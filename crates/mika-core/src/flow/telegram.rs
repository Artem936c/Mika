//! The saved path describes a bounded walk. It never stores a contact,
//! a recording, an instruction to send, or an approved window.
use super::{validate_flow, FlowV1, Job, Kind, Library, Node, Op, Test, Version};
use serde::Serialize;

/// Only a complete, closed sequence is runnable. Node labels, vector order
/// and the name of the command have no authority over execution.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TelegramPath {
    pub window: String,
    pub scroll: String,
    pub limit: u16,
    pub seconds: u16,
    pub voice: Option<String>,
    pub send: Option<String>,
    pub present: String,
}

fn action(node: &Node, job: Job) -> Option<&[String]> {
    match &node.op {
        Op::Do { job: kind, args } if *kind == job && node.fallback == "stop" => Some(args),
        _ => None,
    }
}

impl TelegramPath {
    pub fn current(book: &Library<'_>, version: Version) -> Option<Self> {
        let f = book.read(version).ok()?;
        book.current(version).ok()?.then_some(())?;
        Self::recognize(&f)
    }
    pub fn recognize(flow: &FlowV1) -> Option<Self> {
        if !flow.no_search
            || !(2..=4).contains(&flow.nodes.len())
            || flow.params.iter().any(|v| v.preset.is_some())
        {
            return None;
        }
        validate_flow(flow).ok()?;
        let param = |id: &str, kind| flow.params.iter().any(|p| p.id == id && p.kind == kind);
        let scroll = flow.node(&flow.first)?;
        let Op::Repeat {
            job: Job::Scroll,
            input,
            limit,
            seconds,
            until: Test::Found,
        } = &scroll.op
        else {
            return None;
        };
        if !param(input, Kind::Window) || scroll.fallback != "stop" {
            return None;
        }
        let mut next = flow.node(&scroll.next)?;
        let mut voice = None;
        let mut send = None;
        if let Some(args) = action(next, Job::DraftVoice) {
            let [chat, phrase] = args else { return None };
            if flow.params.len() != 3 || !param(chat, Kind::Chat) || !param(phrase, Kind::Text) {
                return None;
            }
            voice = Some(next.id.clone());
            next = flow.node(&next.next)?;
            if let Some(recipient) = action(next, Job::Send) {
                if !matches!(recipient,[name] if name==chat) {
                    return None;
                }
                send = Some(next.id.clone());
                next = flow.node(&next.next)?;
            }
        } else if flow.params.len() != 1 {
            return None;
        }
        if !action(next, Job::Present)?.is_empty()
            || next.next != "end"
            || flow.nodes.len() != 2 + usize::from(voice.is_some()) + usize::from(send.is_some())
        {
            return None;
        }
        Some(Self {
            window: input.clone(),
            scroll: scroll.id.clone(),
            limit: *limit,
            seconds: *seconds,
            voice,
            send,
            present: next.id.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> FlowV1 {
        serde_json::from_value(json!({
            "v":1,"name":"Голосовое","phrase":"","no_search":true,"first":"s4",
            "params":[
                {"id":"p2","name":"Чат","kind":"chat","preset":null},
                {"id":"p1","name":"Окно","kind":"window","preset":null},
                {"id":"p3","name":"Текст","kind":"text","preset":null}
            ],
            "nodes":[
                {"id":"s1","label":"","op":{"kind":"do","job":"present","args":[]},"next":"end","fallback":"stop"},
                {"id":"s2","label":"","op":{"kind":"do","job":"send","args":["p2"]},"next":"s1","fallback":"stop"},
                {"id":"s3","label":"","op":{"kind":"do","job":"draft_voice","args":["p2","p3"]},"next":"s2","fallback":"stop"},
                {"id":"s4","label":"","op":{"kind":"repeat","job":"scroll","until":"found","input":"p1","limit":7,"seconds":43},"next":"s3","fallback":"stop"}
            ]
        })).unwrap()
    }

    #[test]
    fn follow_edges_and_keep_the_limits_of_the_saved_walk() {
        let mut f = sample();
        let path = TelegramPath::recognize(&f).unwrap();
        assert_eq!((path.limit, path.seconds), (7, 43));
        assert_eq!(path.scroll, "s4");
        assert_eq!(path.window, "p1");
        assert_eq!(path.present, "s1");
        assert_eq!(path.send.as_deref(), Some("s2"));
        assert_eq!(path.voice.as_deref(), Some("s3"));
        f.nodes[2].next = "s1".into();
        f.nodes.remove(1);
        let draft = TelegramPath::recognize(&f).unwrap();
        assert!(draft.send.is_none());
        assert!(draft.voice.is_some());
        f.nodes[2].next = "s1".into();
        f.nodes.remove(1);
        f.params.retain(|p| p.kind == Kind::Window);
        let walk = TelegramPath::recognize(&f).unwrap();
        assert!(walk.send.is_none() && walk.voice.is_none());
    }

    #[test]
    fn no_preset_fallback_search_duplicate_or_unattached_effect() {
        for index in 0..10 {
            let mut f = sample();
            match index {
                0 => f.no_search = false,
                1 => f.params[2].preset = Some("отправь".into()),
                2 => f.nodes[2].fallback = "s2".into(),
                3 => f.nodes[3].next = "s2".into(),
                4 => f.nodes[2].next = "s1".into(),
                5 => f.nodes[0].next = "s2".into(),
                6 => {
                    f.nodes[1].op = Op::Do {
                        job: Job::Send,
                        args: vec!["p3".into()],
                    }
                }
                7 => {
                    f.nodes[3].op = Op::Do {
                        job: Job::Search,
                        args: vec!["p1".into()],
                    }
                }
                8 => f.nodes[1].op = f.nodes[2].op.clone(),
                _ => f.first = "s3".into(),
            }
            assert!(TelegramPath::recognize(&f).is_none(), "case {index}");
        }
    }

    #[test]
    fn editing_or_deleting_the_current_command_invalidates_the_launch() {
        let db = crate::storage::Db::open_in_memory().unwrap();
        let book = Library::new(&db);
        let mut flow = sample();
        let first = book.save(None, &flow).unwrap();
        assert!(TelegramPath::current(&book, first).is_some());
        flow.name = "Исправлено".into();
        let next = book.save(Some(first), &flow).unwrap();
        assert!(TelegramPath::current(&book, first).is_none());
        assert!(TelegramPath::current(&book, next).is_some());
        book.remove(next).unwrap();
        assert!(TelegramPath::current(&book, next).is_none());
    }
}
