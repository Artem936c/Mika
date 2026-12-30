"""Try to recover synthetic private data independently of Mika."""
from io import BytesIO
from pathlib import Path
import argparse
import json
import re

import fitz
from PIL import Image
import pypdf

from pdf_roundtrip import crop, digits, render, run
from redaction_fixtures import TOKEN, prove_channels


def ocr(image):
    buf = BytesIO()
    image.save(buf, "PNG")
    return run(["tesseract", "stdin", "stdout", "-l", "eng", "--psm", "6"],
               buf.getvalue()).decode()


def normalized(text):
    return re.sub(r"[^A-Z0-9]", "", text.upper()).replace("O", "0")


def retained(text):
    assert "017" in text and "96200" in text


def check_pixels(image, page):
    # Positions are independent of the OCR boxes returned by the fixture reader.
    boxes = [[(224, 242, 325, 251), (226, 298, 323, 310)], [(58, 237, 192, 248)]]
    w, h = image.size
    for x1, y1, x2, y2 in boxes[page]:
        region = image.crop((round(x1 * w / 540), round(y1 * h / 720),
                             round(x2 * w / 540), round(y2 * h / 720)))
        assert region.convert("L").getextrema()[1] < 12
    text = ocr(image)
    assert normalized(TOKEN) not in normalized(text)
    if page == 0:
        retained(text)
        assert all(s in text for s in ("Order", "Revenue", "Contact"))
    else:
        assert "Appendix" in text and "Receipt" in text


def challenge(path, report):
    data = path.read_bytes()
    for encoded in (TOKEN.encode(), TOKEN.encode("utf-16-be"), TOKEN.encode("utf-16-le")):
        assert encoded not in data
    assert data.count(b"%%EOF") == 1 and data.count(b"startxref") == 1
    assert all(tag not in data for tag in [
        b"/AcroForm", b"/Annots", b"/EmbeddedFiles", b"/Metadata",
        b"/OCProperties", b"/Prev", b"/JavaScript", b"/OpenAction", b"/Info",
    ])
    doc = pypdf.PdfReader(path, strict=True)
    assert len(doc.pages) == 2 and not doc.get_fields() and not doc.attachments
    assert not doc.metadata and not doc.xmp_metadata
    assert not any(page.extract_text().strip() for page in doc.pages)
    assert not run(["pdftotext", str(path), "-"]).strip()
    with fitz.open(path) as reopened:
        assert not reopened.embfile_count() and not reopened.get_ocgs()
        assert reopened.xref_length() == 9
        for i, page in enumerate(reopened):
            assert not list(page.widgets()) and not list(page.annots())
            assert not page.get_links()
            assert not page.search_for(TOKEN) and not page.get_text().strip()
            assert page.rect == fitz.Rect(0, 0, 540, 720)
            [(xref, *_)] = page.get_images()
            extracted = Image.open(BytesIO(reopened.extract_image(xref)["image"])).convert("RGB")
            check_pixels(extracted, i)
    for engine in ("MuPDF", "Poppler"):
        for index in (0, 1):
            check_pixels(render(path, index + 1, engine), index)

    assert TOKEN not in report and "017" not in report and "96200" not in report
    summary = json.loads(report)
    assert summary["pages"] == 2 and summary["kept"] == 2 and summary["regions"] >= 3
    assert set(summary["checks"]) == {
        "structure", "history", "fields", "annotations", "layers", "metadata", "attachments",
        "extraction", "pixels", "rendering", "ocr",
    }


def check_chain(root):
    combined, flat = root / "assembled.pdf", root / "flat.pdf"
    for path, sizes in [
        (combined, [(320, 600), (560, 720), (460, 580), (500, 720)]),
        (flat, [(595, 842)]),
    ]:
        with fitz.open(path) as doc:
            assert [(p.rect.width, p.rect.height) for p in doc] == sizes
            assert not any(p.get_text().strip() or list(p.widgets()) or list(p.annots()) for p in doc)
        assert not pypdf.PdfReader(path, strict=True).get_fields()
        assert not run(["pdftotext", str(path), "-"]).strip()
    for engine in ("MuPDF", "Poppler"):
        form = render(combined, 2, engine)
        sheet = render(flat, 1, engine)
        assert digits(form, (182, 115, 230, 138)) == "017"
        assert digits(form, (182, 175, 237, 198)) == "96200"
        assert digits(sheet, (54, 281, 116, 316)) == "017"
        assert digits(sheet, (54, 396, 138, 431)) == "96200"
        assert crop(form, (182, 235, 423, 258)).convert("L").getextrema()[1] < 12
        assert crop(sheet, (58, 514, 251, 545)).convert("L").getextrema()[1] < 12
        assert "example" not in ocr(sheet).lower()
        print(engine, "verified both contact areas and both retained values in the PDF workflow")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("controls", type=Path)
    parser.add_argument("result", type=Path)
    parser.add_argument("--chain", type=Path)
    args = parser.parse_args()
    for name in ("source.pdf", "covered.pdf"):
        prove_channels(args.controls / name)
    try:
        challenge(args.controls / "covered.pdf", "{}")
    except AssertionError:
        print("Rejected the cover-only control")
    else:
        raise AssertionError("Ineffective cover passed")
    challenge(args.result / "clean.pdf", (args.result / "coverage.json").read_text("utf-8"))
    print("Independent parsers, renderers, OCR, extracted images and coverage passed")
    if args.chain:
        check_chain(args.chain)
