//! Declarative input for the local Web exercise. A sketch contributes only
//! coarse measurements. No file path, image pixels, HTML or executable action
//! is transferred to the renderer.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Locale {
    Ru,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    Rows,
    Cards,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Palette {
    Iris,
    Teal,
    Amber,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Assumption {
    Layout,
    Theme,
    Empty,
    Narrow,
    Graphic,
    DemoData,
    Approximate,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sketch {
    pub width: u16,
    pub height: u16,
    pub columns: u8,
    pub dark: bool,
    pub rgb: [u8; 3],
    pub graphic: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Brief {
    pub request: String,
    pub title: String,
    pub locale: Locale,
    pub sketch: Option<Sketch>,
    pub filter: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenSpec {
    pub title: String,
    pub locale: Locale,
    pub layout: Layout,
    pub palette: Palette,
    pub dark: bool,
    pub filter: bool,
    pub dimensions: Option<[u16; 2]>,
    pub assumptions: Vec<Assumption>,
}

fn safe(text: &str, max: usize, multiline: bool) -> bool {
    text.len() <= max * 4
        && text.chars().count() <= max
        && !text.chars().any(|ch| {
            (ch.is_control() && !(multiline && matches!(ch, '\n' | '\r' | '\t')))
                || matches!(ch,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
}

impl ScreenSpec {
    pub fn valid(&self) -> bool {
        !self.title.trim().is_empty()
            && safe(&self.title, 80, false)
            && self.assumptions.len() <= 7
            && self
                .dimensions
                .is_none_or(|dims| dims.iter().all(|n| (32..=8192).contains(n)))
    }
}

impl Brief {
    /// Interpret the supported run-panel vocabulary. An explicit request can
    /// override the measured layout. Unspecified behavior stays visible.
    pub fn interpret(&self) -> Option<ScreenSpec> {
        if !safe(&self.request, 900, true)
            || !safe(&self.title, 80, false)
            || (self.request.trim().is_empty() && self.sketch.is_none())
        {
            return None;
        }
        let lower = self.request.to_lowercase();
        let has = |tokens: &[&str]| tokens.iter().any(|text| lower.contains(text));
        let mut assumptions = vec![Assumption::DemoData];
        let mut layout = None;
        let mut dark = None;
        let mut palette = Palette::Iris;
        if let Some(sketch) = &self.sketch {
            if !(1..=4).contains(&sketch.columns) {
                return None;
            }
            layout = Some(if sketch.columns == 1 {
                Layout::Rows
            } else {
                Layout::Cards
            });
            dark = Some(sketch.dark);
            let [red, green, blue] = sketch.rgb;
            palette = if green > red && green >= blue {
                Palette::Teal
            } else if red > blue && red >= green {
                Palette::Amber
            } else {
                Palette::Iris
            };
            assumptions.push(Assumption::Approximate);
        }
        if has(&["table", "rows", "list", "таблиц", "спис", "строк"]) {
            layout = Some(Layout::Rows);
        } else if has(&["cards", "grid", "карточ", "плитк", "сетк"]) {
            layout = Some(Layout::Cards);
        }
        if has(&["dark", "тёмн", "темн"]) {
            dark = Some(true);
        } else if has(&["light", "светл"]) {
            dark = Some(false);
        }
        if layout.is_none() {
            assumptions.push(Assumption::Layout);
        }
        if dark.is_none() {
            assumptions.push(Assumption::Theme);
        }
        if !has(&["empty", "no data", "нет данных", "пуст"]) {
            assumptions.push(Assumption::Empty);
        }
        if !has(&["mobile", "360", "narrow", "узк", "мобиль"]) {
            assumptions.push(Assumption::Narrow);
        }
        if has(&[
            "logo",
            "illustration",
            "image",
            "картин",
            "логотип",
            "иллюстрац",
        ]) || self.sketch.as_ref().is_some_and(|v| v.graphic)
        {
            assumptions.push(Assumption::Graphic);
        }
        let filter = self.filter.unwrap_or_else(|| {
            !has(&["no filter", "без фильтр", "without filter"])
                && has(&["filter", "only errors", "фильтр", "только ошиб"])
        });
        let title = match self.title.trim() {
            "" if self.locale == Locale::Ru => "Результаты проверок",
            "" => "Test results",
            t => t,
        }
        .to_owned();
        let spec = ScreenSpec {
            title,
            locale: self.locale,
            layout: layout.unwrap_or(Layout::Rows),
            dark: dark.unwrap_or(true),
            palette,
            filter,
            assumptions,
            dimensions: self.sketch.as_ref().map(|s| [s.width, s.height]),
        };
        spec.valid().then_some(spec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Brief {
        Brief {
            request: "Светлая таблица запусков с фильтром ошибок".into(),
            title: "Мои проверки".into(),
            locale: Locale::Ru,
            filter: None,
            sketch: None,
        }
    }

    #[test]
    fn a_brief_records_unknown_states_and_cannot_supply_markup() {
        let mut brief = sample();
        let spec = brief.interpret().unwrap();
        assert_eq!(spec.layout, Layout::Rows);
        assert!(spec.filter && !spec.dark);
        assert!(spec.assumptions.contains(&Assumption::Empty));
        assert!(spec.assumptions.contains(&Assumption::Narrow));
        assert!(!spec.assumptions.contains(&Assumption::Layout));
        brief.sketch = Some(Sketch {
            width: 1440,
            height: 850,
            columns: 3,
            dark: true,
            rgb: [22, 151, 138],
            graphic: true,
        });
        brief.request = "Cards for test results".into();
        brief.filter = Some(false);
        brief.locale = Locale::En;
        let spec = brief.interpret().unwrap();
        assert!(spec.dark && !spec.filter);
        assert_eq!(spec.layout, Layout::Cards);
        assert_eq!(spec.palette, Palette::Teal);
        assert!(spec.assumptions.contains(&Assumption::Graphic));
        brief.sketch.as_mut().unwrap().columns = 41;
        assert!(brief.interpret().is_none());
        brief.sketch = None;
        brief.title = "x\u{202e}gnp".into();
        assert!(brief.interpret().is_none());
        brief.title = "Local".into();
        brief.request = "z".repeat(5000);
        assert!(brief.interpret().is_none());
    }
}
