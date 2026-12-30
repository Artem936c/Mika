//! Keep the native picker, excerpts, replacement and save in one local task.
//! The webview has no path-based open, overwrite or grant operation.
use crate::{app::Ctx, file_dialog, strings::tr};
use mika_core::flow::{Library, MonthlyRun, Version};
use mika_core::work_order::{current, Phase};
use mika_tools::{
    csv_document::{Dialect, Guess, Schema},
    document_anchor::{Matches, Passage},
    document_import::Capabilities,
    papers::{BundleSaved, BundleView, Choice, Revision, Table, WordPreview},
    papers::{ComparedCopy, Comparison, Desk, Error, ImportPreview, Saved, View},
    papers::{PdfRequest, PdfView, RedactRequest, RedactView, ScanRequest, ScanView},
    text_document::{Charset, Detection, Document},
    word_document::{Section, WordPatch},
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::{Emitter, WebviewWindow};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
type Result<T> = std::result::Result<T, Error>;

#[derive(Default, Clone)]
pub struct Host {
    task: Arc<Mutex<Option<Arc<Task>>>>,
    pub(crate) editor: crate::document_editor::Host,
}
struct Task {
    run: Option<MonthlyRun>,
    token: u64,
    stop: CancellationToken,
    done: CancellationToken,
    touched: Mutex<Instant>,
    desk: Mutex<Option<Desk>>,
}
struct Guard(Host, Arc<Task>);
impl Drop for Guard {
    fn drop(&mut self) {
        self.1.stop.cancel();
        let mut active = self.0.task.lock();
        if active.as_ref().is_some_and(|t| Arc::ptr_eq(t, &self.1)) {
            *active = None
        }
    }
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    History {
        messages: bool,
    },
    VerifyOutput {
        attempt: u64,
    },
    Start,
    BeginCommand {
        version: Version,
        period: String,
    },
    End,
    Keep,
    Attest {
        ticket: Option<u64>,
    },
    Refresh,
    Finish,
    Search {
        query: String,
    },
    Read {
        file: usize,
        piece: usize,
        query: String,
    },
    Inspect {
        template: usize,
        month: String,
    },
    Replace {
        file: usize,
    },
    Cell {
        file: usize,
        address: String,
    },
    SaveSheet,
    StageBundle {
        templates: bool,
    },
    CorrectBundle {
        ticket: u64,
    },
    OpenResult {
        ticket: u64,
        kind: mika_core::document_bundle::Format,
    },
    CommitBundle {
        ticket: u64,
        another: bool,
    },
    CsvGuess {
        file: usize,
    },
    CsvSample {
        file: usize,
        dialect: Dialect,
    },
    CsvReview {
        file: usize,
        dialect: Dialect,
        schema: Schema,
    },
    TextGuess {
        file: usize,
    },
    TextView {
        file: usize,
        charset: Charset,
    },
    TextContent {
        file: usize,
        charset: Charset,
        start: usize,
    },
    TextChange {
        file: usize,
        charset: Charset,
        start: usize,
        replacement: String,
    },
    Minutes {
        file: usize,
        charset: Charset,
        title: String,
        choices: Vec<Choice>,
    },
    Compare {
        base: usize,
        other: usize,
    },
    CompareCopy {
        review: u64,
        take: Vec<usize>,
    },
    WordSections {
        file: usize,
    },
    WordChange {
        file: usize,
        patch: WordPatch,
    },
    Scan {
        scan: ScanRequest,
    },
    Pdf {
        pdf: PdfRequest,
    },
    Redact {
        redact: RedactRequest,
    },
    LegacyStatus {
        file: usize,
    },
    LegacyCopy {
        file: usize,
        pdf: bool,
    },
    SaveCopy {
        ticket: u64,
    },
    Discard,
}
#[derive(Serialize)]
#[serde(untagged)]
pub enum ResultView {
    History {
        rows: Vec<mika_core::recovery::SavedRun>,
        messages: u32,
    },
    Ok(bool),
    Desk(View),
    Command {
        desk: Box<View>,
        run: Box<MonthlyRun>,
    },
    Search(Matches),
    Quote(Passage),
    Saved(Saved),
    Bundle(Box<BundleView>),
    Published(BundleSaved),
    Guess(Guess),
    Detection(Detection),
    Table(Table),
    Document(Document),
    Content(String),
    Revision(Revision),
    Word(WordPreview),
    Comparison(Comparison),
    ComparedCopy(ComparedCopy),
    Sections(Vec<Section>),
    Scan(Box<ScanView>),
    Pdf(Box<PdfView>),
    Redact(Box<RedactView>),
    LegacyStatus(Capabilities),
    LegacyCopy(Box<ImportPreview>),
}
fn allowed(ctx: &Ctx) -> bool {
    let config = ctx.config.lock();
    !config.voice.on_call
        && !config.tools.disabled_groups.iter().any(|g| g == "files")
        && ctx.session.orders.control_available()
}
impl Host {
    /// Handle exact read-only shortcuts before opening another turn, which
    /// would revoke the source selection. Never include raw text or values.
    pub fn prompt(&self, ctx: &Ctx, text: &str) -> bool {
        if ctx.session.confirms.pending().is_some() || !allowed(ctx) {
            return false;
        }
        let token = self
            .task
            .lock()
            .as_ref()
            .filter(|task| !task.done.is_cancelled() && !task.stop.is_cancelled())
            .map(|task| task.token);
        let command = {
            let c = ctx.config.lock();
            mika_core::document_prompt::interpret(
                text,
                &[&c.assistant.name, &c.assistant.wake_phrase],
                token.is_some(),
            )
        };
        let Some(prompt) = command else { return false };
        if let Some(app) = ctx.app.get() {
            let _ = app.emit_to(
                "island",
                crate::tray::UI_CHANNEL,
                serde_json::json!({"action":"report_prompt","prompt":prompt,"token":token}),
            );
        }
        true
    }
    // Both entry points acquire the file desk lock before the editor
    // lock. Do not release it between the idle check and the new claim.
    pub(crate) fn with_free_desk<R>(&self, claim: impl FnOnce() -> R) -> Option<R> {
        let active = self.task.lock();
        if active
            .as_ref()
            .is_some_and(|t| !t.stop.is_cancelled() && !t.done.is_cancelled())
        {
            return None;
        }
        Some(claim())
    }
    pub fn stop(&self) {
        let mut active = self.task.lock();
        self.editor.stop();
        if let Some(t) = active.take() {
            t.stop.cancel()
        }
    }
    fn claim(&self, token: u64, stop: CancellationToken, run: Option<MonthlyRun>) -> Result<Guard> {
        let mut active = self.task.lock();
        if self.editor.active() {
            return Err(Error::Busy);
        }
        if active
            .as_ref()
            .is_some_and(|t| !t.stop.is_cancelled() && !t.done.is_cancelled())
            || token == 0
        {
            return Err(Error::Busy);
        }
        let task = Arc::new(Task {
            token,
            run,
            stop,
            done: CancellationToken::new(),
            touched: Mutex::new(Instant::now()),
            desk: Mutex::new(None),
        });
        *active = Some(task.clone());
        Ok(Guard(self.clone(), task))
    }
    async fn verify(ctx: Arc<Ctx>, owner: isize, token: u64, attempt: u64) -> Result<ResultView> {
        let permit = ctx.session.orders.queue_local();
        let guard = ctx.papers.claim(token, permit.cancel_handle(), None)?;
        let work = ctx.clone();
        let task = guard.1.clone();
        let matched = permit
            .run(&tr("paper.recovery.check"), async move {
                let order = current().ok_or(Error::Stopped)?;
                tokio::task::spawn_blocking(move || {
                    let live = || order.is_live() && task.current(&work) && allowed(&work);
                    if !live() {
                        return Err(Error::Stopped);
                    }
                    let picked =
                        mika_tools::win::pick_report_folder(owner, tr("paper.recovery.pick"))
                            .map_err(|_| Error::Destination)?
                            .ok_or(Error::Cancelled)?;
                    let same = mika_tools::papers::verify_output(&work.db, attempt, &picked, live)?;
                    if !live() {
                        return Err(Error::Stopped);
                    }
                    Ok(same)
                })
                .await
                .map_err(|_| Error::Stopped)?
            })
            .await
            .ok_or(Error::Stopped)??;
        if !guard.1.current(&ctx) || !allowed(&ctx) {
            return Err(Error::Stopped);
        }
        Ok(ResultView::Ok(matched))
    }
    async fn begin(
        ctx: Arc<Ctx>,
        owner: isize,
        token: u64,
        start: Option<(Version, String)>,
    ) -> Result<ResultView> {
        let permit = ctx.session.orders.queue_local();
        let run = if let Some((version, period)) = start {
            let db = ctx.db.clone();
            let command = tokio::task::spawn_blocking(move || {
                MonthlyRun::prepare(&Library::new(&db), version, &period)
            })
            .await
            .map_err(|_| Error::Stale)?
            .ok_or(Error::Stale)?;
            if !permit.is_current() || !allowed(&ctx) {
                return Err(Error::Stopped);
            }
            Some(command)
        } else {
            None
        };
        let guard = ctx.papers.claim(token, permit.cancel_handle(), run)?;
        let (tx, rx) = oneshot::channel();
        tauri::async_runtime::spawn(async move {
            let task = guard.1.clone();
            let mut sender = Some(tx);
            let title = task
                .run
                .as_ref()
                .map(|r| r.name.clone())
                .unwrap_or_else(|| tr("paper.title"));
            let outcome = permit
                .run(&title, task.review(&ctx, owner, &mut sender))
                .await;
            drop(guard);
            if let Some(sender) = sender {
                let _ = sender.send(Err(outcome.and_then(|r| r.err()).unwrap_or(Error::Stopped)));
            }
        });
        rx.await.map_err(|_| Error::Stopped)?
    }
}

impl Task {
    async fn review(
        &self,
        ctx: &Arc<Ctx>,
        owner: isize,
        sender: &mut Option<oneshot::Sender<Result<ResultView>>>,
    ) -> Result<()> {
        let order = current().ok_or(Error::Stopped)?;
        let cancel = self.stop.clone();
        let picker = order.clone();
        let command = self.run.clone();
        let work = ctx.clone();
        let desk = tokio::task::spawn_blocking(move || {
            if !picker.is_live() || cancel.is_cancelled() || !allowed(&work) {
                return Err(Error::Stopped);
            }
            if let Some(run) = command {
                return Desk::start_monthly(picker, cancel, &Library::new(&work.db), &run, || {
                    let selected = file_dialog::pick_open_many(
                        owner,
                        &tr("paper.report"),
                        &[(&tr("paper.book"), "*.xlsx")],
                    )
                    .map_err(|_| Error::Selection)?;
                    if !allowed(&work) {
                        return Err(Error::Stopped);
                    }
                    Ok(selected)
                });
            }
            let paths = file_dialog::pick_for_desk(owner, &tr("paper.title"))
                .map_err(|_| Error::Selection)?;
            if !allowed(&work) {
                return Err(Error::Stopped);
            }
            Desk::start(picker, paths, cancel)
        })
        .await
        .map_err(|_| Error::Stopped)??;
        if !allowed(ctx) || !self.current(ctx) || !desk.live() {
            return Err(Error::Stopped);
        }
        let view = desk.state()?;
        *self.touched.lock() = Instant::now();
        *self.desk.lock() = Some(desk);
        order.progress(Phase::Doing);
        let answer = if let Some(r) = &self.run {
            ResultView::Command {
                desk: Box::new(view),
                run: Box::new(r.clone()),
            }
        } else {
            ResultView::Desk(view)
        };
        sender
            .take()
            .ok_or(Error::Stopped)?
            .send(Ok(answer))
            .map_err(|_| Error::Stopped)?;
        loop {
            tokio::select! {
                biased;
                _ = self.stop.cancelled() => return Err(Error::Stopped),
                _ = order.revoked() => return Err(Error::Stopped),
                _ = self.done.cancelled() => return Ok(()),
                _ = tokio::time::sleep(Duration::from_secs(2)) => {
                    if !allowed(ctx) || !self.current(ctx)
                        || self.touched.lock().elapsed()>Duration::from_secs(90) {
                        return Err(Error::Stopped)
                    }
                }
            }
        }
    }

    fn current(&self, ctx: &Ctx) -> bool {
        !self.stop.is_cancelled()
            && self
                .run
                .as_ref()
                .is_none_or(|run| run.current(&Library::new(&ctx.db)))
    }
    fn apply(&self, ctx: &Ctx, owner: isize, id: u64, request: Request) -> Result<ResultView> {
        let mut slot = self.desk.try_lock().ok_or(Error::Busy)?;
        let desk = slot.as_mut().filter(|d| d.live()).ok_or(Error::Stopped)?;
        if id != desk.id() {
            return Err(Error::Stale);
        }
        if let Some(run) = &self.run {
            if !self.current(ctx) {
                return Err(Error::Stopped);
            }
            match &request {
                Request::Inspect { month, .. } if month == &run.period => {}
                Request::Refresh
                | Request::Cell { .. }
                | Request::Attest { .. }
                | Request::Replace { .. }
                | Request::Discard
                | Request::StageBundle { templates: false }
                | Request::OpenResult { .. }
                | Request::CommitBundle { .. } => {}
                _ => return Err(Error::Invalid),
            }
        }
        let value = match request {
            Request::Search { query } => ResultView::Search(desk.search(&query)?),
            Request::Read { file, piece, query } => {
                ResultView::Quote(desk.excerpt(file, piece, &query)?)
            }
            Request::Cell { file, address } => ResultView::Quote(desk.cell(file, &address)?),
            Request::Attest { ticket } => {
                desk.attest_report(ticket)?;
                ResultView::Ok(true)
            }
            Request::Refresh => ResultView::Desk(desk.refresh()?),
            Request::Inspect { template, month } => {
                desk.assess(template, &month)?;
                ResultView::Desk(desk.state()?)
            }
            Request::Replace { file } => {
                let path = file_dialog::pick_open(
                    owner,
                    &tr("paper.replaceTitle"),
                    (&tr("paper.book"), "*.xlsx"),
                )
                .map_err(|_| Error::Selection)?
                .ok_or(Error::Cancelled)?;
                if !self.current(ctx) || !allowed(ctx) {
                    return Err(Error::Stopped);
                }
                ResultView::Desk(desk.replace(file, path)?)
            }
            Request::Discard => {
                desk.forget_copy();
                ResultView::Ok(true)
            }
            Request::CsvGuess { file } => ResultView::Guess(desk.csv_guess(file)?),
            Request::CsvSample { file, dialect } => {
                ResultView::Table(desk.csv_sample(file, dialect)?)
            }
            Request::CsvReview {
                file,
                dialect,
                schema,
            } => ResultView::Table(desk.csv_review(file, dialect, schema)?),
            Request::TextGuess { file } => ResultView::Detection(desk.text_guess(file)?),
            Request::TextView { file, charset } => {
                ResultView::Document(desk.text_view(file, charset)?)
            }
            Request::TextContent {
                file,
                charset,
                start,
            } => ResultView::Content(desk.text_view(file, charset)?.content(start)?),
            Request::TextChange {
                file,
                charset,
                start,
                replacement,
            } => ResultView::Revision(desk.text_change(file, charset, start, &replacement)?),
            Request::Minutes {
                file,
                charset,
                title,
                choices,
            } => ResultView::Word(desk.minutes(file, charset, &title, &choices)?),
            Request::Compare { base, other } => ResultView::Comparison(desk.compare(base, other)?),
            Request::CompareCopy { review, take } => {
                ResultView::ComparedCopy(desk.compare_copy(review, &take)?)
            }
            Request::WordSections { file } => ResultView::Sections(desk.word_sections(file)?),
            Request::WordChange { file, patch } => {
                ResultView::Revision(desk.word_change(file, &patch)?)
            }
            Request::Scan { scan } => ResultView::Scan(Box::new(desk.scan(scan)?)),
            Request::Pdf { pdf } => ResultView::Pdf(Box::new(desk.pdf(pdf)?)),
            Request::Redact { redact } => ResultView::Redact(Box::new(desk.redact(redact)?)),
            Request::LegacyStatus { file } => ResultView::LegacyStatus(desk.legacy_status(file)?),
            Request::LegacyCopy { file, pdf } => {
                ResultView::LegacyCopy(Box::new(desk.legacy_copy(file, pdf)?))
            }
            Request::SaveCopy { ticket } => {
                let ext = desk.copy_extension(ticket)?;
                let path = file_dialog::pick_save(
                    owner,
                    &tr("paper.saving"),
                    (&tr("paper.copy"), &format!("*.{ext}")),
                    &format!("{}.{ext}", tr("paper.copy")),
                    ext,
                )
                .map_err(|_| Error::Destination)?
                .ok_or(Error::Cancelled)?;
                ResultView::Saved(desk.save_prepared(ticket, &path)?)
            }
            Request::StageBundle { templates } => {
                let selected = if templates {
                    let picks = file_dialog::pick_open_many(
                        owner,
                        &tr("paper.chooseModels"),
                        &[(&tr("paper.templateFormats"), "*.docx;*.pptx")],
                    )
                    .map_err(|_| Error::Selection)?;
                    if picks.is_empty() {
                        return Err(Error::Cancelled);
                    }
                    picks
                } else {
                    Vec::new()
                };
                ResultView::Bundle(Box::new(desk.stage_bundle(selected)?))
            }
            Request::CorrectBundle { ticket } => {
                ResultView::Bundle(Box::new(desk.correct_bundle(ticket)?))
            }
            Request::OpenResult { ticket, kind } => {
                use mika_tools::sys::Launcher;
                desk.open_result(ticket, kind, |path| {
                    if !allowed(ctx) || !self.current(ctx) {
                        return Err(Error::Stopped);
                    }
                    mika_tools::win::ShellLauncher
                        .open(path.to_str().ok_or(Error::Destination)?, None)
                        .map_err(|_| Error::OpenFailed)
                })?;
                ResultView::Ok(true)
            }
            Request::CommitBundle { ticket, another } => {
                desk.bundle_ready(ticket)?;
                let parent = mika_tools::win::pick_report_folder(owner, tr("paper.bundleFolder"))
                    .map_err(|_| Error::Destination)?
                    .ok_or(Error::Cancelled)?;
                ResultView::Published(desk.commit_recorded(
                    ticket,
                    &parent,
                    another,
                    mika_tools::papers::History {
                        db: &ctx.db,
                        version: self.run.as_ref().map(|r| r.version),
                    },
                    || self.current(ctx) && allowed(ctx),
                )?)
            }
            Request::SaveSheet => {
                let path = file_dialog::pick_save(
                    owner,
                    &tr("paper.saveSheet"),
                    (&tr("paper.book"), "*.xlsx"),
                    "Продажи.xlsx",
                    "xlsx",
                )
                .map_err(|_| Error::Destination)?
                .ok_or(Error::Cancelled)?;
                ResultView::Saved(desk.save_sheet(&path)?)
            }
            _ => return Err(Error::Stale),
        };
        if !desk.live() || !self.current(ctx) || !allowed(ctx) {
            return Err(Error::Stopped);
        }
        Ok(value)
    }
}

#[tauri::command]
pub async fn paper_task(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    token: u64,
    id: u64,
    request: Request,
) -> Result<ResultView> {
    if window.label() != "island" {
        return Err(Error::Stopped);
    }
    let host = &ctx.papers;
    let owner = window.hwnd().map(|w| w.0 as isize).unwrap_or(0);
    if !allowed(&ctx) {
        host.stop();
        return Err(Error::Stopped);
    }
    match request {
        Request::History { messages } => {
            let db = ctx.db.clone();
            let result = tokio::task::spawn_blocking(move || -> Result<ResultView> {
                let book = mika_core::recovery::Receipts::new(&db);
                let messages = if messages {
                    book.waiting_messages().map_err(|_| Error::Receipt)?
                } else {
                    0
                };
                Ok(ResultView::History {
                    rows: book.rows().map_err(|_| Error::Receipt)?,
                    messages,
                })
            })
            .await
            .map_err(|_| Error::Stopped)??;
            if !allowed(&ctx) {
                return Err(Error::Stopped);
            }
            return Ok(result);
        }
        Request::VerifyOutput { attempt } => {
            return Host::verify(ctx.inner().clone(), owner, token, attempt).await
        }
        Request::Start => return Host::begin(ctx.inner().clone(), owner, token, None).await,
        Request::BeginCommand { version, period } => {
            return Host::begin(ctx.inner().clone(), owner, token, Some((version, period))).await
        }
        _ => {}
    }
    let task = host
        .task
        .lock()
        .as_ref()
        .filter(|t| t.token == token && !t.stop.is_cancelled() && !t.done.is_cancelled())
        .cloned()
        .ok_or(Error::Stopped)?;
    *task.touched.lock() = Instant::now();
    match request {
        Request::Keep => return Ok(ResultView::Ok(true)),
        Request::End => {
            task.stop.cancel();
            return Ok(ResultView::Ok(true));
        }
        Request::Finish => {
            let desk = task.desk.try_lock().ok_or(Error::Busy)?;
            if desk.as_ref().is_none_or(|d| d.id() != id || !d.live()) {
                return Err(Error::Stale);
            }
            if task.run.is_some() && desk.as_ref().is_none_or(|d| !d.published()) {
                task.stop.cancel()
            } else {
                task.done.cancel()
            }
            return Ok(ResultView::Ok(true));
        }
        _ => {}
    }
    let worker = task.clone();
    let data = ctx.inner().clone();
    let answer = tokio::task::spawn_blocking(move || worker.apply(&data, owner, id, request))
        .await
        .map_err(|_| Error::Stopped)??;
    if task.stop.is_cancelled() || task.done.is_cancelled() || !allowed(&ctx) {
        return Err(Error::Stopped);
    }
    Ok(answer)
}

#[cfg(test)]
mod editor_tests {
    use super::*;

    #[test]
    fn listing_editors_and_claiming_the_file_desk_share_one_lock() {
        let host = Host::default();
        assert!(host
            .with_free_desk(|| host.task.try_lock().is_none())
            .unwrap());
        let desk = host.claim(11, CancellationToken::new(), None).unwrap();
        assert!(host
            .with_free_desk(|| panic!("opened an editor alongside a chosen file"))
            .is_none());
        drop(desk);
        assert_eq!(host.with_free_desk(|| 42), Some(42));
    }
}
