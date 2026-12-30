//! A headless conversion gets its own profile and scratch directory. The
//! helper receives only fixed names and a checked byte snapshot, never an
//! original filename, a destination, or access to a running Office session.
use super::*;
use fidelity::{Aspect, Check, Rendered};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Sandbox;
#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod linux;
#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
use linux::Sandbox;
#[cfg(not(any(windows, all(test, target_os = "linux", target_arch = "x86_64"))))]
struct Sandbox;
#[cfg(not(any(windows, all(test, target_os = "linux", target_arch = "x86_64"))))]
impl Sandbox {
    fn new() -> Result<Self> {
        Err(Error::ImportUnavailable)
    }
    fn root(&self) -> &Path {
        unreachable!()
    }
    fn run(&self, _: &Path, _: &[String], _: Instant, _: &dyn Fn() -> bool) -> Result<u32> {
        Err(Error::ImportUnavailable)
    }
}

const SETTINGS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<oor:items xmlns:oor="http://openoffice.org/2001/registry">
  <item oor:path="/org.openoffice.Office.Common/Security/Scripting">
    <prop oor:name="DisableMacrosExecution" oor:op="fuse"><value>true</value></prop>
    <prop oor:name="MacroSecurityLevel" oor:op="fuse"><value>3</value></prop>
    <prop oor:name="DisableActiveContent" oor:op="fuse"><value>true</value></prop>
    <prop oor:name="DisablePythonRuntime" oor:op="fuse"><value>true</value></prop>
    <prop oor:name="BlockUntrustedRefererLinks" oor:op="fuse"><value>true</value></prop>
  </item>
  <item oor:path="/org.openoffice.Office.Writer/Content/Update">
    <prop oor:name="Link" oor:op="fuse"><value>2</value></prop>
    <prop oor:name="Field" oor:op="fuse"><value>false</value></prop>
    <prop oor:name="Chart" oor:op="fuse"><value>false</value></prop>
  </item>
  <item oor:path="/org.openoffice.Office.Calc/Content/Update">
    <prop oor:name="Link" oor:op="fuse"><value>2</value></prop>
  </item>
</oor:items>"#;
fn profile_url(path: &Path) -> Result<String> {
    let raw = path
        .to_str()
        .ok_or(Error::ImportIsolation)?
        .replace('\\', "/");
    if !path.is_absolute() || raw.starts_with("//") {
        return Err(Error::ImportIsolation);
    }
    let mut out = String::from("file://");
    if !raw.starts_with('/') {
        out.push('/')
    }
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || b"/:-._~".contains(&b) {
            out.push(b as char)
        } else {
            out.push_str(&format!("%{b:02X}"))
        }
    }
    Ok(out)
}

pub(super) struct Office {
    exe: PathBuf,
}
impl Office {
    pub(super) fn installed() -> Option<Self> {
        #[cfg(windows)]
        {
            Some(Self {
                exe: windows::installed()?,
            })
        }
        #[cfg(not(windows))]
        {
            None
        }
    }
    #[cfg(test)]
    pub(super) fn synthetic() -> Option<Self> {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            Some(Self {
                exe: linux::test_installation()?,
            })
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        {
            Self::installed()
        }
    }
    pub(super) fn probe(&self, live: &dyn Fn() -> bool) -> Result<()> {
        self.worker(None, live).map(drop)
    }
    fn worker(&self, job: Option<(&[u8], &str, &str)>, live: &dyn Fn() -> bool) -> Result<Vec<u8>> {
        use Error::{ImportConversion as failed, ImportIsolation as denied};
        if !live() {
            return Err(Error::Stopped);
        }
        let work = Sandbox::new()?;
        let root = work.root();
        let profile = root.join("profile");
        fs::create_dir_all(profile.join("user")).map_err(|_| denied)?;
        fs::write(profile.join("user/registrymodifications.xcu"), SETTINGS).map_err(|_| denied)?;
        let mut args = vec![
            format!("-env:UserInstallation={}", profile_url(&profile)?),
            "--headless".into(),
            "--norestore".into(),
            "--nodefault".into(),
            "--nolockcheck".into(),
            "--nofirststartwizard".into(),
        ];
        if let Some((bytes, source, target)) = job {
            let format = match target {
                "docx" => "docx:Office Open XML Text",
                "pptx" => "pptx:Impress MS PowerPoint 2007 XML",
                "pdf" => "pdf",
                _ => return Err(failed),
            };
            let input = format!("selected.{source}");
            if !live() {
                return Err(Error::Stopped);
            }
            fs::write(root.join(&input), bytes).map_err(|_| denied)?;
            args.extend([
                "--convert-to".into(),
                format.into(),
                "--outdir".into(),
                ".".into(),
                input,
            ]);
        } else {
            args.push("--version".into())
        }
        let deadline = Instant::now() + Duration::from_secs(if job.is_some() { 50 } else { 12 });
        if !live() {
            return Err(Error::Stopped);
        }
        let mut code = work.run(&self.exe, &args, deadline, live)?;
        // A freshly bootstrapped profile can request one explicit restart.
        if code == 81 && live() {
            code = work.run(&self.exe, &args, deadline, live)?
        }
        if !live() {
            return Err(Error::Stopped);
        }
        if code != 0 {
            return Err(failed);
        }
        let Some((_, _, target)) = job else {
            return Ok(vec![]);
        };
        let path = root.join(format!("selected.{target}"));
        let bytes =
            crate::document_probe::load_bytes(&path, MAX_OUTPUT as u64).map_err(|_| failed)?;
        if bytes.is_empty() {
            return Err(failed);
        }
        Ok(bytes)
    }
    pub(super) fn convert(
        &self,
        plan: &Plan<'_>,
        original: Pages,
        live: impl Fn() -> bool + Clone + Send + 'static,
    ) -> Result<FidelityReport> {
        let source = plan.source;
        let clean = if source.odf() {
            package::canonical(plan.bytes, source)?
        } else {
            binary::canonical(plan.bytes, source)?
        };
        let bytes = clean.as_slice();
        let produce =
            |data: &[u8], ext: &str, target: &str| self.worker(Some((data, ext, target)), &live);
        if plan.pdf {
            let pdf = produce(bytes, source.name(), "pdf")?;
            let read = Rendered::read(&pdf)?;
            let mut checks = read.flattened(&original);
            let preview = fidelity::visuals(None, &pdf, &mut checks, live.clone());
            let mut report = FidelityReport::new("pdf", checks, pdf);
            report.preview = preview;
            return Ok(report);
        }
        let output = produce(bytes, source.name(), source.modern())?;
        let (output, copy) = package::modern(source, &output)?;
        let mut checks = fidelity::structure(&original, &copy);
        let mut preview = None;
        let reference = produce(bytes, source.name(), "pdf");
        let representation = produce(&output, source.modern(), "pdf");
        if !live() {
            return Err(Error::Stopped);
        }
        match (reference, representation) {
            (Ok(a), Ok(b)) => match (Rendered::read(&a), Rendered::read(&b)) {
                (Ok(left), Ok(right)) => {
                    checks.extend(left.compare(&right));
                    preview = fidelity::visuals(Some(&a), &b, &mut checks, live.clone());
                }
                _ => unverified(&mut checks),
            },
            (Err(Error::Stopped), _) | (_, Err(Error::Stopped)) => return Err(Error::Stopped),
            (Err(Error::ImportIsolation), _) | (_, Err(Error::ImportIsolation)) => {
                return Err(Error::ImportIsolation)
            }
            _ => unverified(&mut checks),
        }
        let mut report = FidelityReport::new(source.modern(), checks, output);
        report.preview = preview;
        Ok(report)
    }
}
fn unverified(checks: &mut Vec<Check>) {
    use Aspect::*;
    checks.extend([Pages, Fonts, Readback, Layout, Overflow].map(Check::unknown));
}
