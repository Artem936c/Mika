//! Interpret UIA roles and bounds, never search an OCR dump for a person's
//! name. The OCR fallback is confined to a known chat row's title band.
use super::{normal, Area, ChatRow, ChatViewport, Header};
use crate::observation::{clip, WindowScope};
use crate::screen::ScreenEnv;
use crate::sys::{OcrWord, Rect, UiNode};
use crate::util::failed;
use mika_core::tools::ToolError;
use mika_core::work_order::captured;
use std::sync::atomic::Ordering;

fn split_title(raw: &str) -> (String, Option<String>) {
    let title = raw.trim();
    if let Some((name, username)) = title.rsplit_once(" · @") {
        if username.len() >= 3
            && username
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            return (name.trim().into(), Some(username.to_ascii_lowercase()));
        }
    }
    (title.into(), None)
}

fn account_text(n: &UiNode) -> Option<String> {
    if !matches!(
        n.role.as_str(),
        "Button" | "MenuItem" | "TitleBar" | "Header"
    ) {
        return None;
    }
    let name = normal(&n.name);
    for prefix in [
        "аккаунт: ",
        "учётная запись: ",
        "account: ",
        "текущий аккаунт: ",
        "current account: ",
    ] {
        if let Some(id) = name.strip_prefix(prefix).filter(|s| !s.is_empty()) {
            return Some(id.into());
        }
    }
    None
}

fn group(text: &str) -> bool {
    let low = normal(text);
    [
        "группа:",
        "канал:",
        "участник",
        "подписчик",
        "members",
        "subscribers",
        "group:",
        "channel:",
    ]
    .iter()
    .any(|p| low.contains(p))
}

fn personal_status(text: &str) -> bool {
    let value = normal(text);
    matches!(
        value.as_str(),
        "в сети" | "online" | "печатает…" | "typing…"
    ) || ["был ", "была ", "был(а) ", "last seen "]
        .iter()
        .any(|prefix| value.starts_with(prefix))
}

fn title_band(row: Rect, text: Rect) -> bool {
    row.h >= 20
        && text.w > 0
        && text.h > 0
        && clip(text, row) == Some(text)
        && text.center().1 - row.y < row.h / 2
}

fn parse(
    nodes: &[UiNode],
    bounds: Rect,
    mut rect: impl FnMut(u32) -> Option<Rect>,
) -> Option<ChatViewport> {
    let mut lists = nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            n.enabled
                && matches!(n.role.as_str(), "List" | "Tree" | "DataGrid")
                && matches!(
                    normal(&n.name).as_str(),
                    "чаты"
                        | "список чатов"
                        | "все чаты"
                        | "диалоги"
                        | "chats"
                        | "chat list"
                        | "all chats"
                        | "dialogs"
                )
        })
        .filter_map(|(i, n)| {
            let r = clip(rect(n.n)?, bounds)?;
            (r.x - bounds.x < bounds.w / 3 && r.h > bounds.h / 4 && r.w >= 110).then_some((i, n, r))
        });
    let (index, container, region) = lists.next()?;
    if lists.next().is_some() {
        return None;
    }
    drop(lists);
    let start = index + 1;
    let end = nodes[start..]
        .iter()
        .position(|n| n.depth <= container.depth)
        .map_or(nodes.len(), |count| start + count);
    let mut rows = Vec::new();
    for (i, n) in nodes[start..end]
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            n.enabled && matches!(n.role.as_str(), "ListItem" | "DataItem" | "TreeItem")
        })
        .take(100)
    {
        let Some(r) =
            rect(n.n).filter(|r| r.w >= region.w / 3 && r.h >= 20 && clip(*r, region) == Some(*r))
        else {
            continue;
        };
        let mut text = n.name.trim();
        // The first *line* can be a named child. A message preview is
        // never a substitute, even if the preview is exactly the full name.
        let mut labels = nodes[start + i + 1..end]
            .iter()
            .take_while(|child| child.depth > n.depth)
            .filter(|child| child.role == "Text" && !child.name.is_empty())
            .filter(|child| rect(child.n).is_some_and(|p| title_band(r, p)));
        if let Some(child) = labels.next() {
            if labels.next().is_none() {
                text = child.name.trim();
            }
        }
        let (title, key) = split_title(text);
        let collective = group(&n.name) || group(&n.value) || group(&title);
        rows.push(ChatRow {
            title,
            key,
            personal: false,
            collective,
            position: None,
            area: Area {
                node: Some(n.n),
                rect: r,
            },
        });
    }
    rows.sort_by_key(|r| r.area.rect.y);
    if rows.is_empty() {
        return None;
    }
    let mut account = None;
    let mut title = None;
    let mut personal = false;
    let mut collective = false;
    let mut limit = 0;
    for n in nodes[..index].iter().chain(nodes[end..].iter()) {
        if let Some(label) = account_text(n) {
            let r = rect(n.n)?;
            if r.center().1 <= region.y
                && r.center().0 < region.x + region.w
                && clip(r, bounds) == Some(r)
            {
                if account.as_ref().is_some_and(|old| old != &label) {
                    return None;
                }
                account = Some(label);
            }
            continue;
        }
        if n.name.is_empty()
            || !matches!(
                n.role.as_str(),
                "Header" | "HeaderItem" | "Button" | "Text" | "StatusBar"
            )
        {
            continue;
        }
        let is_title = matches!(n.role.as_str(), "Header" | "HeaderItem")
            || n.role == "Button" && rows.iter().any(|row| normal(&row.title) == normal(&n.name));
        if !is_title && !group(&n.name) && !personal_status(&n.name) {
            continue;
        }
        limit += 1;
        if limit > 48 {
            return None;
        }
        let Some(r) = rect(n.n) else {
            continue;
        };
        // Exclude the search box, list and message body.
        if r.x < region.x + region.w
            || r.center().1 > bounds.y + bounds.h / 6
            || clip(r, bounds) != Some(r)
        {
            continue;
        }
        if group(&n.name) {
            collective = true;
        }
        if personal_status(&n.name) {
            personal = true;
        }
        if is_title {
            let named = split_title(&n.name);
            if title.as_ref().is_some_and(|prior| prior != &named) {
                return None;
            }
            title = Some(named);
            if group(&n.value) {
                collective = true;
            }
            personal |= personal_status(&n.value);
        }
    }
    Some(ChatViewport {
        account,
        rows,
        list: Area {
            node: Some(container.n),
            rect: region,
        },
        header: title.map(|(title, key)| Header {
            title,
            key,
            personal: personal && !collective,
        }),
        start: false,
        end: false,
    })
}

pub(super) fn fill_titles(view: &mut ChatViewport, words: &[OcrWord], origin: (i32, i32)) {
    for row in &mut view.rows {
        if !row.title.is_empty() {
            continue;
        }
        let mut labels = words
            .iter()
            .filter(|word| {
                let text = Rect {
                    x: origin.0.saturating_add(word.x.round() as i32),
                    y: origin.1.saturating_add(word.y.round() as i32),
                    w: word.w.round() as i32,
                    h: word.h.round() as i32,
                };
                title_band(row.area.rect, text)
            })
            .collect::<Vec<_>>();
        labels.sort_by(|a, b| a.x.total_cmp(&b.x));
        if let Some(first) = labels.first() {
            if labels.iter().all(|n| n.line == first.line) {
                let title = labels
                    .iter()
                    .map(|w| w.text.trim())
                    .collect::<Vec<_>>()
                    .join(" ");
                (row.title, row.key) = split_title(&title);
                row.collective |= group(&row.title);
                row.personal &= !row.collective;
            }
        }
    }
}

pub(super) async fn read(env: &ScreenEnv, id: u64) -> Result<ChatViewport, ToolError> {
    let scope = WindowScope::granted(&env.ui, id, Some(env.screen.clone()))
        .map_err(|e| failed(e.to_string()))?;
    let frame = scope.verify().map_err(|e| failed(e.to_string()))?;
    let nodes = env.ui.tree(id).await?;
    let ui = env.ui.ui.clone();
    let enabled = env.enabled.clone();
    let screen = env.screen.clone();
    tokio::task::spawn_blocking(captured(move ||{
        let check=|| scope.unchanged(&frame).map_err(|e|failed(e.to_string()));
        check()?;
        let mut view=parse(&nodes,frame.bounds,|n|ui.rect(id,n).ok()).ok_or_else(||
            failed("Не удалось отделить список личных чатов Telegram от сообщений. Покажи список «Все чаты». Поиск не использовала."))?;
        check()?;
        let rows:Vec<_>=view.rows.iter().filter_map(|row|row.area.node).collect();
        let info=ui.list_metadata(id,view.list.node.ok_or(ToolError::Cancelled)?,&rows).map_err(failed)?;
        check()?;
        view.start=info.at_start;
        view.end=info.at_end;
        for (i,row) in view.rows.iter_mut().enumerate(){
            let kind=info.item_types.get(i).map(|s|normal(s)).unwrap_or_default();
            row.collective |= matches!(kind.as_str(),"группа"|"канал"|"групповой чат"|"group"|"channel"|"group chat"|"bot"|"бот");
            row.personal = !row.collective && matches!(kind.as_str(),
                "личный чат"|"личный диалог"|"контакт"|"пользователь"|"private chat"|"personal chat"|"contact"|"user"|"direct message");
            row.position=info.position.and_then(|(first,count)|first.checked_add(i as u32).map(|n|(n,count)));
        }
        if enabled.load(Ordering::Acquire) && view.rows.iter().any(|r|r.title.is_empty()){
            let (_,shot)=scope.capture(0).map_err(|e|failed(e.to_string()))?;
            check()?;
            if !enabled.load(Ordering::Acquire){return Err(ToolError::Cancelled);}
            let words=screen.ocr_words(&shot.png).map_err(failed)?;
            check()?;
            if !enabled.load(Ordering::Acquire){return Err(ToolError::Cancelled);}
            fill_titles(&mut view,&words,shot.origin);
        }
        if view.rows.iter().any(|row|row.title.is_empty()){
            return Err(failed("В списке есть непрочитанный заголовок. Выбор человека приостановлен."));
        }
        Ok(view)
    })).await.map_err(|e|failed(e.to_string()))?
}
