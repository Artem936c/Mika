"""Check synthetic PDF results with PyMuPDF, pypdf, Poppler and Tesseract."""
import argparse
from io import BytesIO
import os
from pathlib import Path
import subprocess

import fitz
from PIL import Image, ImageChops
import pypdf


def run(command, data=None):
    return subprocess.run(
        command, input=data, check=True, timeout=45, stdout=subprocess.PIPE,
        env={**os.environ, "OMP_THREAD_LIMIT": "1"},
    ).stdout


def render(path, page, backend, scale=3):
    if backend == "MuPDF":
        with fitz.open(path) as doc:
            pix = doc[page - 1].get_pixmap(matrix=fitz.Matrix(scale, scale), annots=True)
            return Image.frombytes("RGB", (pix.width, pix.height), pix.samples)
    result = run([
        "pdftoppm", "-singlefile", "-r", str(scale * 72), "-png",
        "-f", str(page), "-l", str(page), str(path),
    ])
    return Image.open(BytesIO(result)).convert("RGB")


def crop(image, box):
    return image.crop(tuple(round(3 * n) for n in box))


def digits(image, box):
    area = crop(image, box)
    buf = BytesIO()
    area.save(buf, "PNG")
    return run([
        "tesseract", "stdin", "stdout", "-l", "eng", "--psm", "7",
        "-c", "tessedit_char_whitelist=0123456789",
    ], buf.getvalue()).decode().strip()


def check_widgets(image):
    assert digits(image, (182, 115, 230, 138)) == "017"
    assert digits(image, (182, 175, 237, 198)) == "96200"
    assert crop(image, (183, 303, 197, 317)).convert("L").getextrema()[0] < 30
    for x, selected in [(189, True), (309, False)]:
        lo, hi = crop(image, (x - 2, 369, x + 2, 373)).convert("L").getextrema()
        assert hi < 30 if selected else lo > 235


def verify(original, result):
    combined = result / "review.pdf"
    flat = result / "flat.pdf"
    expected = {
        "Code": "017", "Revenue": "96200", "Contact": "Май",
        "Confirmed": "/Yes", "Region": "/North", "Stage": "review",
    }
    before = pypdf.PdfReader(original / "form.pdf", strict=True)
    assert all(not before.get_fields()[k]["/V"] for k in ["Code", "Revenue", "Contact"])
    with fitz.open(combined) as doc:
        assert len(doc) == 4
        assert [page.rotation for page in doc] == [90, 0, 0, 0]
        assert [(page.rect.width, page.rect.height) for page in doc] == [
            (320, 600), (560, 720), (460, 580), (500, 720)
        ]
        for number, label in enumerate(["Appendix 3", "Order details", "Appendix 2", "Extra 2"], 1):
            part = result / f"split-{number}.pdf"
            with fitz.open(part) as piece:
                assert len(piece) == 1
                assert piece[0].rotation == doc[number - 1].rotation
                assert piece[0].rect == doc[number - 1].rect
                assert label in doc[number - 1].get_text()
                assert doc[number - 1].get_text() == piece[0].get_text()
                assert bool(list(piece[0].widgets())) == (number == 2)
        text = doc[1].get_text().splitlines()
        assert all(word in text for word in ("017", "96200", "Май", "In review"))

    for path in (combined, result / "split-2.pdf"):
        checked = pypdf.PdfReader(path, strict=True)
        assert {name: field["/V"] for name, field in checked.get_fields().items()} == expected
        assert not checked.trailer["/Root"]["/AcroForm"]["/NeedAppearances"].value
        extracted = run(["pdftotext", "-layout", str(path), "-"]).decode("utf-8")
        assert all(v in extracted for v in ("017", "96200", "Май", "In review"))
    assert not pypdf.PdfReader(flat, strict=True).get_fields()
    with fitz.open(flat) as doc:
        assert not list(doc[0].widgets())
        for value, top in [("017", 276), ("96200", 391)]:
            [rect] = doc[0].search_for(value)
            assert fitz.Rect(48, top, 547, top + 45).contains(rect)
    for engine in ("MuPDF", "Poppler"):
        check_widgets(render(combined, 2, engine))
        sheet = render(flat, 1, engine)
        assert digits(sheet, (55, 281, 125, 315)) == "017"
        assert digits(sheet, (55, 396, 143, 430)) == "96200"
        for n in (1, 2, 3, 4):
            combined_page = render(combined, n, engine, 1)
            split_page = render(result / f"split-{n}.pdf", 1, engine, 1)
            assert combined_page.size == split_page.size
            assert ImageChops.difference(combined_page, split_page).getbbox() is None
        print(engine, "checked visible values, controls, page order and all split pages")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("controls", type=Path)
    parser.add_argument("results", type=Path)
    args = parser.parse_args()
    verify(args.controls, args.results)
