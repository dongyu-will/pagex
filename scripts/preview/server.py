"""Loopback-only workbench. The renderer and Docker image do not serve this UI."""
import http.client
import json
import os
import re
import secrets
from collections import OrderedDict
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Lock

import pymupdf

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BANK_ENV = os.getenv("PREVIEW_BANK_DIR", "").strip()
BANK = Path(BANK_ENV) if BANK_ENV else None
PORT = int(os.getenv("PREVIEW_PORT", "8788"))
RENDER_PORT = int(os.getenv("PAGEX_HOST_PORT", os.getenv("PDF_HOST_PORT", "8787")))

LIMIT = 8 * 1024 * 1024
FILES = {"/": ("index.html", "text/html"), "/app.js": ("app.js", "text/javascript"),
         "/app.css": ("app.css", "text/css")}
# PyMuPDF must never be entered concurrently, even for different documents.
lock = Lock()
documents = OrderedDict()


def expand_paths(count, sections):
    if not sections:
        return None
    paths = [None] * count
    for idx, section in enumerate(sections):
        start = section["start"] - 1
        end = sections[idx + 1]["start"] - 1 if idx + 1 < len(sections) else count
        for pos in range(start, end):
            paths[pos] = section["path"]
    return paths


def catalog():
    if BANK is None or not (BANK / "rows.json").exists():
        sample = json.loads((ROOT / "examples/document.json").read_bytes())
        doc = sample["document"]
        rows = sample.get("items") or sample["questions"]
        data = dict(title=doc.get("title", "练习册"), rows=rows)
        paths = expand_paths(len(rows), doc.get("sections"))
        if paths:
            data["paths"] = paths
        if doc.get("solutions"):
            data["solutions"] = doc["solutions"]
        if doc.get("notes"):
            data["notes"] = doc["notes"]
        return data
    rows = json.loads((BANK / "rows.json").read_bytes())
    current = json.loads((BANK / "current.json").read_bytes())
    ids = current["questionIds"]
    if ids != [row[0][1].split()[-1] for row in rows]:
        raise ValueError("题目顺序与题库索引不一致")
    directory = current["meta"]["directoryByQuestionId"]
    data = dict(
        title=current.get("title") or BANK.name,
        rows=rows,
        paths=[directory[k]["path"] for k in ids],
    )
    if (BANK / "solutions.json").exists():
        saved = json.loads((BANK / "solutions.json").read_bytes())
        if (saved["revision"] != current["revision"] or saved["questionIds"] != ids
                or len(saved["solutions"]) != len(rows)):
            raise ValueError("答案版本或题序不匹配，请更新 solutions.json")
        data["solutions"] = saved["solutions"]
    return data


class Handler(BaseHTTPRequestHandler):
    def reply(self, status, data, mime="text/plain; charset=utf-8", extra_headers=None):
        if isinstance(data, str):
            data = data.encode()
        self.send_response(status)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Cross-Origin-Resource-Policy", "same-origin")
        self.send_header("Content-Security-Policy", "default-src 'self'; img-src 'self' blob: data:; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'")
        if extra_headers:
            for key, value in extra_headers.items():
                self.send_header(key, value)
        self.end_headers()
        self.wfile.write(data)

    def send_json(self, obj):
        self.reply(200, json.dumps(obj, ensure_ascii=False, separators=(",", ":")), "application/json")

    @property
    def host(self):
        return f"127.0.0.1:{self.server.server_port}"

    def allowed(self):
        return (self.headers.get("Host") == self.host
                and self.headers.get("Origin", "http://" + self.host) == "http://" + self.host
                and self.headers.get("Sec-Fetch-Site", "none") in ("same-origin", "none"))

    def do_GET(self):
        # Direct links from chat can be cross-site navigations. Only the empty UI shell is public.
        if self.headers.get("Host") != self.host or (self.path != "/" and not self.allowed()):
            return self.reply(403, "仅限本机访问")
        if self.path in FILES:
            file, mime = FILES[self.path]
            return self.reply(200, (HERE / file).read_bytes(), mime + "; charset=utf-8")
        if self.path == "/bank":
            try:
                return self.send_json(catalog())
            except (OSError, ValueError, KeyError, IndexError, TypeError) as e:
                return self.reply(422, f"本地题库读取失败，{e}")
        match = re.fullmatch(r"/pdf/([0-9a-f]{32})(?:/([1-9]\d{0,5}))?", self.path)
        if not match:
            return self.reply(404, "未找到页面")
        token, page = match.groups()
        with lock:
            if token not in documents:
                return self.reply(410, "预览已过期，请重新生成")
            pdf, doc = documents[token]
            if page:
                if int(page) > len(doc):
                    return self.reply(404, "页码超出范围")
                sheet = doc[int(page)-1]
                links = [[a["page"]+1, *a["from"], a["to"].x, a["to"].y]
                         for a in sheet.get_links() if a["kind"] == pymupdf.LINK_GOTO]
                png = sheet.get_pixmap(matrix=pymupdf.Matrix(2.5, 2.5)).tobytes("png")
        if not page:
            return self.reply(200, pdf, "application/pdf")
        return self.reply(200, png, "image/png", {"X-Links": json.dumps(links, separators=(",", ":"))})

    def do_POST(self):
        if not self.allowed() or self.path not in ("/render", "/export"):
            return self.reply(403, "仅限本机渲染")
        if self.headers.get_content_type() != "application/json":
            return self.reply(415, "请使用 JSON")
        length = self.headers.get("Content-Length", "")
        if not re.fullmatch(r"[0-9]{1,8}", length):
            return self.reply(411, "缺少有效的 Content-Length")
        if not 0 < int(length) <= LIMIT:
            return self.reply(413, "请求须在 8 MiB 以内")
        conn = http.client.HTTPConnection("127.0.0.1", RENDER_PORT, timeout=90)
        try:
            conn.request("POST", "/render", self.rfile.read(int(length)), {"Content-Type": "application/json"})
            res = conn.getresponse()
            pdf = res.read()
            if res.status != 200:
                return self.reply(res.status, pdf)
            if not pdf.startswith(b"%PDF-"):
                return self.reply(502, "PDF 生成服务未返回 PDF")
            elapsed = res.getheader("Server-Timing", "").partition("dur=")[2]
        except (OSError, http.client.HTTPException):
            return self.reply(502, f"无法连接本地 PDF 生成服务，请检查端口 {RENDER_PORT}")
        finally:
            conn.close()
        if self.path == "/export":
            return self.reply(200, pdf, "application/pdf")
        token = secrets.token_hex(16)
        with lock:
            doc = pymupdf.open(stream=pdf, filetype="pdf")
            targets = [item[1:] for item in doc.get_toc() if item[0] == 1]
            documents[token] = (pdf, doc)
            while len(documents) > 3:
                documents.popitem(last=False)[1][1].close()
            result = dict(url="/pdf/"+token, pages=len(doc), size=len(pdf), ms=elapsed, targets=targets)
        self.send_json(result)


if __name__ == "__main__":
    with ThreadingHTTPServer(("127.0.0.1", PORT), Handler) as server:
        print(f"http://127.0.0.1:{server.server_port}/", flush=True)
        server.serve_forever()
