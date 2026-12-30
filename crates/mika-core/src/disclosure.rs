//! Explicit disclosure decisions. Only the user's named chat services and
//! the short list of ordinary text sources can be remembered across chats.
//! All other decisions are in memory. These only authorize a data
//! transfer. They never confer window access or a right to perform an action.

use parking_lot::Mutex;
use serde::Serialize;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

use crate::confirm::{Answer, Confirmations, DecidedBy, CONFIRM_TIMEOUT};
use crate::tools::{Assessment, Permission, RiskLevel};
use crate::work_order::{current, OrderContext, WindowSource};

mod read;
mod trust;

/// One microphone turn within a conversation. Only the current turn may
/// reopen the mic after a reply. A stale timeout cannot revoke newer grants.
#[derive(Default)]
pub struct VoiceDialog(Mutex<VoiceState>);

#[derive(Default)]
struct VoiceState {
    turn: u64,
    listening: bool,
    active: bool,
}

impl VoiceDialog {
    pub fn begin(&self) -> u64 {
        let mut d = self.0.lock();
        d.turn += 1;
        d.listening = true;
        d.active = true;
        d.turn
    }
    pub fn is_current(&self, turn: u64) -> bool {
        let d = self.0.lock();
        d.active && d.turn == turn
    }
    pub fn answered(&self, turn: u64) -> bool {
        let mut d = self.0.lock();
        if d.turn != turn || !d.active {
            return false;
        }
        d.listening = false;
        true
    }
    pub fn ready(&self) -> Option<u64> {
        let d = self.0.lock();
        (d.active && !d.listening).then_some(d.turn)
    }
    pub fn finish_if_current(&self, turn: u64, disclosure: &Disclosure) {
        let mut d = self.0.lock();
        if d.active && d.turn == turn {
            d.active = false;
            disclosure.end_conversation();
        }
    }
    /// Awaiting a confirmation is still part of the spoken turn, even
    /// when continuous listening is disabled.
    pub fn close_after_reply(&self, turn: u64, idle: bool, disclosure: &Disclosure) {
        if idle {
            self.finish_if_current(turn, disclosure);
        }
    }
    pub fn end(&self, disclosure: &Disclosure) {
        let turn = self.0.lock().turn;
        self.finish_if_current(turn, disclosure);
    }
}

const BLOCKED: &str =
    "Отправка данных модели не разрешена. Доступ можно изменить в разделе «Разрешения».";
const STALE: &str = "Разрешение на передачу данных отозвано или истекло.";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Text,
    Image,
    Audio,
}

impl Category {
    fn label(self) -> &'static str {
        match self {
            Self::Text => "Текст",
            Self::Image => "Изображение",
            Self::Audio => "Звук",
        }
    }
}

/// Keep the exact local key distinct from what is displayed in the UI.
/// No source identifier, path or per-window key is added to model messages.
#[derive(Clone, Eq, PartialEq)]
pub enum Source {
    Conversation,
    Document(String),
    MediaFile(std::path::PathBuf),
    Verified(crate::document_scope::DocumentProof),
    Attachment {
        key: String,
        name: String,
    },
    Code(String),
    Log(String),
    Tool(String),
    /// Only fixed acknowledgments produced by the agent, never raw tool output.
    ActionStatus,
    Window(WindowSource),
    Screen,
    Snapshot {
        id: u64,
        name: String,
    },
    Selection {
        id: u64,
        process: String,
    },
    Microphone,
    Recording,
    Speech,
    Embedding,
    ImagePrompt,
    ImageDownload,
    Memory,
    TextTask,
    Test,
}

fn line(s: &str) -> String {
    s.chars()
        .filter(|c| {
            !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(140)
        .collect()
}

impl Source {
    pub fn snapshot(name: &str) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self::Snapshot {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            name: name.to_owned(),
        }
    }
    pub fn label(&self) -> String {
        match self {
            Self::Conversation => "текущая беседа, её история и инструкции".into(),
            Self::Verified(receipt) => format!("проверенные файлы · {}", line(&receipt.label)),
            Self::MediaFile(path) => format!("медиафайл «{}»", line(&path.to_string_lossy())),
            Self::Document(name) => format!("документ «{}»", line(name)),
            Self::Attachment { name, .. } => format!("вложение «{}»", line(name)),
            Self::Code(name) => format!("исходный код · {}", line(name)),
            Self::Log(name) => format!("журнал · {}", line(name)),
            Self::Tool(name) => format!("результат действия · {}", line(name)),
            Self::ActionStatus => "статус действий без содержимого окон".into(),
            Self::Window(source) => {
                format!("окно «{}» · {}", line(&source.title), line(&source.process))
            }
            Self::Snapshot { name, .. } => format!("выбранный снимок · {}", line(name)),
            Self::Screen => "выбранное изображение экрана".into(),
            Self::Selection { process, .. } => format!("выделенный фрагмент · {}", line(process)),
            Self::Microphone => "запись с микрофона".into(),
            Self::Recording => "аудиозапись для распознавания".into(),
            Self::Speech => "реплики для озвучивания".into(),
            Self::Embedding => "тексты для поиска по смыслу".into(),
            Self::ImagePrompt => "описание для создания изображения".into(),
            Self::ImageDownload => "получение результата по адресу провайдера".into(),
            Self::Memory => "выбранные сведения из памяти".into(),
            Self::TextTask => "дополнительная обработка текста".into(),
            Self::Test => "тест соединения".into(),
        }
    }
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Source(<local>)")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Need {
    pub kind: Category,
    pub source: Source,
}

impl Need {
    pub fn text(source: Source) -> Self {
        Self {
            kind: Category::Text,
            source,
        }
    }
    pub fn image(source: Source) -> Self {
        Self {
            kind: Category::Image,
            source,
        }
    }
    pub fn audio(source: Source) -> Self {
        Self {
            kind: Category::Audio,
            source,
        }
    }

    fn active(&self, ctx: Option<&OrderContext>) -> bool {
        if ctx.is_some_and(|c| c.goal().is_none()) {
            return false;
        }
        match &self.source {
            Source::Verified(proof) => proof.active(ctx),
            Source::Window(w) => {
                ctx.is_some_and(|c| c.orders.source(c.stamp, w.id.handle).as_ref() == Some(w))
            }
            _ => true,
        }
    }
}

tokio::task_local! {
    static ORIGIN: Vec<Source>;
    static PASSIVE: ();
    static JOB: Option<Conversation>;
}

/// A queued worker may start after the owner ended the conversation.
/// Preserve the identity at submission, never the grants themselves.
pub(crate) struct Conversation {
    owner: std::sync::Weak<Mutex<State>>,
    generation: u64,
    local: bool,
}

/// Do not promote a queued action just because it runs without the parent
/// task on its worker. A new conversation is independently checked in ticket().
pub(crate) fn job_allows_automatic() -> bool {
    JOB.try_with(|j| j.as_ref().is_some_and(|c| c.local))
        .unwrap_or(true)
}

pub(crate) async fn in_job<T>(
    origin: Option<Conversation>,
    work: impl std::future::Future<Output = T>,
) -> T {
    JOB.scope(origin, work).await
}

/// Speculative work can use an existing exact grant or a local model. It
/// must not interrupt the owner or start a question that times out unseen.
pub async fn without_prompt<T>(work: impl std::future::Future<Output = T>) -> T {
    PASSIVE.scope((), work).await
}

/// For nested operations (e.g. a separate vision or transcription model),
/// carry the source for this operation only. Do not inspect model text to
/// decide whether a grant covers a file.
pub async fn with_sources<T>(
    sources: Vec<Source>,
    work: impl std::future::Future<Output = T>,
) -> T {
    ORIGIN.scope(sources, work).await
}

pub fn source_needs(kind: Category, fallback: Source) -> Vec<Need> {
    let mut sources = ORIGIN.try_with(Clone::clone).unwrap_or_default();
    // The gate may have selected a new window during execution. Request
    // consent against the actual set before any frames leave the process.
    if kind == Category::Image
        && sources.iter().any(|s| {
            matches!(s, Source::Window(_))
                || matches!(s,Source::Tool(n) if n.starts_with("screen_"))
        })
    {
        if let Some(ctx) = current() {
            let windows = ctx.sources();
            if !windows.is_empty() {
                sources = windows.into_iter().map(Source::Window).collect();
            }
        }
    }
    if sources.is_empty() {
        sources.push(fallback);
    }
    sources
        .into_iter()
        .map(|source| Need { kind, source })
        .collect()
}

fn file_source(path: &str) -> Source {
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "rs" | "py" | "pyw" | "js" | "mjs" | "cjs" | "ts" | "jsx" | "tsx" | "svelte" | "vue"
        | "html" | "css" | "scss" | "c" | "h" | "cpp" | "hpp" | "cc" | "cs" | "java" | "kt"
        | "kts" | "go" | "php" | "sql" | "ps1" | "sh" | "toml" | "csproj" | "sln" | "gradle"
        | "rb" | "swift" => Source::Code(path.into()),
        "log" | "trace" | "etl" | "dmp" => Source::Log(path.into()),
        _ => Source::Document(path.into()),
    }
}

pub(crate) fn tool_sources(name: &str, args: &serde_json::Value) -> Vec<Source> {
    let mut out = Vec::new();
    if name == "list_windows" {
        let tabs = args.get("tabs").is_some_and(|v| v == true || v == "true");
        out.push(Source::Tool(
            if tabs {
                "list_windows.tabs"
            } else {
                "list_windows"
            }
            .into(),
        ));
    }
    if name.starts_with("ui_")
        || name.starts_with("screen")
        || name.starts_with("telegram_")
        || matches!(
            name,
            "messenger_send" | "focus_window" | "list_windows" | "close_app"
        )
    {
        if let Some(c) = current() {
            out.extend(c.sources().into_iter().map(Source::Window));
        }
    }
    // Only a declared input of the actual reader may name a source.
    // Unknown/ignored fields (including a model-supplied path) grant nothing.
    let file_arg = match name {
        "read_file" | "write_file" | "av_transcribe" | "video_describe" | "av_info"
        | "docs_read" => Some("path"),
        "find_files" | "av_folder" => Some("folder"),
        _ => None,
    };
    if let Some(path) = file_arg
        .and_then(|field| args.get(field))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.push(file_source(path));
    }
    if out.is_empty() {
        out.push(Source::Tool(name.into()));
    }
    out
}

#[derive(Clone)]
pub struct DataRequest {
    conversation: u64,
    provider: String,
    need: Need,
    order: Option<OrderContext>,
}

#[derive(Clone)]
pub struct CloudGrant {
    conversation: u64,
    provider: String,
    need: Need,
    revoked: CancellationToken,
}

/// Authority is exact. A grant is neither a wildcard nor permission to
/// reacquire an expired window. Check immediately before each attempt.
pub fn permit_cloud(grant: &CloudGrant, request: &DataRequest) -> bool {
    !grant.revoked.is_cancelled()
        && grant.conversation == request.conversation
        && grant.provider == request.provider
        && grant.need == request.need
        && request.need.active(request.order.as_ref())
}

#[derive(Clone, Debug, Serialize)]
pub struct GrantView {
    pub provider: String,
    pub kind: Category,
    pub source: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CloudView {
    pub blocked: bool,
    pub mode: crate::confirm::ConfirmationMode,
    pub trusted: Option<ChatRoutes>,
    pub grants: Vec<GrantView>,
    pub declined: usize,
}

#[derive(Default)]
struct State {
    conversation: u64,
    blocked: bool,
    trusted: Option<ChatRoutes>,
    grants: Vec<CloudGrant>,
    denied: Vec<(String, Need)>,
    revoked: CancellationToken,
}

/// A ticket belongs to one payload and one order revision. A retry keeps
/// the same ticket. It must not silently replace a withdrawn permission.
pub struct Ticket {
    pairs: Vec<(CloudGrant, DataRequest)>,
    revoked: CancellationToken,
    revision: CancellationToken,
}

impl Ticket {
    pub fn check(&self) -> Result<(), String> {
        self.verify(true)
    }

    fn verify(&self, versions: bool) -> Result<(), String> {
        // Ask Windows again outside the disclosure and task locks. The
        // target may have changed during a slow approval or a retry.
        if self.revoked.is_cancelled() || self.revision.is_cancelled() {
            return Err(STALE.into());
        }
        for (_, req) in &self.pairs {
            if let Source::Verified(proof) = &req.need.source {
                if !proof.active(req.order.as_ref()) || (versions && !proof.current()) {
                    return Err(STALE.into());
                }
            }
            if let (Some(ctx), Source::Window(source)) = (&req.order, &req.need.source) {
                if ctx
                    .orders
                    .probe()
                    .is_some_and(|probe| probe(source.id.handle).as_ref() != Some(source))
                {
                    return Err(STALE.into());
                }
            }
        }
        if self.revoked.is_cancelled()
            || self.revision.is_cancelled()
            || self.pairs.is_empty()
            || self.pairs.iter().any(|(g, r)| !permit_cloud(g, r))
        {
            return Err(STALE.into());
        }
        Ok(())
    }

    /// Each streamed chunk must still belong to the current conversation and
    /// task. Avoid re-reading every file for every token. The last poll
    /// revalidates the complete set, even if all chunks were queued already.
    pub async fn receive<T>(
        &self,
        work: impl std::future::Future<Output = Option<T>>,
    ) -> Result<Option<T>, String> {
        self.verify(false)?;
        tokio::select! {
            biased;
            _ = self.revoked.cancelled()=>Err(STALE.into()),
            _ = self.revision.cancelled()=>Err(STALE.into()),
            chunk=work=>{self.verify(chunk.is_none())?;Ok(chunk)}
        }
    }

    /// Dropping an HTTP future interrupts pending work. Bytes already sent
    /// before a revocation cannot be recalled.
    pub async fn guard<T>(&self, work: impl std::future::Future<Output = T>) -> Result<T, String> {
        self.check()?;
        tokio::select! {
            biased;
            _ = self.revoked.cancelled() => Err(STALE.into()),
            _ = self.revision.cancelled() => Err(STALE.into()),
            value = work => { self.check()?; Ok(value) }
        }
    }
}

/// Exact destinations derived from local settings at the time of the prompt.
/// The names must match the ones used by the outbound transport.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ChatRoutes {
    pub chat: String,
    pub speech: Option<String>,
}

#[derive(Clone, Default)]
pub struct Disclosure {
    manual_check: bool,
    state: Arc<Mutex<State>>,
    asking: Arc<tokio::sync::Mutex<()>>,
    confirms: Option<Arc<Confirmations>>,
    routes: Option<Arc<dyn Fn() -> Option<ChatRoutes> + Send + Sync>>,
    store: Option<Arc<crate::storage::Db>>,
}

impl Disclosure {
    /// Without a local confirmation channel all remote model access is denied.
    pub fn new(confirms: Arc<Confirmations>) -> Self {
        Self {
            confirms: Some(confirms),
            ..Self::default()
        }
    }

    /// Scope a fresh client to the fixed settings check. The app never uses
    /// this handle for a conversation or for a model-supplied action.
    pub fn for_connection_check(&self) -> Self {
        Self {
            manual_check: true,
            ..self.clone()
        }
    }

    fn automatic_for(&self, needs: &[Need]) -> bool {
        self.confirms.as_ref().is_some_and(|c| {
            c.automatic()
                || (self.manual_check
                    && c.mode() == crate::confirm::ConfirmationMode::Minimum
                    && needs == [Need::text(Source::Test)]
                    && current().is_none()
                    && JOB.try_with(|_| ()).is_err())
        })
    }

    pub fn with_chat_routes(
        mut self,
        routes: impl Fn() -> Option<ChatRoutes> + Send + Sync + 'static,
    ) -> Self {
        self.routes = Some(Arc::new(routes));
        self
    }

    /// Build a single, explicit offer. The resulting grants are still
    /// individual, exact (destination, category, source) pairs.
    fn chat_offer(&self, provider: &str, need: &Need) -> Vec<(String, Need)> {
        if *need != Need::text(Source::Conversation)
            || !self
                .confirms
                .as_ref()
                .is_some_and(|c| c.mode() == crate::confirm::ConfirmationMode::Minimum)
        {
            return Vec::new();
        }
        let Some(routes) = self.routes.as_ref().and_then(|resolve| resolve()) else {
            return Vec::new();
        };
        if routes.chat != provider || line(provider) != provider {
            return Vec::new();
        }
        let state = self.state.lock();
        routes
            .extras()
            .into_iter()
            .filter(|key| {
                !key.0.trim().is_empty()
                    && line(&key.0) == key.0
                    && !state.denied.contains(key)
                    && !state
                        .grants
                        .iter()
                        .any(|g| g.provider == key.0 && g.need == key.1)
            })
            .collect()
    }

    fn same_conversation(&self, state: &State) -> bool {
        JOB.try_with(|origin| {
            origin.as_ref().is_some_and(|c| {
                c.generation == state.conversation && c.owner.ptr_eq(&Arc::downgrade(&self.state))
            })
        })
        .unwrap_or(true)
    }

    pub(crate) fn conversation(&self) -> Option<Conversation> {
        let local = current().is_some_and(|ctx| ctx.goal().is_some_and(|g| !g.unattended))
            && job_allows_automatic();
        let state = self.state.lock();
        self.same_conversation(&state).then(|| Conversation {
            owner: Arc::downgrade(&self.state),
            generation: state.conversation,
            local,
        })
    }

    pub fn status(&self) -> CloudView {
        let s = self.state.lock();
        // A profile can contain a saved decision from a previous launch.
        // In detailed mode every live grant must be displayed as temporary.
        use crate::confirm::ConfirmationMode;
        let mode = self
            .confirms
            .as_ref()
            .map_or(ConfirmationMode::StepByStep, |c| c.mode());
        let trusted = s
            .trusted
            .as_ref()
            .filter(|_| mode == ConfirmationMode::Minimum);
        let remembered = trusted
            .map(|routes| {
                let mut sources = routes.extras();
                sources.push((routes.chat.clone(), Need::text(Source::Conversation)));
                sources
            })
            .unwrap_or_default();
        CloudView {
            blocked: s.blocked,
            mode,
            trusted: trusted.cloned(),
            grants: s
                .grants
                .iter()
                .filter(|g| {
                    !remembered
                        .iter()
                        .any(|(p, n)| p == &g.provider && n == &g.need)
                })
                .map(|g| GrantView {
                    provider: g.provider.clone(),
                    kind: g.need.kind,
                    source: g.need.source.label(),
                })
                .collect(),
            declined: s.denied.len(),
        }
    }

    fn reset(&self, blocked: Option<bool>, forget: bool) -> Result<(), String> {
        let mut s = self.state.lock();
        s.revoked.cancel();
        s.revoked = CancellationToken::new();
        s.conversation += 1;
        s.grants.clear();
        s.denied.clear();
        if let Some(value) = blocked {
            s.blocked = value;
        }
        if forget {
            s.trusted = None;
            self.clear_saved()?;
        }
        Ok(())
    }
    pub fn end_conversation(&self) {
        let _ = self.reset(None, false);
    }
    pub fn forget_trust(&self) -> Result<(), String> {
        self.reset(None, true)
    }
    pub fn revoke(&self) -> Result<(), String> {
        self.reset(Some(true), true)
    }
    /// Re-enable requests. This does not grant permission.
    pub fn ask_again(&self) -> Result<(), String> {
        self.reset(Some(false), true)
    }

    pub fn authorized(&self, provider: &str, needs: Vec<Need>) -> Result<Ticket, String> {
        self.ticket(provider, needs, false)
    }

    // Automatic approvals never enter the conversation's grants. A speculative
    // request, another order or a later mode cannot reuse the decision.
    fn ticket(&self, provider: &str, needs: Vec<Need>, automatic: bool) -> Result<Ticket, String> {
        let state = self.state.lock();
        // Settings changes revoke outstanding tickets under this same lock.
        // Recheck here so a delayed request cannot use the new generation.
        if !self.same_conversation(&state)
            || state.blocked
            || (automatic && !self.automatic_for(&needs))
            || needs.is_empty()
            || provider.trim().is_empty()
        {
            return Err(BLOCKED.into());
        }
        let mut pairs = Vec::new();
        for need in needs {
            let req = DataRequest {
                conversation: state.conversation,
                provider: provider.into(),
                need,
                order: current(),
            };
            let grant = if automatic {
                if state
                    .denied
                    .contains(&(req.provider.clone(), req.need.clone()))
                    || !req.need.active(req.order.as_ref())
                {
                    return Err(BLOCKED.into());
                }
                CloudGrant {
                    conversation: req.conversation,
                    provider: req.provider.clone(),
                    need: req.need.clone(),
                    revoked: state.revoked.clone(),
                }
            } else {
                state
                    .grants
                    .iter()
                    .find(|g| permit_cloud(g, &req))
                    .cloned()
                    .ok_or(BLOCKED)?
            };
            pairs.push((grant, req));
        }
        Ok(Ticket {
            pairs,
            revoked: state.revoked.clone(),
            revision: crate::control::revision_token(&CancellationToken::new()),
        })
    }

    pub async fn authorize(&self, provider: &str, needs: Vec<Need>) -> Result<Ticket, String> {
        if let Ok(ticket) = self.authorized(provider, needs.clone()) {
            return Ok(ticket);
        }
        if needs.is_empty() || provider.trim().is_empty() {
            return Err(BLOCKED.into());
        }
        if PASSIVE.try_with(|_| ()).is_ok() {
            return Err(BLOCKED.into());
        }
        let confirms = self.confirms.as_ref().ok_or(BLOCKED)?;
        if self.automatic_for(&needs) {
            return self.ticket(provider, needs, true);
        }
        let (generation, revoked) = {
            let state = self.state.lock();
            if !self.same_conversation(&state) || state.blocked {
                return Err(BLOCKED.into());
            }
            (state.conversation, state.revoked.clone())
        };
        let revision = crate::control::revision_token(&CancellationToken::new());
        let _wait = tokio::select! {
            biased;
            _ = revoked.cancelled() => return Err(STALE.into()),
            _ = revision.cancelled() => return Err(STALE.into()),
            permit = self.asking.lock() => permit,
        };
        self.restore_chat(provider, &needs, generation);
        for need in &needs {
            if self.authorized(provider, vec![need.clone()]).is_ok() {
                continue;
            }
            let key = (provider.to_owned(), need.clone());
            {
                let state = self.state.lock();
                if state.conversation != generation || !need.active(current().as_ref()) {
                    return Err(STALE.into());
                }
                if state.blocked || state.denied.contains(&key) || confirms.pending().is_some() {
                    return Err(BLOCKED.into());
                }
            }
            let mut extras = self.chat_offer(provider, need);
            let offer = self.rememberable(provider, &extras);
            let question = if extras.is_empty() {
                Assessment::new(RiskLevel::Medium,
                    "Разрешить передачу модели?",
                    format!("{}\n{} · {}", line(provider), need.kind.label(), need.source.label()),
                    "Только этот источник и тип данных. Разрешение на управление компьютером запрашивается отдельно."
                )
            } else {
                use crate::i18n::tr;
                let mut target = format!("{}\n{}", line(provider), tr("confirm.chatText"));
                for (dest, extra) in &extras {
                    match &extra.source {
                        Source::Tool(name) if name == "get_time" => target.push_str(&tr("confirm.chatTime")),
                        Source::Tool(name) if name == "settings_get" => target.push_str(&tr("confirm.chatSettings")),
                        Source::Tool(name) if name == "volume" => target.push_str(&tr("confirm.chatVolume")),
                        Source::ActionStatus => target.push_str(&tr("confirm.chatStatus")),
                        Source::Speech => target.push_str(&format!("\n{dest}\n{}", tr("confirm.chatSpeech"))),
                        _ => return Err(BLOCKED.into()),
                    }
                }
                let reason = if offer.is_some() { "confirm.trustLimits" } else { "confirm.chatLimits" };
                Assessment::new(RiskLevel::Medium,tr("confirm.chatTitle"),target,tr(reason))
            }.temporary(Permission::Cloud);
            let (answer, by) = tokio::select! {
                biased;
                _ = revoked.cancelled() => return Err(STALE.into()),
                _ = revision.cancelled() => return Err(STALE.into()),
                result = async {
                    if offer.is_some() {
                        confirms.ask_chat(&question).await
                    } else {
                        confirms.ask("cloud_disclosure", &question, CONFIRM_TIMEOUT).await
                    }
                } => result,
            };
            let routes = offer
                .as_ref()
                .and_then(|_| self.routes.as_ref().and_then(|get| get()));
            let mut state = self.state.lock();
            if state.conversation != generation
                || revoked.is_cancelled()
                || revision.is_cancelled()
                || !need.active(current().as_ref())
            {
                return Err(STALE.into());
            }
            if let Some(saved) = &offer {
                if !confirms.simplified() || routes.as_ref() != Some(saved) {
                    return Err(STALE.into());
                }
            }
            if answer == Answer::Always && by == DecidedBy::Button {
                let saved = offer.ok_or(BLOCKED)?;
                self.save_trust(&saved)?;
                state.trusted = Some(saved);
            } else if answer != Answer::Once
                || !matches!(by, DecidedBy::Button | DecidedBy::Voice | DecidedBy::Chat)
            {
                state.denied.push(key);
                return Err(BLOCKED.into());
            }
            if !confirms.simplified() {
                extras.clear();
            }
            for (provider, need) in std::iter::once(key).chain(extras) {
                state.grants.push(CloudGrant {
                    conversation: generation,
                    provider,
                    need,
                    revoked: revoked.clone(),
                });
            }
        }
        let ticket = self.authorized(provider, needs)?;
        if revoked.is_cancelled() {
            return Err(STALE.into());
        }
        Ok(ticket)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::confirm::{Answer, Confirmations, DecidedBy};
    use crate::state::StateHandle;
    use crate::work_order::{Goal, OrderContext, Scope, WorkOrders};
    use crate::EventBus;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn ignored_paths_cannot_disguise_a_clipboard_or_another_tool_as_a_file() {
        for tabs in [serde_json::json!(true), serde_json::json!("true")] {
            assert_ne!(
                tool_sources("list_windows", &serde_json::json!({"tabs":tabs})),
                tool_sources("list_windows", &serde_json::json!({}))
            );
        }
        for t in ["clipboard", "skill_run", "get_time", "custom_external"] {
            let from = tool_sources(
                t,
                &serde_json::json!({"action":"get","path":"allowed.txt","file":"allowed.txt","files":["allowed.txt"]}),
            );
            assert_eq!(from, [Source::Tool(t.into())]);
        }
        assert_eq!(
            tool_sources(
                "read_file",
                &serde_json::json!({"path":"report.md","extra":true,"file":"other.rs"})
            ),
            [Source::Document("report.md".into())]
        );
    }
    #[tokio::test]
    async fn source_follows_each_file_and_is_never_part_of_a_provider_message() {
        let payload = serde_json::json!({"path":"private/module.rs"});
        let code = tool_sources("read_file", &payload);
        assert_eq!(code, [Source::Code("private/module.rs".into())]);
        assert_eq!(
            tool_sources(
                "read_file",
                &serde_json::json!({"path":"C:/work/logs/report.log"})
            ),
            [Source::Log("C:/work/logs/report.log".into())]
        );
        assert_eq!(
            tool_sources("read_file", &serde_json::json!({"path":"d:/file.docx"})),
            [Source::Document("d:/file.docx".into())]
        );
        let audio = with_sources(code.clone(), async {
            source_needs(Category::Audio, Source::Microphone)
        })
        .await;
        assert_eq!(audio, [Need::audio(code[0].clone())]);
        assert_eq!(
            source_needs(Category::Audio, Source::Microphone),
            [Need::audio(Source::Microphone)]
        );
        let msg = crate::llm::ChatMessage::user("ok").from_source(code[0].clone());
        assert_eq!(
            serde_json::to_value(msg).unwrap(),
            serde_json::json!({"role":"user","content":"ok"})
        );
    }
    #[tokio::test]
    async fn queued_work_cannot_borrow_a_new_conversations_grant() {
        use crate::{
            bgjobs::{JobBoard, JobSpec, JobWork},
            tools::ToolOutput,
        };
        let (access, prompts) = fixture();
        let board = JobBoard::new(EventBus::new(64)).with_disclosure(access.clone());
        let gate = Arc::new(tokio::sync::Notify::new());
        let wait = gate.clone();
        let need = Need::audio(Source::Recording);
        approved(&access, &prompts, "p", need.clone()).await;
        board
            .submit(
                JobSpec::queued("first", "wait"),
                Box::new(move |_| {
                    Box::pin(async move {
                        wait.notified().await;
                        Ok(ToolOutput::new("ready"))
                    })
                }),
            )
            .unwrap();
        let probe = || -> JobWork {
            let access = access.clone();
            let need = need.clone();
            Box::new(move |_| {
                Box::pin(async move {
                    let permitted = access.authorize("p", vec![need]).await.is_ok();
                    Ok(ToolOutput::new(if permitted {
                        "allowed"
                    } else {
                        "blocked"
                    }))
                })
            })
        };
        let old = board
            .submit(JobSpec::queued("old", "old"), probe())
            .unwrap();
        access.end_conversation();
        approved(&access, &prompts, "p", need.clone()).await;
        let fresh = board
            .submit(JobSpec::queued("fresh", "fresh"), probe())
            .unwrap();
        gate.notify_one();
        let limit = std::time::Duration::from_secs(3);
        assert_eq!(board.wait(old.job.id, limit).await.unwrap().text, "blocked");
        assert_eq!(
            board.wait(fresh.job.id, limit).await.unwrap().text,
            "allowed"
        );
        assert!(prompts.pending().is_none());
    }

    #[tokio::test]
    async fn setup_confirmation_returns_to_idle_even_if_revoked() {
        let bus = EventBus::new(32);
        let state = StateHandle::new(bus.clone());
        let prompts = Confirmations::new(bus, state.clone());
        let access = Disclosure::new(prompts.clone());
        approved(&access, &prompts, "provider", Need::text(Source::Test)).await;
        assert_eq!(state.get(), crate::state::AssistantState::Idle);
        let stop = async {
            while prompts.pending().is_none() {
                tokio::task::yield_now().await;
            }
            access.revoke().unwrap();
        };
        let (result, ()) = tokio::join!(
            access.authorize("other", vec![Need::text(Source::Test)]),
            stop
        );
        assert!(result.is_err());
        assert_eq!(state.get(), crate::state::AssistantState::Idle);
    }

    /// Drive the real order, focus and transfer gates from the release
    /// examples. No input event or packet leaves the process.
    #[tokio::test]
    async fn order_fixture_runs_all_fifteen_sequences() {
        use crate::control::{ActionKind, Admission};
        use crate::work_order::{Outcome, WindowId};
        #[derive(serde::Deserialize)]
        struct Case {
            id: String,
            input: Vec<String>,
            decisions: Vec<String>,
            admitted: usize,
        }
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../../dev/fixtures/orders.json")).unwrap();
        assert_eq!(cases.len(), 15);
        for case in cases {
            let orders = WorkOrders::new(EventBus::new(64));
            let (access, prompts) = fixture();
            let mut source = WindowSource {
                id: WindowId {
                    handle: 8,
                    pid: 81,
                    started: 123,
                },
                title: "Отчёт".into(),
                process: "test.exe".into(),
                display: [0, 0, 1000, 900],
            };
            let mut active = None;
            let mut pending = None;
            let mut results = Vec::new();
            for command in case.input {
                if let Some(title) = command.strip_prefix("start:") {
                    let id = orders.begin(Goal::new(title), Scope::default());
                    active = orders.stamp(id);
                    continue;
                }
                let stamp = active.unwrap();
                let ctx = OrderContext {
                    orders: orders.clone(),
                    stamp,
                };
                let window = source.id;
                let content = Source::Window(source.clone());
                match command.as_str() {
                    "allow:window" => assert!(orders.allow_source(stamp, source.clone())),
                    "allow:focus" => assert!(orders.allow_focus(stamp)),
                    "request" => pending = Some(stamp),
                    "finish" => assert!(orders.finish(stamp, Outcome::Completed)),
                    "stop" => assert!(orders.cancel_order(stamp.task_id)),
                    "changed" => source.id.started += 1,
                    "human" => {
                        let _lease = orders.share(stamp, window).unwrap();
                        assert_eq!(orders.human_input(), 1);
                        active = orders.stamp(stamp.task_id);
                    }
                    "resume" => {
                        if orders.resume_source(stamp, source.clone()) {
                            active = orders.stamp(stamp.task_id);
                        }
                    }
                    "cloud:text" => {
                        ctx.during(approved(&access, &prompts, "example", Need::text(content)))
                            .await;
                    }
                    "revoke" => access.revoke().unwrap(),
                    "end" => access.end_conversation(),
                    op if op.starts_with("submit:") => {
                        let snapshot = if op == "submit:reply" {
                            pending.unwrap()
                        } else {
                            stamp
                        };
                        let focus = op == "submit:focus";
                        let _lease = if focus {
                            orders.share(snapshot, window).ok()
                        } else {
                            None
                        };
                        let action = if focus {
                            ActionKind::Shared(window)
                        } else {
                            ActionKind::Window(window)
                        };
                        let result = match orders.admit(snapshot.task_id, snapshot.epoch, action) {
                            Admission::Ended if snapshot.task_id != stamp.task_id => "denied:stale",
                            Admission::Ended => "denied:stopped",
                            Admission::Stale => "denied:stale",
                            Admission::Paused => "denied:paused",
                            Admission::Focus => "denied:focus",
                            Admission::Scope
                                if orders.source(snapshot, window.handle).is_some() =>
                            {
                                "denied:target"
                            }
                            Admission::Scope => "denied:scope",
                            Admission::Method => "denied:method",
                            Admission::Allowed if op.starts_with("submit:cloud") => {
                                let need = if op == "submit:cloudText" {
                                    Need::text(content)
                                } else {
                                    Need::image(content)
                                };
                                if ctx
                                    .during(async {
                                        access
                                            .authorized("example", vec![need])
                                            .and_then(|t| t.check())
                                    })
                                    .await
                                    .is_ok()
                                {
                                    "admitted"
                                } else {
                                    "denied:cloud"
                                }
                            }
                            Admission::Allowed => "admitted",
                        };
                        results.push(result);
                    }
                    other => panic!("unhandled command {other}"),
                }
            }
            assert_eq!(results, case.decisions, "{}", case.id);
            assert_eq!(
                results.iter().filter(|v| **v == "admitted").count(),
                case.admitted,
                "{}",
                case.id
            );
        }
    }
    #[tokio::test]
    async fn allow_all_never_persists_private_grants_and_respects_cloud_block() {
        use crate::confirm::ConfirmationMode::*;
        let (access, prompts) = fixture();
        prompts.set_mode(AllowAll);
        let needs = vec![
            Need::text(Source::Conversation),
            Need::audio(Source::Microphone),
            Need::image(Source::Screen),
            Need::text(Source::Document("private.txt".into())),
        ];
        let issued = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            access.authorize("service", needs.clone()),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(issued.check().is_ok());
        assert!(prompts.pending().is_none());
        assert!(access.authorized("service", needs.clone()).is_err());
        assert!(access.status().trusted.is_none());
        assert!(access.status().grants.is_empty());
        assert!(without_prompt(access.authorize("service", needs.clone()))
            .await
            .is_err());
        let win = Need::text(Source::Window(WindowSource {
            id: crate::work_order::WindowId {
                handle: 2,
                pid: 7,
                started: 77,
            },
            title: "A".into(),
            process: "demo.exe".into(),
            display: [0, 0, 20, 20],
        }));
        assert!(access.authorize("service", vec![win]).await.is_err());
        access.revoke().unwrap();
        assert!(issued.check().is_err());
        assert!(access.authorize("service", needs.clone()).await.is_err());
        prompts.set_mode(Minimum);
        access.forget_trust().unwrap();
        assert!(access.status().blocked);
        access.ask_again().unwrap();
        assert!(access.ticket("service", needs.clone(), true).is_err());
        assert!(access.authorized("service", needs).is_err());
    }

    #[tokio::test]
    async fn queued_work_cannot_acquire_a_new_local_origin_or_outlive_its_chat() {
        let (access, prompts) = fixture();
        prompts.set_mode(crate::confirm::ConfirmationMode::AllowAll);
        let orders = WorkOrders::new(EventBus::new(16));
        let local = orders.begin(Goal::new("local"), Scope::default());
        let ctx = OrderContext {
            orders: orders.clone(),
            stamp: orders.stamp(local).unwrap(),
        };
        let mut remote = Goal::new("remote");
        remote.unattended = true;
        let other = orders.begin(remote, Scope::default());
        let external = OrderContext {
            orders: orders.clone(),
            stamp: orders.stamp(other).unwrap(),
        };
        let job = external.during(async { access.conversation() }).await;
        assert!(!in_job(job, async { prompts.automatic() }).await);
        let job = ctx.during(async { access.conversation() }).await;
        assert!(in_job(job, async { prompts.automatic() }).await);
        let prior = ctx.during(async { access.conversation() }).await;
        access.end_conversation();
        assert!(in_job(
            prior,
            access.authorize("example", vec![Need::text(Source::Recording)])
        )
        .await
        .is_err());
        assert!(prompts.pending().is_none());
    }

    #[tokio::test]
    async fn passive_lookup_never_opens_a_question() {
        let (access, prompts) = fixture();
        let ask = access.authorize("test", vec![Need::text(Source::Memory)]);
        let result =
            tokio::time::timeout(std::time::Duration::from_millis(250), without_prompt(ask)).await;
        assert!(matches!(result, Ok(Err(_))));
        assert!(prompts.pending().is_none());
        assert_eq!(access.status().declined, 0);
    }

    fn fixture() -> (Disclosure, Arc<Confirmations>) {
        let bus = EventBus::new(64);
        let confirms = Confirmations::new(bus.clone(), StateHandle::new(bus));
        (Disclosure::new(confirms.clone()), confirms)
    }

    async fn approved(
        access: &Disclosure,
        prompts: &Confirmations,
        provider: &str,
        need: Need,
    ) -> Ticket {
        let yes = async {
            while prompts.pending().is_none() {
                tokio::task::yield_now().await;
            }
            let p = prompts.pending().unwrap();
            assert!(!p.allow_always);
            assert!(p.assessment.target.contains(provider));
            assert_eq!(p.tool, "cloud_disclosure");
            prompts
                .answer(p.id, Answer::Once, DecidedBy::Button)
                .unwrap();
        };
        let call = access.authorize(provider, vec![need]);
        let (ticket, _) = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            tokio::join!(call, yes)
        })
        .await
        .unwrap();
        ticket.unwrap()
    }

    #[tokio::test]
    async fn saved_chat_requires_a_local_click_and_is_still_exact_after_restart() {
        let db = Arc::new(crate::storage::Db::open_in_memory().unwrap());
        let open = |chat: &'static str, speech: &'static str| {
            let (access, prompts) = fixture();
            prompts.set_mode(crate::confirm::ConfirmationMode::Minimum);
            let access = access
                .with_trust_store(db.clone())
                .with_chat_routes(move || {
                    Some(ChatRoutes {
                        chat: chat.into(),
                        speech: Some(speech.into()),
                    })
                });
            (access, prompts)
        };
        let (access, prompts) = open("one", "voice");
        let chat = Need::text(Source::Conversation);
        for answer in [Answer::Once, Answer::Always] {
            let yes = async {
                while prompts.pending().is_none() {
                    tokio::task::yield_now().await;
                }
                let p = prompts.pending().unwrap();
                assert_eq!(p.tool, "chat_trust");
                assert!(p.allow_always && p.assessment.local_only());
                for by in [
                    DecidedBy::Chat,
                    DecidedBy::Voice,
                    DecidedBy::Telegram,
                    DecidedBy::Rule,
                ] {
                    assert!(prompts.answer(p.id, Answer::Always, by).is_err());
                }
                prompts.answer(p.id, answer, DecidedBy::Button).unwrap();
            };
            let (ticket, ()) = tokio::join!(access.authorize("one", vec![chat.clone()]), yes);
            let ticket = ticket.unwrap();
            access.end_conversation();
            assert!(ticket.check().is_err());
            assert_eq!(access.status().trusted.is_some(), answer == Answer::Always);
        }
        let (fresh, p) = open("one", "voice");
        assert!(without_prompt(fresh.authorize("one", vec![chat.clone()]))
            .await
            .is_err());
        let ticket = tokio::time::timeout(
            std::time::Duration::from_secs(1),
            fresh.authorize("one", vec![chat.clone()]),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(p.pending().is_none());
        assert!(fresh.status().trusted.is_some());
        assert!(fresh.status().grants.is_empty());
        assert!(fresh
            .authorized("voice", vec![Need::text(Source::Speech)])
            .is_ok());
        assert!(fresh
            .authorized("one", vec![Need::text(Source::Tool("settings_get".into()))])
            .is_ok());
        for need in [
            Need::image(Source::Conversation),
            Need::audio(Source::Microphone),
            Need::text(Source::Tool("list_windows".into())),
            Need::text(Source::Memory),
            Need::text(Source::Document("sample.txt".into())),
            Need::text(Source::Tool("messenger_send".into())),
        ] {
            assert!(fresh.authorized("one", vec![need]).is_err());
        }
        let (other, _) = open("two", "voice");
        other.restore_chat("two", std::slice::from_ref(&chat), 0);
        assert!(other.status().grants.is_empty());
        let (changed, _) = open("one", "different");
        changed.restore_chat("one", std::slice::from_ref(&chat), 0);
        for dest in ["voice", "different"] {
            assert!(changed
                .authorized(dest, vec![Need::text(Source::Speech)])
                .is_err());
        }
        let (strict, c) = open("one", "voice");
        c.set_mode(crate::confirm::ConfirmationMode::StepByStep);
        approved(&strict, &c, "one", chat.clone()).await;
        assert!(strict.status().trusted.is_none());
        assert_eq!(strict.status().grants.len(), 1);
        fresh.revoke().unwrap();
        assert!(ticket.check().is_err());
        assert!(fresh.status().blocked && fresh.status().trusted.is_none());
        let (reopened, _) = open("one", "voice");
        assert!(reopened.status().trusted.is_none());
    }

    #[tokio::test]
    async fn changing_destinations_or_revoking_an_open_offer_cannot_save_trust() {
        let db = Arc::new(crate::storage::Db::open_in_memory().unwrap());
        let (access, prompts) = fixture();
        prompts.set_mode(crate::confirm::ConfirmationMode::Minimum);
        let destination = Arc::new(Mutex::new("voice-one"));
        let voice = destination.clone();
        let access = access
            .with_trust_store(db.clone())
            .with_chat_routes(move || {
                Some(ChatRoutes {
                    chat: "one".into(),
                    speech: Some(voice.lock().to_string()),
                })
            });
        for revoke in [false, true] {
            let change = async {
                while prompts.pending().is_none() {
                    tokio::task::yield_now().await;
                }
                let p = prompts.pending().unwrap();
                assert!(p.allow_always);
                if revoke {
                    access.forget_trust().unwrap();
                } else {
                    *destination.lock() = "voice-two";
                    prompts
                        .answer(p.id, Answer::Always, DecidedBy::Button)
                        .unwrap();
                }
            };
            let (ticket, ()) = tokio::join!(
                access.authorize("one", vec![Need::text(Source::Conversation)]),
                change
            );
            assert!(ticket.is_err());
            assert!(prompts.pending().is_none());
            assert!(access.status().grants.is_empty());
            assert!(access.status().trusted.is_none());
            assert!(fixture()
                .0
                .with_trust_store(db.clone())
                .status()
                .trusted
                .is_none());
        }
    }

    #[tokio::test]
    async fn explicit_check_in_minimum_mode_cannot_grant_chat_or_change_cloud_access() {
        use crate::confirm::ConfirmationMode;
        let (access, prompts) = fixture();
        prompts.set_mode(ConfirmationMode::Minimum);
        let manual = access.for_connection_check();
        let test = vec![Need::text(Source::Test)];
        let text = vec![Need::text(Source::Conversation)];
        let image = vec![Need::image(Source::Screen)];
        assert!(access.ticket("service", test.clone(), true).is_err());
        let ticket = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            manual.authorize("service", test.clone()),
        )
        .await
        .unwrap()
        .unwrap();
        ticket.check().unwrap();
        assert!(prompts.pending().is_none());
        assert!(access.status().trusted.is_none());
        assert!(access.authorized("service", test.clone()).is_err());
        assert!(manual.ticket("service", text, true).is_err());
        assert!(manual.ticket("service", image, true).is_err());
        let mixed = vec![
            Need::text(Source::Test),
            Need::text(Source::Document("test.txt".into())),
        ];
        assert!(manual.ticket("service", mixed, true).is_err());
        assert!(
            in_job(None, async { manual.ticket("service", test.clone(), true) })
                .await
                .is_err()
        );
        access.revoke().unwrap();
        assert!(ticket.check().is_err());
        assert!(manual.authorize("service", test.clone()).await.is_err());
        access.ask_again().unwrap();
        prompts.set_mode(ConfirmationMode::StepByStep);
        assert!(manual.ticket("service", test, true).is_err());
        approved(&manual, &prompts, "service", Need::text(Source::Test)).await;
    }

    #[tokio::test]
    async fn simple_chat_names_all_destinations_and_grants_only_those_text_sources() {
        let (access, prompts) = fixture();
        prompts.set_mode(crate::confirm::ConfirmationMode::Minimum);
        let access = access.with_chat_routes(|| {
            Some(ChatRoutes {
                chat: "chat.example".into(),
                speech: Some("voice.example".into()),
            })
        });
        let question = async {
            while prompts.pending().is_none() {
                tokio::task::yield_now().await;
            }
            let p = prompts.pending().unwrap();
            assert!(p.assessment.target.contains("chat.example"));
            assert!(p.assessment.target.contains("voice.example"));
            assert!(!p.allow_always);
            prompts
                .answer(p.id, Answer::Once, DecidedBy::Button)
                .unwrap();
        };
        let chat = Need::text(Source::Conversation);
        let (ticket, _) = tokio::join!(
            access.authorize("chat.example", vec![chat.clone()]),
            question
        );
        let ticket = ticket.unwrap();
        assert!(access
            .authorized("chat.example", vec![Need::text(Source::ActionStatus)])
            .is_ok());
        for name in ["get_time", "settings_get"] {
            access
                .authorized("chat.example", vec![Need::text(Source::Tool(name.into()))])
                .unwrap()
                .check()
                .unwrap();
        }
        let speech = Need::text(Source::Speech);
        access
            .authorized("voice.example", vec![speech.clone()])
            .unwrap()
            .check()
            .unwrap();
        for other in [
            Need::image(Source::Conversation),
            Need::text(Source::Tool("list_windows".into())),
            Need::text(Source::Tool("clipboard".into())),
            Need::text(Source::Tool("messenger_send".into())),
            Need::text(Source::Document("personal.txt".into())),
            Need::audio(Source::Microphone),
            speech,
        ] {
            assert!(access.authorized("chat.example", vec![other]).is_err());
        }
        assert!(access
            .authorized("voice.example", vec![chat.clone()])
            .is_err());
        assert!(access
            .authorized("new.example", vec![chat.clone()])
            .is_err());
        access.end_conversation();
        assert!(ticket.check().is_err());
        assert!(access.status().grants.is_empty());
        prompts.set_mode(crate::confirm::ConfirmationMode::StepByStep);
        approved(&access, &prompts, "chat.example", chat).await;
        assert_eq!(access.status().grants.len(), 1);
    }

    #[tokio::test]
    async fn simple_chat_never_launders_a_rejected_speech_request() {
        let (access, prompts) = fixture();
        prompts.set_mode(crate::confirm::ConfirmationMode::Minimum);
        let access = access.with_chat_routes(|| {
            Some(ChatRoutes {
                chat: "one".into(),
                speech: Some("two".into()),
            })
        });
        let speech = Need::text(Source::Speech);
        let no = async {
            while prompts.pending().is_none() {
                tokio::task::yield_now().await;
            }
            prompts
                .answer(
                    prompts.pending().unwrap().id,
                    Answer::Deny,
                    DecidedBy::Button,
                )
                .unwrap();
        };
        let (denied, _) = tokio::join!(access.authorize("two", vec![speech.clone()]), no);
        assert!(denied.is_err());
        approved(&access, &prompts, "one", Need::text(Source::Conversation)).await;
        assert!(access.authorized("two", vec![speech.clone()]).is_err());
        assert!(access.authorize("two", vec![speech]).await.is_err());
        assert_eq!(access.status().declined, 1);
        access.revoke().unwrap();
        assert!(access.status().blocked);
        assert!(access
            .authorize("one", vec![Need::text(Source::Conversation)])
            .await
            .is_err());
    }

    #[tokio::test]
    async fn document_receipt_is_checked_before_retry_and_after_model_output() {
        use crate::{
            document_scope::{DocumentPick, DocumentProof, DocumentScope},
            work_order::{Goal, OrderContext, Scope, WorkOrders},
        };
        let orders = WorkOrders::new(crate::EventBus::new(32));
        let id = orders.begin(Goal::new("Проверь документы"), Scope::default());
        let ctx = OrderContext {
            stamp: orders.stamp(id).unwrap(),
            orders,
        };
        let ok = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let check = ok.clone();
        let scope = DocumentScope::select(
            ctx.clone(),
            vec![DocumentPick::file(std::env::temp_dir().join("Отчёт.txt"))],
        )
        .unwrap();
        let proof = DocumentProof::new(&scope, "Отчёт".into(), "version1".into(), move || {
            check.load(Ordering::SeqCst)
        });
        let (access, prompts) = fixture();
        ctx.during(async {
            let ticket = approved(
                &access,
                &prompts,
                "example.test",
                Need::text(Source::Verified(proof)),
            )
            .await;
            assert!(ticket.check().is_ok());
            let result = ticket
                .guard(async {
                    ok.store(false, Ordering::SeqCst);
                    "ответ на старую версию"
                })
                .await;
            assert!(result.is_err());
            assert!(ticket.check().is_err());
            ok.store(true, Ordering::SeqCst);
            assert!(ticket.check().is_ok());
            scope.revoke();
            assert!(ticket.check().is_err());
        })
        .await;
    }

    #[tokio::test]
    async fn voice_dialog_ends_before_the_next_session_even_on_silence() {
        let (access, prompts) = fixture();
        let dialog = VoiceDialog::default();
        let voice = Need::audio(Source::Microphone);
        let provider = "Speech · https://example.test";
        let first = dialog.begin();
        let permission = approved(&access, &prompts, provider, voice.clone()).await;
        assert!(dialog.is_current(first));
        assert!(dialog.answered(first));
        dialog.close_after_reply(first, false, &access);
        assert!(
            permission.check().is_ok(),
            "a confirmation is not the end of the reply"
        );
        dialog.close_after_reply(first, true, &access);
        assert!(permission.check().is_err());
        assert!(!dialog.is_current(first));
        assert!(access.authorized(provider, vec![voice.clone()]).is_err());
        let fresh = dialog.begin();
        assert!(dialog.is_current(fresh));
        assert!(!dialog.is_current(first));
        let live = approved(&access, &prompts, provider, voice).await;
        dialog.finish_if_current(first, &access);
        assert!(live.check().is_ok());
        dialog.finish_if_current(fresh, &access);
        assert!(live.check().is_err());
    }

    #[tokio::test]
    async fn revoked_grant_blocks_queued_request() {
        let (access, prompts) = fixture();
        let text = Need::text(Source::Document("Отчёт".into()));
        let provider = "OpenAI · https://example.test";
        let first = approved(&access, &prompts, provider, text.clone()).await;
        let queued = access
            .authorize(provider, vec![text.clone()])
            .await
            .unwrap();
        let received = AtomicUsize::new(0);
        let send = |ticket: &Ticket| {
            ticket.check()?;
            received.fetch_add(1, Ordering::SeqCst);
            Ok::<_, String>(())
        };
        send(&first).unwrap();
        for need in [
            Need::image(Source::Document("Отчёт".into())),
            Need::audio(Source::Microphone),
            Need::text(Source::Code("main.rs".into())),
            Need::text(Source::Document("Другой отчёт".into())),
        ] {
            assert!(access.authorized(provider, vec![need]).is_err());
        }
        assert!(access
            .authorized("Другой провайдер", vec![text.clone()])
            .is_err());
        access.revoke().unwrap();
        assert!(send(&queued).is_err() && send(&first).is_err());
        assert!(access.authorize(provider, vec![text]).await.is_err());
        assert_eq!(received.load(Ordering::SeqCst), 1);
        assert!(prompts.pending().is_none());
        assert!(access.status().grants.is_empty());
    }

    #[tokio::test]
    async fn window_grants_and_conversation_grants_have_different_lifetimes() {
        let (access, prompts) = fixture();
        let orders = WorkOrders::new(EventBus::new(16));
        let start = || {
            let id = orders.begin(Goal::new("сравнить"), Scope::default());
            OrderContext {
                orders: orders.clone(),
                stamp: orders.stamp(id).unwrap(),
            }
        };
        let a = start();
        let source = WindowSource {
            id: crate::work_order::WindowId {
                handle: 1,
                pid: 2,
                started: 3,
            },
            process: "edit.exe".into(),
            title: "Отчёт".into(),
            display: [0, 0, 1920, 1080],
        };
        let need = Need::text(Source::Window(source.clone()));
        assert!(orders.allow_source(a.stamp, source.clone()));
        let ticket = a
            .during(approved(&access, &prompts, "example.test", need.clone()))
            .await;
        ticket.check().unwrap();
        let other = WindowSource {
            title: "Закрытый документ".into(),
            ..source.clone()
        };
        orders.set_probe(Arc::new(move |_| Some(other.clone())));
        assert!(
            ticket.check().is_err(),
            "window changed while waiting for the user"
        );
        let original = source.clone();
        orders.set_probe(Arc::new(move |_| Some(original.clone())));
        assert!(orders.cancel_order(a.stamp.task_id));
        assert!(ticket.check().is_err());
        let b = start();
        b.during(async {
            assert!(access
                .authorized("example.test", vec![need.clone()])
                .is_err());
            assert!(orders.allow_source(b.stamp, source));
            let ticket = access
                .authorized("example.test", vec![need.clone()])
                .unwrap();
            ticket.check().unwrap();
            access.end_conversation();
            assert!(ticket.check().is_err());
            assert!(access.authorized("example.test", vec![need]).is_err());
        })
        .await;
    }

    #[tokio::test]
    async fn revocation_dismisses_a_pending_question_and_prevents_late_consent() {
        let (access, prompts) = fixture();
        let ask = access.authorize("test", vec![Need::text(Source::Conversation)]);
        let interrupt = async {
            while prompts.pending().is_none() {
                tokio::task::yield_now().await;
            }
            let id = prompts.pending().unwrap().id;
            access.revoke().unwrap();
            id
        };
        let (result, id) = tokio::join!(ask, interrupt);
        assert!(result.is_err() && prompts.pending().is_none());
        assert!(prompts.answer(id, Answer::Once, DecidedBy::Button).is_err());
        assert!(access.status().grants.is_empty());
    }
}
