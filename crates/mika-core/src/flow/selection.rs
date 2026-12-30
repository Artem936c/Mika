//! Interactive selection command. The saved flow names the operation and
//! parameter roles only. A shortcut and a reviewed replacement are per-run.
use super::{validate_flow, FlowV1, Job, Kind, Library, Node, Op, Version};
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SelectionPath {
    pub input: String,
    pub shorten: String,
    pub apply: Option<String>,
}

fn operation(step: &Node, expected: Job, input: &str) -> bool {
    matches!(&step.op, Op::Do{job,args} if *job==expected&&matches!(args.as_slice(),[arg] if arg==input))
        && step.fallback == "stop"
}

impl SelectionPath {
    pub fn recognize(flow: &FlowV1) -> Option<Self> {
        let [input] = flow.params.as_slice() else {
            return None;
        };
        if input.kind != Kind::Selection
            || input.preset.is_some()
            || !(1..=2).contains(&flow.nodes.len())
        {
            return None;
        }
        validate_flow(flow).ok()?;
        let shorten = flow.node(&flow.first)?;
        if !operation(shorten, Job::Shorten, &input.id) {
            return None;
        }
        let apply = if flow.nodes.len() == 1 && shorten.next == "end" {
            None
        } else {
            let apply = flow.node(&shorten.next)?;
            if !operation(apply, Job::Apply, &input.id) || apply.next != "end" {
                return None;
            }
            Some(apply.id.clone())
        };
        Some(Self {
            input: input.id.clone(),
            shorten: shorten.id.clone(),
            apply,
        })
    }
    pub fn current(book: &Library<'_>, version: Version) -> Option<Self> {
        let flow = book.read(version).ok()?;
        if !book.current(version).ok()? {
            return None;
        }
        Self::recognize(&flow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn example() -> FlowV1 {
        serde_json::from_value(json!({"v":1,"name":"Кратко","phrase":"сократи отчёт","no_search":true,
    "first":"s3","params":[{"id":"p7","kind":"selection","name":"Выделение","preset":null}],
    "nodes":[
        {"id":"s1","label":"Вручную","op":{"kind":"do","job":"apply","args":["p7"]},"next":"end","fallback":"stop"},
        {"id":"s3","label":"","op":{"kind":"do","job":"shorten","args":["p7"]},"next":"s1","fallback":"stop"}
    ]})).unwrap()
    }
    #[test]
    fn selection_flow_uses_wiring_not_display_order_or_label() {
        let mut f = example();
        let path = SelectionPath::recognize(&f).unwrap();
        assert_eq!(path.input, "p7");
        assert_eq!(path.apply.as_deref(), Some("s1"));
        f.nodes.remove(0);
        f.nodes[0].next = "end".into();
        assert!(SelectionPath::recognize(&f).unwrap().apply.is_none());
    }
    #[test]
    fn selection_flow_never_infers_an_effect_or_inherits_text() {
        for case in 0..5 {
            let mut f = example();
            match case {
                0 => f.params[0].preset = Some("previous selection".into()),
                1 => f.nodes[1].fallback = "s1".into(),
                2 => {
                    f.nodes[0].op = Op::Do {
                        job: Job::Send,
                        args: vec!["p7".into()],
                    }
                }
                3 => {
                    f.nodes[0].op = Op::Do {
                        job: Job::Apply,
                        args: vec!["p8".into()],
                    }
                }
                _ => {
                    f.first = "s1".into();
                    f.nodes[0].next = "s3".into();
                    f.nodes[1].next = "end".into()
                }
            }
            assert!(SelectionPath::recognize(&f).is_none(), "{case}");
        }
    }
    #[test]
    fn a_replaced_or_deleted_version_revokes_selection_review() {
        let db = crate::storage::Db::open_in_memory().unwrap();
        let book = Library::new(&db);
        let mut f = example();
        let a = book.save(None, &f).unwrap();
        assert!(SelectionPath::current(&book, a).is_some());
        f.name = "Изменено".into();
        let b = book.save(Some(a), &f).unwrap();
        assert!(SelectionPath::current(&book, a).is_none());
        assert!(SelectionPath::current(&book, b).is_some());
        book.remove(b).unwrap();
        assert!(SelectionPath::current(&book, b).is_none());
    }
}
