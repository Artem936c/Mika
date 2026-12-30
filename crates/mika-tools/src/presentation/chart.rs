use super::{package::DRAW, *};
use crate::office_package::{escape, xlsx, HEAD, NS, REL};
use std::fmt::Write;

const CHART_NS: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
fn decimal(v: i64) -> String {
    format!(
        "{}{}.{:02}",
        if v < 0 { "-" } else { "" },
        v.unsigned_abs() / 100,
        v.unsigned_abs() % 100
    )
}
fn decimals(data: &Sales) -> bool {
    data.lines.iter().any(|r| r.kopecks % 100 != 0)
}

pub(super) fn values(data: &Sales) -> Result<Vec<u8>> {
    let format = if decimals(data) { 4 } else { 3 };
    let styles = format!(
        r#"{HEAD}<styleSheet xmlns="{NS}"><fonts count="1"><font><sz val="11"/><name val="Arial"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="{format}" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#
    );
    let mut s = format!(
        r#"{HEAD}<worksheet xmlns="{NS}"><cols><col min="1" max="2" width="30" customWidth="1"/></cols><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Регион</t></is></c><c r="B1" t="inlineStr"><is><t>Выручка</t></is></c></row>"#
    );
    for (i, r) in data.lines.iter().enumerate() {
        let k = i + 2;
        write!(s,r#"<row r="{k}"><c r="A{k}" t="inlineStr"><is><t>{}</t></is></c><c r="B{k}" s="1"><v>{}</v></c></row>"#,escape(&r.name),decimal(r.kopecks)).unwrap()
    }
    s.push_str("</sheetData></worksheet>");
    xlsx("Sales", styles.as_bytes(), s).ok_or(BAD)
}
fn tx(size: u16, bold: bool) -> String {
    let b = u8::from(bold);
    format!(
        r#"<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="{size}" b="{b}"><a:solidFill><a:srgbClr val="302854"/></a:solidFill><a:latin typeface="Arial"/></a:defRPr></a:pPr><a:endParaRPr lang="ru-RU"/></a:p></c:txPr>"#
    )
}
pub(super) fn render(data: &Sales) -> Result<Vec<u8>> {
    let (mut cats, mut nums) = (String::new(), String::new());
    let n = data.lines.len();
    let end = n + 1;
    let mut high = 0;
    let mut low = 0;
    for (i, r) in data.lines.iter().enumerate() {
        high = high.max(r.kopecks);
        low = low.min(r.kopecks);
        write!(
            cats,
            r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#,
            escape(&r.name)
        )
        .unwrap();
        write!(
            nums,
            r#"<c:pt idx="{i}"><c:v>{}</c:v></c:pt>"#,
            decimal(r.kopecks)
        )
        .unwrap();
    }
    let pad = (high - low).max(100) / 2;
    let max = decimal(if high > 0 || low == 0 { high + pad } else { 0 });
    let min = decimal(if low < 0 { low - pad } else { 0 });
    let format = if decimals(data) { "#,##0.00" } else { "#,##0" };
    let biggest = high.max(-low);
    let grouped = if biggest >= 100_000_000 {
        "#&quot; &quot;###&quot; &quot;##0"
    } else if biggest >= 100_000 {
        "#&quot; &quot;##0"
    } else {
        "0"
    };
    let label_format = if decimals(data) {
        format!("{grouped}.00")
    } else {
        grouped.to_owned()
    };
    let size = if n <= 4 { 1480 } else { 1280 };
    let label = tx(size, true);
    let cat = tx(size, false);
    let no_line = r#"<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>"#;
    let mut xml = format!(
        r#"{HEAD}<c:chartSpace xmlns:c="{CHART_NS}" xmlns:a="{DRAW}" xmlns:r="{REL}"><c:lang val="ru-RU"/><c:chart><c:autoTitleDeleted val="1"/><c:plotArea><c:layout/><c:barChart><c:barDir val="bar"/><c:grouping val="clustered"/><c:varyColors val="0"/>"#
    );
    write!(xml,r#"<c:ser><c:idx val="0"/><c:order val="0"/><c:tx><c:strRef><c:f>Sales!$B$1</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>Выручка</c:v></c:pt></c:strCache></c:strRef></c:tx><c:spPr><a:solidFill><a:srgbClr val="6B4AC2"/></a:solidFill><a:ln><a:noFill/></a:ln></c:spPr><c:invertIfNegative val="0"/><c:cat><c:strRef><c:f>Sales!$A$2:$A${end}</c:f><c:strCache><c:ptCount val="{n}"/>{cats}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>Sales!$B$2:$B${end}</c:f><c:numCache><c:formatCode>{format}</c:formatCode><c:ptCount val="{n}"/>{nums}</c:numCache></c:numRef></c:val></c:ser>"#).unwrap();
    write!(xml,r#"<c:dLbls><c:numFmt formatCode="{label_format}&quot; ₽&quot;" sourceLinked="0"/>{label}<c:dLblPos val="outEnd"/><c:showLegendKey val="0"/><c:showVal val="1"/><c:showCatName val="0"/><c:showSerName val="0"/><c:showPercent val="0"/><c:showBubbleSize val="0"/></c:dLbls><c:gapWidth val="135"/><c:axId val="10"/><c:axId val="11"/></c:barChart>"#).unwrap();
    write!(xml,r#"<c:catAx><c:axId val="10"/><c:scaling><c:orientation val="maxMin"/></c:scaling><c:delete val="0"/><c:axPos val="l"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="low"/>{no_line}{cat}<c:crossAx val="11"/><c:crosses val="autoZero"/><c:auto val="1"/><c:lblAlgn val="ctr"/><c:lblOffset val="100"/></c:catAx>"#).unwrap();
    write!(xml,r#"<c:valAx><c:axId val="11"/><c:scaling><c:orientation val="minMax"/><c:max val="{max}"/><c:min val="{min}"/></c:scaling><c:delete val="1"/><c:axPos val="b"/><c:majorTickMark val="none"/><c:minorTickMark val="none"/><c:tickLblPos val="none"/>{no_line}<c:crossAx val="10"/><c:crosses val="max"/><c:crossBetween val="between"/></c:valAx>{no_line}</c:plotArea><c:plotVisOnly val="1"/></c:chart>{no_line}<c:externalData r:id="rId1"><c:autoUpdate val="0"/></c:externalData></c:chartSpace>"#).unwrap();
    Ok(xml.into_bytes())
}
