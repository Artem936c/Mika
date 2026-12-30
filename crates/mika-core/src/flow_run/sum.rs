//! Exact fixed point for the local “add values” command. No expression
//! evaluation, financial rounding or silently discarded fractional digits.
fn scaled(piece: &str) -> Option<i128> {
    let piece = piece.trim();
    let negative = piece.starts_with(['-', '−']);
    let digits = piece.strip_prefix(['+', '-', '−']).unwrap_or(piece);
    let (integer, fraction) = match digits.split_once(['.', ',']) {
        Some((_, "")) => return None,
        Some(parts) => parts,
        None => (digits, ""),
    };
    let groups: Vec<_> = integer.split([' ', '\u{a0}', '\u{202f}']).collect();
    if groups[0].is_empty()
        || groups.len() > 1 && (groups[0].len() > 3 || groups[1..].iter().any(|g| g.len() != 3))
        || !groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit()))
        || fraction.len() > 6
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let whole = groups.concat().parse::<i128>().ok()?;
    let remainder = format!("{fraction:0<6}").parse::<i128>().ok()?;
    let total = whole.checked_mul(1_000_000)?.checked_add(remainder)?;
    if negative {
        total.checked_neg()
    } else {
        Some(total)
    }
}
pub fn decimal_sum(values: &[String]) -> Option<String> {
    if values.is_empty() || values.len() > 50 {
        return None;
    }
    let total = values
        .iter()
        .try_fold(0_i128, |acc, value| acc.checked_add(scaled(value)?))?;
    let n = total.unsigned_abs();
    let formatted = format!(
        "{}{}.{:06}",
        if total < 0 { "-" } else { "" },
        n / 1_000_000,
        n % 1_000_000
    );
    Some(formatted.trim_end_matches('0').trim_end_matches('.').into())
}
