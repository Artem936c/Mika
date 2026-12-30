use super::{Outline, Type, MAIN};
use crate::office_package::{escape, links, package, Parts, HEAD, REL};
use std::fmt::Write;

const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
fn part(name: &str, body: &str) -> Vec<u8> {
    format!(r#"{HEAD}<w:{name} xmlns:w="{WORD}" xmlns:r="{REL}">{body}</w:{name}>"#).into_bytes()
}
fn run(text: &str) -> String {
    format!(
        r#"<w:r><w:t xml:space="preserve">{}</w:t></w:r>"#,
        escape(text)
    )
}
fn paragraph(style: &str, inner: &str) -> String {
    format!(r#"<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr>{inner}</w:p>"#)
}
fn styles() -> Vec<u8> {
    let mut xml = String::from(
        r#"<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:cs="Arial"/><w:sz w:val="22"/><w:lang w:val="ru-RU"/></w:rPr></w:rPrDefault></w:docDefaults>"#,
    );
    for (name, size, color, bold, before, after) in [
        ("Normal", 22, "29273A", false, 0, 140),
        ("Lead", 44, "241F40", true, 90, 180),
        ("Summary", 25, "443777", false, 0, 140),
        ("Heading1", 28, "241F40", true, 320, 150),
        ("TableHeading", 20, "FFFFFF", true, 0, 0),
        ("Cell", 21, "29273A", false, 0, 0),
        ("Total", 22, "453286", true, 0, 0),
        ("Source", 19, "504D66", false, 0, 0),
        ("Margin", 20, "584895", true, 0, 120),
        ("Small", 18, "55526A", false, 60, 0),
        ("Index", 18, "55526A", false, 30, 80),
    ] {
        let heading = name == "Heading1";
        let attr = if name == "Normal" {
            r#" w:default="1""#
        } else {
            ""
        };
        let label = if heading { "heading 1" } else { name };
        let parent = if name == "Normal" {
            ""
        } else {
            r#"<w:basedOn w:val="Normal"/>"#
        };
        let outline = if heading {
            r#"<w:outlineLvl w:val="0"/>"#
        } else {
            ""
        };
        let keep = if heading || name == "Lead" {
            "<w:keepNext/>"
        } else {
            ""
        };
        let weight = if bold { "<w:b/>" } else { "" };
        write!(xml,r#"<w:style w:type="paragraph" w:styleId="{name}"{attr}><w:name w:val="{label}"/>{parent}<w:pPr>{keep}<w:keepLines/><w:spacing w:before="{before}" w:after="{after}" w:line="278" w:lineRule="auto"/>{outline}</w:pPr><w:rPr>{weight}<w:color w:val="{color}"/><w:sz w:val="{size}"/></w:rPr></w:style>"#).unwrap()
    }
    part("styles", &xml)
}
fn table(outline: &Outline) -> String {
    let mut s = String::from(concat!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="9910" w:type="dxa"/>"#,
        r#"<w:tblBorders><w:insideH w:val="single" w:sz="5" w:color="E3E0EF"/></w:tblBorders>"#,
        r#"<w:tblLayout w:type="fixed"/><w:tblCellMar><w:top w:w="135" w:type="dxa"/><w:left w:w="130" w:type="dxa"/>"#,
        r#"<w:bottom w:w="135" w:type="dxa"/><w:right w:w="130" w:type="dxa"/></w:tblCellMar></w:tblPr><w:tblGrid>"#
    ));
    let monthly = outline.kind == Type::Monthly;
    let widths = if monthly {
        [2600, 1970, 2790, 2550]
    } else {
        [1210, 2070, 4870, 1760]
    };
    for w in widths {
        write!(s, r#"<w:gridCol w:w="{w}"/>"#).unwrap()
    }
    s.push_str("</w:tblGrid>");
    for (i, row) in outline.rows.iter().enumerate() {
        let last = monthly && i + 1 == outline.rows.len();
        s.push_str("<w:tr><w:trPr><w:cantSplit/>");
        if i == 0 {
            s.push_str("<w:tblHeader/>")
        }
        s.push_str("</w:trPr>");
        for (j, (text, w)) in row.iter().zip(widths).enumerate() {
            let style = if i == 0 {
                "TableHeading"
            } else if last {
                "Total"
            } else if j == 3 {
                "Source"
            } else {
                "Cell"
            };
            let align = if monthly && j == 2 { "right" } else { "left" };
            let fill = if i == 0 {
                "302854"
            } else if last {
                "EEEAFE"
            } else if i % 2 == 0 {
                "F8F7FC"
            } else {
                "FFFFFF"
            };
            write!(s,r#"<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/><w:shd w:val="clear" w:fill="{fill}"/><w:vAlign w:val="center"/></w:tcPr><w:p><w:pPr><w:pStyle w:val="{style}"/><w:jc w:val="{align}"/></w:pPr>{}</w:p></w:tc>"#,run(text)).unwrap()
        }
        s.push_str("</w:tr>")
    }
    s.push_str("</w:tbl>");
    s
}
fn field(instr: &str, cache: &str) -> String {
    format!(
        r#"<w:r><w:fldChar w:fldCharType="begin" w:fldLock="true"/></w:r><w:r><w:instrText xml:space="preserve"> {} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
        escape(instr),
        run(cache)
    )
}
fn main(outline: &Outline) -> Vec<u8> {
    let mut body = String::from("<w:body>");
    body.push_str(&paragraph("Lead", &run(&outline.lead)));
    body.push_str(&paragraph("Summary", &run(&outline.summary)));
    if outline.kind == Type::Minutes {
        let headings = format!("{}    /    {}", outline.section, outline.detail_title);
        body.push_str(&paragraph(
            "Index",
            &field(r#"TOC \o "1-1" \h \z \u"#, &headings),
        ))
    }
    body.push_str(&paragraph("Heading1",&format!(r#"{}<w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:footnoteReference w:id="1"/></w:r>"#,run(&outline.section))));
    body.push_str(&table(outline));
    let mut title = run(&outline.detail_title);
    if outline.kind == Type::Minutes {
        title = format!(
            r#"<w:commentRangeStart w:id="0"/>{title}<w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r>"#
        )
    }
    body.push_str(&paragraph("Heading1", &title));
    body.push_str(&paragraph("Normal", &run(&outline.detail)));
    body.push_str(concat!(
        r#"<w:sectPr><w:headerReference w:type="default" r:id="rId2"/><w:footerReference w:type="default" r:id="rId3"/>"#,
        r#"<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1500" w:right="998" w:bottom="1460" w:left="998" w:header="770" w:footer="700" w:gutter="0"/>"#,
        r#"</w:sectPr></w:body>"#
    ));
    part("document", &body)
}

pub(super) fn parts(v: &Outline) -> Parts {
    let mut types = vec![
        (MAIN, "wordprocessingml.document.main"),
        ("word/styles.xml", "wordprocessingml.styles"),
        ("word/header1.xml", "wordprocessingml.header"),
        ("word/footer1.xml", "wordprocessingml.footer"),
        ("word/footnotes.xml", "wordprocessingml.footnotes"),
    ];
    let mut rels = vec![
        ("styles", "styles.xml"),
        ("header", "header1.xml"),
        ("footer", "footer1.xml"),
        ("footnotes", "footnotes.xml"),
    ];
    if v.kind == Type::Minutes {
        types.push(("word/comments.xml", "wordprocessingml.comments"));
        rels.push(("comments", "comments.xml"))
    }
    let mut p = package(MAIN, &types);
    p.insert("word/_rels/document.xml.rels".into(), links(&rels));
    p.insert(MAIN.into(), main(v));
    p.insert("word/styles.xml".into(), styles());
    p.insert(
        "word/header1.xml".into(),
        part("hdr", &paragraph("Margin", &run(&v.heading.to_uppercase()))),
    );
    let page = field("PAGE", "1").replace(" w:fldLock=\"true\"", "");
    p.insert(
        "word/footer1.xml".into(),
        part(
            "ftr",
            &paragraph("Small", &format!("{}{}", run("Страница "), page)),
        ),
    );
    let foot = format!(
        r#"<w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote><w:footnote w:type="continuationSeparator" w:id="0"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote><w:footnote w:id="1"><w:p><w:pPr><w:pStyle w:val="Small"/></w:pPr><w:r><w:rPr><w:vertAlign w:val="superscript"/></w:rPr><w:footnoteRef/></w:r>{}</w:p></w:footnote>"#,
        run(&format!("  {}", v.footnote))
    );
    p.insert("word/footnotes.xml".into(), part("footnotes", &foot));
    if v.kind == Type::Minutes {
        let msg = paragraph(
            "Normal",
            &run("Если срок согласован, уточните дату в заметках встречи."),
        );
        p.insert(
            "word/comments.xml".into(),
            part(
                "comments",
                &format!(r#"<w:comment w:id="0" w:author="Мика" w:initials="М">{msg}</w:comment>"#),
            ),
        );
    }
    p
}
