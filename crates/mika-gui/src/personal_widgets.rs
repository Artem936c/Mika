//! The main webview can edit a recipe. The evaluator only consumes typed
//! data already produced by local readers. The two paths never share inputs.
use crate::{app::Ctx, strings::tr};
use mika_core::{
    bgjobs::{JobState, JobView},
    widget_rules::{sample_trace, simulate_rule, Engine, Preview, Reaction, State, Tick, When},
    widget_spec::personal::*,
    workplace::Mode,
};
use mika_tools::{
    live_widgets::load::Counters,
    widget_region::{hub::View, Reading, Stage},
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock},
    time::Instant,
};
use tauri::{Emitter, Manager, WebviewWindow};
type Context<'a> = tauri::State<'a, Arc<Ctx>>;
type Result<T> = std::result::Result<T, Error>;
#[derive(Default)]
pub struct Host {
    editor: Mutex<Option<(u64, Arc<mika_audio::MicControl>)>>,
    engines: Mutex<HashMap<&'static str, Runtime>>,
}
#[derive(Default)]
struct Runtime {
    entry: u64,
    scope: u64,
    engine: Engine,
    folded: bool,
}
impl Host {
    pub fn reset(&self) {
        if let Some((_, mic)) = self.editor.lock().take() {
            mic.cancel()
        }
        self.engines.lock().clear();
    }
    pub fn clear(&self, source: &str) {
        self.engines.lock().remove(source);
    }
}

#[derive(Serialize)]
pub struct Screen {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    scale: f64,
}
#[derive(Serialize)]
pub struct Book {
    library: Library,
    displays: Vec<Screen>,
    saved: Option<u64>,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    List,
    Remove {
        revision: u64,
        id: u64,
    },
    Toggle {
        revision: u64,
        id: u64,
    },
    Save {
        revision: u64,
        id: Option<u64>,
        profile: Profile,
        design: Design,
    },
}
#[tauri::command]
pub fn personal_widgets(window: WebviewWindow, ctx: Context<'_>, request: Change) -> Result<Book> {
    if window.label() != "island" {
        return Err(Error::Blocked);
    }
    let displays = crate::widget_window::monitors(window.app_handle())
        .into_iter()
        .take(64)
        .map(|s| Screen {
            x: s.x,
            y: s.y,
            width: s.width,
            height: s.height,
            scale: s.scale,
        })
        .collect();
    let mut cfg = ctx.config.lock();
    if cfg.voice.on_call {
        return Err(Error::Blocked);
    }
    let mut saved = None;
    if !matches!(request, Change::List) {
        let mut next = cfg.clone();
        let book = &mut next.personal_widgets;
        match request {
            Change::Save {
                revision,
                id,
                profile,
                design,
            } => saved = Some(book.save(revision, id, profile, design)?),
            Change::Remove { revision, id } => book.remove(revision, id)?,
            Change::Toggle { revision, id } => book.toggle(revision, id)?,
            Change::List => unreachable!(),
        }
        let result = next
            .save(&mika_core::paths::config_path())
            .map_err(|e| e.to_string());
        crate::app::note_save(&next, &result);
        result.map_err(|_| Error::Storage)?;
        // Editing a name or an unrelated recipe must not repeat a warning.
        for source in ["load", "region", "runs"] {
            for p in [Profile::Work, Profile::Play] {
                let target = |b: &Library| b.active(source, p).map(|e| (e.id, e.design.rule));
                if target(&next.personal_widgets) != target(&cfg.personal_widgets) {
                    ctx.personal.clear(source)
                }
            }
        }
        *cfg = next;
    }
    if !cfg.personal_widgets.valid() {
        return Err(Error::Invalid);
    }
    Ok(Book {
        library: cfg.personal_widgets.clone(),
        displays,
        saved,
    })
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    New { source: String, name: String },
    Phrase { base: Design, text: String },
    Update { base: Design, patch: Patch },
    Shown { base: Design, fields: Vec<Field> },
    Trial { base: Design },
}
#[derive(Serialize)]
pub struct Trial {
    draft: Draft,
    preview: Option<Preview>,
}
#[tauri::command]
pub fn widget_design(window: WebviewWindow, ctx: Context<'_>, request: Edit) -> Result<Trial> {
    if window.label() != "island" || ctx.config.lock().voice.on_call {
        return Err(Error::Blocked);
    }
    let draft = match request {
        Edit::New { source, name } => Draft {
            design: Design::new(&source, &name)?,
            changed: vec![],
            copy: None,
        },
        Edit::Phrase { base, text } => {
            apply_widget_edit(&base, interpret(&text).ok_or(Error::Unknown)?)?
        }
        Edit::Update { base, patch } => apply_widget_edit(&base, patch)?,
        Edit::Shown { base, fields } => {
            if fields.is_empty() || fields.len() > 4 || base.source != "region" {
                return Err(Error::Invalid);
            }
            apply_widget_edit(
                &base,
                Patch {
                    fields: Some(fields.into_iter().collect()),
                    ..Default::default()
                },
            )?
        }
        Edit::Trial { base } => Draft {
            design: base.validate()?,
            changed: vec![],
            copy: None,
        },
    };
    let preview = draft
        .design
        .rule
        .map(|r| simulate_rule(&r, &sample_trace(&r)))
        .transpose()?;
    Ok(Trial { draft, preview })
}

#[tauri::command]
pub async fn widget_dictate(
    window: WebviewWindow,
    ctx: Context<'_>,
    token: u64,
    action: String,
) -> Result<Option<Patch>> {
    let Some(phrase) = editor_text(window, ctx, token, action, false).await? else {
        return Ok(None);
    };
    interpret(&phrase).map(Some).ok_or(Error::Unknown)
}

pub(crate) async fn editor_text(
    window: WebviewWindow,
    ctx: Context<'_>,
    token: u64,
    action: String,
    flow: bool,
) -> Result<Option<String>> {
    if token > 9_007_199_254_740_991 || window.label() != "island" || token == 0 {
        return Err(Error::Blocked);
    }
    let token = token * 2 + u64::from(flow);
    let mic = Arc::new(mika_audio::MicControl::default());
    {
        let mut current = ctx.personal.editor.lock();
        match action.as_str() {
            "start" if current.is_none() => *current = Some((token, mic.clone())),
            "cancel" | "finish" => {
                if let Some((id, m)) = &*current {
                    if token == *id {
                        if action == "cancel" {
                            m.cancel();
                            *current = None
                        } else {
                            m.finish()
                        }
                    }
                }
                return Ok(None);
            }
            _ => return Err(Error::Blocked),
        }
    }
    let capture = ctx.session.capture_voice();
    let result = ctx.hear_mode(&capture, true, Some(mic.clone())).await;
    {
        let mut current = ctx.personal.editor.lock();
        if !current
            .as_ref()
            .is_some_and(|(_, control)| Arc::ptr_eq(control, &mic))
        {
            return Err(Error::Blocked);
        }
        *current = None;
    }
    if !capture.is_current() || ctx.config.lock().voice.on_call {
        return Err(Error::Blocked);
    }
    let Ok(crate::app::Heard::Text(phrase)) = result else {
        return Err(Error::Blocked);
    };
    if mika_core::pause::only_stop_words(&phrase) {
        ctx.full_stop(true);
        return Ok(None);
    }
    Ok(Some(phrase))
}

fn now() -> u64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_secs()
}
/// Emits only a fixed signal code. Labels, process names, file paths, job
/// notes and measured UI text are not speech templates or command inputs.
fn observe(ctx: &Ctx, source: &'static str, scope: u64, mut tick: Tick, available: &[Field]) {
    let (id, rule, tune, profile, collapse) = {
        let cfg = ctx.config.lock();
        if cfg.voice.on_call {
            return;
        }
        let p = match cfg.places.primary {
            Mode::Work => Profile::Work,
            Mode::Play => Profile::Play,
        };
        let Some(e) = cfg.personal_widgets.active(source, p) else {
            return;
        };
        let Some(rule) = e.design.rule else { return };
        if !e.design.valid() {
            return;
        }
        let has_field = match rule.when {
            When::Missing => e.design.fields.iter().all(|key| available.contains(key)),
            When::Above => available.contains(&rule.metric),
            _ => available.contains(&Field::Stage),
        };
        if !has_field {
            tick = Tick::gap(now())
        }
        (e.id, rule, cfg.tuning(), p, e.design.collapse)
    };
    let (verdict, fold) = {
        let mut map = ctx.personal.engines.lock();
        let runtime = map.entry(source).or_default();
        if runtime.entry != id || runtime.scope != scope {
            *runtime = Runtime {
                entry: id,
                scope,
                ..Default::default()
            };
        }
        let v = runtime.engine.observe(&rule, &tick);
        let fold = collapse && v.ready && !runtime.folded;
        runtime.folded = collapse && v.ready;
        (v, fold)
    };
    if !verdict.fired && !fold {
        return;
    }
    if source == "region" && !ctx.fields.live(scope) {
        return;
    }
    let important = matches!(rule.when, When::Error | When::Missing);
    let can_hint = tune.suggests(important);
    let code = match rule.when {
        When::Ready => "pw.alert.ready",
        When::Error => "pw.alert.error",
        When::Above => "pw.alert.above",
        When::Changed => "pw.alert.changed",
        When::Missing => "pw.alert.missing",
    };
    let reaction = if can_hint {
        rule.reaction
    } else {
        Reaction::Mark
    };
    {
        let cfg = ctx.config.lock();
        if cfg.voice.on_call
            || cfg.tuning() != tune
            || cfg
                .personal_widgets
                .active(source, profile)
                .is_none_or(|e| e.id != id || e.design.rule != Some(rule))
        {
            return;
        }
    }
    if let Some(app) = ctx.app.get() {
        let _ = app.emit_to(
            "island",
            "mika://widget-signal",
            serde_json::json!({
                "source":source,"scope":scope,"id":id,"reaction":reaction,
                "code":code,"fired":verdict.fired,"collapse":fold,
            }),
        );
    }
    if verdict.fired && matches!(reaction, Reaction::Speak | Reaction::Hint) {
        ctx.remark(
            &tr(code),
            "widget",
            reaction == Reaction::Speak && tune.tips,
        );
    }
}
pub fn field(ctx: &Ctx, task: u64, v: &View) {
    let data = match v {
        View::Reading(v) => std::slice::from_ref(v),
        View::Combined { values, .. } => values,
        View::NeedsField => &[] as &[Reading],
        _ => return,
    };
    if !ctx.fields.live(task) {
        return;
    }
    let mut tick = Tick::at(now());
    let mut fields = vec![];
    for &v in data {
        let (key, n) = match v {
            Reading::Percent(n) => (Field::Percent, u32::from(n)),
            Reading::Seconds(n) => (Field::Time, n),
            Reading::Number(n) => (Field::Number, n),
            Reading::Status(stage) => {
                fields.push(Field::Stage);
                tick = tick.stage(match stage {
                    Stage::Error => State::Error,
                    Stage::Running => State::Running,
                    Stage::Finished => State::Finished,
                    Stage::Paused => State::Paused,
                    Stage::Waiting => State::Waiting,
                });
                continue;
            }
        };
        fields.push(key);
        tick = tick.number(key, n)
    }
    if ctx.fields.verified(task) {
        tick = tick.verified()
    }
    observe(ctx, "region", task, tick, &fields);
}
pub fn load(ctx: &Ctx, data: Counters) {
    let mut tick = Tick::at(now());
    let mut fields = vec![];
    for (field, n) in [
        (Field::Cpu, data.cpu),
        (Field::Memory, data.memory),
        (Field::Disk, data.disk),
        (Field::Gpu, data.gpu),
    ] {
        if let Some(p) = n.filter(|v| (0.0..=100.0).contains(v)) {
            fields.push(field);
            tick = tick.percent(field, p)
        }
    }
    observe(ctx, "load", 0, tick, &fields)
}
pub fn jobs(ctx: &Ctx, jobs: &[JobView]) {
    let Some(job) = jobs.iter().max_by_key(|j| j.id) else {
        return;
    };
    if job.remote || job.silent {
        return;
    }
    // Ignore history at launch, but retain a terminal state while testing
    // a hold on a run already observed in this session.
    if !job.state.active()
        && ctx
            .personal
            .engines
            .lock()
            .get("runs")
            .is_none_or(|r| r.scope != job.id)
        && job
            .mark
            .as_ref()
            .is_none_or(|m| chrono::Utc::now().timestamp_millis().abs_diff(m.updated_ms) > 7000)
    {
        return;
    }
    let failed = job
        .mark
        .as_ref()
        .and_then(|m| m.counts)
        .is_some_and(|c| c.failed > 0);
    let mut tick = Tick::at(now()).number(Field::Percent, u32::from(job.share));
    let state = match job.state {
        JobState::Queued => State::Waiting,
        JobState::Running => State::Running,
        JobState::Failed => State::Error,
        JobState::Done if failed => State::Error,
        JobState::Done if !job.incomplete() => {
            tick = tick.verified();
            State::Finished
        }
        JobState::Stopping | JobState::Stopped | JobState::Done => State::Paused,
    };
    observe(ctx, "runs", job.id, tick.stage(state), allowed("runs"))
}
