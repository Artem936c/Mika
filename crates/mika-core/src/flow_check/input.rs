use super::{BTreeSet, Kind};
/// Live handles are opaque, task-local tokens resolved again by the host.
/// Deliberately no serde implementation. A stored flow cannot carry one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Binding {
    Month(u8),
    Number(i64),
    Switch(bool),
    Text(String),
    List(Vec<String>),
    Files(Vec<u64>),
    Folder(u64),
    File(u64),
    Selection(u64),
    Window(u64),
    Chat(u64),
    Build(u64),
}
impl Binding {
    pub fn preset(kind: Kind, value: &str) -> Option<Self> {
        let v = match kind {
            Kind::Month => Self::Month(value.parse().ok()?),
            Kind::Number => Self::Number(value.parse().ok()?),
            Kind::Switch => Self::Switch(value.parse().ok()?),
            Kind::Text => Self::Text(value.to_owned()),
            Kind::List => Self::List(
                value
                    .split(['\n', ';'])
                    .map(|s| s.trim().to_string())
                    .collect(),
            ),
            _ => return None,
        };
        v.valid(kind).then_some(v)
    }
    pub fn valid(&self, kind: Kind) -> bool {
        let text =
            |s: &str| !s.trim().is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control);
        match (self, kind) {
            (Self::Month(n), Kind::Month) => (1..=12).contains(n),
            (Self::Number(_), Kind::Number) | (Self::Switch(_), Kind::Switch) => true,
            (Self::Text(s), Kind::Text) => text(s),
            (Self::List(items), Kind::List) => {
                (1..=50).contains(&items.len()) && items.iter().all(|s| text(s))
            }
            (Self::Files(items), Kind::Files) => {
                (1..=50).contains(&items.len())
                    && !items.contains(&0)
                    && items.iter().collect::<BTreeSet<_>>().len() == items.len()
            }
            (Self::Folder(t), Kind::Folder)
            | (Self::File(t), Kind::File)
            | (Self::Selection(t), Kind::Selection)
            | (Self::Window(t), Kind::Window)
            | (Self::Chat(t), Kind::Chat)
            | (Self::Build(t), Kind::Build) => *t > 0,
            _ => false,
        }
    }
}
