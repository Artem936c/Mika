"""Build six disposable Office/ODF controls from scratch with a local LibreOffice.

The generator accepts only an output directory. It never opens a user document.
"""
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import zlib

import docx
from docx.shared import Pt as WordPt, Inches as WordInches
from pptx import Presentation
from pptx.util import Inches, Pt

FONT = "Liberation Sans"


def block():
    # A disposable two-tone picture. No external image URLs, links or metadata.
    def chunk(kind, data=b""):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    pixels = b"".join(b"\0" + bytes([45, 64 + row * 2, 144]) * 42 for row in range(36))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">2I5B", 42, 36, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND"))


def spreadsheet(path):
    from zipfile import ZipFile, ZIP_DEFLATED, ZIP_STORED
    mime = 'application/vnd.oasis.opendocument.spreadsheet'
    manifest = f"""<?xml version="1.0" encoding="UTF-8"?>
<manifest:manifest xmlns:manifest="urn:oasis:names:tc:opendocument:xmlns:manifest:1.0" manifest:version="1.3">
 <manifest:file-entry manifest:full-path="/" manifest:media-type="{mime}"/>
 <manifest:file-entry manifest:full-path="content.xml" manifest:media-type="text/xml"/>
</manifest:manifest>"""
    prefix = """<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
 xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"
 xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0"
 xmlns:number="urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0"
 xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0"
 xmlns:of="urn:oasis:names:tc:opendocument:xmlns:of:1.2" office:version="1.3">
 <office:automatic-styles>
  <number:date-style style:name="N1">
   <number:year number:style="long"/><number:text>-</number:text>
   <number:month number:style="long"/><number:text>-</number:text>
   <number:day number:style="long"/>
  </number:date-style>
  <style:style style:name="D1" style:family="table-cell" style:data-style-name="N1"/>
  <style:style style:name="Wide" style:family="table-column"><style:table-column-properties style:column-width="3.4cm"/></style:style>
 </office:automatic-styles>
 <office:body><office:spreadsheet>
 <table:table table:name="Items">
 <table:table-column table:style-name="Wide" table:number-columns-repeated="5"/>"""

    def cell(value, fmt="string", formula=""):
        if value is None:
            return '<table:table-cell/>'
        extra = {"string": "", "date": f' table:style-name="D1" office:date-value="{value}"',
                 "float": f' office:value="{value}"'}[fmt]
        if formula:
            extra += f' table:formula="of:={formula}"'
        return f'<table:table-cell office:value-type="{fmt}"{extra}><text:p>{value}</text:p></table:table-cell>'

    def row(*data):
        return "<table:table-row>" + "".join(data) + "</table:table-row>"

    source = prefix + row(*(cell(value) for value in ("Code", "Date", "Count", "Price", "Total")))
    for index, code, day, count, price in [(2, "017", 12, 2, 48100), (3, "018", 14, 1, 1200)]:
        source += row(cell(code), cell(f"2026-03-{day}", "date"), cell(count, "float"),
                      cell(price, "float"), cell(price * count, "float", f"[.C{index}]*[.D{index}]"))
    source += row(cell("Sum"), cell(None), cell(None), cell(None), cell(97400, "float", "SUM([.E2:.E3])"))
    source += '</table:table><table:table table:name="Info"><table:table-column table:style-name="Wide"/>'
    source += row(cell("March 2026")) + '</table:table></office:spreadsheet></office:body></office:document-content>'
    with ZipFile(path, "x", compression=ZIP_DEFLATED) as doc:
        doc.writestr("mimetype", mime, compress_type=ZIP_STORED)
        doc.writestr("content.xml", source)
        doc.writestr("META-INF/manifest.xml", manifest)


def binary_book(path):
    # xlwt writes BIFF8 formulas without cached results by design.
    from datetime import datetime
    import xlwt
    book = xlwt.Workbook()
    sheet = book.add_sheet("Items")
    plain = xlwt.easyxf("font: name Liberation Sans, height 240")
    dates = xlwt.easyxf("font: name Liberation Sans, height 240", num_format_str="YYYY-MM-DD")
    for i, title in enumerate(("Code", "Date", "Count", "Price", "Total")):
        sheet.col(i).width = 14 * 256
        sheet.write(0, i, title, plain)
    for row, code, day, count, price in [(1, "017", 12, 2, 48100), (2, "018", 14, 1, 1200)]:
        sheet.write(row, 0, code, plain)
        sheet.write(row, 1, datetime(2026, 3, day), dates)
        sheet.write(row, 2, count, plain)
        sheet.write(row, 3, price, plain)
        sheet.write(row, 4, xlwt.Formula(f"C{row + 1}*D{row + 1}"), plain)
    sheet.write(3, 0, "Sum", plain)
    sheet.write(3, 4, xlwt.Formula("SUM(E2:E3)"), plain)
    book.add_sheet("Info").write(0, 0, "March 2026", plain)
    book.save(str(path))


def create(folder):
    icon = folder / "sample.png"
    icon.write_bytes(block())
    word = docx.Document()
    default = word.styles["Normal"].font
    default.name = FONT
    default.size = WordPt(13)
    word.add_paragraph("Monthly inventory")
    word.add_picture(str(icon), width=WordInches(.7))
    table = word.add_table(rows=2, cols=2)
    for index, text in enumerate(("Code", "Total", "017", "96200")):
        table.cell(index // 2, index % 2).text = text
    word.add_page_break()
    word.add_paragraph("March 2026")
    word.save(folder / "note.docx")

    spreadsheet(folder / "book.ods")

    deck = Presentation()
    for index, line in enumerate(("Monthly inventory", "March 2026")):
        slide = deck.slides.add_slide(deck.slide_layouts[6])
        for at, text in enumerate([line, "Code 017" if index == 0 else "Total 96200"]):
            box = slide.shapes.add_textbox(Inches(1), Inches(1 + at), Inches(8), Inches(.9))
            run = box.text_frame.paragraphs[0].add_run()
            run.text = text
            run.font.name = FONT
            run.font.size = Pt(30)
        slide.shapes.add_picture(str(icon), Inches(1), Inches(4), width=Inches(1))
    deck.save(folder / "deck.pptx")


def main(folder):
    folder.mkdir(parents=True)
    office = os.environ.get("MIKA_TEST_OFFICE") or shutil.which("soffice")
    if not office:
        raise RuntimeError("A local LibreOffice is required only to create these controls")
    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp).resolve()
        create(home)
        binary_book(folder / "book.xls")
        shutil.copyfile(home / "book.ods", folder / "book.ods")
        for name, fmt, targets in [
            ("note", "docx", ["doc:MS Word 97", "odt"]),
            ("deck", "pptx", ["ppt:MS PowerPoint 97", "odp"]),
        ]:
            for export in targets:
                subprocess.run([office, "-env:UserInstallation=" + (home / "profile").as_uri(),
                                "--headless", "--norestore", "--nodefault", "--nofirststartwizard",
                                "--convert-to", export, "--outdir", str(folder), str(home / f"{name}.{fmt}")],
                               cwd=home, check=True, timeout=120, stdin=subprocess.DEVNULL)
                assert (folder / f"{name}.{export.split(':')[0]}").stat().st_size > 300
    print("Created six synthetic controls")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
