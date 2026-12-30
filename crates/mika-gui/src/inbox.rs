//! In-memory review. Only the owner window can ask for a source. The model
//! never receives an inbox tool, a draft, provider credentials or excerpts.
use crate::app::Ctx;
use mika_core::{
    policy::{PolicyGate, RuleDecision},
    widget_access::Provider,
    work_order::{current, OrderContext},
};
use mika_tools::{
    inbox::{Endpoint, Error, Feed, Overview, Preview, Result, View, VoiceLease},
    mail_folder::{Challenge, Graph},
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tauri::{Emitter, WebviewWindow};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

fn id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
fn online(ctx: &Ctx) -> bool {
    let c = ctx.config.lock();
    !c.voice.on_call && c.tools.web_enabled && !c.tools.disabled_groups.iter().any(|v| v == "web")
}
fn permitted(ctx: &Ctx, provider: Provider) -> bool {
    let name = match provider {
        Provider::Telegram => "Telegram",
        Provider::Outlook => "Outlook",
    };
    online(ctx)
        && matches!(
            ctx.rules.find("inbox_read", name),
            Ok(None | Some(RuleDecision::Allow))
        )
}
pub fn offer(ctx: &Ctx) -> Result<()> {
    if ctx.config.lock().voice.on_call {
        return Err(Error::Denied);
    }
    ctx.app
        .get()
        .ok_or(Error::Unavailable)?
        .emit_to(
            "island",
            crate::tray::UI_CHANNEL,
            serde_json::json!({"action":"inbox"}),
        )
        .map_err(|_| Error::Unavailable)
}
#[derive(Default)]
pub struct Host(Mutex<Option<Arc<Review>>>);
impl Host {
    pub fn at_capture(&self) -> Option<VoiceLease> {
        let active = self.0.lock().clone()?;
        active.preview.capture()
    }

    pub async fn spoken(
        &self,
        ctx: &Ctx,
        lease: Option<VoiceLease>,
        capture: &mika_core::session::VoiceCapture,
    ) -> Result<()> {
        let lease = lease.ok_or(Error::Changed)?;
        if !capture.is_current() || capture.guide_at_start().is_none() {
            return Err(Error::Expired);
        }
        let active = self.0.lock().clone().ok_or(Error::Expired)?;
        let _guard = active.io.try_lock().map_err(|_| Error::Busy)?;
        active.current(ctx)?;
        let cancel = lease.cancellation();
        let ticket = lease.ticket();
        let work = active.send(ctx, ticket, Some(lease));
        tokio::pin!(work);
        let result = tokio::select! {biased;
            _=capture.cancelled()=>{cancel.cancel();work.await},
            _=active.stop.cancelled()=>{cancel.cancel();work.await},
            v=&mut work=>v,
        };
        self.changed(ctx);
        result
    }
    pub fn stop(&self) {
        if let Some(review) = self.0.lock().take() {
            review.end();
        }
    }
    pub fn disconnect_telegram(&self, ctx: &Ctx) {
        if let Some(active) = self.0.lock().clone() {
            active.disconnect(Provider::Telegram);
        }
        self.changed(ctx);
    }
    pub fn changed(&self, ctx: &Ctx) {
        if let Some(active) = self.0.lock().as_ref() {
            active.book.lock().feeds();
        }
        if let Some(app) = ctx.app.get() {
            let _ = app.emit_to("island", "inbox-changed", ());
        }
    }
}

struct Review {
    id: u64,
    owner: OrderContext,
    book: Mutex<Overview>,
    preview: Preview,
    stop: CancellationToken,
    cancel: CancellationToken,
    sources: Mutex<Catalog>,
    io: tokio::sync::Mutex<()>,
}
struct Candidate {
    ticket: u64,
    source: Endpoint,
    children: bool,
}
struct Identity {
    code: String,
    until: Instant,
    token: CancellationToken,
    send: bool,
}
#[derive(Default)]
struct Catalog {
    items: Vec<Candidate>,
    graph: Option<Arc<Graph>>,
    login: Option<Identity>,
    partial: bool,
    failure: Option<Error>,
    generation: u64,
}
impl Catalog {
    fn reset(&mut self, provider: Provider) {
        self.generation = id();
        self.items.retain(|i| i.source.provider() != provider);
        if provider == Provider::Outlook {
            if let Some(g) = self.graph.take() {
                g.disconnect()
            }
            if let Some(v) = self.login.take() {
                v.token.cancel()
            }
            self.failure = None;
        }
    }
    fn display(&self) -> Choices {
        let list = self
            .items
            .iter()
            .map(|c| Choice {
                id: c.ticket,
                provider: c.source.provider(),
                account: c.source.account().into(),
                title: c.source.label().into(),
                group: c.source.group(),
                children: c.children,
            })
            .collect();
        Choices {
            list,
            partial: self.partial,
            mail: self.graph.as_ref().map(|g| g.account().into()),
            writable: self.graph.as_ref().is_some_and(|g| g.writable()),
            error: self.failure,
            code: self.login.as_ref().map(|v| Code {
                value: v.code.clone(),
                seconds: v.until.saturating_duration_since(Instant::now()).as_secs(),
                send: v.send,
            }),
        }
    }
}
#[derive(Serialize)]
struct Code {
    value: String,
    seconds: u64,
    send: bool,
}
#[derive(Serialize)]
struct Choice {
    id: u64,
    provider: Provider,
    account: String,
    title: String,
    group: bool,
    children: bool,
}
#[derive(Serialize)]
struct Choices {
    list: Vec<Choice>,
    partial: bool,
    mail: Option<String>,
    writable: bool,
    code: Option<Code>,
    error: Option<Error>,
}
#[derive(Serialize)]
pub struct Screen {
    session: u64,
    choices: Choices,
    view: View,
}
impl Review {
    fn end(&self) {
        self.stop.cancel();
        self.cancel.cancel();
        self.disconnect(Provider::Telegram);
        self.disconnect(Provider::Outlook);
        self.book.lock().discard();
    }
    fn disconnect(&self, provider: Provider) {
        self.sources.lock().reset(provider);
        self.book.lock().remove_provider(provider);
    }
    fn current(&self, ctx: &Ctx) -> Result<()> {
        if self.stop.is_cancelled()
            || self.cancel.is_cancelled()
            || self.owner.goal().is_none()
            || !online(ctx)
        {
            return Err(Error::Expired);
        }
        Ok(())
    }
    fn source(&self, ctx: &Ctx, provider: Provider) -> Result<()> {
        self.current(ctx)?;
        if !permitted(ctx, provider) {
            return Err(Error::Denied);
        }
        Ok(())
    }
    fn snapshot(&self, ctx: &Ctx) -> Result<Screen> {
        self.current(ctx)?;
        let expired = self
            .sources
            .lock()
            .graph
            .as_ref()
            .is_some_and(|g| !g.active());
        for p in [Provider::Telegram, Provider::Outlook] {
            if !permitted(ctx, p) || (p == Provider::Outlook && expired) {
                self.disconnect(p)
            }
        }
        let choices = self.sources.lock().display();
        let view = self.book.lock().view();
        self.current(ctx)?;
        Ok(Screen {
            session: self.id,
            view,
            choices,
        })
    }
    fn mail(&self) -> Result<Arc<Graph>> {
        self.sources
            .lock()
            .graph
            .clone()
            .filter(|g| g.active())
            .ok_or(Error::NoAccount)
    }
    async fn browse(&self, ctx: &Ctx, p: Provider, parent: Option<u64>) -> Result<()> {
        self.source(ctx, p)?;
        let generation = self.sources.lock().generation;
        let (items, partial) = match p {
            Provider::Telegram => {
                let client = ctx.tool_env().shared.voice_notes.personal.clone();
                let (chats, more) = client.inbox_chats().await?;
                (chats.into_iter().map(|v| (v, false)).collect(), more)
            }
            Provider::Outlook => {
                let from = match parent {
                    None => None,
                    Some(ticket) => Some(
                        self.sources
                            .lock()
                            .items
                            .iter()
                            .find(|v| v.children && v.ticket == ticket)
                            .map(|v| v.source.clone())
                            .ok_or(Error::Changed)?,
                    ),
                };
                self.mail()?.folders(from.as_ref()).await?
            }
        };
        self.source(ctx, p)?;
        let mut c = self.sources.lock();
        if c.generation != generation {
            return Err(Error::Changed);
        }
        c.items = items
            .into_iter()
            .map(|(source, children)| Candidate {
                ticket: id(),
                source,
                children,
            })
            .collect();
        c.partial = partial;
        Ok(())
    }
    async fn connect(
        self: &Arc<Self>,
        ctx: &Arc<Ctx>,
        application: String,
        send: bool,
    ) -> Result<()> {
        self.source(ctx, Provider::Outlook)?;
        let generation = {
            let c = self.sources.lock();
            if c.login.is_some() || c.graph.is_some() {
                return Err(Error::Busy);
            }
            c.generation
        };
        let challenge = Challenge::begin(&application, send).await?;
        self.source(ctx, Provider::Outlook)?;
        let ticket = id();
        let token = self.stop.child_token();
        {
            let mut c = self.sources.lock();
            if c.generation != generation {
                return Err(Error::Changed);
            }
            c.generation = ticket;
            c.failure = None;
            c.login = Some(Identity {
                code: challenge.user_code().to_owned(),
                until: Instant::now() + Duration::from_secs(challenge.seconds()),
                token: token.clone(),
                send,
            });
        }
        let active = self.clone();
        let host = ctx.clone();
        tauri::async_runtime::spawn(async move {
            let result = tokio::select! {biased;
                _=token.cancelled()=>return,
                v=challenge.finish()=>v,
            };
            if token.is_cancelled() || active.source(&host, Provider::Outlook).is_err() {
                return;
            }
            {
                let mut c = active.sources.lock();
                if c.generation != ticket || c.login.is_none() {
                    return;
                }
                c.login = None;
                match result {
                    Ok(g) => c.graph = Some(Arc::new(g)),
                    Err(err) => c.failure = Some(err),
                }
            }
            host.inbox.changed(&host);
        });
        Ok(())
    }
    async fn read(&self, ctx: &Ctx, feed: &Feed) -> Result<()> {
        let p = feed.source().provider();
        self.source(ctx, p)?;
        let orders = &self.owner.orders;
        let result = match p {
            Provider::Telegram => {
                ctx.tool_env()
                    .shared
                    .voice_notes
                    .personal
                    .inbox_read(feed, orders)
                    .await
            }
            Provider::Outlook => self.mail()?.read(feed, orders).await,
        };
        self.source(ctx, p)?;
        let (items, partial) = result?;
        self.book.lock().reduce_inbox(feed, items, partial)
    }
    async fn refresh(&self, ctx: &Ctx, single: Option<u64>) {
        let feeds = self.book.lock().feeds();
        for feed in feeds {
            if single.is_some_and(|s| s != feed.slot()) {
                continue;
            }
            if self.read(ctx, &feed).await.is_err() {
                self.book.lock().unavailable(&feed);
            }
        }
    }
    async fn select(&self, ctx: &Ctx, key: u64) -> Result<()> {
        let (source, gen) = {
            let c = self.sources.lock();
            (
                c.items
                    .iter()
                    .find(|v| v.ticket == key)
                    .ok_or(Error::Changed)?
                    .source
                    .clone(),
                c.generation,
            )
        };
        self.source(ctx, source.provider())?;
        if !self.book.lock().can_add(&source) {
            return Err(Error::Input);
        }
        let gate = PolicyGate::new(
            ctx.rules.clone(),
            ctx.audit.clone(),
            ctx.session.confirms.clone(),
        );
        let grant = self.owner.during(source.authorize(&gate)).await?;
        if self.source(ctx, grant.source().provider()).is_err()
            || gen != self.sources.lock().generation
        {
            self.owner.orders.revoke_widget(grant.binding());
            return Err(Error::Expired);
        }
        let feed = self.book.lock().add(grant)?;
        self.sources.lock().items.retain(|c| c.ticket != key);
        self.refresh(ctx, Some(feed.slot())).await;
        Ok(())
    }
    async fn send(&self, ctx: &Ctx, ticket: u64, voice: Option<VoiceLease>) -> Result<()> {
        if ctx.session.confirms.pending().is_some() {
            return Err(Error::Busy);
        }
        let reply = Arc::new(match voice {
            None => self.book.lock().take_reply(ticket)?,
            Some(lease) => self.book.lock().voice_reply(lease)?,
        });
        let p = reply.feed().source().provider();
        let result = async {
            self.source(ctx, p)?;
            match p {
                Provider::Telegram => {
                    ctx.tool_env()
                        .shared
                        .voice_notes
                        .personal
                        .inbox_post(reply.clone(), ctx.db.clone())
                        .await
                }
                Provider::Outlook => self.mail()?.reply(&reply, &ctx.db).await,
            }
        }
        .await;
        let mut data = self.book.lock();
        match result {
            Ok(receipt) => data.complete(&reply, receipt),
            Err(err) => {
                data.interrupted(&reply);
                return Err(err);
            }
        }
        Ok(())
    }
    async fn update(self: &Arc<Self>, ctx: &Arc<Ctx>, request: Request) -> Result<()> {
        self.current(ctx)?;
        match request {
            Request::Status => return Ok(()),
            Request::Remove { slot } => return self.book.lock().remove(slot),
            Request::Disconnect { provider } => {
                self.disconnect(provider);
                return Ok(());
            }
            Request::Link {
                left,
                right,
                together,
            } => return self.book.lock().link(left, right, together),
            Request::Resolve { id, done } => return self.book.lock().resolve(id, done),
            Request::Draft { id, text } => return self.book.lock().draft(id, &text),
            Request::Discard => {
                self.book.lock().discard();
                return Ok(());
            }
            _ => {}
        }
        let _guard = self.io.try_lock().map_err(|_| Error::Busy)?;
        match request {
            Request::Browse { provider, parent } => self.browse(ctx, provider, parent).await,
            Request::Connect { application, send } => self.connect(ctx, application, send).await,
            Request::Select { id } => self.select(ctx, id).await,
            Request::Refresh => {
                self.refresh(ctx, None).await;
                Ok(())
            }
            Request::Send { ticket } => self.send(ctx, ticket, None).await,
            _ => Err(Error::Input),
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case", tag = "action", deny_unknown_fields)]
pub enum Request {
    Status,
    Begin,
    End,
    Refresh,
    Connect {
        application: String,
        send: bool,
    },
    Browse {
        provider: Provider,
        parent: Option<u64>,
    },
    Select {
        id: u64,
    },
    Remove {
        slot: u64,
    },
    Disconnect {
        provider: Provider,
    },
    Link {
        left: u64,
        right: u64,
        together: bool,
    },
    Resolve {
        id: u64,
        done: bool,
    },
    Draft {
        id: u64,
        text: String,
    },
    Discard,
    Send {
        ticket: u64,
    },
}
async fn start(ctx: Arc<Ctx>) -> Result<Arc<Review>> {
    if !online(&ctx) {
        return Err(Error::Denied);
    }
    if ctx.inbox.0.lock().is_some() {
        return Err(Error::Busy);
    }
    let request = ctx.session.orders.queue_local();
    let cancel = request.cancel_handle();
    let (tx, rx) = oneshot::channel();
    let session = id();
    tauri::async_runtime::spawn(async move {
        let _ = request
            .run("Обзор входящих", async {
                let owner = current().ok_or(Error::Expired)?;
                let review = Arc::new(Review {
                    id: session,
                    preview: Default::default(),
                    book: Mutex::new(Overview::new(owner.orders.clone())),
                    owner,
                    stop: CancellationToken::new(),
                    cancel,
                    sources: Default::default(),
                    io: Default::default(),
                });
                {
                    let mut slot = ctx.inbox.0.lock();
                    if slot.is_some() || !online(&ctx) {
                        return Err(Error::Busy);
                    }
                    *slot = Some(review.clone());
                }
                tx.send(review.clone()).map_err(|_| Error::Expired)?;
                loop {
                    tokio::select! {biased;
                        _=review.stop.cancelled()=>break,
                        _=tokio::time::sleep(Duration::from_secs(90))=>{
                            if review.current(&ctx).is_err(){break}
                            if let Ok(_guard)=review.io.try_lock(){
                                review.refresh(&ctx,None).await;
                                ctx.inbox.changed(&ctx);
                            }
                        }
                    };
                }
                Ok::<_, Error>(())
            })
            .await;
        let old = {
            let mut slot = ctx.inbox.0.lock();
            if slot.as_ref().is_some_and(|s| s.id == session) {
                slot.take()
            } else {
                None
            }
        };
        if let Some(review) = old {
            review.end();
        }
        ctx.inbox.changed(&ctx);
    });
    rx.await.map_err(|_| Error::Expired)
}
#[tauri::command]
pub async fn inbox_review(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    session: Option<u64>,
    request: Request,
) -> Result<Option<Screen>> {
    if window.label() != "island" {
        return Err(Error::Denied);
    }
    if matches!(request, Request::Begin) {
        return start(ctx.inner().clone()).await?.snapshot(&ctx).map(Some);
    }
    let Some(active) = ctx.inbox.0.lock().clone() else {
        return if matches!(request, Request::Status | Request::End) {
            Ok(None)
        } else {
            Err(Error::Expired)
        };
    };
    if !matches!(request, Request::Status) && Some(active.id) != session {
        return Err(Error::Expired);
    }
    if matches!(request, Request::End) {
        active.end();
        ctx.inbox.changed(&ctx);
        return Ok(None);
    }
    tokio::select! {biased;
        _=active.stop.cancelled()=>return Err(Error::Expired),
        result=active.update(&ctx,request)=>result?,
    }
    active.snapshot(&ctx).map(Some)
}
/// Visibility is useful only for an already saved native draft. A webview
/// cannot submit a recipient, invent a ticket or initiate recording here.
#[tauri::command]
pub async fn inbox_attention(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    session: u64,
    sequence: u64,
    ticket: Option<u64>,
) -> Result<()> {
    if window.label() != "island" {
        return Err(Error::Denied);
    }
    let active = ctx
        .inbox
        .0
        .lock()
        .clone()
        .filter(|v| v.id == session)
        .ok_or(Error::Expired)?;
    let visible = ticket.filter(|_| {
        active.current(&ctx).is_ok()
            && ctx.session.confirms.pending().is_none()
            && window.is_visible().unwrap_or(false)
            && window.is_minimized().ok() == Some(false)
            && window.is_focused().unwrap_or(false)
    });
    active.preview.pulse(sequence, visible);
    Ok(())
}
#[tauri::command]
pub async fn inbox_original(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    session: u64,
    id: u64,
) -> Result<String> {
    if window.label() != "island" {
        return Err(Error::Denied);
    }
    let active = ctx
        .inbox
        .0
        .lock()
        .clone()
        .filter(|v| v.id == session)
        .ok_or(Error::Expired)?;
    let (feed, item) = active.book.lock().original(id)?;
    let p = feed.source().provider();
    active.source(&ctx, p)?;
    let orders = &active.owner.orders;
    let body = match p {
        Provider::Telegram => {
            ctx.tool_env()
                .shared
                .voice_notes
                .personal
                .inbox_original(&feed, &item, orders)
                .await?
        }
        Provider::Outlook => active.mail()?.original(&feed, &item, orders).await?,
    };
    active.source(&ctx, p)?;
    active.book.lock().original(id)?;
    Ok(body)
}
