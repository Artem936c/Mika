//! No debugger endpoint is exposed. The inspector worker runs in the same
//! Node process as its target and accepts a single operation in a private dir.
use super::*;
use crate::{
    document_probe::load_bytes, project_commands::Runtime, project_examples::exercise,
    project_process::launch_tracked, project_profiles::Language, project_snapshot::private_folder,
};
use std::{
    cell::RefCell,
    fs,
    io::Write,
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub(super) struct Worker {
    pub target: IdeTarget,
    pub reviews: ProjectReviews,
    pub document: Document,
    pub state: Arc<Mutex<Trace>>,
    pub stop: CancellationToken,
}

struct Proof {
    runtime: Runtime,
    plan: Launch,
}

impl Worker {
    fn stopped(&self) -> bool {
        self.stop.is_cancelled() || !self.target.active()
    }

    fn verified(&self) -> bool {
        let target = &self.target;
        eligible(target, &self.document)
            && target.check_disk().is_ok()
            && self
                .reviews
                .verified_change(target.key, target.file, BEFORE, AFTER)
            && !self.stopped()
    }

    fn prepare(&self) -> Option<Proof> {
        if !self.verified() {
            return None;
        }
        let key = self.target.key;
        let report = self.reviews.check_status(key).ok()??;
        let owner = self.target.scope.owner();
        if report.task_id != owner.task_id.0
            || report.epoch != owner.epoch
            || !matches!(report.language, Language::Javascript | Language::Web)
        {
            return None;
        }
        let frozen = report.runtime?;
        let probe = report.probes.first()?;
        if Path::new(&probe.program) != frozen.path
            || !probe.transcript.evidence()
            || probe.transcript.exit != Some(0)
            || !probe.transcript.stderr.is_empty()
            || probe.args != ["--version"]
        {
            return None;
        }
        let build = probe.transcript.stdout.trim();
        let version = semver::Version::parse(build.strip_prefix('v')?).ok()?;
        if version.major < 20 || !version.pre.is_empty() || !version.build.is_empty() {
            return None;
        }
        let profiles = self.reviews.profiles(key).ok()?;
        let profile = profiles.get(report.profile)?;
        let view = self.reviews.resume_copy(key).ok()?;
        if profile.language != report.language
            || view.files.get(self.target.file)?.root != profile.root
            || Path::new(view.roots.get(profile.root)?) != self.target.root
        {
            return None;
        }
        let runtime = Runtime::resolve(profile, &view.roots)?;
        let tool = runtime.tools.first()?;
        if tool.sha256 != frozen.sha256 || tool.path != frozen.path || self.stopped() {
            return None;
        }
        let plan = Launch {
            program: frozen.path,
            sha256: frozen.sha256,
            build: build.to_owned(),
            driver: driver_digest(),
            module: BEFORE.into(),
            job: report.job,
            bound: 7,
        };
        Some(Proof { runtime, plan })
    }

    fn current_job(&self, proof: &Proof) -> bool {
        !self.stopped()
            && self.verified()
            && self
                .reviews
                .check_status(self.target.key)
                .ok()
                .flatten()
                .is_some_and(|run| {
                    run.job == proof.plan.job
                        && run.task_id == self.target.scope.owner().task_id.0
                        && run.epoch == self.target.scope.owner().epoch
                })
    }

    fn current(&self, proof: &Proof) -> bool {
        self.current_job(proof) && proof.runtime.unchanged() && !self.stopped()
    }

    pub(super) fn run(self) {
        let result = self.work();
        let mut state = self.state.lock();
        match result {
            Err(Phase::Unknown) => state.phase = Phase::Unknown,
            _ if self.stopped() => state.phase = Phase::Stopped,
            Ok(after) => {
                state.after = Some(after);
                state.exit = Some(0);
                state.removed = true;
                state.phase = Phase::Done;
            }
            Err(phase) => state.phase = phase,
        }
    }

    fn work(&self) -> Result<Position, Phase> {
        let proof = self.prepare().ok_or(Phase::Unverified)?;
        {
            let mut state = self.state.lock();
            if self.stopped() {
                return Err(Phase::Stopped);
            }
            state.launch = Some(proof.plan.clone());
            state.phase = Phase::Ready;
        }
        let deadline = Instant::now() + Duration::from_secs(90);
        while !self.stopped()
            && Instant::now() < deadline
            && self.state.lock().phase == Phase::Ready
        {
            thread::sleep(Duration::from_millis(25));
        }
        if self.stopped()
            || Instant::now() >= deadline
            || self.state.lock().phase != Phase::Starting
        {
            return Err(Phase::Stopped);
        }
        let dir =
            private_folder(&std::env::temp_dir(), "mika-debug-").map_err(|_| Phase::Failed)?;
        let result = self.execute(&proof, dir.path());
        dir.close().map_err(|_| Phase::Unknown)?;
        result
    }

    fn execute(&self, proof: &Proof, root: &Path) -> Result<Position, Phase> {
        let example = exercise(Language::Javascript);
        let source = example.0.get("gesture.mjs").ok_or(Phase::Failed)?;
        if digest(source.as_bytes()) != BEFORE {
            return Err(Phase::Unverified);
        }
        for (name, content) in [("gesture.mjs", source.as_str()), ("inspector.mjs", DRIVER)] {
            let path = root.join(name);
            fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&path)
                .and_then(|mut file| file.write_all(content.as_bytes()))
                .map_err(|_| Phase::Failed)?;
            if load_bytes(&path, content.len() as u64).map_err(|_| Phase::Failed)?
                != content.as_bytes()
            {
                return Err(Phase::Unverified);
            }
        }
        if !self.current(proof) {
            return Err(Phase::Unverified);
        }
        let monitor = RefCell::new(Monitor {
            worker: self,
            proof,
            root,
            binding: Binding {
                document: self.document.clone(),
                pid: 0,
                build: proof.plan.build.clone(),
                pause: None,
            },
            direction: None,
            next_check: Instant::now(),
            invalid: false,
        });
        let output = launch_tracked(
            &proof.plan.program,
            &["inspector.mjs".into()],
            root,
            &proof.runtime.paths,
            Duration::from_secs(85),
            || monitor.borrow_mut().cancelled(),
            |pid| monitor.borrow_mut().register(pid),
        );
        let monitor = monitor.into_inner();
        if !output.tree_empty {
            return Err(Phase::Unknown);
        }
        if self.stopped() {
            return Err(Phase::Stopped);
        }
        let current = self.current(proof);
        #[cfg(test)]
        eprintln!("step {:?} · inspector {:?} {:?} · complete {} · proof {} · invalid {} · stdout {} · stderr bytes {}",
            monitor.direction, output.end, output.exit, output.evidence(), current, monitor.invalid,
            output.stdout.trim()=="65",output.stderr.len());
        if monitor.invalid
            || output.pid != Some(monitor.binding.pid)
            || output.exit != Some(0)
            || !output.evidence()
            || output.stdout.trim() != "65"
            || !output.stderr.is_empty()
            || !current
        {
            return Err(Phase::Failed);
        }
        let before = resolve_debug_target(&monitor.binding, &self.document).ok_or(Phase::Failed)?;
        let direction = monitor.direction.ok_or(Phase::Failed)?;
        let after = read_stop(&root.join("stepped.json")).ok_or(Phase::Failed)?;
        if !before.confirms(&after, direction) {
            return Err(Phase::Failed);
        }
        Ok(Position::from(&after))
    }
}

fn read_stop(path: &Path) -> Option<Stop> {
    serde_json::from_slice(&load_bytes(path, 8192).ok()?).ok()
}

struct Monitor<'a> {
    worker: &'a Worker,
    proof: &'a Proof,
    root: &'a Path,
    binding: Binding,
    direction: Option<Direction>,
    next_check: Instant,
    invalid: bool,
}

impl Monitor<'_> {
    fn register(&mut self, pid: u32) {
        self.binding.pid = pid;
        self.worker.state.lock().pid = Some(pid);
    }

    fn cancelled(&mut self) -> bool {
        if self.invalid || self.worker.stopped() {
            return true;
        }
        if self.binding.pid == 0 {
            return false;
        }
        if !self.poll() {
            self.invalid = true;
        }
        self.invalid || self.worker.stopped()
    }

    fn poll(&mut self) -> bool {
        if Instant::now() >= self.next_check {
            self.next_check = Instant::now() + Duration::from_millis(250);
            if self.worker.target.check_disk().is_err() {
                return false;
            }
        }
        if self.direction.is_some() {
            return true;
        }
        if self.root.join("action").exists() {
            return false;
        }
        if self.binding.pause.is_none() {
            let path = self.root.join("paused.json");
            if !path.exists() {
                return true;
            }
            self.binding.pause = read_stop(&path);
            let Some(hit) = resolve_debug_target(&self.binding, &self.worker.document) else {
                return false;
            };
            if !self.worker.current_job(self.proof) {
                return false;
            }
            let mut state = self.worker.state.lock();
            if state.phase != Phase::Starting {
                return false;
            }
            state.hit = Some(Position::from(hit));
            state.phase = Phase::Paused;
            return true;
        }
        let step = self.worker.state.lock().direction;
        let Some(direction) = step else {
            return true;
        };
        if !self.worker.current(self.proof)
            || resolve_debug_target(&self.binding, &self.worker.document).is_none()
        {
            return false;
        }
        let verb = match direction {
            Direction::Over => "over",
            Direction::Into => "into",
            Direction::Out => "out",
        };
        let Ok(mut command) = tempfile::NamedTempFile::new_in(self.root) else {
            return false;
        };
        if command.write_all(verb.as_bytes()).is_err()
            || self.worker.stopped()
            || command.persist_noclobber(self.root.join("action")).is_err()
        {
            return false;
        }
        self.direction = Some(direction);
        true
    }
}
