//! One cancellable order per explicitly selected field. Tauri can only
//! return the opaque choice it was shown. No HWND, image, model or script
//! is accepted over the bridge. Only the island owns the polling handle.
use super::*;
mod proof;
use mika_core::widget_spec::personal::Field;
use mika_core::work_order::{captured, LocalRequest, WorkOrders};
use parking_lot::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

#[derive(Serialize)]
pub struct Choice {
    pub token: u64,
    pub title: String,
    pub process: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case", tag = "state", content = "data")]
pub enum View {
    Numbers(Selection),
    Drawing(u64),
    Reading(Reading),
    Combined {
        values: Vec<Reading>,
        missing: Vec<Field>,
    },
    NeedsField,
    Stopped,
}

#[derive(Clone, Copy)]
pub enum Command {
    Numbers,
    AddNumbers,
    AddDraw,
    Choose {
        generation: u64,
        number: u8,
    },
    Draw,
    Crop {
        generation: u64,
        fractions: [f64; 4],
    },
    Dismiss {
        generation: u64,
    },
    Sample,
}

struct Offered {
    token: u64,
    source: WindowSource,
    until: Instant,
}

type Reply = (Command, oneshot::Sender<View>);

struct Slot {
    ctx: OrderContext,
    generation: u64,
    tx: mpsc::Sender<Reply>,
    export: proof::Export,
}
impl Slot {
    fn id(&self) -> u64 {
        self.ctx.stamp.task_id.0
    }
}

#[derive(Default)]
struct State {
    issued: u64,
    offered: Vec<Offered>,
    request: Option<LocalRequest>,
    slots: Vec<Slot>,
}

#[derive(Default, Clone)]
pub struct FieldHub(Arc<Mutex<State>>);

impl FieldHub {
    pub fn list(&self, env: &ToolEnv, orders: &WorkOrders) -> Vec<Choice> {
        if !orders.control_available() {
            return vec![];
        }
        let request = orders.queue_local();
        let windows = &*env.windows;
        let own = crate::own_process();
        let now = Instant::now();
        let mut pending = Vec::new();
        for info in windows.list().into_iter().take(96) {
            if info.process.eq_ignore_ascii_case(&own) {
                continue;
            }
            let Ok(source) = crate::observation::select(windows, &info) else {
                continue;
            };
            if source.id.pid == std::process::id() || source.process.trim().is_empty() {
                continue;
            }
            pending.push(source);
        }
        let mut state = self.0.lock();
        state.offered.clear();
        state.request = Some(request);
        pending
            .into_iter()
            .map(|source| {
                state.issued += 1;
                let token = state.issued;
                let choice = Choice {
                    token,
                    title: source.title.clone(),
                    process: source.process.clone(),
                };
                state.offered.push(Offered {
                    token,
                    source,
                    until: now + Duration::from_secs(60),
                });
                choice
            })
            .collect()
    }

    pub fn forget_choices(&self) {
        let mut state = self.0.lock();
        state.offered.clear();
        state.request = None;
    }

    pub async fn open(&self, env: &ToolEnv, token: u64) -> Option<u64> {
        let (offered, request) = {
            let mut state = self.0.lock();
            let index = state
                .offered
                .iter()
                .position(|o| o.token == token && o.until > Instant::now())?;
            let o = state.offered.swap_remove(index);
            state.offered.clear();
            (o, state.request.take()?)
        };
        let (started, rx) = oneshot::channel();
        let hub = self.clone();
        let env = env.clone();
        let title = match mika_core::i18n::lang() {
            mika_core::i18n::Lang::En => "Widget · read one field",
            _ => "Виджет · чтение одного поля",
        };
        tokio::spawn(async move {
            let _ = request
                .run(title, async move {
                    let ctx = current().ok_or(ObserveError::Unconfirmed)?;
                    let source = offered.source;
                    if !ctx.orders.watch_field(ctx.stamp, source.clone()) {
                        return Err(ObserveError::Unconfirmed);
                    }
                    let reader = tokio::task::spawn_blocking(captured(move || {
                        FieldBinding::new(&env, source)
                    }))
                    .await
                    .map_err(|_| ObserveError::Unavailable)??;
                    hub.serve(reader, started).await
                })
                .await;
        });
        rx.await.ok()
    }

    async fn serve(&self, reader: FieldBinding, started: oneshot::Sender<u64>) -> Result<()> {
        let ctx = reader.ctx.clone();
        let id = ctx.stamp.task_id.0;
        let (tx, mut rx) = mpsc::channel(4);
        {
            let mut s = self.0.lock();
            if s.slots.len() >= 16 || s.slots.iter().any(|v| v.id() == id) {
                return Err(ObserveError::Unavailable);
            }
            reader.check()?;
            s.slots.push(Slot {
                ctx: ctx.clone(),
                generation: 0,
                tx,
                export: Default::default(),
            });
        }
        struct Guard {
            state: Arc<Mutex<State>>,
            id: u64,
        }
        impl Drop for Guard {
            fn drop(&mut self) {
                self.state.lock().slots.retain(|s| s.id() != self.id);
            }
        }
        let _guard = Guard {
            state: self.0.clone(),
            id,
        };
        ctx.progress(mika_core::work_order::Phase::Doing);
        started.send(id).map_err(|_| ObserveError::Unconfirmed)?;
        let mut worker = Worker {
            reader,
            anchors: Vec::new(),
            missing: Vec::new(),
            view: View::NeedsField,
        };
        // An abandoned UI cannot keep an order open. Polling only reads an
        // armed anchor. An ambiguous field waits for an explicit new choice.
        loop {
            let Ok(Some((action, reply))) =
                tokio::time::timeout(Duration::from_secs(90), rx.recv()).await
            else {
                return Err(ObserveError::Unconfirmed);
            };
            if reply.is_closed() {
                continue;
            }
            worker = tokio::task::spawn_blocking(captured(move || {
                worker.apply(action);
                worker
            }))
            .await
            .map_err(|_| ObserveError::Unavailable)?;
            worker.reader.check()?;
            if matches!(worker.view, View::Stopped) {
                return Err(ObserveError::Unconfirmed);
            }
            let generation = worker.generation();
            {
                let mut state = self.0.lock();
                let slot = state
                    .slots
                    .iter_mut()
                    .find(|s| s.id() == id)
                    .ok_or(ObserveError::Unconfirmed)?;
                slot.generation = generation;
                slot.export.track(&worker.view, action);
            }
            let _ = reply.send(worker.view.clone());
        }
    }

    pub fn stop(&self, id: u64) {
        let slot = {
            let mut s = self.0.lock();
            s.slots
                .iter()
                .position(|p| p.id() == id)
                .map(|i| s.slots.swap_remove(i))
        };
        if let Some(slot) = slot {
            slot.ctx.orders.cancel_order(slot.ctx.stamp.task_id);
        }
    }

    pub fn stop_all(&self) {
        let slots = {
            let mut s = self.0.lock();
            s.offered.clear();
            s.request = None;
            std::mem::take(&mut s.slots)
        };
        for slot in slots {
            slot.ctx.orders.cancel_order(slot.ctx.stamp.task_id);
        }
    }

    pub async fn ask(&self, id: u64, action: Command) -> View {
        let Some((tx, ctx)) = self
            .0
            .lock()
            .slots
            .iter()
            .find(|s| s.id() == id)
            .map(|s| (s.tx.clone(), s.ctx.clone()))
        else {
            return View::Stopped;
        };
        let (reply, answer) = oneshot::channel();
        tokio::select! {
            biased;
            _=ctx.revoked()=>View::Stopped,
            view=async move{
                if tx.send((action,reply)).await.is_err(){return View::Stopped}
                answer.await.unwrap_or(View::Stopped)
            }=> if ctx.orders.field_source(ctx.stamp).is_some(){view}else{View::Stopped},
        }
    }

    pub async fn for_guide(&self, generation: u64, action: Command) -> View {
        if generation == 0 {
            return View::Stopped;
        }
        let slot = self
            .0
            .lock()
            .slots
            .iter()
            .find(|s| s.generation == generation)
            .map(Slot::id);
        match slot {
            Some(id) => self.ask(id, action).await,
            _ => View::Stopped,
        }
    }

    /// Consume the exact local phrase even if its originating overlay expired.
    /// Do not hand an obsolete choice to a cloud model or turn it into a click.
    pub async fn voice(&self, text: &str, generation: u64) -> bool {
        let phrase = text.trim().trim_end_matches(['.', '!']).to_lowercase();
        let words: Vec<_> = phrase.split_whitespace().collect();
        let rest = match &words[..] {
            ["мика" | "мика," | "mika" | "mika,", rest @ ..] => rest,
            words => words,
        };
        let n = match rest {
            ["покажи", "в", "виджете", "поле", n]
            | ["виджет", "поле", n]
            | ["widget", "field", n] => n,
            _ => return false,
        };
        let Some(number) = mika_core::target_grid::numeric(n, 99) else {
            return false;
        };
        let _ = self
            .for_guide(generation, Command::Choose { generation, number })
            .await;
        true
    }
}

struct Worker {
    reader: FieldBinding,
    anchors: Vec<Anchor>,
    missing: Vec<Field>,
    view: View,
}

fn field(unit: Unit) -> Field {
    match unit {
        Unit::Percent => Field::Percent,
        Unit::Status => Field::Stage,
        Unit::Number => Field::Number,
        Unit::Clock | Unit::Minutes | Unit::Seconds => Field::Time,
    }
}
impl Worker {
    fn generation(&self) -> u64 {
        match &self.view {
            View::Numbers(s) => s.generation,
            View::Drawing(g) => *g,
            _ => 0,
        }
    }

    fn sample(&mut self) {
        if self.anchors.is_empty() || matches!(self.view, View::Numbers(_) | View::Drawing(_)) {
            // A delayed choice cannot survive a change of document. Probe
            // only identity and geometry while waiting, no UIA or OCR.
            let Ok((_, frame)) = self.reader.frame() else {
                self.reader.close();
                self.view = View::Stopped;
                return;
            };
            let generation = self.generation();
            if generation > 0
                && self.reader.ctx.orders.targets.current().is_none_or(|g| {
                    g.frame.generation != generation
                        || self.reader.shown.as_ref().is_none_or(|s| s.frame != frame)
                        || !crate::target_grid::unchanged(&*self.reader.env.windows, &g)
                })
            {
                self.reader.dismiss();
                self.view = View::NeedsField;
            }
            return;
        };
        let mut values = Vec::new();
        for anchor in std::mem::take(&mut self.anchors) {
            match self.reader.observe_field(&anchor) {
                FieldObservation::Value(v) => {
                    values.push(v);
                    self.anchors.push(anchor);
                }
                FieldObservation::NeedsField => self.missing.push(field(anchor.key.unit)),
                FieldObservation::Stopped => {
                    self.view = View::Stopped;
                    return;
                }
            }
        }
        self.view = match values.as_slice() {
            [] => View::NeedsField,
            [v] if self.missing.is_empty() => View::Reading(*v),
            _ => View::Combined {
                values,
                missing: self.missing.clone(),
            },
        }
    }

    fn apply(&mut self, action: Command) {
        if self.reader.check().is_err() {
            self.view = View::Stopped;
            return;
        }
        let generation = self.generation();
        let binding = match action {
            Command::Sample => {
                self.sample();
                return;
            }
            Command::Numbers | Command::AddNumbers => {
                if matches!(action, Command::Numbers) {
                    self.anchors.clear();
                    self.missing.clear();
                }
                self.view = self
                    .reader
                    .number()
                    .map(View::Numbers)
                    .unwrap_or(View::NeedsField);
                return;
            }
            Command::Draw | Command::AddDraw => {
                if matches!(action, Command::Draw) {
                    self.anchors.clear();
                    self.missing.clear();
                }
                self.view = self
                    .reader
                    .show_crop()
                    .map(View::Drawing)
                    .unwrap_or(View::NeedsField);
                return;
            }
            Command::Choose {
                generation: g,
                number,
            } if g == generation && g > 0 && matches!(self.view, View::Numbers(_)) => {
                self.reader.choose(g, number)
            }
            Command::Crop {
                generation: g,
                fractions,
            } if g == generation && g > 0 && matches!(self.view, View::Drawing(_)) => {
                self.reader.choose_crop(g, fractions)
            }
            Command::Dismiss { generation: g } if g == generation && g > 0 => {
                Err(ObserveError::Unavailable)
            }
            _ => return,
        };
        self.reader.dismiss();
        if let Ok(anchor) = binding {
            let key = field(anchor.key.unit);
            self.anchors.retain(|a| field(a.key.unit) != key);
            self.missing.retain(|k| *k != key);
            self.anchors.push(anchor);
        }
        self.view = View::NeedsField;
        self.sample();
    }
}
