use super::*;
use regex::Regex;
use std::sync::LazyLock;

static CLAUSE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[0-9]{1,3}(?:\.[0-9]{1,3}){1,3}[.)]?|[0-9]{1,3}[.)])(?:\s|$)").unwrap()
});
static FIGURE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?P<date>\b(?:[0-9]{4}-[0-9]{2}-[0-9]{2}|[0-9]{1,2}[./-][0-9]{1,2}[./-][0-9]{4})\b)",
        r"|[+−-]?[0-9]+(?:[ \x{a0}\x{202f}][0-9]{3})*(?:[.,][0-9]+)?%?"
    ))
    .unwrap()
});
fn figures(line: &str) -> (&str, Vec<String>, Vec<String>) {
    let line = line.trim_start();
    let clause = CLAUSE.find(line).map_or("", |m| m.as_str());
    let mut numbers = Vec::new();
    let mut dates = Vec::new();
    for capture in FIGURE.captures_iter(&line[clause.len()..]) {
        if let Some(d) = capture.name("date") {
            dates.push(d.as_str().into());
        } else {
            numbers.push(capture[0].to_owned());
        }
    }
    (clause.trim_end(), numbers, dates)
}

pub(super) fn compare(before: &str, after: &str) -> Result<Detail> {
    let (a, n1, d1) = figures(before);
    let (b, n2, d2) = figures(after);
    if a != b {
        return Err(Error::Order);
    }
    let changed = |before, after| (before != after).then_some(Values { before, after });
    Ok(Detail::Text {
        before: before.into(),
        after: after.into(),
        numbers: changed(n1, n2),
        dates: changed(d1, d2),
    })
}
