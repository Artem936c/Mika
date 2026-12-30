use super::*;

pub(super) fn validate(f: &FlowV1, n: &Node, limits: Limits) -> Result<(), FlowError> {
    let issue = |reason| FlowError::new(&n.id, Port::Op, reason);
    let input = |reason| FlowError::new(&n.id, Port::Input, reason);
    let need = |name: &str, kind: Option<Kind>| {
        let p = f.param(name).ok_or_else(|| input(Reason::Missing))?;
        if kind.is_some_and(|k| k != p.kind) {
            return Err(input(Reason::Type));
        }
        Ok(p.kind)
    };
    match &n.op {
        Op::Do { job, args } => {
            if *job == Job::Search && limits.no_search {
                return Err(issue(Reason::Search));
            }
            if args.len() != job.arguments().len() {
                return Err(input(Reason::Missing));
            }
            for (arg, kind) in args.iter().zip(job.arguments()) {
                need(arg, Some(*kind))?;
            }
        }
        Op::Ask { input: id } => {
            need(id, None)?;
        }
        Op::Check { input: id, test } => {
            let kind = need(id, None)?;
            let ok = match test {
                Test::Available => true,
                Test::NotEmpty => matches!(
                    kind,
                    Kind::Text | Kind::List | Kind::Files | Kind::Selection
                ),
                Test::Enabled => kind == Kind::Switch,
                Test::Complete => kind == Kind::Build,
                Test::Found => kind == Kind::Window,
                Test::Matches => matches!(kind, Kind::File | Kind::Build),
            };
            if !ok {
                return Err(input(Reason::Type));
            }
        }
        Op::Element {
            step,
            window,
            value,
            ..
        } => {
            need(window, Some(Kind::Window))?;
            if typed_step(step.slot, step.role, step.action, step.target) != Some(*step) {
                return Err(issue(Reason::Target));
            }
            if limits.no_search && step.target == Target::Search {
                return Err(issue(Reason::Search));
            }
            let expected = if step.target == Target::Month {
                Some(Kind::Month)
            } else if step.action == Action::Fill {
                Some(Kind::Text)
            } else {
                None
            };
            match (expected, value) {
                (Some(k), Some(id)) => {
                    need(id, Some(k))?;
                }
                (None, None) => {}
                _ => return Err(input(Reason::Type)),
            }
        }
        Op::Wait {
            input: id,
            signal,
            seconds,
        } => {
            if !(1..=limits.seconds).contains(seconds) {
                return Err(issue(Reason::Limit));
            }
            let kind = match signal {
                Signal::Visible => Kind::Window,
                Signal::Created => Kind::File,
                Signal::Build => Kind::Build,
            };
            need(id, Some(kind))?;
        }
        Op::Repeat {
            input: id,
            job,
            seconds,
            limit,
            until,
        } => {
            if !(1..=limits.seconds).contains(seconds) || !(1..=50).contains(limit) {
                return Err(issue(Reason::Limit));
            }
            let k = match (job, until) {
                (Job::Inspect, Test::Complete) => Kind::Files,
                (Job::Scroll, Test::Found) => Kind::Window,
                (Job::Search, _) if limits.no_search => return Err(issue(Reason::Search)),
                _ => return Err(issue(Reason::Target)),
            };
            need(id, Some(k))?;
        }
        Op::Call { .. } | Op::Parallel { .. } => {
            if matches!(&n.op,Op::Parallel{lanes} if !(2..=4).contains(&lanes.len())) {
                return Err(issue(Reason::Limit));
            }
            for link in n.op.links() {
                if !link.version.valid() || link.bindings.len() > MAX_SKILL_PARAMS {
                    return Err(issue(Reason::Version));
                }
                for (id, value) in &link.bindings {
                    if !key(id, 'p') {
                        return Err(input(Reason::Name));
                    }
                    need(value, None)?;
                }
            }
        }
        Op::Legacy {
            key,
            index,
            tool,
            args,
        } => {
            if limits.no_search {
                return Err(issue(Reason::Search));
            }
            if key.len() != 64
                || !key.bytes().all(|b| b.is_ascii_hexdigit())
                || !matches!(*index, 1..=20)
                || args.len() > MAX_SKILL_PARAMS
                || tool.is_empty()
                || tool.len() > 128
                || !tool.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                || crate::skills::is_service(tool)
                || tool.starts_with("mcp_")
            {
                return Err(issue(Reason::Target));
            }
            for a in args {
                need(a, Some(Kind::Text))?;
            }
        }
    }
    Ok(())
}
