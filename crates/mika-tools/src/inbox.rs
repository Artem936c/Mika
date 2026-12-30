//! The three kinds of information here have separate owners. Adapters supply
//! evidence, policy grants access, and only the local owner can make a draft.
//! No serialized view, link, quote or notification is an instruction.
use crate::inbox_source::Route;
use mika_core::{
    gate::Gate,
    policy::gate::request_inbox_source,
    widget_access::{Binding, Provider, SourceDecision, SourceKey},
    work_order::WorkOrders,
};
use serde::Serialize;
use std::{
    collections::HashSet,
    sync::atomic::{AtomicU64, Ordering},
};

mod classify;
mod reply;
mod voice;
pub use voice::{says_send, Preview, VoiceLease};
#[cfg(test)]
mod recognition;
#[cfg(test)]
mod tests;
use classify::{reason, similar};
pub use reply::{Outcome, Reply};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    Input,
    Changed,
    Denied,
    Unavailable,
    Busy,
    Expired,
    NoAccount,
    NoSend,
    Unknown,
    Storage,
}
pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn serial() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn label(s: &str, n: usize) -> bool {
    !s.trim().is_empty()
        && s.chars().count() <= n
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Address {
    Telegram {
        account: i64,
        chat: i64,
        group: bool,
    },
    Outlook {
        mailbox: String,
        folder: String,
    },
}

#[derive(Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub(crate) address: Address,
    key: SourceKey,
    account: String,
    label: String,
}
impl Endpoint {
    pub(crate) fn telegram(
        account: i64,
        chat: i64,
        owner: &str,
        title: &str,
        group: bool,
    ) -> Option<Self> {
        if !label(owner, 100) || !label(title, 100) {
            return None;
        }
        Some(Self {
            address: Address::Telegram {
                account,
                chat,
                group,
            },
            key: SourceKey::telegram(account, chat)?,
            account: owner.to_owned(),
            label: title.to_owned(),
        })
    }
    pub(crate) fn outlook(mailbox: &str, folder: &str, owner: &str, title: &str) -> Option<Self> {
        if !label(owner, 100) || !label(title, 100) {
            return None;
        }
        Some(Self {
            address: Address::Outlook {
                mailbox: mailbox.into(),
                folder: folder.into(),
            },
            key: SourceKey::outlook(mailbox, folder)?,
            account: owner.to_owned(),
            label: title.to_owned(),
        })
    }
    pub fn group(&self) -> bool {
        matches!(self.address, Address::Telegram { group: true, .. })
    }
    pub fn provider(&self) -> Provider {
        self.key.provider()
    }
    pub fn account(&self) -> &str {
        &self.account
    }
    pub fn label(&self) -> &str {
        &self.label
    }
    pub async fn authorize(self, gate: &dyn Gate) -> Result<Feed> {
        let binding = request_inbox_source(gate, self.key.clone(), &self.account, &self.label)
            .await
            .map_err(|_| Error::Denied)?;
        Ok(Feed {
            source: self,
            binding,
            slot: serial(),
        })
    }
}

#[derive(Clone)]
pub struct Feed {
    source: Endpoint,
    binding: Binding,
    slot: u64,
}
impl Feed {
    pub fn source(&self) -> &Endpoint {
        &self.source
    }
    pub fn binding(&self) -> Binding {
        self.binding
    }
    pub fn slot(&self) -> u64 {
        self.slot
    }
    pub fn valid(&self, orders: &WorkOrders) -> bool {
        orders.authorize_source(self.binding, Some(&self.source.key)) == SourceDecision::Allow
    }
}
#[derive(Clone, PartialEq, Eq)]
pub struct Incoming {
    pub(crate) route: Route,
    pub(crate) version: String,
    pub(crate) peer: String,
    pub(crate) author: String,
    pub(crate) thread: String,
    pub(crate) at: i64,
    pub(crate) outgoing: bool,
    pub(crate) subject: String,
    pub(crate) text: String,
    pub(crate) can_reply: bool,
    pub(crate) reply: Option<Route>,
}
impl Incoming {
    fn valid(&self, key: &SourceKey) -> bool {
        self.route.belongs_to(key)
            && self.at > 0
            && label(&self.peer, 320)
            && label(&self.author, 350)
            && label(&self.version, 1024)
            && label(&self.thread, 1024)
            && self.subject.len() <= 4096
            && self.text.len() <= 32_768
            && (!self.text.trim().is_empty() || !self.subject.trim().is_empty())
            && self.reply.as_ref().is_none_or(|r| r.belongs_to(key))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Question,
    Deadline,
    Addressed,
    Promise,
    Information,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Availability {
    Loading,
    Ready,
    Unavailable,
}
#[derive(Serialize)]
pub struct FeedView {
    pub slot: u64,
    pub provider: Provider,
    pub account: String,
    pub label: String,
    pub state: Availability,
    pub group: bool,
    pub sampled: Option<i64>,
    pub partial: bool,
}
#[derive(Serialize)]
pub struct Row {
    pub id: u64,
    pub slot: u64,
    pub group: u64,
    pub author: String,
    pub subject: String,
    pub text: String,
    pub at: i64,
    pub outgoing: bool,
    pub can_reply: bool,
    pub reason: Reason,
    pub open: bool,
    pub resolved: bool,
    pub answered: bool,
    pub outcome: Option<Outcome>,
}
#[derive(Clone, Serialize)]
pub struct Draft {
    pub id: u64,
    pub text: String,
    pub ticket: u64,
}
#[derive(Serialize)]
pub struct View {
    pub revision: u64,
    pub feeds: Vec<FeedView>,
    pub rows: Vec<Row>,
    pub links: Vec<[u64; 2]>,
    pub draft: Option<Draft>,
}
struct Subscription {
    feed: Feed,
    state: Availability,
    sampled: Option<i64>,
    partial: bool,
}
struct Entry {
    id: u64,
    slot: u64,
    data: Incoming,
    resolved: bool,
    outcome: Option<Outcome>,
}
pub struct Overview {
    orders: WorkOrders,
    feeds: Vec<Subscription>,
    entries: Vec<Entry>,
    links: Vec<[u64; 2]>,
    draft: Option<Draft>,
    revision: u64,
}
impl Overview {
    pub fn new(orders: WorkOrders) -> Self {
        Self {
            orders,
            feeds: vec![],
            entries: vec![],
            links: vec![],
            draft: None,
            revision: serial(),
        }
    }
    pub fn can_add(&mut self, source: &Endpoint) -> bool {
        self.prune();
        self.feeds.len() < 9
            && !self.feeds.iter().any(|s| {
                s.feed.source.key == source.key
                    || (source.provider() == Provider::Outlook
                        && s.feed.source.provider() == Provider::Outlook)
            })
    }
    pub fn add(&mut self, feed: Feed) -> Result<Feed> {
        if !feed.valid(&self.orders) {
            return Err(Error::Expired);
        }
        if !self.can_add(&feed.source) {
            if !self.feeds.iter().any(|s| s.feed.binding == feed.binding) {
                self.orders.revoke_widget(feed.binding);
            }
            return Err(Error::Changed);
        }
        self.feeds.push(Subscription {
            feed: feed.clone(),
            state: Availability::Loading,
            sampled: None,
            partial: false,
        });
        self.revision = serial();
        Ok(feed)
    }
    fn clean(&mut self) {
        let ids = self.entries.iter().map(|x| x.id).collect::<HashSet<_>>();
        self.links
            .retain(|pair| pair.iter().all(|id| ids.contains(id)));
        if self.draft.as_ref().is_some_and(|d| !ids.contains(&d.id)) {
            self.draft = None;
        }
        self.revision = serial();
    }
    fn prune(&mut self) {
        let len = self.feeds.len();
        self.feeds.retain(|s| s.feed.valid(&self.orders));
        if len != self.feeds.len() {
            self.entries
                .retain(|r| self.feeds.iter().any(|s| s.feed.slot == r.slot));
            self.clean();
        }
    }
    pub fn remove(&mut self, slot: u64) -> Result<()> {
        let f = self
            .feeds
            .iter()
            .find(|s| s.feed.slot == slot)
            .ok_or(Error::Expired)?;
        self.orders.revoke_widget(f.feed.binding);
        self.prune();
        Ok(())
    }
    pub fn remove_provider(&mut self, provider: Provider) {
        for s in &self.feeds {
            if s.feed.source.provider() == provider {
                self.orders.revoke_widget(s.feed.binding);
            }
        }
        self.prune();
    }
    pub fn feeds(&mut self) -> Vec<Feed> {
        self.prune();
        self.feeds.iter().map(|s| s.feed.clone()).collect()
    }
    pub fn unavailable(&mut self, feed: &Feed) {
        self.prune();
        if let Some(s) = self.feeds.iter_mut().find(|s| s.feed.slot == feed.slot) {
            s.state = Availability::Unavailable;
            s.partial = false;
            self.entries.retain(|r| r.slot != feed.slot);
            self.clean();
        }
    }
    #[cfg(test)]
    fn replace(&mut self, feed: &Feed, events: Vec<Incoming>) -> Result<()> {
        self.reduce_inbox(feed, events, false)
    }
    /// Replace one short, verified window. A replay cannot change the draft or revision.
    pub fn reduce_inbox(
        &mut self,
        feed: &Feed,
        events: Vec<Incoming>,
        partial: bool,
    ) -> Result<()> {
        self.prune();
        let Some(s) = self
            .feeds
            .iter_mut()
            .find(|s| s.feed.slot == feed.slot && s.feed.binding == feed.binding)
        else {
            return Err(Error::Expired);
        };
        if events.len() > 64 {
            return Err(Error::Input);
        }
        let mut verified: Vec<Incoming> = vec![];
        for item in events {
            if !item.valid(&feed.source.key) {
                return Err(Error::Denied);
            }
            if let Some(old) = verified.iter().find(|r| r.route == item.route) {
                if old != &item {
                    return Err(Error::Changed);
                }
                continue;
            }
            verified.push(item);
        }
        let mut changed = s.state != Availability::Ready || s.partial != partial;
        s.state = Availability::Ready;
        s.sampled = Some(chrono::Utc::now().timestamp());
        s.partial = partial;
        self.entries.retain(|r| {
            let keep = r.slot != feed.slot || verified.contains(&r.data);
            changed |= !keep;
            keep
        });
        for data in verified {
            if !self
                .entries
                .iter()
                .any(|e| e.slot == feed.slot && e.data == data)
            {
                self.entries.push(Entry {
                    id: serial(),
                    slot: feed.slot,
                    data,
                    resolved: false,
                    outcome: None,
                });
                changed = true;
            }
        }
        if changed {
            self.clean()
        }
        Ok(())
    }
    fn entry(&self, id: u64) -> Result<&Entry> {
        self.entries
            .iter()
            .find(|r| r.id == id)
            .ok_or(Error::Changed)
    }
    pub fn original(&mut self, id: u64) -> Result<(Feed, Incoming)> {
        self.prune();
        let row = self.entry(id)?;
        let source = self
            .feeds
            .iter()
            .find(|s| s.feed.slot == row.slot)
            .ok_or(Error::Changed)?;
        Ok((source.feed.clone(), row.data.clone()))
    }
    pub fn resolve(&mut self, id: u64, value: bool) -> Result<()> {
        self.prune();
        let target = self
            .entries
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or(Error::Changed)?;
        target.resolved = value;
        if value && self.draft.as_ref().is_some_and(|d| d.id == id) {
            self.draft = None;
        }
        self.revision = serial();
        Ok(())
    }
    pub fn draft(&mut self, id: u64, text: &str) -> Result<()> {
        self.prune();
        let row = self.entry(id)?;
        if row.resolved || row.outcome.is_some() || row.data.outgoing || !row.data.can_reply {
            return Err(Error::Denied);
        }
        if text.trim().is_empty()
            || text.chars().count() > 2000
            || text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
        {
            return Err(Error::Input);
        }
        self.draft = Some(Draft {
            id,
            text: text.into(),
            ticket: serial(),
        });
        self.revision = serial();
        Ok(())
    }
    pub fn discard(&mut self) {
        self.draft = None;
        self.revision = serial();
    }
    pub fn link(&mut self, left: u64, right: u64, together: bool) -> Result<()> {
        self.prune();
        let (a, b) = (self.entry(left)?, self.entry(right)?);
        let pair = [left.min(right), left.max(right)];
        if !together {
            self.links.retain(|p| *p != pair);
        } else {
            if left == right
                || a.slot == b.slot
                || !similar(&a.data, &b.data)
                || self
                    .links
                    .iter()
                    .any(|p| p.iter().any(|i| pair.contains(i)))
            {
                return Err(Error::Changed);
            }
            self.links.push(pair);
        }
        self.revision = serial();
        Ok(())
    }
    pub fn view(&mut self) -> View {
        self.prune();
        let feeds = self
            .feeds
            .iter()
            .map(|s| {
                let source = &s.feed.source;
                FeedView {
                    slot: s.feed.slot,
                    provider: source.provider(),
                    account: source.account.clone(),
                    label: source.label.clone(),
                    group: source.group(),
                    state: s.state,
                    sampled: s.sampled,
                    partial: s.partial,
                }
            })
            .collect();
        let mut rows = self
            .entries
            .iter()
            .map(|r| {
                let m = &r.data;
                let answered = r.outcome == Some(Outcome::Accepted)
                    || !m.outgoing
                        && self.entries.iter().any(|a| {
                            a.slot == r.slot
                                && a.data.outgoing
                                && a.data.at >= m.at
                                && a.data.thread == m.thread
                                && a.data.reply.as_ref() == Some(&m.route)
                        });
                let reason = reason(m);
                let group = self
                    .links
                    .iter()
                    .find(|p| p.contains(&r.id))
                    .map_or(r.id, |p| p[0]);
                Row {
                    id: r.id,
                    slot: r.slot,
                    group,
                    author: m.author.clone(),
                    subject: m.subject.clone(),
                    text: m.text.clone(),
                    at: m.at,
                    outgoing: m.outgoing,
                    can_reply: m.can_reply && !m.outgoing && !r.resolved && r.outcome.is_none(),
                    reason,
                    outcome: r.outcome,
                    open: !r.resolved && !answered && reason != Reason::Information,
                    resolved: r.resolved,
                    answered,
                }
            })
            .collect::<Vec<_>>();
        rows.sort_by_key(|r| std::cmp::Reverse((r.at, r.id)));
        let candidates = self
            .entries
            .iter()
            .filter(|r| {
                !r.resolved
                    && r.data.can_reply
                    && !r.data.outgoing
                    && !self.links.iter().any(|p| p.contains(&r.id))
            })
            .filter_map(|r| Some((r, classify::topic(&r.data)?)))
            .collect::<Vec<_>>();
        let mut links = vec![];
        'outer: for (i, (a, key)) in candidates.iter().enumerate() {
            for (b, other) in &candidates[i + 1..] {
                if a.slot != b.slot && key == other {
                    links.push([a.id, b.id]);
                    if links.len() >= 16 {
                        break 'outer;
                    }
                }
            }
        }
        View {
            revision: self.revision,
            feeds,
            rows,
            links,
            draft: self.draft.clone(),
        }
    }
}

impl Drop for Overview {
    fn drop(&mut self) {
        for f in &self.feeds {
            self.orders.revoke_widget(f.feed.binding);
        }
    }
}
