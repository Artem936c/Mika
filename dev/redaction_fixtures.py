"""Make a synthetic private PDF and an intentionally ineffective cover."""
from io import BytesIO
from pathlib import Path
import argparse
import shutil

import fitz
from PIL import Image, ImageDraw, ImageFont
import pypdf
from reportlab.lib.utils import ImageReader
from reportlab.pdfgen import canvas

TOKEN = "ORCHID947"


def synthetic_scan():
    image = Image.new("RGB", (1200, 220), "white")
    pen = ImageDraw.Draw(image)
    for family in ("DejaVuSans.ttf", "Arial.ttf"):
        try:
            face = ImageFont.truetype(family, 66)
            break
        except OSError:
            continue
    else:
        raise RuntimeError("Install DejaVu Sans or Arial")
    pen.text((26, 32), "Receipt contact", fill="black", font=face)
    pen.text((26, 117), TOKEN, fill="black", font=face)
    return ImageReader(image)


def write_controls(directory):
    source = directory / "source.pdf"
    out = canvas.Canvas(str(source), pagesize=(540, 720), invariant=True)
    # This older revision survives only in the byte history.
    out.setAuthor("Historical " + TOKEN)
    out.setTitle("Historical copy")
    out.setFont("Helvetica-Bold", 26)
    out.drawString(50, 645, "Order confirmation")
    out.setFont("Helvetica", 21)
    for label, value, y in [
        ("Code", "017", 582), ("Revenue", "96200", 524), ("Contact", TOKEN, 466)
    ]:
        out.drawString(50, y, label)
        out.drawString(218, y, value)
    out.drawString(50, 408, "Other contact")
    out.acroForm.textfield(
        name="Contact", x=210, y=400, width=268, height=33,
        fontSize=18, value=TOKEN, maxlen=90,
    )
    out.showPage()
    out.setFont("Helvetica-Bold", 24)
    out.drawString(50, 645, "Appendix with a scanned note")
    out.drawImage(synthetic_scan(), 44, 452, width=450, height=82.5)
    out.showPage()
    out.save()

    with fitz.open(source) as doc:
        doc.set_metadata({"title": "Current copy", "subject": "private " + TOKEN})
        layer = doc.add_ocg("Hidden " + TOKEN, on=False)
        page = doc[0]
        page.add_text_annot((47, 393), "Comment " + TOKEN)
        page.insert_text((50, 460), "Hidden " + TOKEN, render_mode=3)
        page.insert_text((50, 499), "Layer " + TOKEN, oc=layer)
        doc.embfile_add("control.txt", ("Attachment " + TOKEN).encode())
        doc.saveIncr()

    bad = directory / "covered.pdf"
    shutil.copyfile(source, bad)
    with fitz.open(bad) as doc:
        for n, box in [(0, (205, 225, 445, 263)), (0, (205, 279, 490, 329)),
                       (1, (44, 227, 495, 270))]:
            doc[n].draw_rect(box, color=None, fill=(0, 0, 0), overlay=True)
        doc.saveIncr()
    for path in (source, bad):
        prove_channels(path)
    print("Visible text, invisible text, form, raster, comment, metadata, layer, attachment, history present")


def prove_channels(path):
    raw = path.read_bytes()
    assert raw.count(b"%%EOF") >= 2 and b"/Prev" in raw
    previous = raw.split(b"%%EOF")[0] + b"%%EOF\n"
    assert TOKEN in pypdf.PdfReader(BytesIO(previous)).metadata.author
    reader = pypdf.PdfReader(path, strict=True)
    assert TOKEN in reader.metadata.subject
    assert reader.get_fields()["Contact"]["/V"] == TOKEN
    assert TOKEN in reader.pages[0].extract_text()
    with fitz.open(path) as doc:
        assert TOKEN.encode() in doc.embfile_get(0)
        assert any(TOKEN in v["name"] and not v["on"] for v in doc.get_ocgs().values())
        assert any(TOKEN in annot.info["content"] for annot in doc[0].annots())
        traces = doc[0].get_texttrace()
        def matches(item):
            return TOKEN in "".join(chr(c[0]) for c in item["chars"])
        assert any(t["type"] == 3 and matches(t) for t in traces)
        assert any(t["type"] == 0 and matches(t) for t in traces)
        [(image, *_)] = doc[1].get_images()
        sample = Image.open(BytesIO(doc.extract_image(image)["image"])).convert("RGB")
        assert sample.tobytes() == synthetic_scan().getRGBData()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("new_directory", type=Path)
    args = parser.parse_args()
    args.new_directory.mkdir()
    write_controls(args.new_directory)
