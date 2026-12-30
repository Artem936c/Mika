//! A local report project built from a bounded brief. The supplied text can
//! only fill an escaped heading. Executable content comes from fixed assets.
use crate::{
    document_probe::{load_bytes, ordinary},
    project_examples::Tree,
    project_profiles::Language,
    project_review::{required, Phase},
    project_snapshot::{local_drive, sensitive, ProjectSnapshot, Reason},
};
use mika_core::project_brief::{Assumption, Brief, Layout, Locale, Palette, ScreenSpec};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[cfg(test)]
mod tests;

pub(crate) const NAME: &str = "results-web";
pub(crate) const CONFIG: &str = "mika-panel.json";
const DEFAULT_STYLE: &str = ":root { --round: 16px; --space: 22px; }\n";
const HTML: &str = include_str!("project_create/web/index.html");
const CSS: &str = include_str!("project_create/web/style.css");
const JS: &str = include_str!("project_create/web/results.js.in");
const TESTS: &str = include_str!("project_create/web/checks.cjs");
const STYLE_LINK: &str = r#"<link rel="stylesheet" href="style.css">"#;
const CUSTOM_LINK: &str = r#"<link rel="stylesheet" href="custom.css">"#;
const SCRIPT_LINK: &str = r#"<script src="results.js"></script>"#;

#[derive(Clone)]
pub struct ProjectDraft {
    pub spec: ScreenSpec,
    pub(crate) tree: Tree,
}

fn html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn render(spec: &ScreenSpec) -> String {
    let ru = spec.locale == Locale::Ru;
    let mut page = HTML
        .replace("@@LANG@@", if ru { "ru" } else { "en" })
        .replace(
            "@@LAYOUT@@",
            if spec.layout == Layout::Rows {
                "rows"
            } else {
                "cards"
            },
        )
        .replace("@@THEME@@", if spec.dark { "dark" } else { "light" })
        .replace(
            "@@PALETTE@@",
            match spec.palette {
                Palette::Teal => "teal",
                Palette::Iris => "iris",
                Palette::Amber => "amber",
            },
        )
        .replace(
            "@@HIDDEN@@",
            if spec.assumptions.contains(&Assumption::Graphic) {
                ""
            } else {
                "hidden"
            },
        );
    for (key, a, b) in [
        ("SERIES", "УЧЕБНЫЙ НАБОР", "PRACTICE SUITE"),
        ("VIEW", "Состояние", "Run"),
        ("BEFORE", "До исправления", "Before fix"),
        ("AFTER", "После исправления", "After fix"),
        ("LONG", "Длинные названия", "Long labels"),
        ("NO_DATA", "Нет данных", "No data"),
        ("NO_ERRORS", "Ошибок нет", "No failures"),
        (
            "GRAPHIC",
            "Место для изображения. Исходный файл не приложен.",
            "Image placeholder. No source image was provided.",
        ),
        ("SCORE", "Сводка", "Summary"),
        ("PASSED", "Пройдено", "Passed"),
        ("FAILED", "Ошибок", "Failed"),
        ("TOTAL", "Всего", "Total"),
        ("RECORDINGS", "Записи нажатий", "Recorded gestures"),
        ("FILTERS", "Фильтр результатов", "Result filter"),
        ("ALL", "Все", "All"),
        ("ERRORS", "Ошибки", "Failures"),
        (
            "CAPTION",
            "Демонстрация на записях. Сигнал дают два нажатия в пределах 600 мс.",
            "Recorded input only. Two presses within 600 ms trigger a signal.",
        ),
    ] {
        page = page.replace(&format!("@@{key}@@"), if ru { a } else { b });
    }
    page.replace("@@TITLE@@", &html(&spec.title))
}

fn instructions(spec: &ScreenSpec) -> String {
    let filter = if spec.filter { " --require-filter" } else { "" };
    if spec.locale == Locale::Ru {
        format!(
            r#"# Панель проверок Esc

Открой `index.html` в браузере. Все ресурсы лежат рядом. Установка пакетов и сеть не нужны.

В списке состояний выбери «До исправления» и «После исправления». В первом случае проходит 47 из 48 проверок, во втором все 48. Отдельно проверь «Длинные названия» и «Нет данных».

Для автоматической проверки перейди в эту папку с установленным Node.js и выполни `node checks.cjs{filter}`. Команда проверит удержание Esc, границы интервала и строки панели.

Стили можно менять отдельно в `custom.css`. Мика поддерживает изменение скругления `--round` и отступа `--space` в пикселях.
"#
        )
    } else {
        format!(
            r#"# Esc results panel

Open `index.html` in a browser. The files work locally without package installation or network access.

In the Run menu compare Before fix (47 of 48) and After fix (48 of 48). Also try Long labels and No data.

With Node.js installed, run `node checks.cjs{filter}` from this directory to check a held key, timing boundaries and the panel rows.

You can adjust `--round` and `--space` in pixels in `custom.css` independently.
"#
        )
    }
}

pub fn build_from_brief(brief: &Brief, profile: Language) -> Result<ProjectDraft, Reason> {
    if profile != Language::Web {
        return Err(Reason::Unsupported);
    }
    if sensitive(&brief.request) || sensitive(&brief.title) {
        return Err(Reason::Private);
    }
    let spec = brief.interpret().ok_or(Reason::Unsupported)?;
    ProjectDraft::build(spec)
}

impl ProjectDraft {
    fn build(spec: ScreenSpec) -> Result<Self, Reason> {
        if !spec.valid() || sensitive(&spec.title) {
            return Err(Reason::Untrusted);
        }
        let mut tree = Tree::default();
        let cases =
            serde_json::to_string_pretty(required(Phase::Full)).map_err(|_| Reason::CopyFailed)?;
        let js = JS
            .replace("@@FILTER@@", if spec.filter { "true" } else { "false" })
            .replace("@@CASES@@", &cases.replace('<', "\\u003c"));
        let config = serde_json::to_string_pretty(&spec).map_err(|_| Reason::CopyFailed)? + "\n";
        for (file, text) in [
            (CONFIG, config),
            ("index.html", render(&spec)),
            ("results.js", js),
            ("checks.cjs", TESTS.into()),
            ("style.css", CSS.into()),
            ("custom.css", DEFAULT_STYLE.into()),
            ("README.md", instructions(&spec)),
        ] {
            tree.0.insert(file.to_owned(), text);
        }
        Ok(Self { spec, tree })
    }

    // Allow an independent change to the layout without transferring an
    // arbitrary style sheet into a preview, including imports or url().
    fn user_style(&mut self, text: &str) -> Result<(), Reason> {
        if text.len() > 512 {
            return Err(Reason::Untrusted);
        }
        let values = text
            .trim()
            .strip_prefix(":root")
            .map(str::trim_start)
            .and_then(|s| s.strip_prefix('{'))
            .and_then(|s| s.strip_suffix('}'))
            .ok_or(Reason::Untrusted)?;
        let mut names = std::collections::BTreeSet::new();
        for item in values.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let (name, value) = item.split_once(':').ok_or(Reason::Untrusted)?;
            let key = name.trim();
            let amount = value
                .trim()
                .strip_suffix("px")
                .and_then(|s| s.parse::<u8>().ok())
                .ok_or(Reason::Untrusted)?;
            let range = match key {
                "--round" => 0..=30,
                "--space" => 8..=32,
                _ => return Err(Reason::Untrusted),
            };
            if !names.insert(key) || !range.contains(&amount) {
                return Err(Reason::Untrusted);
            }
        }
        self.tree.0.insert("custom.css".into(), text.to_owned());
        Ok(())
    }

    pub(crate) fn add_filter(&self) -> Result<Self, Reason> {
        if self.spec.filter {
            return Err(Reason::Conflict);
        }
        let mut spec = self.spec.clone();
        spec.filter = true;
        let mut next = Self::build(spec)?;
        next.user_style(&self.tree.0["custom.css"])?;
        Ok(next)
    }

    pub(crate) fn recognize(snapshot: &ProjectSnapshot, root: usize) -> Result<Self, Reason> {
        let read = |path: &str| -> Result<String, Reason> {
            let record = snapshot
                .overview()
                .files
                .iter()
                .find(|f| f.root == root && f.path == path)
                .ok_or(Reason::Untrusted)?;
            if record.active.bytes > 64 * 1024 {
                return Err(Reason::TooLarge);
            }
            String::from_utf8(snapshot.read_file(record.id)?).map_err(|_| Reason::Unsupported)
        };
        let settings =
            serde_json::from_str::<ScreenSpec>(&read(CONFIG)?).map_err(|_| Reason::Untrusted)?;
        let mut draft = Self::build(settings)?;
        draft.user_style(&read("custom.css")?)?;
        for (name, text) in &draft.tree.0 {
            if read(name)? != *text {
                return Err(Reason::Untrusted);
            }
        }
        Ok(draft)
    }

    // Caller supplies a new, private Mika-owned parent. Never merge into an
    // existing directory or remove files that another owner changed.
    pub(crate) fn materialize(&self, parent: &Path) -> Result<PathBuf, Reason> {
        if !local_drive(parent) || !ordinary(parent)?.is_dir() {
            return Err(Reason::InvalidRoot);
        }
        let root = parent.join(NAME);
        fs::create_dir(&root).map_err(|e| {
            if e.kind() == std::io::ErrorKind::AlreadyExists {
                Reason::Conflict
            } else {
                Reason::CopyFailed
            }
        })?;
        if self.tree.write(&root).is_err() || !self.tree.unchanged(&root) {
            for (name, text) in &self.tree.0 {
                let path = root.join(name);
                if load_bytes(&path, text.len() as u64).is_ok_and(|bytes| bytes == text.as_bytes())
                {
                    let _ = fs::remove_file(&path);
                }
            }
            let _ = fs::remove_dir(&root);
            return Err(Reason::CopyFailed);
        }
        Ok(root)
    }

    pub(crate) fn preview(&self) -> String {
        self.tree.0["index.html"]
            .replace(STYLE_LINK, &format!("<style>{}</style>", CSS))
            .replace(
                CUSTOM_LINK,
                &format!("<style>{}</style>", self.tree.0["custom.css"]),
            )
            .replace(
                SCRIPT_LINK,
                &format!("<script>{}</script>", self.tree.0["results.js"]),
            )
    }
}
