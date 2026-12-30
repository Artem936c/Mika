"""Reopen only the synthetic results made by the opt-in legacy import test."""
from datetime import datetime
import json
from pathlib import Path
import sys
import zipfile
from xml.etree import ElementTree as ET

import docx
import fitz
import openpyxl
from pptx import Presentation
from pypdf import PdfReader
import xlrd


def report(path):
    stats = json.loads(path.with_suffix(path.suffix + ".json").read_text(encoding="utf-8"))
    assert stats["summary"] in ("changed", "incomplete")
    assert stats["extension"] == path.suffix[1:]
    checks = {c["kind"]: c for c in stats["checks"]}
    assert len(checks) == len(stats["checks"])
    assert checks["overflow"]["status"] == "unverified"
    assert "bytes" not in stats
    return checks


def check_word(path):
    src = docx.Document(path)
    assert [p.text for p in src.paragraphs if p.text.strip()] == ["Monthly inventory", "March 2026"]
    assert len(src.inline_shapes) == 1
    assert len(src.tables) == 1
    assert [c.text for r in src.tables[0].rows for c in r.cells] == ["Code", "Total", "017", "96200"]
    checks = report(path)
    assert checks["pages"]["before"] == checks["pages"]["after"] == 2
    assert checks["pictures"]["after"] == checks["tables"]["after"] == 1
    assert checks["text"]["status"] == checks["order"]["status"] == "match"


def check_deck(path):
    deck = Presentation(path)
    assert len(deck.slides) == 2
    for slide, expected in zip(deck.slides, (["Monthly inventory", "Code 017"], ["March 2026", "Total 96200"])):
        assert [shape.text for shape in slide.shapes if shape.has_text_frame and shape.text] == expected
        assert len([s for s in slide.shapes if s.shape_type == 13]) == 1
        for shape in slide.shapes:
            assert shape.left >= 0 and shape.top >= 0
            assert shape.left + shape.width <= deck.slide_width
            assert shape.top + shape.height <= deck.slide_height
    checks = report(path)
    for key in ["slides", "pictures", "pages"]:
        assert checks[key]["before"] == checks[key]["after"] == 2
    assert checks["text"]["status"] == checks["order"]["status"] == "match"


def check_books(base):
    original = xlrd.open_workbook(base / "book.xls")
    assert original.sheet_names() == ["Items", "Info"]
    control = original.sheet_by_index(0)
    assert control.cell_value(1, 0) == "017"
    assert control.cell_type(1, 1) == xlrd.XL_CELL_DATE
    with zipfile.ZipFile(base / "book.ods") as package:
        xml = ET.fromstring(package.read("content.xml"))
        assert any("SUM([.E2:.E3])" in v for el in xml.iter() for v in el.attrib.values())
    for source in ("xls", "ods"):
        path = base / "copies" / f"book.{source}.xlsx"
        formulas = openpyxl.load_workbook(path)
        results = openpyxl.load_workbook(path, data_only=True)
        assert formulas.sheetnames == results.sheetnames == original.sheet_names()
        for row, day in [(2, 12), (3, 14)]:
            sheet = formulas["Items"]
            assert sheet[f"A{row}"].value == control.cell_value(row-1, 0)
            assert sheet[f"B{row}"].value == datetime(2026, 3, day)
            x, y = control.cell_value(row-1, 2), control.cell_value(row-1, 3)
            assert sheet[f"E{row}"].value == f"=C{row}*D{row}"
            assert results["Items"][f"E{row}"].value == x * y
        assert formulas["Items"]["E4"].value == "=SUM(E2:E3)"
        assert results["Items"]["E4"].value == 97400
        assert results["Info"]["A1"].value == "March 2026"
        checks = report(path)
        assert checks["formulas"]["before"] == checks["formulas"]["after"] == 3
        assert checks["dates"]["before"] == checks["dates"]["after"] == 2
        assert checks["results"]["status"] == ("match" if source == "ods" else "unverified")
        assert checks["styles"]["status"] == "different"


def check_pdf(path, expected):
    checks = report(path)
    assert checks["styles"]["status"] == "different"
    if path.name.startswith("book"):
        assert checks["formulas"]["status"] == "different" and checks["formulas"]["after"] == 0
    pdf = PdfReader(path, strict=True)
    assert not pdf.is_encrypted and len(pdf.pages) == 2
    with fitz.open(path) as doc:
        assert doc.page_count == 2
        for page, markers in zip(doc, expected):
            text = page.get_text()
            assert all(item in text for item in markers)
            assert not page.get_links()
            for x0, y0, x1, y1, *_ in page.get_text("words"):
                assert page.rect.contains(fitz.Rect(x0, y0, x1, y1))
            pixels = page.get_pixmap(matrix=fitz.Matrix(0.5, 0.5), colorspace=fitz.csGRAY)
            assert min(pixels.samples) < 160


def main(base):
    copies = base / "copies"
    for file in ("note.doc.docx", "note.odt.docx"):
        check_word(copies / file)
    for file in ("deck.ppt.pptx", "deck.odp.pptx"):
        check_deck(copies / file)
    check_books(base)
    check_pdf(copies / "note.odt.pdf", [("Monthly inventory", "017", "96200"), ("March 2026",)])
    check_pdf(copies / "deck.odp.pdf", [("Monthly inventory", "017"), ("March 2026", "96200")])
    check_pdf(copies / "book.ods.pdf", [("017", "96200", "97400"), ("March 2026",)])
    print("Reopened six modern copies and three PDFs, including structure, text, objects, formulas and loss reports.")


if __name__ == "__main__":
    main(Path(sys.argv[1]))
