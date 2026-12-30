//! City-local hours are resolved before fetching. Hourly precipitation
//! probability applies to the previous hour, unlike temperature and wind.
use super::{fresh, LiveError, Result};
use crate::util::url_encode;
use jiff::{civil::Date, tz::TimeZone};
use serde::Serialize;
use serde_json::Value;

pub const WEATHER_TTL: i64 = 3 * 3600;
#[derive(Debug, Clone, Serialize)]
pub struct City {
    pub id: u64,
    pub label: String,
    pub timezone: String,
    #[serde(skip)]
    lat: f64,
    #[serde(skip)]
    lon: f64,
}
#[derive(Debug, Clone, Serialize)]
pub struct Forecast {
    pub city: City,
    pub local: String,
    pub start: i64,
    pub received: i64,
    pub temperature: Option<f64>,
    pub wind: Option<f64>,
    pub precipitation: Option<u8>,
}
impl Forecast {
    pub fn alert_available(&self, now: i64, online: bool) -> bool {
        online
            && self.precipitation.is_some()
            && self.start > now
            && fresh(self.received, now, WEATHER_TTL)
            && self.start - self.received <= WEATHER_TTL + 600
    }
}

pub fn city_lookup(name: &str) -> Result<String> {
    let s = name.trim();
    if !(2..=72).contains(&s.chars().count())
        || !s
            .chars()
            .all(|b| b.is_alphabetic() || matches!(b, ' ' | '-' | ',' | '.' | '\'' | '’'))
        || s.chars().filter(|b| b.is_alphabetic()).count() < 2
    {
        return Err(LiveError::Input);
    }
    Ok(format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=8&language=ru&format=json",
        url_encode(s)
    ))
}
fn part(v: &Value) -> Option<&str> {
    let piece = v.as_str()?.trim();
    (!piece.is_empty() && piece.chars().count() <= 95 && !piece.chars().any(char::is_control))
        .then_some(piece)
}
fn city(v: &Value) -> Option<City> {
    let id = v["id"]
        .as_u64()
        .filter(|&n| (1..=9_007_199_254_740_991).contains(&n))?;
    let name = part(&v["name"])?;
    let timezone = part(&v["timezone"])?;
    if !timezone
        .bytes()
        .all(|b| b.is_ascii_alphabetic() || b"_-/+".contains(&b) || b.is_ascii_digit())
        || timezone.starts_with('/')
        || TimeZone::get(timezone).is_err()
    {
        return None;
    }
    let lat = v["latitude"]
        .as_f64()
        .filter(|v| (-90.0..=90.0).contains(v))?;
    let lon = v["longitude"]
        .as_f64()
        .filter(|v| (-180.0..=180.0).contains(v))?;
    let mut label = vec![name];
    for p in ["admin2", "admin1", "country"] {
        if let Some(p) = part(&v[p]).filter(|s| !label.contains(s)) {
            label.push(p);
        }
    }
    Some(City {
        id,
        label: label.join(", "),
        timezone: timezone.to_owned(),
        lat,
        lon,
    })
}
pub fn cities(raw: &str) -> Result<Vec<City>> {
    let v: Value = serde_json::from_str(raw).map_err(|_| LiveError::NoSource)?;
    let mut places = vec![];
    if let Some(rows) = v["results"].as_array() {
        for place in rows.iter().take(8).filter_map(city) {
            if !places.iter().any(|x: &City| x.id == place.id) {
                places.push(place);
            }
        }
    }
    if places.is_empty() {
        Err(LiveError::NoCity)
    } else {
        Ok(places)
    }
}
impl City {
    pub fn interval(&self, date: &str, hour: u8) -> Result<i64> {
        if hour > 23 || date.len() != 10 {
            return Err(LiveError::Input);
        }
        let parsed: Date = date.parse().map_err(|_| LiveError::Input)?;
        if parsed.to_string() != date {
            return Err(LiveError::Input);
        }
        let zone = TimeZone::get(&self.timezone).map_err(|_| LiveError::NoCity)?;
        let instant = zone
            .to_ambiguous_timestamp(parsed.at(hour as i8, 0, 0, 0))
            .unambiguous()
            .map_err(|_| LiveError::AmbiguousTime)?;
        Ok(instant.as_second())
    }
    pub fn url(&self, date: &str, hour: u8, now: i64) -> Result<String> {
        let start = self.interval(date, hour)?;
        if start < now.saturating_sub(3599) || start > now.saturating_add(6 * 86400) {
            return Err(LiveError::Range);
        }
        // Whole-hour zones use explicit UTC so DST can't shift the interval.
        // For zones such as India use the location's hour grid, then require
        // exact epoch timestamps in the response as with any other location.
        let (timezone, begin, end) = if start.rem_euclid(3600) == 0 {
            let format = |t| {
                chrono::DateTime::from_timestamp(t, 0)
                    .map(|v| v.format("%Y-%m-%dT%H:%M").to_string())
                    .ok_or(LiveError::Range)
            };
            ("GMT".to_owned(), format(start)?, format(start + 3600)?)
        } else {
            let format = |t| {
                jiff::Timestamp::from_second(t)
                    .and_then(|v| v.in_tz(&self.timezone))
                    .map(|z| z.strftime("%Y-%m-%dT%H:%M").to_string())
                    .map_err(|_| LiveError::Range)
            };
            (
                url_encode(&self.timezone),
                format(start)?,
                format(start + 3600)?,
            )
        };
        Ok(format!("https://api.open-meteo.com/v1/forecast?latitude={:.5}&longitude={:.5}&hourly=temperature_2m,wind_speed_10m,precipitation_probability&wind_speed_unit=ms&timeformat=unixtime&timezone={timezone}&start_hour={begin}&end_hour={end}",self.lat,self.lon))
    }
    pub fn reading(&self, date: &str, hour: u8, received: i64, raw: &str) -> Result<Forecast> {
        let start = self.interval(date, hour)?;
        let data: Value = serde_json::from_str(raw).map_err(|_| LiveError::NoSource)?;
        let rows = &data["hourly"];
        let units = &data["hourly_units"];
        if units["time"] != "unixtime" {
            return Err(LiveError::NoHour);
        }
        let times = rows["time"].as_array().ok_or(LiveError::NoHour)?;
        let value = |name: &str, unit: &str, at: i64, low: f64, high: f64| {
            let mut hits = times
                .iter()
                .enumerate()
                .filter(|(_, v)| v.as_i64() == Some(at));
            let (i, _) = hits.next()?;
            if hits.next().is_some() || units[name] != unit {
                return None;
            }
            rows[name][i].as_f64().filter(|v| (low..=high).contains(v))
        };
        let temperature = value("temperature_2m", "°C", start, -120.0, 90.0);
        let wind = value("wind_speed_10m", "m/s", start, 0.0, 180.0);
        let precipitation = value("precipitation_probability", "%", start + 3600, 0.0, 100.0)
            .map(|v| v.round() as u8);
        if temperature.is_none() && wind.is_none() && precipitation.is_none() {
            return Err(LiveError::NoHour);
        }
        Ok(Forecast {
            city: self.clone(),
            local: format!("{date}T{hour:02}:00"),
            start,
            received,
            temperature,
            wind,
            precipitation,
        })
    }
}
