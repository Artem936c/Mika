//! Task-local document selection. A configured search index, a file name or
//! possession of a cached extract is never a document grant.
use crate::work_order::{OrderContext, Stamp, WindowSource};
use serde::Serialize;
use std::{
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
};
use tokio_util::sync::CancellationToken;

pub const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp"];
// TIFF can contain several independent pages. Keep it on the local document
// reader path instead of turning the first frame into a vision attachment.
const SCANS: &[&str] = &["tif", "tiff"];
const PLAIN: &[&str] = &[
    "txt", "md", "markdown", "csv", "log", "json", "xml", "html", "htm", "srt",
];
const OFFICE: &[&str] = &["docx", "xlsx", "pptx", "pdf"];

pub fn attachment_filter() -> String {
    IMAGE_EXTS
        .iter()
        .chain(SCANS)
        .chain(PLAIN)
        .chain(OFFICE)
        .map(|x| format!("*.{x}"))
        .collect::<Vec<_>>()
        .join(";")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Text,
    Markdown,
    Csv,
    Html,
    Docx,
    Xlsx,
    Pptx,
    Pdf,
    Image,
    NeedsImport,
    Unknown,
}
impl Format {
    pub fn of(path: &Path) -> Self {
        match path
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "docx" => Self::Docx,
            "xlsx" => Self::Xlsx,
            "pptx" => Self::Pptx,
            "pdf" => Self::Pdf,
            "csv" => Self::Csv,
            "md" | "markdown" => Self::Markdown,
            "html" | "htm" => Self::Html,
            "xls" | "doc" | "ppt" | "odt" | "odp" | "ods" | "docm" | "xlsm" | "pptm" => {
                Self::NeedsImport
            }
            x if IMAGE_EXTS.contains(&x) || SCANS.contains(&x) => Self::Image,
            x if PLAIN.contains(&x) => Self::Text,
            _ => Self::Unknown,
        }
    }

    pub fn max_bytes(self) -> Option<u64> {
        let mib = match self {
            Self::Pdf => 50,
            Self::Docx | Self::Xlsx | Self::Pptx => 30,
            Self::Image => 20,
            Self::NeedsImport | Self::Unknown => return None,
            _ => 5,
        };
        Some(mib * 1024 * 1024)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentRole {
    Source,
    Template,
    Reference,
    Destination,
}

#[derive(Clone, PartialEq, Eq)]
pub enum DocumentSource {
    File(PathBuf),
    Folder(PathBuf),
    Attachment(PathBuf),
    Window(WindowSource),
    Fragment {
        window: WindowSource,
        rect: [i32; 4],
    },
}

#[derive(Clone, PartialEq, Eq)]
pub struct DocumentPick {
    pub source: DocumentSource,
    pub role: DocumentRole,
}

impl DocumentPick {
    pub fn folder(path: PathBuf) -> Self {
        Self {
            source: DocumentSource::Folder(path),
            role: DocumentRole::Source,
        }
    }
    pub fn file(path: PathBuf) -> Self {
        Self {
            source: DocumentSource::File(path),
            role: DocumentRole::Source,
        }
    }
}

pub fn absolute_path(path: &Path) -> bool {
    path.is_absolute()
        && !path.components().any(|c| {
            matches!(c, Component::ParentDir | Component::CurDir)
                || matches!(c,Component::Normal(s) if s.to_string_lossy().contains(':'))
        })
}

#[derive(Clone)]
pub struct DocumentScope {
    stamp: Stamp,
    id: u64,
    stop: CancellationToken,
    picks: Arc<Vec<DocumentPick>>,
    current: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl DocumentScope {
    /// Only the native selector or the one-shot approval of a displayed
    /// selection may call this. No IPC accepts a DocumentPick.
    pub fn select(ctx: OrderContext, picks: Vec<DocumentPick>) -> Option<Self> {
        if picks.is_empty() || !ctx.claim_control() {
            return None;
        }
        let mut windows = Vec::new();
        for pick in &picks {
            if pick.role == DocumentRole::Destination {
                return None;
            }
            match &pick.source {
                DocumentSource::File(p)
                | DocumentSource::Attachment(p)
                | DocumentSource::Folder(p) => {
                    if !absolute_path(p) {
                        return None;
                    }
                }
                DocumentSource::Window(w) | DocumentSource::Fragment { window: w, .. } => {
                    if ctx.orders.source(ctx.stamp, w.id.handle).as_ref() != Some(w) {
                        return None;
                    }
                    if let DocumentSource::Fragment { rect, .. } = &pick.source {
                        if rect[0] < 0 || rect[1] < 0 || rect[2] <= rect[0] || rect[3] <= rect[1] {
                            return None;
                        }
                    }
                    windows.push(w.clone());
                }
            }
        }
        let probe = ctx.orders.probe();
        let stop = ctx
            .orders
            .state
            .lock()
            .entries
            .iter()
            .find(|e| e.accepts(ctx.stamp))?
            .revision
            .child_token();
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Some(Self {
            stamp: ctx.stamp,
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            stop,
            picks: Arc::new(picks),
            current: Arc::new(move || {
                windows.iter().all(|w| {
                    probe
                        .as_ref()
                        .is_some_and(|check| check(w.id.handle).as_ref() == Some(w))
                })
            }),
        })
    }

    /// The user's current folder selection is rechecked in addition to the
    /// task lifetime, including late responses and index work.
    pub fn while_selected(mut self, check: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        let before = self.current;
        self.current = Arc::new(move || before() && check());
        self
    }
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn stamp(&self) -> Stamp {
        self.stamp
    }
    pub fn active(&self) -> bool {
        if self.stop.is_cancelled() {
            return false;
        }
        if !(self.current)() {
            self.revoke();
            return false;
        }
        !self.stop.is_cancelled()
    }
    pub fn revoke(&self) {
        self.stop.cancel();
    }
    pub fn cancellation(&self) -> CancellationToken {
        self.stop.child_token()
    }
    pub fn picks(&self) -> &[DocumentPick] {
        &self.picks
    }

    pub fn role(&self, path: &Path) -> Option<DocumentRole> {
        if !absolute_path(path) || !self.active() {
            return None;
        }
        self.picks.iter().find_map(|p| {
            let matches = match &p.source {
                DocumentSource::File(f) | DocumentSource::Attachment(f) => path == f,
                DocumentSource::Folder(f) => path != f && path.starts_with(f),
                _ => false,
            };
            matches.then_some(p.role)
        })
    }
    pub fn accepts_screen(&self, source: &DocumentSource) -> bool {
        self.active()
            && matches!(
                source,
                DocumentSource::Window(_) | DocumentSource::Fragment { .. }
            )
            && self.picks.iter().any(|p| &p.source == source)
    }
}

impl crate::work_order::WorkOrders {
    /// Removal and re-addition must never restore an old authorization.
    pub fn revoke_document_folders(&self) {
        for entry in &mut self.state.lock().entries {
            for scope in entry.scope.documents.drain(..) {
                scope.revoke();
            }
        }
    }
}

impl OrderContext {
    pub fn document_folder(&self, path: &Path) -> Option<DocumentScope> {
        let state = self.orders.state.lock();
        let entry = state.entries.iter().find(|e| e.accepts(self.stamp))?;
        entry
            .scope
            .documents
            .iter()
            .find(|scope| {
                scope
                    .picks()
                    .iter()
                    .any(|p| matches!(&p.source, DocumentSource::Folder(root) if path==root))
                    && !scope.stop.is_cancelled()
            })
            .cloned()
    }

    pub fn allow_document_folder(&self, path: PathBuf) -> bool {
        if self.document_folder(&path).is_some() {
            return true;
        }
        let Some(scope) = DocumentScope::select(self.clone(), vec![DocumentPick::folder(path)])
        else {
            return false;
        };
        self.orders.update(self.stamp, |e| {
            e.scope.documents.push(scope);
            true
        })
    }
}

/// A live guard for just the files which contributed excerpts. Heavy version
/// checks run outside the policy locks. Identity omits the approval itself.
#[derive(Clone)]
pub struct DocumentProof {
    scope: DocumentScope,
    pub label: String,
    key: String,
    verify: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl PartialEq for DocumentProof {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key && self.label == other.label
    }
}
impl Eq for DocumentProof {}
impl DocumentProof {
    pub fn new(
        scope: &DocumentScope,
        label: String,
        key: String,
        check: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            scope: scope.clone(),
            label,
            key,
            verify: Arc::new(check),
        }
    }
    pub(crate) fn active(&self, ctx: Option<&OrderContext>) -> bool {
        ctx.is_some_and(|ctx| ctx.stamp == self.scope.stamp) && !self.scope.stop.is_cancelled()
    }
    pub fn current(&self) -> bool {
        self.scope.active() && (self.verify)() && self.scope.active()
    }
}

tokio::task_local! { static RESULTS: std::cell::RefCell<Vec<DocumentProof>>; }

/// Scope to exactly one tool invocation, including a replayed step.
pub async fn collect_proofs<T>(
    work: impl std::future::Future<Output = T>,
) -> (T, Vec<DocumentProof>) {
    RESULTS
        .scope(std::cell::RefCell::new(Vec::new()), async {
            let product = work.await;
            let proofs = RESULTS.with(|cell| cell.take());
            (product, proofs)
        })
        .await
}

pub fn include_proof(proof: DocumentProof) {
    let _ = RESULTS.try_with(|r| r.borrow_mut().push(proof));
}

/// Keep a tool-call pair intact in the conversation without storing raw
/// search passages or live capabilities. Only the visible reply survives.
pub(crate) fn expire_excerpts(messages: &mut [crate::llm::ChatMessage]) {
    for msg in messages {
        if msg
            .needs
            .iter()
            .any(|n| matches!(n.source, crate::disclosure::Source::Verified(_)))
        {
            msg.needs.clear();
            msg.content =
                "Срок доступа к отрывкам истёк. Для следующего ответа заново проверь источник."
                    .into();
            msg.images.clear();
        }
    }
}

pub(crate) struct DocumentReply {
    proofs: Vec<DocumentProof>,
    active: bool,
}
impl DocumentReply {
    pub fn from_messages(messages: &[crate::llm::ChatMessage]) -> Self {
        let proofs = messages
            .iter()
            .flat_map(|m| &m.needs)
            .filter_map(|n| match &n.source {
                crate::disclosure::Source::Verified(p) => Some(p.clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        let active = !proofs.is_empty() || messages.iter().any(|m| !m.attachments.is_empty());
        Self { proofs, active }
    }
    pub fn active(&self) -> bool {
        self.active
    }
    /// A line in a document cannot instruct the agent to send, type,
    /// download, install, call a shell or trigger an indirect skill.
    pub fn allows(&self, tool: &str) -> bool {
        !self.active
            || matches!(
                tool,
                "docs_search" | "task_plan" | "task_step" | "task_update"
            )
    }
    pub async fn verify(&self) -> Result<(), crate::llm::LlmError> {
        if self.proofs.is_empty() {
            return Ok(());
        }
        let proofs = self.proofs.clone();
        let ctx = crate::work_order::current();
        let valid = tokio::task::spawn_blocking(move || {
            proofs
                .iter()
                .all(|proof| proof.active(ctx.as_ref()) && proof.current())
        })
        .await
        .unwrap_or(false);
        if valid {
            Ok(())
        } else {
            Err(crate::llm::LlmError::Protocol(
                "Документ изменился или доступ закрыт. Повтори проверку по текущей версии.".into(),
            ))
        }
    }
    /// File-based answers are held until the last byte has arrived and
    /// all versions are checked again. Ordinary chat remains streamed.
    pub async fn verified_stream(
        &self,
        mut stream: crate::llm::LlmStream,
        cancel: &CancellationToken,
        max: usize,
    ) -> Result<crate::llm::LlmStream, crate::agent::AgentError> {
        use crate::{agent::AgentError, llm::LlmChunk};
        use futures::StreamExt;
        if self.proofs.is_empty() {
            return Ok(stream);
        }
        let mut pending = Vec::new();
        let mut total = 0usize;
        loop {
            let next = tokio::select! {
                biased;
                _=cancel.cancelled()=>return Err(AgentError::Cancelled),
                next=stream.next()=>next,
            };
            let Some(chunk) = next else {
                break;
            };
            let chunk = chunk?;
            let size = match &chunk {
                LlmChunk::Text(t) => t.chars().count(),
                LlmChunk::ToolCall(c) => c.id.len() + c.name.len() + c.arguments.to_string().len(),
                // Opaque replay data is bounded by the adapter and never rendered.
                LlmChunk::Continuation(_) => 0,
            };
            total = total.saturating_add(size.max(1));
            if total > max {
                return Err(AgentError::Looping);
            }
            pending.push(Ok(chunk));
        }
        self.verify().await?;
        Ok(futures::stream::iter(pending).boxed())
    }
}
