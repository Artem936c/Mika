"""Create local sample forms. Only synthetic values are used."""
from pathlib import Path
import argparse
from reportlab.pdfgen import canvas


def controls(root):
    out = canvas.Canvas(str(root / "form.pdf"), pagesize=(560, 720), invariant=True)
    out.setTitle("Synthetic field controls")
    out.setFont("Helvetica-Bold", 24)
    out.drawString(50, 650, "Order details")
    out.setFont("Helvetica", 14)
    for y, name in [(580, "Code"), (520, "Revenue"), (460, "Contact")]:
        out.drawString(50, y + 5, name)
        out.acroForm.textfield(
            name=name, x=180, y=y, width=245, height=27, fontSize=13, maxlen=80,
            fieldFlags="required" if name != "Contact" else "",
        )
    out.drawString(50, 405, "Checked")
    out.acroForm.checkbox(name="Confirmed", x=180, y=400, size=20, fieldFlags="")
    for x, state in [(180, "North"), (300, "West")]:
        out.drawString(x + 26, 345, state)
        out.acroForm.radio(
            name="Region", value=state, x=x, y=340, size=18,
            selected=state == "West", fieldFlags="radio",
        )
    out.drawString(50, 345, "Region")
    out.drawString(50, 279, "Stage")
    out.acroForm.choice(
        name="Stage", options=[("Open", "open"), ("In review", "review"), ("Closed", "closed")],
        value="open", x=180, y=270, width=245, height=27, fontSize=13,
    )
    out.showPage()
    for number, size in [(2, (460, 580)), (3, (600, 320))]:
        out.setPageSize(size)
        out.setFont("Helvetica", 24)
        out.drawString(46, size[1] - 82, f"Appendix {number}")
        out.showPage()
    out.save()

    extra = canvas.Canvas(str(root / "appendix.pdf"), pagesize=(500, 720), invariant=True)
    for number in [1, 2]:
        extra.setFont("Helvetica", 22)
        extra.drawString(42, 620, f"Extra {number}")
        extra.showPage()
    extra.save()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir()
    controls(args.output)
