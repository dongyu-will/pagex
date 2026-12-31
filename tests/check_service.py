"""Exercise the release server with local print resources, including a batch boundary."""
import base64
from concurrent.futures import ThreadPoolExecutor
import http.client
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from xml.etree import ElementTree

import pymupdf

from check_document import bank, check, check_center, check_document, check_no_header, check_study


def check_preview(port, sample):
    script = Path(__file__).resolve().parents[1] / "scripts/preview/server.py"
    proc = subprocess.Popen([sys.executable, str(script)], stdout=subprocess.PIPE, text=True,
                            env=dict(os.environ, PAGEX_HOST_PORT=str(port), PREVIEW_PORT="0"))
    try:
        local_port = int(proc.stdout.readline().strip().rstrip("/").split(":")[-1])

        def fetch(path, status=200, body=None, **headers):
            conn = http.client.HTTPConnection("127.0.0.1", local_port, timeout=10)
            try:
                conn.request("GET" if body is None else "POST", path, body,
                             {"Content-Type": "application/json", **headers})
                res = conn.getresponse()
                data = res.read()
                check(res.status == status, f"preview {path} returned {res.status}")
                return data
            finally:
                conn.close()

        check(b'id="reset"' not in fetch("/"), "button shadows form.reset()")
        fetch("/bank", 403, Origin="https://example.org")
        fetch("/bank", 403, Host="example.org")
        fetch("/resources/banks/complete/current.json", 404)
        bank_info = json.loads(fetch("/bank"))
        check(len(bank_info["rows"]) == 3 and bank_info.get("paths") and bank_info.get("solutions"),
              "preview fallback should load examples/document.json")
        check(isinstance(bank_info.get("notes"), list) and len(bank_info["notes"]) == 3
              and any(bank_info["notes"]),
              "preview fallback should preserve sample notes")
        fetch("/render", 422, b"[]")
        info = json.loads(fetch("/render", body=json.dumps(sample).encode()))
        check(info["pages"] == 1 and float(info["ms"]) >= 0, "preview metadata")
        pdf = fetch(info["url"])
        check(len(pdf) == info["size"] and pdf.startswith(b"%PDF-"), "preview download")
        fetch("/export", 403, b"[]", Origin="https://example.org")
        fetch("/export", 422, b"[]")
        for _ in range(3):
            exported = fetch("/export", body=json.dumps(sample).encode())
            check(exported.startswith(b"%PDF-"), "export should return PDF directly")
        # Downloads must not evict the active preview from the three-document cache.
        conn = http.client.HTTPConnection("127.0.0.1", local_port, timeout=10)
        try:
            conn.request("GET", info["url"] + "/1")
            res = conn.getresponse()
            img = res.read()
            check(res.status == 200 and img.startswith(b"\x89PNG"), "preview image")
            check(res.getheader("X-Content-Type-Options") == "nosniff", "preview nosniff")
            check(res.getheader("Cross-Origin-Resource-Policy") == "same-origin", "preview corp")
            check(bool(res.getheader("Content-Security-Policy")), "preview csp")
        finally:
            conn.close()
        conn = http.client.HTTPConnection("127.0.0.1", local_port, timeout=10)
        try:
            conn.putrequest("POST", "/render")
            conn.putheader("Content-Type", "application/json")
            conn.endheaders()
            res = conn.getresponse()
            res.read()
            check(res.status == 411, f"missing content-length returned {res.status}")
        finally:
            conn.close()
        fetch("/pdf/" + info["url"].rsplit("/", 1)[1] + "/2", 404)
    finally:
        proc.terminate()
        proc.wait(timeout=5)


def check_robustness(post):
    dashed = [[["tag", "1"], ["block", r"\begin{array}{c:c}a&b\\\hdashline c&d\end{array}"]]]
    with pymupdf.open(stream=post(dashed, 200)) as pdf:
        check(len(pdf) == 1 and pdf[0].get_drawings(), "dashed array did not render")
    with pymupdf.open(stream=post([[["tag", "1"], ["text", "第一行\r\n第二行\t测试"]]], 200)) as pdf:
        text = pdf[0].get_text()
        check("第一行" in text and "第二行" in text and "测试" in text, "CRLF/tab text lost")
    for bad in [
        [[["tag", "1"], ["text", "计算 😀"]]],
        [[["tag", "1"], ["inline", r"\text{😀}"]]],
        [[["tag", "😀"], ["text", "已知"]]],
        [[["tag", "1"], ["text", "测试\ufffc文字"]]],
        [[["tag", "Q1\nQ2"], ["text", "已知"]]],
        {"document": {"title": "t", "sections": [{"start": 1, "path": ["数学", "极限"]}]},
         "questions": [[["tag", "1"], ["text", "计算 😀"]]]},
    ]:
        post(bad, 422)
        post(bank[:1], 200)
    for payload in [
        [[["tag", "1"], ["inline", "x"], ["text", "。" * 60]]],
        [[["tag", "1"], ["inline", ""], ["text", "。" * 60]]],
        {"document": {"title": "t", "answer_columns": 2,
                      "solutions": [{"answer": [["inline", "x"], ["text", "。" * 25]]}]},
         "questions": [[["tag", "1"], ["text", "题"]]]},
    ]:
        with pymupdf.open(stream=post(payload, 200)) as pdf:
            for page in pdf:
                cmds = page.read_contents()
                check(b"NaN" not in cmds and b"nan" not in cmds and b"inf" not in cmds,
                      "non-finite number in PDF content stream")
                check(re.search(rb"-\d+(?:\.\d+)?\s+Tf", cmds) is None,
                      "negative font size in PDF content stream")
    with pymupdf.open(stream=post([[["tag", "ℝ第一题"], ["text", "已知"]]], 200)) as pdf:
        text = pdf[0].get_text()
        check("ℝ" in text and "第一题" in text and "\x00" not in text, "mixed-script tag broken")
    with pymupdf.open(stream=post({"document": {"title": "测试😀"},
                                   "questions": [[["tag", "1"], ["text", "已知"]]]}, 200)) as pdf:
        check(pdf.metadata["title"] == "测试😀", "metadata title rejected or altered")


def _image_fixtures():
    pm_png = pymupdf.Pixmap(pymupdf.csRGB, (0, 0, 40, 30), True)
    pm_png.set_rect(pm_png.irect, (200, 40, 40, 128))
    pm_jpg = pymupdf.Pixmap(pymupdf.csRGB, (0, 0, 40, 30), False)
    pm_jpg.set_rect(pm_jpg.irect, (40, 120, 220))
    pm_gray = pymupdf.Pixmap(pymupdf.csGRAY, (0, 0, 40, 30), False)
    pm_gray.set_rect(pm_gray.irect, (120,))
    # 1x1 lossless VP8L WebP fixture.
    webp = base64.b64decode("UklGRhoAAABXRUJQVlA4TA4AAAAvAAAAEAcQERGIiP4HAA==")
    return (
        base64.b64encode(pm_png.tobytes("png")).decode(),
        base64.b64encode(pm_jpg.tobytes("jpg")).decode(),
        base64.b64encode(pm_gray.tobytes("jpg")).decode(),
        base64.b64encode(webp).decode(),
    )


def check_images_and_notes(post):
    png_b64, jpg_b64, gray_jpg_b64, webp_b64 = _image_fixtures()
    img_q = [[
        ["tag", "1"],
        ["text", "附图"],
        ["image", {"data": png_b64, "max_width": 60, "max_height": 60}],
        ["image", {"data": jpg_b64, "max_width": 60, "max_height": 60}],
        ["image", {"data": gray_jpg_b64, "max_width": 60, "max_height": 60}],
        ["image", {"data": webp_b64, "max_width": 60, "max_height": 60}],
    ]]
    with pymupdf.open(stream=post(img_q, 200)) as pdf:
        images = pdf[0].get_images(full=True)
        check(len(images) == 4, f"expected 4 embedded images, got {len(images)}")
        for img in images:
            check(img[5] == "DeviceGray", f"expected grayscale image, got {img[5]}")
        rects = [pdf[0].get_image_rects(img[0])[0] for img in images]
        check(abs(rects[0].y0 - rects[1].y0) < 0.5 and rects[1].x0 > rects[0].x1,
              "consecutive images should pack side-by-side")
    for bad in [
        [[["tag", "1"], ["image", {"data": base64.b64encode(b"not an image").decode()}]]],
        [[["tag", "1"], ["image", {"data": base64.b64encode(b"\x89PNG\r\n\x1a\nbad").decode()}]]],
        {"document": {"notes": [[]]}, "questions": bank[:1]},
        {"document": {"notes": [None, None]}, "questions": bank[:1]},
    ]:
        post(bad, 422)
        post(bank[:1], 200)

    # All-null notes must not create an empty appendix.
    with pymupdf.open(stream=post(
        {"document": {"title": "练习", "notes": [None, None]}, "questions": bank[:2]}, 200
    )) as pdf:
        check(len(pdf) == 1 and not pdf.get_toc(), "all-null notes created appendix")

    # 1. Full edition (explanations) + inline notes (with image + multi-page continuation).
    sols_full = [
        {"answer": [["text", "答1"]], "explanation": [["text", "解1"]]},
        {"answer": [["text", "答2"]], "explanation": [["text", "解2"]]},
    ]
    long_note = [
        ["text", "笔记内容\n" * 95 + "笔记末尾"],
        ["image", {"data": png_b64, "max_width": 80}],
    ]
    full_doc = {
        "document": {
            "title": "解析笔记",
            "sections": [{"start": 1, "path": ["数学", "极限"]}],
            "solutions": sols_full,
            "notes": [long_note, None],
        },
        "questions": bank[:2],
    }
    with pymupdf.open(stream=post(full_doc, 200)) as pdf:
        all_text = "".join(p.get_text() for p in pdf)
        check("笔记" in all_text and "笔记末尾" in all_text, "missing inline note text")
        check("续" in all_text, "missing inline note continuation marker")
        check(any(p.get_images(full=True) for p in pdf), "missing note image in full edition")
        check(all(t[1] != "个人笔记" for t in pdf.get_toc()), "full edition should inline notes")

    # 2. Single-column answer-only + inline notes.
    sols_ans = [{"answer": [["text", "答1"]]}, {"answer": [["text", "答2"]]}]
    one_col_doc = {
        "document": {
            "title": "单栏笔记",
            "solutions": sols_ans,
            "answer_columns": 1,
            "notes": [[["text", "单栏备注"]], None],
        },
        "questions": bank[:2],
    }
    with pymupdf.open(stream=post(one_col_doc, 200)) as pdf:
        check(len(pdf) == 2, "single-column answer + note should stay inline")
        check("笔记" in pdf[1].get_text() and "单栏备注" in pdf[1].get_text(),
              "single-column note missing")

    # 3. Two-column answer-only + separate notes appendix.
    two_col_doc = {
        "document": {
            "title": "双栏笔记",
            "sections": [{"start": 1, "path": ["数学", "极限"]}],
            "solutions": sols_ans,
            "answer_columns": 2,
            "notes": [None, [["text", "双栏备注"]]],
        },
        "questions": bank[:2],
    }
    with pymupdf.open(stream=post(two_col_doc, 200)) as pdf:
        toc = pdf.get_toc()
        check(any(t[0] == 1 and t[1] == "个人笔记" for t in toc), "missing notes bookmark")
        check("个人笔记" in pdf[0].get_text(), "missing notes link on contents page")
        check("双栏备注" in pdf[-1].get_text() and "答1" not in pdf[-1].get_text(),
              "two-col note should be in separate appendix")
        check(any(l["page"] == len(pdf) - 1 for l in pdf[0].get_links()),
              "contents page missing link to notes appendix")
        check(any(l["page"] == 0 for l in pdf[-1].get_links()),
              "notes page missing footer link to contents")
        check(any(l["page"] == 1 and l["from"].intersects(pdf[-1].search_for("2.")[0])
                  for l in pdf[-1].get_links()),
              "notes backlink must jump to question page")

    # 4. Practice-only + separate notes appendix (bidirectional question <-> note links).
    prac_doc = {
        "document": {
            "title": "练习笔记",
            "sections": [{"start": 1, "path": ["数学", "极限"]}],
            "notes": [None, [["text", "练习备注"], ["inline", "x^2"]]],
        },
        "questions": bank[:2],
    }
    with pymupdf.open(stream=post(prac_doc, 200)) as pdf:
        check(len(pdf) == 3, f"expected contents + q + notes, got {len(pdf)}")
        check(any(t[0] == 1 and t[1] == "个人笔记" and t[2] == 3 for t in pdf.get_toc()),
              "missing practice notes bookmark")
        check("个人笔记" in pdf[0].get_text(), "missing notes header link in practice mode")
        check(any(l["page"] == 2 for l in pdf[1].get_links()),
              "question number must link to separate note")
        check(any(l["page"] == 1 for l in pdf[2].get_links()),
              "note number must link back to question")
        check("练习备注" in pdf[2].get_text(), "practice note text missing")

    # 5. Cumulative raster pixel budget rejects PNG bombs (9 unique 2800x2800 = 70.56M > 64M).
    bomb_parts = []
    for i in range(9):
        pix = pymupdf.Pixmap(pymupdf.csGRAY, pymupdf.IRect(0, 0, 2800, 2800), False)
        pix.clear_with(255)
        pix.set_pixel(0, 0, (i,))
        bomb_parts.append(["image", {"data": base64.b64encode(pix.tobytes("png")).decode()}])
    err = post([[["tag", "1"], *bomb_parts]], 422)
    check(b"request image pixel budget exceeded" in err, f"unexpected pixel budget error: {err!r}")
    post(bank[:1], 200)


def exercise(workers, compression=None, preload=None, fonts=None, requests=1, fixture=None):
    env = dict(os.environ, PAGEX_PORT="0", PAGEX_WORKERS=str(workers),
               PAGEX_BIND="127.0.0.1", PAGEX_RESOURCES=str(fixture or Path(sys.argv[2]).resolve()))
    env["PAGEX_REQUEST_WORKERS"] = str(requests)
    env.pop("PAGEX_PAGE_COMPRESSION", None)
    env.pop("PAGEX_PRERENDER", None)
    env.pop("PAGEX_PRERENDER_FONTS", None)
    if fonts is not None:
        env["PAGEX_PRERENDER_FONTS"] = fonts
    if preload:
        env["PAGEX_PRERENDER"] = str(preload)
    if compression is not None:
        env["PAGEX_PAGE_COMPRESSION"] = str(compression)
    process = subprocess.Popen(
        [str(Path(sys.argv[1]).resolve())],
        env=env,
        stderr=subprocess.PIPE, text=True,
    )
    try:
        address = process.stderr.readline().strip()
        if preload:
            check(address.startswith("preloaded 3 forms "), address)
            address = process.stderr.readline().strip()
        check(address.startswith("listening on 127.0.0.1:"), address)
        port = int(address.rsplit(":", 1)[1])

        def post(book, status, content_type="application/json"):
            client = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
            try:
                client.request("POST", "/render", json.dumps(book),
                               {"Content-Type": content_type})
                response = client.getresponse()
                data = response.read()
                check(response.status == status, response.status)
                if status == 200:
                    check(response.getheader("Cache-Control") == "private, no-store", "cache policy")
                    check(response.getheader("Content-Type") == "application/pdf", "PDF required")
                return data
            finally:
                client.close()

        sample = json.loads((Path(__file__).resolve().parents[1] / "examples/basic.json").read_text())
        doc_example = json.loads((Path(__file__).resolve().parents[1] / "examples/document.json").read_text())
        if workers == 2 and not preload and compression is None:
            check_preview(port, sample)
        if compression is None and fonts is None:
            check_document(post)
            check_study(post)
            check_robustness(post)
            check_images_and_notes(post)
            with pymupdf.open(stream=post(doc_example, 200)) as pdf:
                toc = pdf.get_toc()
                check(any(t[1] == "目录" for t in toc) and any("参考答案与解析" in t[1] for t in toc),
                      "examples/document.json missing expected bookmarks")
                all_text = "".join(p.get_text() for p in pdf)
                check("笔记" in all_text and "牛顿" in all_text, "examples/document.json lost content")
        if fixture:
            figure = [[["tag", "1"], ["asset", ["figs/color.svg", 1, 80, 40, []]]]]
            with pymupdf.open(stream=post(figure, 200)) as pdf:
                paints = [item[k] for item in pdf[0].get_drawings() for k in ("color", "fill")
                          if item[k] is not None]
                check(len(set(paints)) >= 2 and all(max(c)-min(c) < .01 for c in paints),
                      "SVG fill and stroke must keep distinct gray tones")
        post(sample, 415, "text/plain")
        post([], 422)
        with pymupdf.open(stream=post(sample, 200)) as pdf:
            text = pdf[0].get_text()
            check_center(pdf[0], "1")
            check("DEMO-1" in text and "DEMO-2" in text, "example lost content")
        book = [[["tag", f"{i:04} / Q{i}"], ["text", "求"], ["inline", "x^2"], ["text", "。"]]
                for i in range(1, 102)]
        bad = [["tag", "bad"], ["asset", ["../missing.svg", 1, 20, 30, []]]]
        error = post(book[:100] + [bad], 422)
        check(b"question 101:" in error, "wrong error index across batches")
        mixed = [[["tag", "第九题"], ["inline", "x^2"], ["block", "x^2"]]]
        with pymupdf.open(stream=post(mixed, 200)) as pdf:
            check("第九题" in pdf[0].get_text(), "non-ASCII question tag lost")
            check_no_header(pdf[0])
        with pymupdf.open(stream=post(book, 200)) as pdf:
            text = "".join(page.get_text() for page in pdf)
            numbers = [w[4] for page in pdf for w in page.get_text("words")
                       if w[4].endswith(".") and w[4][:-1].isdigit()]
            check(numbers == [f"{i}." for i in range(1, 102)] and " / Q" not in text, "lost batch")
            check("100." in pdf[-1].get_text(), "forced break at batch boundary")
            pixels = [page.get_pixmap().digest for page in pdf]
            commands = [page.read_contents() for page in pdf]
            page_refs = {ref for page in pdf for ref in page.get_contents()}
            compressed = [pdf.xref_stream_raw(ref) for ref in sorted(page_refs)]
            resources = [pdf.xref_stream_raw(ref) for ref in range(1, pdf.xref_length())
                         if ref not in page_refs and pdf.xref_is_stream(ref)
                         and ref != pdf.xref_xml_metadata()]
            # Krilla derives these two IDs from the compressed document bytes.
            metadata = ElementTree.fromstring(pdf.get_xml_metadata())
            for key in ("InstanceID", "DocumentID"):
                node = metadata.find(".//{http://ns.adobe.com/xap/1.0/mm/}" + key)
                check(node is not None and node.text, f"missing XMP {key}")
                node.text = ""
            check(resources and compressed, "expected embedded fonts and page streams")
        with pymupdf.open(stream=post(book[:1], 200)) as pdf:
            check(len(pdf) == 1 and "2." not in pdf[0].get_text(), "stale pages")
        for length, columns in [(1, 4), (13, 2), (28, 1)]:
            question = [["tag", "0001 / Q1"], ["text", "选择"]]
            for letter in "ABCD":
                question.extend([["opt", letter + ". "], ["text", "例" * length]])
            with pymupdf.open(stream=post([question], 200)) as pdf:
                labels = [word for word in pdf[0].get_text("words")
                          if word[4] in ("A.", "B.", "C.", "D.")]
                check([w[4] for w in labels] == ["A.", "B.", "C.", "D."], labels)
                check(len({round(w[0]) for w in labels}) == columns, labels)
        # Reorder, retag, repeat and edit a known question without changing its tag.
        trial = [[["tag", f"R{i}"], *bank[i % 2][1:]] for i in range(21)]
        trial[5] = [["tag", "B"], ["text", "Edited"], ["inline", "y^3"]]
        with pymupdf.open(stream=post(trial, 200)) as pdf:
            actual = "".join(page.get_text() for page in pdf)
            check("Edited" in actual and "Unused" not in actual, "stale or unselected question")
            forms = [ref for ref in range(1, pdf.xref_length())
                     if pdf.xref_get_key(ref, "Subtype")[1] == "/Form"]
            check(len(forms) == (2 if preload else 0), "form reuse or isolation failed")
            proof = (actual, [page.get_pixmap(dpi=144).digest for page in pdf])
        with pymupdf.open(stream=post([trial[5]], 200)) as pdf:
            check(not pdf[0].get_xobjects(), "unmatched request retained forms")
        if preload:
            # Switching selections must discard the previous request's glyphs.
            for selected, present, absent in [(2, "独", "证"), (0, "证", "独")]:
                with pymupdf.open(stream=post([bank[selected]], 200)) as pdf:
                    check(present in pdf[0].get_text(), "missing selected glyph")
                    refs = {f[0] for f in pdf[0].get_fonts(full=True) if f[-1]}
                    maps = b"".join(pdf.xref_stream(int(pdf.xref_get_key(ref, "ToUnicode")[1].split()[0]))
                                    for ref in refs).lower()
                    check(f"<{ord(present):04x}>".encode() in maps, "missing form Unicode map")
                    check((f"<{ord(absent):04x}>".encode() in maps) == (fonts == "shared"),
                          "unexpected unselected glyph in font subset")
        if requests == 2:
            books = [trial, [bank[0]], [bank[2]], sample, [trial[5]]]
            reference = [post(book, 200) for book in books]
            # 100 Continue proves a worker has entered the request body reader.
            # Keep it occupied until another worker completes a different PDF.
            pending = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
            try:
                body = json.dumps(books[0]).encode()
                pending.putrequest("POST", "/render")
                pending.putheader("Expect", "100-continue")
                pending.putheader("Content-Type", "application/json")
                pending.putheader("Content-Length", str(len(body)))
                pending.endheaders()
                with pending.sock.makefile("rb") as stream:
                    check(stream.readline().split()[1] == b"100", "missing continue")
                    http.client.parse_headers(stream)
                check(post(books[1], 200) == reference[1], "second worker blocked or changed PDF")
                pending.send(body)
                check(pending.getresponse().read() == reference[0], "pending request changed PDF")
            finally:
                pending.close()
            with ThreadPoolExecutor(max_workers=6) as pool:
                actual = list(pool.map(lambda book: post(book, 200), books * 5))
            check(actual == reference * 5, "concurrent responses differ from isolated PDFs")
        return (pixels, text, commands, resources, ElementTree.tostring(metadata), proof), compressed
    finally:
        process.terminate()
        process.wait(timeout=5)


default = exercise(2)
with tempfile.TemporaryDirectory() as folder:
    fixture = Path(folder)
    (fixture / "fonts").symlink_to(Path(sys.argv[2]).resolve() / "fonts", target_is_directory=True)
    (fixture / "figs").mkdir()
    (fixture / "figs/color.svg").write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" width="80" height="40">'
        '<rect x="2" y="2" width="76" height="36" fill="red" stroke="blue"/></svg>')
    check(exercise(1, compression=3, fixture=fixture) == default, "fixture changed ordinary PDFs")
check(exercise(1) == default, "worker counts changed output")
check(exercise(2, 3) == default, "expected level 3 by default")
streams = [default[1]]
for level in (1, 6):
    content, encoded = exercise(2, level)
    check(content == default[0], f"level {level} changed content or resources")
    check(encoded not in streams, f"level {level} ignored")
    streams.append(encoded)
bad = subprocess.run([str(Path(sys.argv[1]).resolve())], timeout=5, capture_output=True,
                     env=dict(os.environ, PAGEX_PAGE_COMPRESSION="2", PAGEX_PORT="0"))
check(bad.returncode != 0 and b"PAGEX_PAGE_COMPRESSION" in bad.stderr, "invalid level accepted")
bad = subprocess.run([str(Path(sys.argv[1]).resolve())], timeout=5, capture_output=True,
                     env=dict(os.environ, PAGEX_PRERENDER_FONTS="typo", PAGEX_PORT="0"))
check(bad.returncode != 0 and b"PAGEX_PRERENDER_FONTS" in bad.stderr, "invalid font mode accepted")
bad = subprocess.run([str(Path(sys.argv[1]).resolve())], timeout=5, capture_output=True,
                     env=dict(os.environ, PAGEX_REQUEST_WORKERS="3", PAGEX_PORT="0"))
check(bad.returncode != 0 and b"PAGEX_REQUEST_WORKERS" in bad.stderr, "invalid request workers accepted")
with tempfile.TemporaryDirectory() as directory:
    source = Path(directory) / "book.json"
    # Leave a gap in the font codes between the two selected forms.
    source.write_text(json.dumps([bank[0], bank[2], bank[1]]))
    for workers in (1, 2):
        check(exercise(workers, preload=source) == default, "default font subset changed output")
        check(exercise(workers, preload=source, fonts="shared") == default,
              "shared fonts changed output")
        check(exercise(workers, preload=source, fonts="subset") == default,
              "sparse font mapping changed output")
    check(exercise(2, preload=source, requests=2) == default, "request workers changed output")
    source.write_text("[]")
    bad = subprocess.run([str(Path(sys.argv[1]).resolve())], timeout=10, capture_output=True,
                         env=dict(os.environ, PAGEX_PRERENDER=str(source), PAGEX_PORT="0",
                                  PAGEX_RESOURCES=str(Path(sys.argv[2]).resolve())))
    check(bad.returncode != 0 and b"empty book" in bad.stderr, "invalid preload accepted")
    # Empty PAGEX_PRERENDER disables preloading cleanly.
    proc = subprocess.Popen([str(Path(sys.argv[1]).resolve())], stderr=subprocess.PIPE, text=True,
                            env=dict(os.environ, PAGEX_PRERENDER="", PAGEX_PORT="0",
                                     PAGEX_BIND="127.0.0.1",
                                     PAGEX_RESOURCES=str(Path(sys.argv[2]).resolve())))
    try:
        line = proc.stderr.readline().strip()
        check(line.startswith("listening on 127.0.0.1:"), f"empty prerender failed: {line}")
    finally:
        proc.terminate()
        proc.wait(timeout=5)
    # Non-font files in fonts/ must be ignored.
    fixture = Path(directory) / "res"
    (fixture / "fonts").mkdir(parents=True)
    (fixture / "figs").mkdir()
    ignored_names = {"KaTeX_Main-Regular.woff2", "KaTeX_LICENSE.txt"}
    for font_file in (Path(sys.argv[2]).resolve() / "fonts").iterdir():
        if font_file.name not in ignored_names:
            (fixture / "fonts" / font_file.name).symlink_to(font_file)
    with open(fixture / "fonts" / "KaTeX_Main-Regular.woff2", "xb") as out:
        out.write(b"ignored")
    with open(fixture / "fonts" / "KaTeX_LICENSE.txt", "xb") as out:
        out.write(b"ignored")
    proc = subprocess.Popen([str(Path(sys.argv[1]).resolve())], stderr=subprocess.PIPE, text=True,
                            env=dict(os.environ, PAGEX_PORT="0", PAGEX_BIND="127.0.0.1",
                                     PAGEX_RESOURCES=str(fixture)))
    try:
        line = proc.stderr.readline().strip()
        check(line.startswith("listening on 127.0.0.1:"), f"extra font files failed: {line}")
    finally:
        proc.terminate()
        proc.wait(timeout=5)
    # Preloading a dashed-line question (and a duplicate) succeeds and matches dynamic render.
    dashed = [[["tag", "1"], ["block", r"\begin{array}{c:c}a&b\\\hdashline c&d\end{array}"]]]
    source.write_text(json.dumps(dashed + dashed))
    proc_dyn = subprocess.Popen([str(Path(sys.argv[1]).resolve())], stderr=subprocess.PIPE, text=True,
                                env=dict(os.environ, PAGEX_PORT="0", PAGEX_BIND="127.0.0.1",
                                         PAGEX_RESOURCES=str(Path(sys.argv[2]).resolve())))
    proc_pre = subprocess.Popen([str(Path(sys.argv[1]).resolve())], stderr=subprocess.PIPE, text=True,
                                env=dict(os.environ, PAGEX_PRERENDER=str(source), PAGEX_PORT="0",
                                         PAGEX_BIND="127.0.0.1",
                                         PAGEX_RESOURCES=str(Path(sys.argv[2]).resolve())))
    try:
        p_dyn = int(proc_dyn.stderr.readline().strip().rsplit(":", 1)[1])
        first = proc_pre.stderr.readline().strip()
        check(first.startswith("preloaded 1 forms "), f"expected deduped dashed preload: {first}")
        p_pre = int(proc_pre.stderr.readline().strip().rsplit(":", 1)[1])
        def render_on(port):
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
            try:
                conn.request("POST", "/render", json.dumps(dashed),
                             {"Content-Type": "application/json"})
                res = conn.getresponse()
                data = res.read()
                check(res.status == 200, f"dashed render status {res.status}")
                with pymupdf.open(stream=data) as doc:
                    return doc[0].get_text(), doc[0].get_pixmap(dpi=144).digest
            finally:
                conn.close()
        check(render_on(p_dyn) == render_on(p_pre), "preloaded dashed PDF differs from dynamic")
    finally:
        for p in (proc_dyn, proc_pre):
            p.terminate()
            p.wait(timeout=5)
    # Preloading skips questions containing inline raster images.
    png_b64, _, _, _ = _image_fixtures()
    mixed_bank = [bank[0], [["tag", "img"], ["image", {"data": png_b64}]]]
    source.write_text(json.dumps(mixed_bank))
    proc = subprocess.Popen([str(Path(sys.argv[1]).resolve())], stderr=subprocess.PIPE, text=True,
                            env=dict(os.environ, PAGEX_PRERENDER=str(source), PAGEX_PORT="0",
                                     PAGEX_BIND="127.0.0.1",
                                     PAGEX_RESOURCES=str(Path(sys.argv[2]).resolve())))
    try:
        first = proc.stderr.readline().strip()
        check(first.startswith("preloaded 1 forms "), f"preload should skip image q: {first}")
    finally:
        proc.terminate()
        proc.wait(timeout=5)
print("PDF service checks passed")
