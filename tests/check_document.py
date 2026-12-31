"""PDF layout, pagination, navigation and answer checks shared by service scenarios."""
from pathlib import Path
import sys

import pymupdf

bank = [
    [["tag", "A"], ["text", "证明"], ["inline", r"\frac{a}{b}"]],
    [["tag", "B"], ["text", "计算"], ["block", r"\sqrt{x^2+1}"]],
    [["tag", "C"], ["text", "Unused独孤"]],
]


def check(condition, detail):
    if not condition:
        raise RuntimeError(detail)


def check_no_header(page):
    check(all(w[1] >= 32 for w in page.get_text("words")), "unexpected header text")
    check(all(a["from"].y0 >= 32 for a in page.get_links()), "invisible header link")


def check_center(page, label):
    check_no_header(page)
    footer = [w for w in page.get_text("words") if w[1] > 805 and w[4] == label]
    check(len(footer) == 1 and abs((footer[0][0]+footer[0][2]-page.rect.width)/2) < 1,
          f"page number {label} is not centered")


def check_study(post):
    short = dict(answer=[["text", "答案甲"]], explanation=[["text", "解析甲"]])
    long = dict(answer=[["inline", "x^2"]], explanation=[["text", "步骤\n" * 95 + "解析结束"]])
    spec = dict(title="练习", solutions=[short, long])
    answers = [dict(answer=item["answer"]) for item in (short, long)]
    # Duplicate display tags cannot serve as jump keys.
    rows = [[["tag", "0007 / Q14"], *bank[0][1:]]] * 2
    for override in (dict(question_ids=["Q14", "Q18"]),
                     dict(solutions=[long]), dict(solutions=[short, answers[1]]),
                     dict(solutions=[short, dict(long, explanation=[])]),
                     dict(solutions=[short, dict(long, answer=[])])):
        post(dict(document={**spec, **override}, questions=rows), 422)
    for key in ("duplex", "qr_codes", "watermark", "independent_pages", "subject",
                "keywords", "header", "footer"):
        post(dict(document={**spec, key: True}, questions=rows), 422)
    for key in ("author", "description"):
        for bad_val in (True, "   ", "a" * 129, "a\nb"):
            post(dict(document={**spec, key: bad_val}, questions=rows), 422)
    with pymupdf.open(stream=post(dict(document=dict(title="练习", solutions=answers),
                                       questions=rows), 200)) as doc:
        check(len(doc) == 2 and doc.get_toc()[0] == [1, "参考答案", 2], "answer-only outline")
        check("答案甲" in doc[1].get_text() and all("解析" not in p.get_text() for p in doc),
              "unexpected explanation in answer-only edition")
        check([a["page"] for a in doc[0].get_links()] == [1, 1] and
              [a["page"] for a in doc[1].get_links()] == [0, 0], "answer-only links")
        key = doc[1]
        check_center(key, "002")
        check("参考答案" not in key.get_text() and "返回原题" not in key.get_text(),
              "repeated answer banners")
        for i, link in enumerate(key.get_links()):
            check(link["from"].intersects(key.search_for(f"{i+1}.")[0]), "answer number backlink")
    indexed = dict(spec, sections=[dict(start=1, path=["数学", "微分"])])
    with pymupdf.open(stream=post(dict(document=indexed, questions=rows), 200)) as doc:
        for i, page in enumerate(doc):
            check_center(page, f"{i+1:03}")
            if i:
                footer = page.search_for(f"{i+1:03}")[-1]
                check(any(a["page"] == 0 and a["from"].intersects(footer) for a in page.get_links()),
                      "missing footer link to contents")
    one_column = dict(title="答案", solutions=answers, answer_columns=1,
                      question_numbering="parentheses", density="compact")
    with pymupdf.open(stream=post(dict(document=one_column, questions=rows), 200)) as doc:
        links = doc[1].get_links()
        check(links[0]["from"].x0 == links[1]["from"].x0 and
              links[0]["from"].y0 < links[1]["from"].y0, "single-column answers split")
        for page in doc:
            check(all(page.search_for(f"({n})") for n in (1, 2)), "inconsistent question labels")
    count = 90
    compact = dict(title="答案", solutions=[answers[0]] * count)
    with pymupdf.open(stream=post(dict(document=compact, questions=rows * (count//2)), 200)) as doc:
        first = doc.get_toc()[0][2]-1
        forward = [(i, a) for i in range(first) for a in doc[i].get_links()]
        reverse = [(i, a) for i in range(first, len(doc)) for a in doc[i].get_links()]
        check(len(doc)-first == 2 and len(forward) == len(reverse) == count,
              "compact answer pagination")
        for page in range(first, len(doc)):
            cells = [a["from"] for a in doc[page].get_links()]
            check(len(cells) % 2 == 0, "answer pair split across pages")
            bottom = 0
            for left, right in zip(cells[::2], cells[1::2]):
                check(right.x0-left.x0 > 250 and abs(left.y0-right.y0) < .1
                      and left.y0 > bottom, "answers must run left to right, then down")
                bottom = left.y1
        for (question, target), (answer, back) in zip(forward, reverse):
            check(target["page"] == answer and back["page"] == question and
                  abs(back["from"].x0-target["to"].x) < 55 and
                  0 < back["from"].y0-target["to"].y < 24, "compact answer destination")
    mixed = dict(solutions=[answers[0], dict(answer=[["inline", r"\dfrac{1}{2}"],
                                                    ["text", "\n下一行\n末行"]]), answers[1]])
    with pymupdf.open(stream=post(dict(document=mixed, questions=rows + rows[:1]), 200)) as doc:
        key = doc[-1]
        left, right, last = [a["from"] for a in key.get_links()]
        check(abs(left.y0-right.y0) < .1 and right.x0-left.x0 > 250
              and last.x0 == left.x0 and last.y0 > key.search_for("末行")[0].y1,
              "odd answer should start below the taller cell in the left column")
        for i, cell in enumerate((left, right, last), 1):
            check(cell.intersects(key.search_for(f"{i}.")[0]), "misordered answer number")
    with pymupdf.open(stream=post(dict(document=spec, questions=rows), 200)) as doc:
        check(all(" / Q" not in page.get_text() for page in doc) and
              "参考答案" not in doc[0].get_text(), "question metadata visible")
        for i, link in enumerate(doc[0].get_links()):
            number = doc[0].search_for(f"{i+1}.")[0]
            check(number.intersects(link["from"]) and link["from"].x1 <= doc[0].search_for("证明")[i].x0+1,
                  "answer target must be on the number")
        check(not doc.get_page_labels() and "002" in doc[1].get_text(), "solution page number")
        check(doc.get_toc()[0] == [1, "参考答案与解析", 2], "solution bookmark")
        links = doc[0].get_links()
        check([a["page"] for a in links] == [1, 2], "solution links")
        check(all("在线练习" not in page.get_text() and
                  all(a["kind"] == pymupdf.LINK_GOTO for a in page.get_links())
                  for page in doc), "external practice link in PDF")
        check("答案甲" in doc[1].get_text() and "解析结束" in doc[-1].get_text(), "lost explanation")
        for page in list(doc)[1:]:
            check("返回原题" not in page.get_text() and "参考答案" not in page.get_text(),
                  "repeated solution banners")
            for link in page.get_links():
                check(link["from"].width <= 32.1 and any(link["from"].intersects(number)
                      for label in ("1.", "2.") for number in page.search_for(label)),
                      "solution backlink should sit on its question number")
        check("续" in doc[-1].get_text(), "missing solution continuation marker")
        start = doc[1].get_links()[0]
        end = doc[-1].get_links()[0]
        check(start["page"] == end["page"] == 0 and start["to"].y < end["to"].y,
              "wrong return target on continuation")
    with pymupdf.open(stream=post(rows, 200)) as doc:
        check(len(doc) == 1 and not doc[0].get_links() and "答案甲" not in doc[0].get_text(),
              "answers leaked across requests")


def check_document(post):
    spec = dict(title="数学练习")
    def export(sections, status=200):
        return post(dict(document=dict(spec, sections=sections), questions=bank), status)

    for key, value in [("answer_columns", 0), ("answer_columns", 3), ("answer_columns", "2"),
                       ("density", "tight"), ("contents", True), ("chapter_numbering", "bad"),
                       ("chapter_headings", "bad"), ("question_numbering", "bad")]:
        post(dict(document={**spec, key: value}, questions=bank), 422)
    def spacing(density):
        params = dict(spec, density=density)
        with pymupdf.open(stream=post(dict(document=params, questions=bank), 200)) as doc:
            page = doc[0]
            return page.search_for("2.")[0].y0 - page.search_for("1.")[0].y0
    check(spacing("compact") < spacing("standard") < spacing("spacious"), "density order")
    check(abs(spacing("spacious") - spacing("compact") - (25*72/25.4 - 6)) < .1,
          "preset question spacing changed")
    for removed in (dict(cover=True), dict(answer_space_mm=20)):
        post(dict(document={**spec, **removed}, questions=bank), 422)
    wrapped = [[["tag", "0012 / Q87"], ["text", "已知" + "数学" * 32]]]
    with pymupdf.open(stream=post(dict(document=spec, questions=wrapped), 200)) as doc:
        spans = [span for block in doc[0].get_text("dict")["blocks"]
                 for line in block.get("lines", []) for span in line["spans"]]
        number = next(span for span in spans if span["text"] == "1.")
        lines = [span for span in spans if "数学数学" in span["text"]]
        check(len(lines) > 1 and abs(number["origin"][1] - lines[0]["origin"][1]) < 0.1
              and all(abs(line["origin"][0] - lines[0]["origin"][0]) < 0.1 for line in lines)
              and number["color"] == 0, "number baseline or hanging indent")
    first = dict(start=1, path=["数学", "微分", "基础"])
    second = dict(start=2, path=["数学", "积分"])
    for style, label in [("chinese", "第一章"), ("arabic", "第1章"), ("decimal", "02.01"), ("none", "")]:
        params = dict(spec, chapter_numbering=style, contents="by_subject",
                      sections=[first, second, dict(start=3, path=["代数", "矩阵"])])
        with pymupdf.open(stream=post(dict(document=params, questions=bank), 200)) as doc:
            check(len(doc) == 3 and doc[1].get_links()[0]["page"] == 2, "subject contents pages")
            check([2, (label+" 矩阵").strip(), 3] in doc.get_toc(), "chapter bookmark")
            for i in (1, 2):
                check("矩阵" in doc[i].get_text() and (not label or label in doc[i].get_text()),
                      "chapter numbering mismatch")
    for mode, count in [("first", 1), ("all", 2), ("none", 0)]:
        params = dict(spec, contents="none", chapter_headings=mode,
                      sections=[first, second, dict(first, start=3)])
        with pymupdf.open(stream=post(dict(document=params, questions=bank), 200)) as doc:
            check(len(doc) == 1 and not doc[0].get_links() and
                  [2, "第一章 微分", 1] in doc.get_toc(), "hidden contents lost bookmarks")
            check(doc[0].get_text().count("第一章") == count, "chapter heading frequency")
            if count:
                page = doc[0]
                marker = page.search_for("第一章")[0]
                title = page.search_for("微分")[0]
                stem = page.search_for("证明")[0]
                check(marker.x1 < title.x0 and abs(title.x0 - stem.x0) < 1
                      and title.height > stem.height, "chapter title must align with the question text")
    for sections in ([second], [first, first], [first, dict(second, start=4)],
                     [dict(first, path=["数学", " "])], [dict(first, path=["数学"])]):
        export(sections, 422)
    with pymupdf.open(stream=export([])) as doc:
        check(not doc.get_toc() and not doc[0].get_links(), "unexpected directory")
        check_no_header(doc[0])
    with pymupdf.open(stream=export([first, second, dict(first, start=3)])) as doc:
        check(doc.metadata["title"] == spec["title"] and doc.metadata["author"] == ""
              and doc.metadata["subject"] == "" and doc.metadata["creator"] == "pagex",
              f"unexpected default document metadata: {doc.metadata}")
        check(len(doc) == 2 and doc.get_toc()[0] == [1, "目录", 1], "wrong contents pages")
        check([3, "基础", 2] in doc.get_toc(), "missing nested bookmark")
        links = doc[0].get_links()
        check(len(links) == 2 and all(a["page"] == 1 for a in links), "wrong destinations")
        segments = [entry[3]["to"].y for entry in doc.get_toc(False)
                    if entry[1] in ("第 1 题起", "第 3 题起") and entry[0] == 3]
        check(len(segments) == 2 and segments[0] == links[0]["to"].y < links[1]["to"].y < segments[1],
              "repeated chapter bookmarks lost original positions")
        check(doc[0].get_text().count("微分") == 1, "duplicated chapter row")
        check(doc[1].get_links()[0]["page"] == 0, "missing return link")
        for i, page in enumerate(doc):
            footer = [w[4] for w in page.get_text("words") if w[1] > 805]
            check(footer == [f"{i+1:03}"], "footer should only show the page number")
            check_center(page, footer[0])
            if i:
                check(page.get_links()[0]["from"].intersects(page.search_for(footer[0])[-1]),
                      "return link must cover the page number")
        colors = {span["color"] for page in doc for block in page.get_text("dict")["blocks"]
                  for line in block.get("lines", []) for span in line["spans"]}
        check(colors == {0, 0x484848}, f"expected black text and neutral page numbers, got {colors}")
        fonts_dir = Path(sys.argv[2]) / "fonts"
        if (fonts_dir / "NotoSerifSC-Regular.otf").exists():
            spans = [span for block in doc[1].get_text("dict")["blocks"]
                     for line in block.get("lines", []) for span in line["spans"]]
            for text, face in [("证明", "NotoSerifSC-Regular"), ("微分", "NotoSerifSC-Bold")]:
                check(any(text in span["text"] and face in span["font"] for span in spans),
                      f"expected {face} for {text}")
        has_custom_sans = any(
            (fonts_dir / name).exists()
            for name in ("gb.ttc", "gb.ttf", "gb.otf", "sans.ttc", "sans.ttf", "sans.otf")
        )
        if not has_custom_sans and (fonts_dir / "NotoSansSC-Regular.otf").exists():
            spans = [span for block in doc[1].get_text("dict")["blocks"]
                     for line in block.get("lines", []) for span in line["spans"]]
            for text, face in [("1.", "NotoSansSC-Bold"), ("002", "NotoSansSC-Regular")]:
                check(any(text in span["text"] and face in span["font"] for span in spans),
                      f"expected {face} for {text}")
    meta_doc = dict(spec, author="Test Author", description="Test Description")
    with pymupdf.open(stream=post(dict(document=meta_doc, items=bank), 200)) as doc_items, \
         pymupdf.open(stream=post(dict(document=meta_doc, questions=bank), 200)) as doc_qs:
        check(doc_items.metadata["author"] == "Test Author"
              and doc_items.metadata["subject"] == "Test Description"
              and doc_items.metadata["creator"] == "pagex", "custom metadata not written")
        check(len(doc_items) == len(doc_qs)
              and [p.get_text() for p in doc_items] == [p.get_text() for p in doc_qs],
              "items alias output differs from questions")
    post(dict(document=spec, questions=bank, items=bank), 422)
    post(dict(document=spec, items=bank, questions=None), 422)
    post(dict(document=spec, questions=bank, items=None), 422)
    post(dict(document=spec), 422)
    variant = dict(sections=[first, second], density="spacious")
    with pymupdf.open(stream=post(dict(document=variant, questions=bank*6), 200)) as doc:
        check(len(doc) >= 4 and not doc.get_page_labels(), "expected multi-page document")
        check(doc.metadata["title"] == "练习册", "missing default title")
        check(doc.get_toc()[0] == [1, "目录", 1] and "第一章" not in doc[0].get_text(),
              "compact directory must start on page one without chapter numbers")
        check(doc[0].get_links()[0]["page"] == 1 and doc[1].get_links()[0]["page"] == 0,
              "directory destinations")
        catalog = doc.pdf_catalog()
        check("Duplex" not in doc.xref_get_key(catalog, "ViewerPreferences")[1]
              and doc.xref_get_key(catalog, "PageLayout")[0] == "null", "forced viewer layout")
        for i in range(1, len(doc)):
            page = doc[i]
            x = page.search_for("证明")[0].x0 if page.search_for("证明") else page.search_for("计算")[0].x0
            check(abs(x - (14*72/25.4 + 32)) < 1, "inconsistent page margin")
            check_center(page, f"{i+1:03}")
    sections = [dict(start=i+1, path=["学科", f"章节{i}"]) for i in range(55)]
    with pymupdf.open(stream=post(dict(document=dict(spec, sections=sections),
                                      questions=[bank[0]] * 55), 200)) as doc:
        links = [link for page in list(doc)[:3] for link in page.get_links()]
        check(len(links) == 55 and links[0]["page"] == 3 and links[-1]["page"] == len(doc)-1,
              "multi-page directory or last-page balancing lost a link")
