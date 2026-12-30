"""Build synthetic scan controls in a new directory. No existing documents are opened."""
from io import BytesIO
from pathlib import Path
import argparse
import hashlib
import os
import subprocess

from PIL import Image, ImageDraw, ImageFont
from reportlab.lib.utils import ImageReader
from reportlab.pdfgen import canvas


def invoice():
    image = Image.new("RGB", (1200, 640), "white")
    draw = ImageDraw.Draw(image)
    for name in ("DejaVuSans.ttf", "arial.ttf"):
        try:
            font = ImageFont.truetype(name, 43)
            break
        except OSError:
            continue
    else:
        raise RuntimeError("Install DejaVu Sans or Arial to build sample images")
    for y, row in [
        (90, ["Code", "Qty", "Price", "Amount"]),
        (230, ["017", "4", "24 050", "96 200"]),
        (370, ["018", "3", "11 400", "34 200"]),
    ]:
        for x, value in zip([85, 335, 575, 875], row):
            draw.text((x, y), value, "black", font)
    return image


def make_controls(root):
    sheet = invoice()
    rotated = sheet.transpose(Image.Transpose.ROTATE_90)
    rotated.save(root / "turned.jpg", quality=94)
    rotated.save(root / "frames.tiff", save_all=True, append_images=[sheet], compression="tiff_deflate")
    doc = canvas.Canvas(str(root / "mixed.pdf"), pagesize=(600, 320), invariant=True)
    doc.setFont("Helvetica", 26)
    doc.drawString(48, 190, "Order 017")
    doc.showPage()
    doc.setPageSize((320, 600))
    doc.drawImage(ImageReader(rotated), 0, 0, 320, 600)
    doc.showPage()
    doc.setPageSize((600, 320))
    doc.drawImage(ImageReader(sheet), 0, 0, 600, 320)
    layer = doc.beginText(45, 240)
    layer.setTextRenderMode(3)
    layer.textLine("Code Qty Price Amount 017 4 24 050 96 200 018 3 11 400 34 200")
    doc.drawText(layer)
    doc.showPage()
    doc.showPage()
    doc.save()


def make_reference(root):
    import fitz

    with fitz.open(root / "mixed.pdf") as doc:
        assert len(doc) == 4
        for number, page in enumerate(doc, 1):
            pixels = page.get_pixmap(matrix=fitz.Matrix(2, 2), colorspace=fitz.csRGB)
            image = Image.frombytes("RGB", (pixels.width, pixels.height), pixels.samples)
            image.save(root / f"page-{number}.png")
            if number == 4:
                continue
            for _ in range(4):
                name = hashlib.sha256(image.tobytes()).hexdigest() + ".tsv"
                if not (root / name).exists():
                    buf = BytesIO()
                    image.save(buf, "PNG")
                    output = subprocess.run(
                        ["tesseract", "stdin", "stdout", "-l", "eng", "--psm", "6", "tsv"],
                        input=buf.getvalue(), check=True, timeout=45, stdout=subprocess.PIPE,
                        env={**os.environ, "OMP_THREAD_LIMIT": "1"},
                    )
                    (root / name).write_bytes(output.stdout)
                image = image.transpose(Image.Transpose.ROTATE_270)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--reference", action="store_true", help="Also render with PyMuPDF and read with Tesseract")
    args = parser.parse_args()
    args.output.mkdir()
    make_controls(args.output)
    if args.reference:
        make_reference(args.output)
