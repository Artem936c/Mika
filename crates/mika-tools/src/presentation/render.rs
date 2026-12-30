use super::{
    package::{root, tree},
    *,
};
use crate::office_package::escape;
use std::fmt::Write;
const INK: &str = "241F40";
const PURPLE: &str = "6240AE";
const SUB: &str = "55516B";
const UNIT: i32 = 12700;
type Rect = [i32; 4];
#[derive(Clone, Copy)]
struct Style<'a> {
    size: i32,
    bold: bool,
    color: &'a str,
}
fn typeface(size: i32, bold: bool, color: &str) -> Style<'_> {
    Style { size, bold, color }
}

fn metrics(s: &str, t: Style<'_>) -> Result<f32> {
    let font = if t.bold {
        dejavu::sans::bold()
    } else {
        dejavu::sans::regular()
    };
    let face = ttf_parser::Face::parse(font, 0).map_err(|_| E::UnsupportedFont)?;
    let mut units = 0u32;
    for ch in s.chars() {
        let glyph = face.glyph_index(ch).ok_or(E::UnsupportedFont)?;
        units += u32::from(face.glyph_hor_advance(glyph).ok_or(E::UnsupportedFont)?);
    }
    Ok(units as f32 * t.size as f32 / f32::from(face.units_per_em()))
}
fn fits_box(s: &str, w: i32, h: i32, style: Style<'_>) -> Result<()> {
    let mut lines = 1;
    let mut width = 0.;
    let space = metrics(" ", style)?;
    for word in s.split(' ') {
        let advance = metrics(word, style)?;
        if advance > w as f32 {
            return Err(E::Layout);
        }
        if width + advance > w as f32 {
            lines += 1;
            width = 0.
        }
        width += advance + space;
    }
    if lines * style.size * 13 > h * 10 {
        return Err(E::Layout);
    }
    Ok(())
}
fn position(prefix: &str, [x, y, w, h]: Rect) -> String {
    format!(
        r#"<{prefix}:xfrm><a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/></{prefix}:xfrm>"#,
        x * UNIT,
        y * UNIT,
        w * UNIT,
        h * UNIT
    )
}
fn paragraph(s: &str, style: Style<'_>, align: &str) -> String {
    let size = style.size * 100;
    let bold = u8::from(style.bold);
    let color = style.color;
    format!(
        r#"<a:p><a:pPr algn="{align}"><a:buNone/></a:pPr><a:r><a:rPr lang="ru-RU" sz="{size}" b="{bold}"><a:solidFill><a:srgbClr val="{color}"/></a:solidFill><a:latin typeface="Arial"/><a:cs typeface="Arial"/></a:rPr><a:t>{}</a:t></a:r><a:endParaRPr lang="ru-RU" sz="{size}"/></a:p>"#,
        escape(s)
    )
}
fn text_box(id: i32, name: &str, rect: Rect, style: Style<'_>, s: &str) -> Result<String> {
    fits_box(s, rect[2], rect[3], style)?;
    let p = paragraph(s, style, "l");
    let pos = position("a", rect);
    Ok(format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr>{pos}<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln><a:noFill/></a:ln></p:spPr><p:txBody><a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0"><a:noAutofit/></a:bodyPr><a:lstStyle/>{p}</p:txBody></p:sp>"#
    ))
}
fn frame(id: i32, name: &str, r: Rect, kind: &str, body: &str) -> String {
    let pos = position("p", r);
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="{name}"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>{pos}<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/{kind}">{body}</a:graphicData></a:graphic></p:graphicFrame>"#
    )
}
fn table(v: &Sales) -> Result<String> {
    let mut s = String::from(r#"<a:tbl><a:tblPr firstRow="1"/><a:tblGrid>"#);
    let widths = [212, 174, 232, 242];
    for w in widths {
        write!(s, r#"<a:gridCol w="{}"/>"#, w * UNIT).unwrap()
    }
    s.push_str("</a:tblGrid>");
    let rows = v.rows();
    let (size, h) = match rows.len() {
        0..=5 => (18, 57),
        6 => (17, 51),
        _ => (15, 40),
    };
    for (i, r) in rows.iter().enumerate() {
        let last = i + 1 == rows.len();
        write!(s, r#"<a:tr h="{}">"#, h * UNIT).unwrap();
        let fill = if i == 0 {
            "302854"
        } else if last {
            "EEEAFE"
        } else if i % 2 == 0 {
            "F6F5FA"
        } else {
            "FFFFFF"
        };
        for (k, (text, w)) in r.iter().zip(widths).enumerate() {
            let color = if i == 0 {
                "FFFFFF"
            } else if last {
                PURPLE
            } else if k == 3 {
                SUB
            } else {
                INK
            };
            let style = typeface(if k == 3 { size - 1 } else { size }, i == 0 || last, color);
            if metrics(text, style)? > (w - 24) as f32 {
                return Err(E::Layout);
            }
            let p = paragraph(text, style, if k == 2 { "r" } else { "l" });
            write!(s,r#"<a:tc><a:txBody><a:bodyPr/><a:lstStyle/>{p}</a:txBody><a:tcPr marL="152400" marR="152400" marT="38100" marB="38100" anchor="ctr">"#).unwrap();
            for side in ["L", "R", "T", "B"] {
                write!(s, r#"<a:ln{side}><a:noFill/></a:ln{side}>"#).unwrap()
            }
            write!(
                s,
                r#"<a:solidFill><a:srgbClr val="{fill}"/></a:solidFill></a:tcPr></a:tc>"#
            )
            .unwrap()
        }
        s.push_str("</a:tr>")
    }
    s.push_str("</a:tbl>");
    Ok(frame(
        4,
        "RegionalTable",
        [50, 127, 860, h * rows.len() as i32],
        "table",
        &s,
    ))
}
pub(super) fn slide(v: &Sales, total: &str, i: usize) -> Result<Vec<u8>> {
    let title = if i == 0 {
        format!("Продажи за {} года", v.period())
    } else {
        "Выручка по регионам".to_owned()
    };
    let mut s = text_box(
        2,
        "Heading",
        [50, 42, 798, 56],
        typeface(33, true, INK),
        &title,
    )?;
    s += &text_box(
        3,
        "Page",
        [864, 55, 74, 24],
        typeface(14, true, PURPLE),
        &format!("{} / 2", i + 1),
    )?;
    if i == 0 {
        let mut size = 55;
        while size > 29 && metrics(total, typeface(size, true, PURPLE))? > 373. {
            size -= 1
        }
        if metrics(total, typeface(size, true, PURPLE))? > 373. {
            return Err(E::Layout);
        }
        s += &text_box(
            4,
            "RevenueTotal",
            [50, 196, 382, 81],
            typeface(size, true, PURPLE),
            total,
        )?;
        s += &text_box(
            5,
            "Comparison",
            [50, 286, 370, 126],
            typeface(19, false, INK),
            &v.summary()?,
        )?;
        s += &text_box(
            6,
            "TotalCaption",
            [50, 162, 360, 30],
            typeface(18, false, SUB),
            "Общая выручка",
        )?;
        s += &frame(
            7,
            "RegionalChart",
            [438, 125, 482, 311],
            "chart",
            r#"<c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId3"/>"#,
        );
        let caption = format!(
            "Продажи.xlsx   /   Лист «Продажи»   /   Строки 3–{}",
            v.lines.len() + 2
        );
        s += &text_box(
            8,
            "Source",
            [50, 478, 848, 24],
            typeface(13, false, SUB),
            &caption,
        )?;
    } else {
        s += &table(v)?;
        s += &text_box(
            5,
            "Source",
            [50, 478, 864, 26],
            typeface(13, false, SUB),
            "Лист «Данные»   /   B4 — дата, C4 — выручка. Номера файлов даны в порядке выбора.",
        )?;
    }
    Ok(root(
        "sld",
        "",
        &format!(
            r#"<p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>{}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>"#,
            tree(&s)
        ),
    ))
}
pub(super) fn notes(note: &str) -> Vec<u8> {
    let body = paragraph(note, typeface(14, false, INK), "l");
    let shape = format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="Notes"/><p:cNvSpPr/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{body}</p:txBody></p:sp>"#
    );
    root(
        "notes",
        "",
        &format!(
            r#"<p:cSld>{}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>"#,
            tree(&shape)
        ),
    )
}
