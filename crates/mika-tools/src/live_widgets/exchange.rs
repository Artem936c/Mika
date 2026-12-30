//! The exchange feed quotes a nominal number of units in roubles.
//! Never divide or round the unit price before computing the entire amount.
use super::{LiveError, Result};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize)]
pub struct Quote {
    pub nominal: u32,
    pub value: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Rates {
    pub date: String,
    pub received: i64,
    pub quotes: BTreeMap<String, Quote>,
}

fn fixed(s: &str, places: u32) -> Option<u128> {
    if s.len() > 20 {
        return None;
    }
    let (a, b) = s.split_once(['.', ',']).unwrap_or((s, ""));
    if a.is_empty()
        || b.len() > places as usize
        || !a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit())
        || s.ends_with(['.', ','])
    {
        return None;
    }
    let units = a.parse::<u128>().ok()? * 10_u128.pow(places);
    let fraction = if b.is_empty() {
        0
    } else {
        b.parse::<u128>().ok()? * 10_u128.pow(places - b.len() as u32)
    };
    (units + fraction > 0).then_some(units + fraction)
}

pub fn rates(body: &str, received: i64) -> Result<Rates> {
    let data: Value = serde_json::from_str(body).map_err(|_| LiveError::NoSource)?;
    let date =
        chrono::DateTime::parse_from_rfc3339(data["Date"].as_str().ok_or(LiveError::NoSource)?)
            .map_err(|_| LiveError::NoSource)?
            .date_naive()
            .to_string();
    let rows = data["Valute"].as_object().ok_or(LiveError::NoSource)?;
    let mut quotes = BTreeMap::new();
    for (code, row) in rows {
        if code.len() != 3
            || !code.bytes().all(|b| b.is_ascii_uppercase())
            || row["CharCode"] != *code
        {
            continue;
        }
        let Some(nominal) = row["Nominal"]
            .as_u64()
            .filter(|n| (1..=1_000_000).contains(n))
        else {
            continue;
        };
        let value = row["Value"].to_string();
        if fixed(&value, 6).is_some_and(|v| v <= 1_000_000_000_000_000) {
            quotes.insert(
                code.clone(),
                Quote {
                    nominal: nominal as u32,
                    value,
                },
            );
        }
    }
    if quotes.is_empty() {
        return Err(LiveError::NoSource);
    }
    Ok(Rates {
        date,
        received,
        quotes,
    })
}
impl Rates {
    pub fn rubles(&self, code: &str, amount: &str, months: u8) -> Result<String> {
        let quote = self.quotes.get(code).ok_or(LiveError::UnknownCurrency)?;
        let cents = fixed(amount.trim(), 2)
            .filter(|n| *n <= 100_000_000_000)
            .ok_or(LiveError::Input)?;
        if !(1..=120).contains(&months) || quote.nominal == 0 {
            return Err(LiveError::Input);
        }
        let micro = fixed(&quote.value, 6).ok_or(LiveError::NoSource)?;
        let denominator = u128::from(quote.nominal) * 1_000_000;
        let product = (cents * u128::from(months))
            .checked_mul(micro)
            .ok_or(LiveError::Range)?;
        let kopecks = product
            .checked_add(denominator / 2)
            .ok_or(LiveError::Range)?
            / denominator;
        Ok(format!("{}.{:02}", kopecks / 100, kopecks % 100))
    }
}
