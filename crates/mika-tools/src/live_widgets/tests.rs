use super::*;
use serde_json::json;

#[test]
fn rates_keep_decimal_nominal_effective_date_and_unknown_values_separate() {
    let body = json!({"Date":"2026-06-30T11:30:00+03:00", "Valute":{
        "AAA":{"CharCode":"AAA", "Nominal":100, "Value":8000.0},
        "BBB":{"CharCode":"BBB", "Nominal":1, "Value":72.5198},
        "CCC":{"CharCode":"CCC","Nominal":0,"Value":23.0},
        "DDD":{"Nominal":1},
        "FFF":{"CharCode":"FFF","Nominal":100,"Value":0.50},
        "GGG":{"CharCode":"XYZ","Nominal":1,"Value":67}
    }});
    let book = rates(&body.to_string(), 1782829800).unwrap();
    assert_eq!(book.date, "2026-06-30");
    assert_eq!(book.quotes.len(), 3);
    let answer = book.rubles("AAA", "10", 3).unwrap();
    assert_eq!(answer, "2400.00");
    assert_eq!(book.rubles("BBB", "1,25", 3).unwrap(), "271.95");
    assert_eq!(book.rubles("FFF", "1", 1).unwrap(), "0.01");
    for code in ["CCC", "DDD", "EEE", "GGG", "USD"] {
        assert!(book.rubles(code, "2", 3).is_err());
    }
    for amount in [
        "",
        "+1",
        "-5",
        "1,2,3",
        "3.5555",
        "NaN",
        "0",
        "10000000000000",
        "1e3",
    ] {
        assert!(book.rubles("AAA", amount, 3).is_err());
    }
    assert!(book.rubles("AAA", "1", 0).is_err());
    assert!(book.rubles("AAA", "1", 121).is_err());
    assert!(rates(
        &body.to_string().replace("2026-06-30", "2026-66-30"),
        1782829800
    )
    .is_err());
}

fn city() -> City {
    let places=cities(&json!({"results":[
       {"name":"Paris","id":1,"latitude":48.85,"longitude":2.352,"timezone":"Europe/Paris","country":"France","admin1":"Île-de-France"},
       {"name":"Paris","id":2,"latitude":33.66,"longitude":-95.55,"timezone":"America/Chicago","country":"USA","admin1":"Texas"},
       {"name":"Paris","id":3,"latitude":191,"longitude":-95.55,"timezone":"America/Chicago","country":"USA"}
    ]}).to_string()).unwrap();
    assert_eq!(places.len(), 2);
    places[0].clone()
}

#[test]
fn only_exact_city_hour_is_eligible_for_an_umbrella_alert() {
    let c = city();
    let date = "2026-06-30";
    let local = c.interval(date, 20).unwrap();
    // Paris in summer. The probability at 21:00 covers the preceding hour.
    let utc = 1782842400;
    assert_eq!(local, utc);
    let source = c.url(date, 20, utc - 7200).unwrap();
    assert!(
        source.contains("start_hour=2026-06-30T18:00")
            && source.contains("end_hour=2026-06-30T19:00")
    );
    assert!(!source.contains("Paris") && !source.contains("Texas"));
    let mut body = json!({"utc_offset_seconds":0,"hourly_units":{
        "temperature_2m":"°C", "wind_speed_10m":"m/s","precipitation_probability":"%","time":"unixtime"
    },"hourly":{
        "time":[utc,utc+3600],"temperature_2m":[17.5,16.0],"wind_speed_10m":[3.5,3.2],
        "precipitation_probability":[2,82]
    }});
    let f = c.reading(date, 20, utc - 1800, &body.to_string()).unwrap();
    assert_eq!(f.precipitation, Some(82));
    assert_eq!(f.temperature, Some(17.5));
    assert!(f.alert_available(utc - 600, true));
    assert!(!f.alert_available(utc - 600, false));
    assert!(!f.alert_available(utc + 300, true));
    assert!(!f.alert_available(utc - 1801, true));
    let stale = c.reading(date, 20, utc - 18200, &body.to_string()).unwrap();
    assert!(!stale.alert_available(utc - 3600, true));
    body["hourly"]["time"] = json!([utc]);
    assert!(c
        .reading(date, 20, utc - 1800, &body.to_string())
        .unwrap()
        .precipitation
        .is_none());
    body["hourly"] = json!(null);
    assert!(c.reading(date, 20, utc - 1800, &body.to_string()).is_err());
    assert!(c.interval("2026-03-29", 2).is_err());
    assert!(c.interval("2026-10-25", 2).is_err());
    assert!(c.interval(date, 24).is_err());
    assert!(c.url(date, 20, utc - 30 * 86400).is_err());
    assert!(c.url(date, 20, utc + 7200).is_err());
}

#[test]
fn lookup_rejects_instructions_and_limits_network_parameters() {
    assert!(city_lookup("Paris, France")
        .unwrap()
        .ends_with("&count=8&language=ru&format=json"));
    for s in [
        "",
        "!",
        "x&foo=bar",
        "/tmp/test",
        "Имя\nили файл",
        "Текст:user@domain.ru",
    ] {
        assert!(city_lookup(s).is_err());
    }
}

#[test]
fn legacy_quote_does_not_invent_a_zero_rate_or_unknown_daily_change() {
    let body = json!({"Date":"2026-06-30T11:30:00+03:00","Valute":{
        "GBP":{"Nominal":1,"Name":"GBP"},
        "USD":{"Value":125,"Name":"USD","Nominal":100}
    }});
    let shown =
        crate::info::format_rates(&body.to_string(), &["GBP".into(), "USD".into()]).unwrap();
    assert!(shown.contains("GBP: нет данных"));
    assert!(!shown.contains("за день"));
    assert!(shown.contains("1,25 ₽"));
    assert!(crate::info::format_rates(r#"{"Date":"Я ещё читаю","Valute":{}}"#, &[]).is_err());
}

#[test]
#[ignore = "uses saved sample replies from reference providers, no network"]
fn sample_reading_matches_live_provider_shapes() {
    let dir = std::path::PathBuf::from(std::env::var_os("MIKA_TEST_REFERENCE").unwrap());
    let load = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap();
    let raw = load("weather.json");
    let first = serde_json::from_str::<serde_json::Value>(&raw).unwrap()["hourly"]["time"][0]
        .as_i64()
        .unwrap();
    let city = cities(&load("cities.json"))
        .unwrap()
        .into_iter()
        .find(|c| c.timezone == "Europe/Berlin")
        .unwrap();
    let time = jiff::Timestamp::from_second(first)
        .unwrap()
        .in_tz(&city.timezone)
        .unwrap();
    let f = city
        .reading(
            &time.date().to_string(),
            time.hour() as u8,
            first - 1800,
            &raw,
        )
        .unwrap();
    assert!(f.temperature.is_some() && f.wind.is_some() && f.precipitation.is_some());
    let table = rates(&load("rates.json"), first).unwrap();
    assert!(table.quotes.contains_key("USD"));
    assert!(table.quotes.len() >= 12);
}

#[test]
fn removing_access_cancels_pending_alerts_but_keeps_dated_values() {
    let start = 1782842400;
    let mut state = Reference::default();
    let f = Forecast {
        city: city(),
        start,
        local: "2026-06-30T20:00".into(),
        received: start - 1800,
        temperature: Some(12.2),
        wind: None,
        precipitation: Some(80),
    };
    state.accept(Sample::Weather(f.clone()));
    state.arm(f.city.id, start, start - 1200, true).unwrap();
    assert!(!state.take_due(start - 700, true));
    assert!(state.take_due(start - 600, true));
    assert!(!state.take_due(start - 600, true));
    state.arm(f.city.id, start, start - 1000, true).unwrap();
    state.disconnect();
    assert!(!state.take_due(start - 590, true));
    assert!(state.forecast.is_some());
    assert!(state.arm(f.city.id, start, start - 900, true).is_err());
    state.accept(Sample::Weather(f.clone()));
    assert!(state.arm(f.city.id + 1, start, start - 900, true).is_err());
    assert!(state.arm(f.city.id, start, start - 900, false).is_err());
    state.arm(f.city.id, start, start - 800, true).unwrap();
    assert!(!state.take_due(start - 550, false));
    assert!(!state.take_due(start - 500, true));
    state.arm(f.city.id, start, start - 750, true).unwrap();
    state.accept(Sample::Weather(f));
    assert!(!state.take_due(start - 600, true));
}
