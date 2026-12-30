use super::{cities, city_lookup, rates, City, Forecast, LiveError, Rates, Result};
use crate::info::RATES_URL;
use serde::Serialize;
use std::time::Duration;

pub enum Sample {
    Cities(Vec<City>),
    Weather(Forecast),
    Rates(Rates),
}

/// No free-form URL or headers from a window. Don't follow a provider's
/// redirect to another host. A widget can only ask for its small JSON reply.
async fn get(url: &str) -> Result<String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(14))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Mika desktop widgets")
        .build()
        .map_err(|_| LiveError::NoSource)?;
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|_| LiveError::Offline)?;
    if !response.status().is_success() {
        return Err(LiveError::Offline);
    }
    let mut bytes = vec![];
    while let Some(fragment) = response.chunk().await.map_err(|_| LiveError::Offline)? {
        if bytes.len() + fragment.len() > 512 * 1024 {
            return Err(LiveError::NoSource);
        }
        bytes.extend(fragment);
    }
    String::from_utf8(bytes).map_err(|_| LiveError::NoSource)
}

pub enum Query {
    Cities(String),
    Weather(City, String, u8),
    Rates,
}
impl Query {
    pub fn scopes(&self) -> (&'static str, Vec<&str>) {
        match self {
            Self::Cities(name) => (
                "get_weather",
                vec![name.as_str(), "geocoding-api.open-meteo.com"],
            ),
            Self::Weather(city, _, _) => (
                "get_weather",
                vec![
                    &city.label,
                    city.label.split(',').next().unwrap_or(""),
                    "api.open-meteo.com",
                ],
            ),
            Self::Rates => (
                "get_rates",
                vec!["USD, EUR, CNY", "www.cbr-xml-daily.ru", "cbr-xml-daily.ru"],
            ),
        }
    }
    pub async fn fetch(&self) -> Result<Sample> {
        let now = || chrono::Utc::now().timestamp();
        Ok(match self {
            Self::Cities(name) => Sample::Cities(cities(&get(&city_lookup(name)?).await?)?),
            Self::Rates => Sample::Rates(rates(&get(RATES_URL).await?, now())?),
            Self::Weather(city, date, hour) => {
                let raw = get(&city.url(date, *hour, now())?).await?;
                Sample::Weather(city.reading(date, *hour, now(), &raw)?)
            }
        })
    }
}

/// In-memory only. Permission to refresh never follows from seeing a cached
/// amount, a name in a document, or an alarm that has already fired.
#[derive(Default, Clone, Debug, Serialize)]
pub struct Reference {
    pub cities: Vec<City>,
    pub forecast: Option<Forecast>,
    pub rates: Option<Rates>,
    pub weather_failed: bool,
    pub rates_failed: bool,
    pub alert: bool,
}
impl Reference {
    pub fn locate(&self, id: u64) -> Result<City> {
        self.cities
            .iter()
            .chain(self.forecast.iter().map(|f| &f.city))
            .find(|c| c.id == id)
            .cloned()
            .ok_or(LiveError::Changed)
    }
    pub fn accept(&mut self, sample: Sample) {
        match sample {
            Sample::Cities(list) => self.cities = list,
            Sample::Weather(weather) => {
                self.forecast = Some(weather);
                self.weather_failed = false;
                self.alert = false;
            }
            Sample::Rates(book) => {
                self.rates = Some(book);
                self.rates_failed = false;
            }
        }
    }
    pub fn failed(&mut self, query: &Query) {
        match query {
            Query::Cities(_) => self.cities.clear(),
            Query::Weather(..) => {
                self.weather_failed = true;
                self.alert = false;
            }
            Query::Rates => self.rates_failed = true,
        }
    }
    pub fn disconnect(&mut self) {
        self.cities.clear();
        self.weather_failed = self.forecast.is_some();
        self.rates_failed = self.rates.is_some();
        self.alert = false;
    }
    pub fn arm(&mut self, id: u64, start: i64, now: i64, online: bool) -> Result<()> {
        let f = self.forecast.as_ref().ok_or(LiveError::Changed)?;
        if f.city.id != id || f.start != start {
            return Err(LiveError::Changed);
        }
        if self.weather_failed
            || !f.alert_available(now, online)
            || !matches!(f.precipitation, Some(50..=100))
            || start - now < 600
        {
            return Err(LiveError::Stale);
        }
        self.alert = true;
        Ok(())
    }
    pub fn take_due(&mut self, now: i64, online: bool) -> bool {
        if !self.alert {
            return false;
        }
        let Some(f) = self
            .forecast
            .as_ref()
            .filter(|f| !self.weather_failed && f.alert_available(now, online))
        else {
            self.alert = false;
            return false;
        };
        if f.start - now > 600 {
            return false;
        }
        self.alert = false;
        true
    }
}
