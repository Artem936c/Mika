//! Telegram Desktop navigation by visible rows only. No search box, deep
//! links, clipboard, keyboard input or delivery operations in this module.
use crate::sys::Rect;

const LIMIT: usize = 48;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Area {
    node: Option<u32>,
    rect: Rect,
}

#[derive(Clone, PartialEq, Eq)]
struct ChatRow {
    title: String,
    /// Only a visible identifier, never inferred from the name or row number.
    key: Option<String>,
    personal: bool,
    collective: bool,
    position: Option<(u32, u32)>,
    area: Area,
}

#[derive(Clone, PartialEq, Eq)]
struct Header {
    title: String,
    key: Option<String>,
    personal: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ChatViewport {
    account: Option<String>,
    rows: Vec<ChatRow>,
    list: Area,
    header: Option<Header>,
    start: bool,
    end: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChatStep {
    Scroll,
    Open(usize),
    Choose,
    Missing,
}

fn normal(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Compare the full displayed name with a nominative or a single consistent
/// grammatical case. Never use initials, a prefix, fuzzy spelling or a
/// transliteration to choose between people.
fn inflect(word: &str, surname: bool, dative: bool) -> String {
    let suffix =
        |base: &str, acc: &str, dat: &str| format!("{}{}", base, if dative { dat } else { acc });
    if surname {
        if let Some(root) = word.strip_suffix("ая") {
            return suffix(root, "ую", "ой");
        }
        if let Some(root) = word.strip_suffix("ий") {
            return suffix(root, "ого", "ому");
        }
        if let Some(root) = word.strip_suffix("ый").or_else(|| word.strip_suffix("ой")) {
            return suffix(root, "ого", "ому");
        }
        if let Some(root) = word.strip_suffix('а') {
            if ["ов", "ев", "ёв", "ин", "ын"]
                .iter()
                .any(|end| root.ends_with(end))
            {
                return suffix(root, "у", "ой");
            }
        }
    }
    if let Some(root) = word.strip_suffix("ия") {
        return suffix(root, "ию", "ии");
    }
    if let Some(root) = word.strip_suffix('а') {
        return suffix(root, "у", "е");
    }
    if let Some(root) = word.strip_suffix('я') {
        return suffix(root, "ю", "е");
    }
    if let Some(root) = word.strip_suffix('й').or_else(|| word.strip_suffix('ь')) {
        return suffix(root, "я", "ю");
    }
    if word.ends_with(|c: char| "бвгджзклмнпрстфхцчшщ".contains(c)) {
        return suffix(word, "а", "у");
    }
    word.into()
}

fn matches_contact(title: &str, target: &str) -> bool {
    let display = normal(title);
    let target = normal(target);
    if display.is_empty() || target.is_empty() {
        return false;
    }
    if display == target {
        return true;
    }
    let words = display.split_whitespace().collect::<Vec<_>>();
    if words.len() != 2
        || !words.iter().all(|s| {
            s.chars()
                .all(|c| ('а'..='я').contains(&c) || c == 'ё' || c == '-')
        })
    {
        return false;
    }
    [false, true].iter().any(|&dat| {
        format!(
            "{} {}",
            inflect(words[0], false, dat),
            inflect(words[1], true, dat)
        ) == target
    })
}

fn unmarked_match(view: &ChatViewport, target: &str) -> bool {
    view.rows
        .iter()
        .any(|r| !r.personal && !r.collective && matches_contact(&r.title, target))
}

pub fn next_chat_step(view: &ChatViewport, target: &str) -> ChatStep {
    let mut matching = view
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.personal && matches_contact(&row.title, target));
    match (matching.next(), matching.next()) {
        (Some(_), Some(_)) => ChatStep::Choose,
        (Some((i, _)), None) => ChatStep::Open(i),
        _ if view.end => ChatStep::Missing,
        _ => ChatStep::Scroll,
    }
}

fn verified(account: &Option<String>, wanted: &ChatRow, after: &ChatViewport) -> bool {
    account.as_ref().is_some_and(|a| !a.trim().is_empty())
        && account == &after.account
        && wanted.personal
        && after.header.as_ref().is_some_and(|h| {
            h.personal
                && normal(&h.title) == normal(&wanted.title)
                && wanted
                    .key
                    .as_ref()
                    .is_none_or(|key| h.key.as_ref() == Some(key))
        })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    Down,
    Up,
    Pick(usize),
    Choose,
    Missing,
    Recheck,
}

#[derive(PartialEq, Eq)]
struct Listed {
    title: String,
    key: Option<String>,
    personal: bool,
    position: Option<(u32, u32)>,
}
type Page = Vec<Listed>;
fn signature(view: &ChatViewport) -> Page {
    view.rows
        .iter()
        .map(|r| Listed {
            title: normal(&r.title),
            key: r.key.clone(),
            personal: r.personal,
            position: r.position,
        })
        .collect()
}

/// Do not skip unobserved rows. Consecutive views need a matching suffix
/// and prefix, or consecutive UIA positions with an unchanged total.
fn continues(earlier: &Page, later: &Page) -> bool {
    let (Some(a), Some(b)) = (earlier.last(), later.first()) else {
        return false;
    };
    match (a.position, b.position) {
        (Some((i, total)), Some((j, count))) if total == count && i.checked_add(1) == Some(j) => {
            true
        }
        (Some((_, total)), Some((_, count))) if total != count => false,
        _ => {
            (1..=earlier.len().min(later.len())).any(|n| earlier[earlier.len() - n..] == later[..n])
        }
    }
}

#[derive(Default)]
struct Scan {
    account: Option<String>,
    seen: Vec<Page>,
    choice: Option<ChatRow>,
    returning: bool,
    back: Vec<Page>,
}

impl Scan {
    /// Scan to the end *before* opening a match. A second occurrence needs
    /// a choice unless a matching set position or username identifies the
    /// same row in two overlapping views.
    fn visit(&mut self, view: &ChatViewport, target: &str) -> Move {
        if self.seen.is_empty() {
            self.account = view.account.clone();
        }
        if self.account != view.account || view.account.is_none() {
            return Move::Recheck;
        }
        if unmarked_match(view, target) {
            return Move::Recheck;
        }
        let page = signature(view);
        let step = next_chat_step(view, target);
        if step == ChatStep::Choose {
            return Move::Choose;
        }
        let same = self.seen.contains(&page);
        if !self.returning
            && (same
                || self
                    .seen
                    .last()
                    .is_some_and(|prior| !continues(prior, &page)))
        {
            return Move::Recheck;
        }
        if self.returning
            && (self.back.contains(&page)
                || self
                    .back
                    .last()
                    .is_some_and(|later| !continues(&page, later)))
        {
            return Move::Recheck;
        }
        if let ChatStep::Open(i) = step {
            let row = &view.rows[i];
            if let Some(prior) = &self.choice {
                if normal(&row.title) != normal(&prior.title)
                    || row.key != prior.key
                    || row.position != prior.position
                    || (!same && row.key.is_none() && row.position.is_none())
                {
                    return Move::Choose;
                }
            } else {
                self.choice = Some(row.clone());
            }
        }
        if self.returning || view.end {
            if self.choice.is_none() {
                return Move::Missing;
            }
            if let ChatStep::Open(i) = step {
                return Move::Pick(i);
            }
            if view.start || self.back.len() >= LIMIT {
                return Move::Recheck;
            }
            self.returning = true;
            self.back.push(page);
            return Move::Up;
        }
        if self.seen.len() >= LIMIT {
            return Move::Recheck;
        }
        self.seen.push(page);
        Move::Down
    }
}

#[derive(PartialEq, Eq)]
pub(crate) struct Recipient {
    account: String,
    title: String,
    key: Option<String>,
}

/// The caller supplies the user's intended contact, never a claim from the
/// model that verification has already happened. No preview fields are used.
pub(crate) async fn recipient(
    env: &crate::screen::ScreenEnv,
    id: u64,
    contact: &str,
) -> Result<Recipient, mika_core::tools::ToolError> {
    let view = view::read(env, id).await?;
    let denied = || {
        crate::util::failed(
            "Не смогла проверить заголовок личного чата и аккаунт. Отправку остановила.",
        )
    };
    if unmarked_match(&view, contact) {
        return Err(denied());
    }
    let ChatStep::Open(i) = next_chat_step(&view, contact) else {
        return Err(denied());
    };
    let row = &view.rows[i];
    if !verified(&view.account, row, &view) {
        return Err(denied());
    }
    let header = view.header.ok_or_else(denied)?;
    Ok(Recipient {
        account: view.account.ok_or_else(denied)?,
        title: header.title,
        key: header.key,
    })
}

impl Recipient {
    pub(crate) async fn check(
        &self,
        env: &crate::screen::ScreenEnv,
        id: u64,
    ) -> Result<(), mika_core::tools::ToolError> {
        if &recipient(env, id, &self.title).await? != self {
            return Err(crate::util::failed(
                "Аккаунт или собеседник изменился. Ввод остановлен.",
            ));
        }
        crate::desktop_route::Step::prepare(&env.ui, id)?.ready(None)
    }
}

mod navigation;
mod view;
pub use navigation::TelegramScrollTool;
pub(crate) use navigation::{is_client, unique};

#[cfg(test)]
mod tests;
