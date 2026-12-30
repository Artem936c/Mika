//! The reference lives only in the controlling process. Neither window metadata
//! nor the content of a user's clipboard can be saved with a skill.

use mika_core::{
    gate::Approval,
    llm::ToolSpec,
    skills::{resolve, NewSkill, Skill, SkillParam, SkillStep},
    tools::{arg_str, spec, Assessment, RiskLevel, Tool, ToolError, ToolOutput},
    work_order::WindowSource,
};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct SelectionRef {
    pub source: WindowSource,
    pub text: String,
    /// Owned by the UI Automation worker. Scope includes the document
    /// ancestor, focused field and the original text range.
    pub key: u64,
    pub clipboard_revision: Option<u32>,
}

pub fn validate_selection(saved: &SelectionRef, current: &SelectionRef) -> bool {
    saved.key != 0
        && saved.key == current.key
        && saved.source == current.source
        && saved.clipboard_revision.is_some()
        && saved.clipboard_revision == current.clipboard_revision
        && !saved.text.trim().is_empty()
        && saved.text == current.text
        && saved.text.chars().count() <= 8000
}

mod shorten;
pub use shorten::{condense, keeps_facts};

const STEP: &str = "text_edit";
fn valid(operation: &str) -> bool {
    matches!(operation, "compact" | "bullets" | "unique")
}
pub fn recipe(name: &str, op: &str) -> Option<NewSkill> {
    valid(op).then(|| NewSkill {
        name: name.to_owned(),
        description: String::new(),
        params: vec![SkillParam {
            name: "selection".into(),
            about: String::new(),
        }],
        steps: vec![SkillStep {
            tool: STEP.into(),
            args: json!({"text":"{{selection}}","operation":op}),
        }],
    })
}
pub fn operation(skill: &Skill) -> Option<&str> {
    let [step] = skill.steps.as_slice() else {
        return None;
    };
    let [param] = skill.params.as_slice() else {
        return None;
    };
    let op = step.args.get("operation")?.as_str()?;
    (step.tool == STEP
        && param.name == "selection"
        && valid(op)
        && step.args.as_object()?.len() == 2
        && step.args.get("text")? == "{{selection}}")
        .then_some(op)
}
pub fn run_recipe(skill: &Skill, selection: &str) -> Option<String> {
    let op = operation(skill)?;
    let params = Map::from_iter([("selection".into(), Value::String(selection.into()))]);
    let steps = resolve(skill, &params).ok()?;
    apply(op, steps.first()?.args["text"].as_str()?)
}
fn apply(op: &str, text: &str) -> Option<String> {
    if text.trim().is_empty() || text.contains('\0') || text.chars().count() > 8000 {
        return None;
    }
    let lines = text.lines().map(str::trim).filter(|s| !s.is_empty());
    Some(match op {
        "compact" => text.split_whitespace().collect::<Vec<_>>().join(" "),
        "bullets" => lines
            .map(|s| format!("• {s}"))
            .collect::<Vec<_>>()
            .join("\n"),
        "unique" => {
            let mut seen = HashSet::new();
            lines
                .filter(|s| seen.insert(*s))
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => return None,
    })
}

/// Ordinary replay is a pure string operation. There is no ambient right to
/// read a document or put the result back into an application.
pub struct TextEdit;
#[async_trait::async_trait]
impl Tool for TextEdit {
    fn spec(&self) -> ToolSpec {
        spec(STEP,"Преобразовать переданный текст локально. compact убирает лишние пробелы, bullets оформляет список, unique удаляет повторяющиеся строки.",
            crate::util::schema(&[("text","string","Исходный текст"),("operation","string","compact, bullets, unique")],&["text","operation"]))
    }
    fn assess(&self, args: &Value) -> Result<Assessment, ToolError> {
        let op = arg_str(args, "operation")?;
        if !valid(op) {
            return Err(ToolError::BadArguments(
                "Неизвестная операция над строками".into(),
            ));
        }
        arg_str(args, "text")?;
        Ok(Assessment::new(
            RiskLevel::Low,
            "Преобразовать текст",
            op,
            "без изменения документа",
        ))
    }
    async fn run(
        &self,
        args: Value,
        _a: Approval,
        c: CancellationToken,
    ) -> Result<ToolOutput, ToolError> {
        if c.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        apply(arg_str(&args, "operation")?, arg_str(&args, "text")?)
            .map(ToolOutput::new)
            .ok_or_else(|| ToolError::BadArguments("Нужен текст до 8 000 символов".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mika_core::work_order::WindowId;
    fn original() -> SelectionRef {
        SelectionRef {
            source: WindowSource {
                id: WindowId {
                    handle: 811,
                    pid: 4,
                    started: 1189,
                },
                title: "Договор • Отдел".into(),
                process: "Writer.exe".into(),
                display: [-1280, 0, 1280, 720],
            },
            key: 18,
            text: "На 15.06 — 12 345 ₽. https://example.org/a?q=2".into(),
            clipboard_revision: Some(841),
        }
    }
    #[test]
    fn selection_changed_blocks_replace() {
        let saved = original();
        assert!(validate_selection(&saved, &original()));
        for change in 0..10 {
            let mut later = original();
            match change {
                0 => later.key += 1,
                1 => later.text.push('.'),
                2 => later.source.title.push('*'),
                3 => later.source.id.started += 1,
                4 => later.source.id.handle += 1,
                5 => later.source.id.pid += 1,
                6 => later.source.process = "Editor.exe".into(),
                7 => later.source.display[0] += 1280,
                8 => later.clipboard_revision = Some(842),
                _ => later.clipboard_revision = None,
            }
            assert!(!validate_selection(&saved, &later), "{change}");
        }
        let mut missing = original();
        missing.key = 0;
        assert!(!validate_selection(&missing, &missing));
    }
    #[test]
    fn selection_changed_blocks_replace_if_shortening_loses_sources_or_amounts() {
        let source = "Пожалуйста, передайте до 15.06 сумму 12 345 ₽. См. https://example.org/a?q=2";
        let good = "До 15.06 • 12 345 ₽. https://example.org/a?q=2";
        assert!(keeps_facts(source, good));
        for bad in [
            good.replace("345", "344"),
            good.replace("₽", "$"),
            good.replace("/a", "/b"),
            good.replace("15.06", "06.15"),
            good.replace("https:", "http:"),
            format!("{good} и 89"),
            good.replace("12 ", "12,"),
        ] {
            assert!(!keeps_facts(source, &bad), "{bad}");
        }
        assert!(keeps_facts("Первая версия без цифр", "Без цифр"));
        assert!(!keeps_facts("Скидка −5%", "Скидка 5%"));
        assert!(!keeps_facts("Адрес http://test.local/docs.", "Ссылка."));
    }
}
#[cfg(test)]
mod recipe_tests {
    use super::*;
    use mika_core::skills::{SkillStep, SkillStore};
    use mika_core::storage::Db;
    use std::sync::Arc;
    #[test]
    fn selection_parameter_does_not_save_text_or_execute_other_steps() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let store = SkillStore::new(db.clone());
        let entry = store.create(recipe("Пункты", "bullets").unwrap()).unwrap();
        assert!(store.create(recipe("Пункты", "compact").unwrap()).is_err());
        assert!(recipe("Ошибка", "shell").is_none());
        assert_eq!(
            run_recipe(&entry, "чужой {{код}}\nодно").unwrap(),
            "• чужой {{код}}\n• одно"
        );
        assert!(!serde_json::to_string(&store.list().unwrap())
            .unwrap()
            .contains("чужой"));
        assert!(matches!(operation(&entry), Some("bullets")));
        assert_eq!(
            apply("compact", "  одна  строка\n\n  и вторая   ").unwrap(),
            "одна строка и вторая"
        );
        assert_eq!(
            apply("unique", "одна\nодна\nоднажды").unwrap(),
            "одна\nоднажды"
        );
        let mut changed = entry.clone();
        changed.steps.push(SkillStep {
            tool: "write_file".into(),
            args: serde_json::json!({}),
        });
        assert!(run_recipe(&changed, "секрет").is_none());
        changed = entry;
        changed.steps[0].args["text"] = serde_json::json!("подмена");
        assert!(run_recipe(&changed, "секрет").is_none());
    }
}
