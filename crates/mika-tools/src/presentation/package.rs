use super::*;
use crate::office_package::{links, package, HEAD, REL};
use std::fmt::Write;
pub(super) const DRAW: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const PRES: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";
const LAYOUT: &str = "ppt/slideLayouts/slideLayout1.xml";
const NOTES: &str = "ppt/notesMasters/notesMaster1.xml";
const COLORS: &str = r#"<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>"#;
pub(super) fn root(name: &str, extra: &str, body: &str) -> Vec<u8> {
    format!(r#"{HEAD}<p:{name} xmlns:p="{PRES}" xmlns:a="{DRAW}" xmlns:r="{REL}"{extra}>{body}</p:{name}>"#).into_bytes()
}
pub(super) fn tree(content: &str) -> String {
    format!(
        r#"<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="12192000" cy="6858000"/><a:chOff x="0" y="0"/><a:chExt cx="12192000" cy="6858000"/></a:xfrm></p:grpSpPr>{content}</p:spTree>"#
    )
}
fn theme() -> Vec<u8> {
    let mut colors = String::new();
    for (key, hex) in [
        ("dk1", "241F40"),
        ("lt1", "FFFFFF"),
        ("dk2", "302854"),
        ("lt2", "F7F6FC"),
        ("accent1", "6847B7"),
        ("accent2", "36776F"),
        ("accent3", "AB6A37"),
        ("accent4", "544480"),
        ("accent5", "4372A4"),
        ("accent6", "915573"),
        ("hlink", "5739A0"),
        ("folHlink", "742E68"),
    ] {
        write!(colors, r#"<a:{key}><a:srgbClr val="{hex}"/></a:{key}>"#).unwrap()
    }
    let font = r#"<a:latin typeface="Arial"/><a:ea typeface=""/><a:cs typeface="Arial"/>"#;
    let fill = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#;
    let fills = fill.repeat(3);
    let lines = [6350, 12700, 19050]
        .map(|w| format!(r#"<a:ln w="{w}">{fill}<a:prstDash val="solid"/></a:ln>"#))
        .concat();
    let effects = r#"<a:effectStyle><a:effectLst/></a:effectStyle>"#.repeat(3);
    format!(r#"{HEAD}<a:theme xmlns:a="{DRAW}" name="Mika"><a:themeElements><a:clrScheme name="Mika">{colors}</a:clrScheme><a:fontScheme name="Mika"><a:majorFont>{font}</a:majorFont><a:minorFont>{font}</a:minorFont></a:fontScheme><a:fmtScheme name="Mika"><a:fillStyleLst>{fills}</a:fillStyleLst><a:lnStyleLst>{lines}</a:lnStyleLst><a:effectStyleLst>{effects}</a:effectStyleLst><a:bgFillStyleLst>{fills}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#).into_bytes()
}
fn masters(p: &mut Parts) {
    let blank = tree("");
    let group = format!("<p:cSld>{blank}</p:cSld>");
    let master = root(
        "sldMaster",
        "",
        &format!(
            r#"{group}{COLORS}<p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle/><p:bodyStyle/><p:otherStyle/></p:txStyles>"#
        ),
    );
    p.insert(MASTER.into(), master);
    p.insert(
        "ppt/slideMasters/_rels/slideMaster1.xml.rels".into(),
        links(&[
            ("slideLayout", "../slideLayouts/slideLayout1.xml"),
            ("theme", "../theme/theme1.xml"),
        ]),
    );
    p.insert(
        LAYOUT.into(),
        root(
            "sldLayout",
            r#" type="blank" preserve="1""#,
            &format!(r#"{group}<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>"#),
        ),
    );
    p.insert(
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels".into(),
        links(&[("slideMaster", "../slideMasters/slideMaster1.xml")]),
    );
    p.insert(
        NOTES.into(),
        root(
            "notesMaster",
            "",
            &format!("{group}{COLORS}<p:notesStyle/>"),
        ),
    );
    p.insert(
        "ppt/notesMasters/_rels/notesMaster1.xml.rels".into(),
        links(&[("theme", "../theme/theme1.xml")]),
    );
    p.insert(THEME.into(), theme());
}

pub(super) fn create(v: &Sales, notes: &[String; 2], cover: &str) -> Result<Parts> {
    v.validate()?;
    if notes.iter().any(|n| !n.is_empty() && !fits(n, 720)) {
        return Err(E::Layout);
    }
    const MAIN: &str = "ppt/presentation.xml";
    let mut p = package(
        MAIN,
        &[
            (MAIN, "presentationml.presentation.main"),
            (FIRST, "presentationml.slide"),
            (SECOND, "presentationml.slide"),
            (MASTER, "presentationml.slideMaster"),
            (LAYOUT, "presentationml.slideLayout"),
            (THEME, "theme"),
            (NOTES, "presentationml.notesMaster"),
            (NOTE1, "presentationml.notesSlide"),
            (NOTE2, "presentationml.notesSlide"),
            (CHART, "drawingml.chart"),
        ],
    );
    let manifest = p.get_mut("[Content_Types].xml").ok_or(BAD)?;
    *manifest=String::from_utf8_lossy(manifest).replace("</Types>",r#"<Override PartName="/ppt/embeddings/values.xlsx" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"/></Types>"#).into_bytes();
    p.insert(MAIN.into(),root("presentation","",concat!(
        r#"<p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>"#,
        r#"<p:notesMasterIdLst><p:notesMasterId r:id="rId4"/></p:notesMasterIdLst>"#,
        r#"<p:sldIdLst><p:sldId id="256" r:id="rId2"/><p:sldId id="257" r:id="rId3"/></p:sldIdLst>"#,
        r#"<p:sldSz cx="12192000" cy="6858000" type="screen16x9"/><p:notesSz cx="6858000" cy="9144000"/>"#
    )));
    p.insert(
        "ppt/_rels/presentation.xml.rels".into(),
        links(&[
            ("slideMaster", "slideMasters/slideMaster1.xml"),
            ("slide", "slides/slide1.xml"),
            ("slide", "slides/slide2.xml"),
            ("notesMaster", "notesMasters/notesMaster1.xml"),
        ]),
    );
    masters(&mut p);
    for (i, (slide, note)) in [(FIRST, NOTE1), (SECOND, NOTE2)].into_iter().enumerate() {
        let num = i + 1;
        let notes_file = format!("../notesSlides/notesSlide{num}.xml");
        let mut targets = vec![
            ("slideLayout", "../slideLayouts/slideLayout1.xml"),
            ("notesSlide", &notes_file),
        ];
        if i == 0 {
            targets.push(("chart", "../charts/chart1.xml"))
        }
        p.insert(slide.into(), render::slide(v, cover, i)?);
        p.insert(
            format!("ppt/slides/_rels/slide{num}.xml.rels"),
            links(&targets),
        );
        p.insert(note.into(), render::notes(&notes[i]));
        p.insert(
            format!("ppt/notesSlides/_rels/notesSlide{num}.xml.rels"),
            links(&[
                ("notesMaster", "../notesMasters/notesMaster1.xml"),
                ("slide", &format!("../slides/slide{num}.xml")),
            ]),
        );
    }
    p.insert(CHART.into(), chart::render(v)?);
    p.insert(
        "ppt/charts/_rels/chart1.xml.rels".into(),
        links(&[("package", "../embeddings/values.xlsx")]),
    );
    p.insert(VALUES.into(), chart::values(v)?);
    Ok(p)
}
