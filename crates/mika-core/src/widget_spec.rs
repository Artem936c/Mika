//! Preferences may be persisted and copied. A template cannot hold an
//! identifier, a title, message text, provider credentials or a grant.
pub mod personal;
use serde::{Deserialize, Serialize};

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum InboxContent {
    #[default]
    Counter,
    Subject,
    Preview,
}

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct WidgetTemplate {
    pub content: InboxContent,
}

impl WidgetTemplate {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_roundtrips_only_a_display_preference() {
        let mut cfg = crate::config::Config::default();
        assert!(!toml::to_string(&cfg).unwrap().contains("inbox_template"));
        cfg.inbox_template.content = InboxContent::Subject;
        let saved = toml::to_string(&cfg).unwrap();
        assert!(saved.contains("[inbox_template]"));
        let loaded: crate::config::Config = toml::from_str(&saved).unwrap();
        assert_eq!(loaded.inbox_template, cfg.inbox_template);
        for key in [
            "account",
            "folder_id",
            "window",
            "permission",
            "token",
            "message",
        ] {
            let unsafe_data = format!("content = \"counter\"\n{key} = \"secret\"");
            assert!(toml::from_str::<WidgetTemplate>(&unsafe_data).is_err());
        }
    }
}
