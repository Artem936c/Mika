"""Create and reread fresh synthetic files for the Windows editor checks."""
import sys
from pathlib import Path
from zipfile import ZipFile

from docx import Document
from docx.opc.constants import CONTENT_TYPE as CT, RELATIONSHIP_TYPE as RT
from docx.opc.packuri import PackURI
from docx.opc.part import XmlPart
from docx.oxml import parse_xml
from docx.oxml.ns import nsdecls
from docx.shared import Pt as WordPt
from openpyxl import Workbook, load_workbook
from openpyxl.styles import Font, PatternFill
from pptx import Presentation
from pptx.dml.color import RGBColor
from pptx.util import Inches, Pt

OFFER = "На данный момент скидка 15 % не действует. Подробнее https://example.org/offer."
TERM = "2.1 Срок — 5 рабочих дней."
NOTE = "4.1 Моя заметка"
STATUS = "Сверка назначена на 15.02.2027"
ACCENT = "413C80"


def footnote(doc, at):
    body = parse_xml(f"""<w:footnotes {nsdecls("w")}>
      <w:footnote w:type="separator" w:id="-1">
        <w:p><w:r><w:separator/></w:r></w:p></w:footnote>
      <w:footnote w:type="continuationSeparator" w:id="0">
        <w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>
      <w:footnote w:id="1">
        <w:p><w:r><w:footnoteRef/></w:r>
        <w:r><w:t xml:space="preserve"> Проверка сноски</w:t></w:r></w:p>
      </w:footnote></w:footnotes>""")
    part = XmlPart(PackURI("/word/footnotes.xml"), CT.WML_FOOTNOTES, body, doc.part.package)
    doc.part.relate_to(part, RT.FOOTNOTES)
    at.add_run()._r.append(parse_xml(f'<w:footnoteReference {nsdecls("w")} w:id="1"/>'))


def word(folder):
    title = f"Тестовая копия {folder.name}"
    doc = Document()
    doc.styles["Normal"].font.name = "Calibri"
    doc.styles["Normal"].font.size = WordPt(12)
    doc.sections[0].header.paragraphs[0].text = title
    doc.add_heading("Условия договора", 0)
    doc.add_heading("Первая глава", 1)
    doc.add_paragraph(OFFER)
    doc.add_heading("Вторая глава", 1)
    doc.add_paragraph(OFFER)
    doc.add_paragraph(TERM)
    doc.add_paragraph("3.2 Сумма — 96 200 ₽.")
    doc.add_paragraph(NOTE)
    anchor = doc.add_paragraph("Служебная отметка")
    doc.add_comment(anchor.runs[0], text="Не менять примечание", author="Проверка", initials="Т")
    footnote(doc, doc.add_paragraph("Сноска к сумме"))
    file = folder / "Договор.docx"
    with file.open("xb") as out:
        doc.save(out)
    check = Document(file)
    paragraphs = [p.text for p in check.paragraphs]
    assert paragraphs.count(OFFER) == 2 and paragraphs.count(TERM) == 1
    assert check.sections[0].header.paragraphs[0].text == title
    assert [c.text for c in check.comments] == ["Не менять примечание"]
    with ZipFile(file) as parts:
        assert "Проверка сноски".encode() in parts.read("word/footnotes.xml")
        assert parts.read("word/document.xml").count(b"<w:footnoteReference") == 1
    txt = folder / "Сверка.txt"
    lines = [title, TERM, "3.2 Сумма — 96 200 ₽.", NOTE]
    with txt.open("x", encoding="utf-8", newline="\r\n") as out:
        out.write("\n".join(lines))
    assert txt.read_text(encoding="utf-8").splitlines() == lines


def excel(root):
    book = Workbook()
    page = book.active
    page.title = "Условия"
    page.column_dimensions["A"].width = 21
    page.column_dimensions["B"].width = 54
    page["A2"] = "Строка"
    page["B2"] = "Проверяемое значение"
    page["A5"], page["B5"] = "Текст", STATUS
    page["B5"].number_format = "@"
    page["A6"], page["B6"] = "Сумма", 96200
    page["A7"], page["B7"] = "Формула", "=B6"
    for col in ["A", "B"]:
        page[f"{col}2"].fill = PatternFill("solid", fgColor=ACCENT)
        page[f"{col}2"].font = Font(name="Calibri", size=11, bold=True, color="FFFFFF")
        page[f"{col}5"].fill = PatternFill("solid", fgColor="E9E8FC")
    page.sheet_view.selection[0].activeCell = "B5"
    page.sheet_view.selection[0].sqref = "B5"
    file = root / "Согласование.xlsx"
    with file.open("xb") as out:
        book.save(out)
    page = load_workbook(file).active
    assert page["B5"].value == STATUS and page["B5"].number_format == "@"
    assert page["B6"].value == 96200 and page["B7"].value == "=B6"


def slides(root):
    deck = Presentation()
    slide = deck.slides.add_slide(deck.slide_layouts[6])
    values = [("Срок согласования", 24), ("Февраль", 46), ("Сумма по договору 96 200 ₽", 24)]
    for row, (text, size) in enumerate(values):
        box = slide.shapes.add_textbox(Inches(1), Inches(1.4 + 1.4 * row), Inches(8), Inches(1.25))
        run = box.text_frame.paragraphs[0].add_run()
        run.text = text
        run.font.name = "Calibri"
        run.font.size = Pt(size)
        run.font.color.rgb = RGBColor.from_string(ACCENT)
    file = root / "Сроки.pptx"
    with file.open("xb") as out:
        deck.save(out)
    check = Presentation(file)
    assert [s.text for s in check.slides[0].shapes] == [text for text, _ in values]


def make(root):
    root.mkdir()
    for name in ["A", "B"]:
        folder = root / name
        folder.mkdir()
        word(folder)
    excel(root)
    slides(root)
    files = sorted(p for p in root.rglob("*") if p.is_file())
    assert len(files) == 6
    for file in files:
        if file.suffix != ".txt":
            with ZipFile(file) as parts:
                assert parts.testzip() is None
                assert not any("vbaproject" in s.lower() for s in parts.namelist())
                assert all(b'TargetMode="External"' not in parts.read(s)
                           for s in parts.namelist() if s.endswith(".rels"))
        print(file.relative_to(root))


if __name__ == "__main__":
    make(Path(sys.argv[1]))
