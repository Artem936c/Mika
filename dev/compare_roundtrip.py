"""Independent readback of four files from document_compare::tests::export_agreement."""
import sys
from pathlib import Path
from zipfile import ZipFile

from docx import Document


def parts(path):
    with ZipFile(path) as archive:
        assert archive.testzip() is None
        return {name: archive.read(name) for name in archive.namelist()}


def check(folder):
    docs = {name: folder / (name + ".docx") for name in ("mine", "other", "term", "styled")}
    source = parts(docs["mine"])
    body = source.pop("word/document.xml")
    assert {"word/comments.xml", "word/footnotes.xml", "word/header1.xml", "word/footer1.xml"} <= source.keys()
    old = "2.1 Срок — 5 рабочих дней, до 15.02.2027."
    new = "2.1 Срок — 10 календарных дней, до 18.02.2027."
    for name, path in docs.items():
        doc = Document(path)
        texts = [p.text for p in doc.paragraphs]
        expected = old if name == "mine" else new
        assert texts.count(expected) == 1, texts
        price = "98 200" if name == "other" else "96 200"
        assert texts.count(f"3.2 Сумма — {price} ₽.") == 1, texts
        line = doc.paragraphs[texts.index(expected)]
        run, = line.runs
        if name in ("other", "styled"):
            assert run.bold and run.italic and run.font.size.pt == 12
        else:
            assert run.bold is None and run.italic is None and run.font.size is None
        assert len(doc.tables) == 1
        if name in ("term", "styled"):
            actual = parts(path)
            main = actual.pop("word/document.xml")
            assert actual == source
            if name == "term":
                assert main == body.replace(old.encode(), new.encode(), 1)
        print(name, expected, price, run.bold, run.italic)


if __name__ == "__main__":
    check(Path(sys.argv[1]))
