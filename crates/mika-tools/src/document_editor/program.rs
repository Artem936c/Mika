use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum App {
    Word,
    Excel,
    PowerPoint,
    Notepad,
}

impl App {
    pub(crate) fn named(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "winword.exe" => Some(Self::Word),
            "excel.exe" => Some(Self::Excel),
            "powerpnt.exe" => Some(Self::PowerPoint),
            "notepad.exe" => Some(Self::Notepad),
            _ => None,
        }
    }
    /// Resolve the process image and system installation directories in
    /// native code. An arbitrary executable with the same name is not an
    /// Office application. Reject nonstandard installations conservatively.
    pub(crate) fn accepts(self, path: &str, roots: &[&str; 3]) -> bool {
        let path = path.to_ascii_lowercase();
        if path.starts_with('\\') || path.split('\\').any(|p| matches!(p, "" | "." | "..")) {
            return false;
        }
        let Some((parent, file)) = path.rsplit_once('\\') else {
            return false;
        };
        if Self::named(file) != Some(self) {
            return false;
        }
        let windows = roots[2].trim_end_matches('\\').to_ascii_lowercase();
        if self == Self::Notepad
            && !windows.is_empty()
            && (parent == windows || parent == format!("{windows}\\system32"))
        {
            return true;
        }
        roots[..2].iter().any(|folder| {
            let root = folder.trim_end_matches('\\').to_ascii_lowercase();
            if root.is_empty() {
                return false;
            }
            let Some(rest) = parent
                .strip_prefix(&root)
                .and_then(|p| p.strip_prefix('\\'))
            else {
                return false;
            };
            if self == Self::Notepad {
                return rest.starts_with("windowsapps\\microsoft.windowsnotepad_")
                    && (rest.ends_with("__8wekyb3d8bbwe\\notepad")
                        || rest.ends_with("__8wekyb3d8bbwe"));
            }
            let Some(office) = rest.strip_prefix("microsoft office\\") else {
                return false;
            };
            matches!(
                office.strip_prefix("root\\").unwrap_or(office),
                "office14" | "office15" | "office16"
            )
        })
    }

    pub(crate) fn allows(self, text: &str) -> bool {
        self != Self::Excel || !text.trim_start().starts_with(['=', '+', '-', '@', '\''])
    }
}
