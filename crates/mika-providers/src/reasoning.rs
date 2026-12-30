//! Reasoning controls are a property of the endpoint and the selected model.
//! A provider may support reasoning without exposing a way to change it.
use mika_core::config::{ProviderKind, ReasoningApi, ReasoningSetting};
use serde::Serialize;
use serde_json::Value;

const LEVELS: &[&str] = &["none", "minimal", "low", "medium", "high", "xhigh", "max"];

#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct ReasoningInfo {
    pub supported: Option<bool>,
    pub levels: Vec<String>,
    pub default: Option<String>,
    pub api: Option<ReasoningApi>,
    pub source: &'static str,
}

impl ReasoningInfo {
    fn status(supported: bool) -> Self {
        Self {
            supported: Some(supported),
            source: "catalog",
            ..Self::default()
        }
    }

    fn levels(api: ReasoningApi, levels: Vec<String>, default: Option<String>) -> Self {
        Self {
            default: default.filter(|s| levels.contains(s)),
            api: (!levels.is_empty()).then_some(api),
            levels,
            ..Self::status(true)
        }
    }

    pub fn setting(&self, model: &str, effort: &str) -> Option<ReasoningSetting> {
        let api = self.api?;
        self.levels
            .iter()
            .any(|v| v == effort)
            .then(|| ReasoningSetting {
                model: model.trim().to_string(),
                effort: effort.to_string(),
                api,
            })
    }

    pub fn saved(setting: &ReasoningSetting) -> Self {
        Self {
            source: "saved",
            ..Self::levels(setting.api, vec![setting.effort.clone()], None)
        }
    }
}

fn named(level: &str) -> bool {
    !level.is_empty()
        && level.len() <= 32
        && level
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn unique(mut values: Vec<String>) -> Vec<String> {
    values.retain(|v| named(v));
    values.sort_by_cached_key(|v| {
        (
            LEVELS.iter().position(|n| n == v).unwrap_or(LEVELS.len()),
            v.clone(),
        )
    });
    values.dedup();
    values.truncate(24);
    values
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

pub(crate) fn parse(m: &Value) -> ReasoningInfo {
    use ReasoningApi::*;
    let capabilities = &m["capabilities"];
    let effort = &capabilities["effort"];
    let thinking = &capabilities["thinking"]["types"];
    if effort["supported"] != true
        && thinking["adaptive"]["supported"] == true
        && thinking["disabled"]["supported"] == true
    {
        return ReasoningInfo::levels(Anthropic, vec!["off".into(), "on".into()], None);
    }
    if let Some(supported) = effort["supported"].as_bool() {
        if !supported {
            return ReasoningInfo::status(
                capabilities["thinking"]["supported"]
                    .as_bool()
                    .unwrap_or(false),
            );
        }
        let levels = ["low", "medium", "high", "xhigh", "max"]
            .into_iter()
            .filter(|&name| effort[name]["supported"] == true || effort[name] == true)
            .map(str::to_owned)
            .collect();
        return ReasoningInfo::levels(Anthropic, levels, None);
    }
    let r = &m["reasoning"];
    if r == false || r["supported"] == false || m["supports_reasoning"] == false {
        return ReasoningInfo::status(false);
    }
    let params = strings(&m["supported_parameters"]);
    let flat = params.iter().any(|x| x == "reasoning_effort");
    let nested = params.iter().any(|x| x == "reasoning");
    let explicit = r
        .get("supported_efforts")
        .or_else(|| r.get("effort_levels"))
        .or_else(|| m.get("supported_reasoning_efforts"))
        .or_else(|| m.get("reasoning_efforts"))
        .or_else(|| m.get("reasoning_effort_levels"));
    if let Some(values) = explicit {
        let mut levels = if values.is_null() && r.get("supported_efforts").is_some() {
            LEVELS.iter().map(|s| s.to_string()).collect()
        } else {
            unique(strings(values))
        };
        if r["mandatory"] == true {
            levels.retain(|s| s != "none");
        }
        let api = if r.get("supported_efforts").is_some() || (nested && !flat) {
            Router
        } else {
            Chat
        };
        return ReasoningInfo::levels(api, levels, r["default_effort"].as_str().map(str::to_owned));
    }
    if r.is_object() && r["mandatory"].is_boolean() {
        if r["mandatory"] == false && nested {
            let default = r["default_enabled"].as_bool().map(|enabled| {
                if enabled {
                    "on".to_string()
                } else {
                    "off".to_string()
                }
            });
            return ReasoningInfo::levels(Router, vec!["off".into(), "on".into()], default);
        }
        return ReasoningInfo::status(true);
    }
    if flat {
        // Older Chat-compatible catalogues advertise only the parameter.
        // Keep the common three presets separate from confirmed enumerations.
        return ReasoningInfo {
            source: "parameter",
            ..ReasoningInfo::levels(
                Chat,
                vec!["low".into(), "medium".into(), "high".into()],
                None,
            )
        };
    }
    if nested
        || r == true
        || r.is_object()
        || m["supports_reasoning"] == true
        || capabilities["thinking"]["supported"] == true
    {
        return ReasoningInfo::status(true);
    }
    if m["supported_parameters"].is_array() {
        return ReasoningInfo::status(false);
    }
    ReasoningInfo::default()
}

/// Ollama's native /api/show is metadata-only. A boolean switch and named
/// levels have different meanings, even though both use its OpenAI endpoint.
pub fn ollama_show(m: &Value) -> ReasoningInfo {
    let thinking = &m["thinking"];
    let Some(values) = thinking["values"].as_array() else {
        return if strings(&m["capabilities"]).iter().any(|x| x == "thinking") {
            ReasoningInfo::status(true)
        } else {
            ReasoningInfo::default()
        };
    };
    if values.len() == 1 && values[0] == false {
        return ReasoningInfo::status(false);
    }
    let value = |v: &Value| match v {
        Value::Bool(true) => Some("on".to_string()),
        Value::Bool(false) => Some("off".to_string()),
        _ => v.as_str().map(str::to_owned),
    };
    let levels = unique(values.iter().filter_map(value).collect());
    ReasoningInfo::levels(ReasoningApi::Ollama, levels, value(&thinking["default"]))
}

pub fn official(base: &str) -> bool {
    base.trim()
        .trim_end_matches('/')
        .eq_ignore_ascii_case("https://api.openai.com/v1")
}

/// The OpenAI Models endpoint currently returns identifiers, not supported
/// levels. Use only documented model IDs and dated snapshots on that host.
fn family(model: &str) -> &str {
    if let Some((prefix, suffix)) = model
        .len()
        .checked_sub(11)
        .and_then(|at| model.split_at_checked(at))
    {
        if suffix.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 0 | 5 | 8) {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        }) {
            return prefix;
        }
    }
    model
}

pub fn chat_tools_need_none(model: &str) -> bool {
    matches!(family(model), "gpt-6-luna" | "gpt-6-sol")
}

pub fn tools_require_responses(model: &str) -> bool {
    matches!(
        family(model),
        "gpt-6-astra" | "gpt-6.1-terra" | "gpt-6.2-sol" | "gpt-6.2-astra" | "gpt-6.3-astra"
    )
}

pub fn resolve(
    kind: ProviderKind,
    base: &str,
    model: &str,
    entry: Option<ReasoningInfo>,
) -> ReasoningInfo {
    let direct = kind == ProviderKind::Openai && official(base);
    if let Some(mut info) = entry.filter(|x| x.supported.is_some()) {
        if direct && !info.levels.is_empty() {
            info.api = Some(ReasoningApi::Responses);
        }
        return info;
    }
    if !direct {
        return ReasoningInfo::default();
    }
    let levels: &[&str] = match family(model.trim()) {
        "gpt-6-luna" | "gpt-6-sol" | "gpt-6.1-terra" => {
            &["none", "low", "medium", "high", "xhigh", "max"]
        }
        "gpt-6-astra" | "gpt-6.2-astra" | "gpt-6.2-sol" | "gpt-6.3-astra" => {
            &["low", "medium", "high", "xhigh", "max"]
        }
        "gpt-5.5" | "gpt-5.4" | "gpt-5.4-mini" | "gpt-5.4-nano" | "gpt-5.2" => {
            &["none", "low", "medium", "high", "xhigh"]
        }
        "gpt-5.1" => &["none", "low", "medium", "high"],
        "gpt-5" | "gpt-5-mini" | "gpt-5-nano" => &["minimal", "low", "medium", "high"],
        "o3" | "o3-mini" | "o4-mini" | "o1" => &["low", "medium", "high"],
        "gpt-4o" | "gpt-4o-mini" | "gpt-4.1" | "gpt-4.1-mini" | "gpt-4.1-nano" => {
            return ReasoningInfo {
                source: "documentation",
                ..ReasoningInfo::status(false)
            };
        }
        _ => return ReasoningInfo::default(),
    };
    ReasoningInfo {
        source: "documentation",
        ..ReasoningInfo::levels(
            ReasoningApi::Responses,
            levels.iter().map(|s| s.to_string()).collect(),
            None,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn openai_fallback_is_bound_to_the_official_provider_and_exact_model() {
        let openai = |model: &str| {
            resolve(
                ProviderKind::Openai,
                "https://api.openai.com/v1",
                model,
                None,
            )
        };
        let luna = openai("gpt-6-luna");
        assert_eq!(luna.api, Some(ReasoningApi::Responses));
        assert_eq!(
            luna.levels,
            ["none", "low", "medium", "high", "xhigh", "max"]
        );
        assert_eq!(openai("gpt-6.3-astra").levels[0], "low");
        assert!(openai("gpt-6-luna-fake").levels.is_empty());
        assert!(openai("gpt-4o-mini").levels.is_empty());
        for base in ["https://api.openai.com.example/v1", "https://proxy.test/v1"] {
            assert!(resolve(ProviderKind::Openai, base, "gpt-6-luna", None)
                .levels
                .is_empty());
        }
    }

    #[test]
    fn advertised_levels_override_defaults_and_mandatory_excludes_none() {
        let switch = parse(
            &json!({"supported_parameters":["reasoning"],"reasoning":{"mandatory":false, "default_enabled":true}}),
        );
        assert_eq!(switch.levels, ["off", "on"]);
        assert_eq!(switch.default.as_deref(), Some("on"));
        let forced = parse(
            &json!({"supported_parameters":["reasoning_effort"],"reasoning":{"mandatory":true}}),
        );
        assert!(forced.levels.is_empty());
        let entry = parse(&json!({"reasoning": {
            "supported_efforts": ["high", "none", "low", "high"],
            "mandatory": true, "default_effort":"low"
        }}));
        assert_eq!(entry.api, Some(ReasoningApi::Router));
        assert_eq!(entry.levels, ["low", "high"]);
        assert_eq!(entry.default.as_deref(), Some("low"));
        assert_eq!(
            parse(&json!({"reasoning":{"mandatory":true}})).supported,
            Some(true)
        );
        assert!(parse(&json!({"reasoning":{"mandatory":true}}))
            .levels
            .is_empty());
        assert!(parse(&json!({"reasoning":{"supported_efforts":null}}))
            .levels
            .contains(&"xhigh".to_string()));
        assert!(parse(&json!({"supported_parameters":["reasoning"]}))
            .levels
            .is_empty());
        assert_eq!(
            parse(&json!({"supported_parameters":["reasoning_effort"]})).api,
            Some(ReasoningApi::Chat)
        );
        let off = parse(&json!({"reasoning":{"supported":false}}));
        assert_eq!(
            resolve(
                ProviderKind::Openai,
                "https://api.openai.com/v1",
                "gpt-6-luna",
                Some(off)
            )
            .supported,
            Some(false)
        );
        assert_eq!(parse(&json!({"id":"unknown"})).supported, None);
    }

    #[test]
    fn claude_capabilities_and_ollama_show_report_exact_controls() {
        assert_eq!(
            parse(&json!({"capabilities":{"thinking":{"types":{
                "adaptive":{"supported":true},"disabled":{"supported":true}
            }}}}))
            .levels,
            ["off", "on"]
        );
        let claude = parse(&json!({"capabilities":{"effort":{
            "supported":true,"low":{"supported":true},"medium":{"supported":false},
            "high":{"supported":true},"max":{"supported":false}
        }}}));
        assert_eq!(claude.api, Some(ReasoningApi::Anthropic));
        assert_eq!(claude.levels, ["low", "high"]);
        let ollama = ollama_show(&json!({"thinking":{"values":[false,true],"default":true}}));
        assert_eq!(ollama.levels, ["off", "on"]);
        assert_eq!(ollama.default.as_deref(), Some("on"));
        assert_eq!(
            ollama_show(&json!({"thinking":{"values":[false]}})).supported,
            Some(false)
        );
        assert_eq!(
            ollama_show(&json!({"thinking":{"values":["low","high","extreme"]}})).levels,
            ["low", "high", "extreme"]
        );
        assert!(ollama_show(&json!({"capabilities":["thinking"]}))
            .levels
            .is_empty());
    }
}
