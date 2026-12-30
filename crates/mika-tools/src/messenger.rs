//! A message to a person in Telegram Desktop, by a fixed recipe instead of the
//! model wandering through a window that hides its text from UI Automation.
//!
//! The chat is found through the global search (Esc closes the open chat and
//! its search, Ctrl+F then searches all chats). Before the text is sent, the
//! top strip of the chat pane is read on this computer by OCR before and after
//! the search result is opened: the name must appear there only after. So the
//! query typed into the search box, which may reach into the strip, never
//! passes for the header. When the screen may not be read, or the check fails,
//! this legacy route stops. In a work order the actual account, visible
//! contact and header must still agree even when chat_open was requested.

use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use mika_core::gate::Approval;
use mika_core::llm::ToolSpec;
use mika_core::tools::{arg_str, spec, Assessment, RiskLevel, Tool, ToolError, ToolOutput};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

use crate::cliphist::ClipLoan;
use crate::desktop_route::Step;
use crate::screen::ScreenEnv;
use crate::sys::WindowInfo;
use crate::telegram_desktop::{recipient, Recipient};
use crate::util::{arg_bool, failed};
use mika_core::work_order::current;

const VK_ESCAPE: u16 = 0x1B;
const VK_RETURN: u16 = 0x0D;
const VK_CONTROL: u16 = 0x11;
const VK_DELETE: u16 = 0x2E;
const VK_V: u16 = 0x56;

pub struct MessengerSendTool(pub ScreenEnv);

/// Lower case, «ё» as «е», only letters and digits: OCR and names agree on that.
fn plain(text: &str) -> String {
    text.to_lowercase()
        .replace('ё', "е")
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect()
}

fn text_arg(args: &Value) -> String {
    args.get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

/// A Windows path to a file of a known kind inside a text, and the text
/// without it. A text that only announced the file («Прикрепляю картинку:»)
/// becomes empty.
pub fn attachment_in(text: &str) -> Option<(String, PathBuf)> {
    static PATH: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = PATH.get_or_init(|| {
        let start = if cfg!(windows) { r"[a-z]:\\" } else { r"(?:[a-z]:\\|/)" };
        regex::Regex::new(&format!(
            r#"(?i){start}[^\[\]\n"«»<>|?*]*?\.(jpe?g|png|gif|webp|bmp|mp4|mov|avi|mp3|ogg|pdf|docx?|xlsx?|pptx?|zip|rar|7z|txt)\b"#,
        ))
        .expect("path pattern")
    });
    let m = re.find(text)?;
    let path = PathBuf::from(
        m.as_str()
            .trim()
            .replace('\\', std::path::MAIN_SEPARATOR_STR),
    );
    let rest = format!("{}{}", &text[..m.start()], &text[m.end()..]);
    let rest = rest
        .trim()
        .trim_matches(|c: char| c == '[' || c == ']' || c == '(' || c == ')')
        .trim()
        .trim_end_matches(':')
        .trim()
        .to_string();
    let words: Vec<String> = rest
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();
    let announces = words.len() <= 4
        && words.iter().any(|w| {
            [
                "прикрепл",
                "прикреп",
                "отправл",
                "файл",
                "картинк",
                "вложени",
                "attach",
            ]
            .iter()
            .any(|stem| w.starts_with(stem))
        });
    let rest = if rest.is_empty() || announces {
        String::new()
    } else {
        rest
    };
    Some((rest, path))
}

/// True when every word of the name is in the text read from the chat header.
pub fn header_names(header: &str, contact: &str) -> bool {
    let header = plain(header);
    let words: Vec<String> = plain(contact)
        .split_whitespace()
        .map(str::to_string)
        .collect();
    !words.is_empty()
        && words
            .iter()
            .all(|w| header.split_whitespace().any(|h| h == w))
}

/// The top strip of the chat pane: right of the chat list, a few lines high.
/// A picture that cannot be cut is read whole.
fn header_strip(png: &[u8]) -> Vec<u8> {
    crop(png, 0.4, 0.0, 1.0, 0.08).unwrap_or_else(|| png.to_vec())
}

/// Cuts a part of an RGB or RGBA PNG; the bounds are shares of its size.
fn crop(png: &[u8], left: f32, top: f32, right: f32, bottom: f32) -> Option<Vec<u8>> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let channels = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        _ => return None,
    };
    if info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let (w, h) = (info.width as f32, info.height as f32);
    let (x0, x1) = ((w * left) as usize, (w * right) as usize);
    let (y0, y1) = ((h * top) as usize, ((h * bottom) as usize).max(1));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let stride = info.line_size;
    let mut out_px = Vec::with_capacity((x1 - x0) * (y1 - y0) * 3);
    for y in y0..y1 {
        let row = &buf[y * stride..(y + 1) * stride];
        for x in x0..x1 {
            let p = &row[x * channels..x * channels + 3];
            out_px.extend_from_slice(p);
        }
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, (x1 - x0) as u32, (y1 - y0) as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().ok()?;
        w.write_image_data(&out_px).ok()?;
    }
    Some(out)
}

fn search_allowed() -> Result<(), ToolError> {
    if let Some(ctx) = mika_core::work_order::current() {
        if ctx.goal().ok_or(ToolError::Cancelled)?.no_search {
            return Err(failed(
                "Поручение запрещает поиск. Для просмотра списка доступен только telegram_scroll.",
            ));
        }
    }
    Ok(())
}

impl MessengerSendTool {
    fn telegram(&self) -> Option<WindowInfo> {
        crate::telegram_desktop::unique(&self.0).ok().flatten()
    }

    async fn keys(&self, w: &WindowInfo, keys: &[u16], pause_ms: u64) -> Result<(), ToolError> {
        search_allowed()?;
        Step::prepare(&self.0.ui, w.id)?.ready(None)?;
        self.0.ui.input.chord(keys).map_err(failed)?;
        tokio::time::sleep(Duration::from_millis(pause_ms)).await;
        Ok(())
    }

    /// Text of the opened chat's header, or `None` when the screen may not be read.
    async fn header(&self, w: &WindowInfo) -> Result<Option<String>, ToolError> {
        if !self.0.enabled.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(None);
        }
        let (screen, id) = (self.0.screen.clone(), w.id);
        let text = tokio::task::spawn_blocking(move || {
            let shot = screen.capture(Some(id), 0)?;
            screen.ocr(&header_strip(&shot.png))
        })
        .await
        .map_err(|e| failed(e.to_string()))?
        .map_err(failed)?;
        Ok(Some(text))
    }

    /// Types the text and sends it. With a file, the file goes first through
    /// the clipboard, as if pasted from Explorer: Telegram opens its sending
    /// box, the text becomes the caption, Enter sends both. The user's
    /// clipboard comes back whole, after an error or «Стоп» too.
    pub(crate) async fn send_here(
        &self,
        w: &WindowInfo,
        text: &str,
        file: Option<&PathBuf>,
    ) -> Result<(), ToolError> {
        search_allowed()?;
        if current().is_some() {
            return Err(failed("Не указан проверенный собеседник."));
        }
        self.send_checked(w, text, file, None).await
    }

    async fn send_checked(
        &self,
        w: &WindowInfo,
        text: &str,
        file: Option<&PathBuf>,
        to: Option<&Recipient>,
    ) -> Result<(), ToolError> {
        search_allowed()?;
        let ui = &self.0.ui;
        let key = match file {
            Some(f) => format!("{}\n{text}", f.display()),
            None => text.to_string(),
        };
        if let Some((to, sent, at)) = ui.sent.lock().clone() {
            if to == w.id && sent == key && at.elapsed() < Duration::from_secs(90) {
                return Err(failed(
                    "это сообщение уже отправлено в Telegram только что, второй раз не отправляю",
                ));
            }
        }
        if let Some(recipient) = to {
            recipient.check(&self.0, w.id).await?;
        } else if current().is_none() {
            crate::sys::focus(&ui.windows, w.id).await.map_err(failed)?;
            tokio::time::sleep(Duration::from_millis(300)).await;
        } else {
            return Err(ToolError::Cancelled);
        }
        let mut loan = None;
        if let Some(f) = file {
            let clipboard = ui
                .clipboard
                .clone()
                .ok_or_else(|| failed("буфер обмена недоступен"))?;
            Step::prepare(ui, w.id)?.ready(None)?;
            loan = Some(ClipLoan::start(clipboard.clone(), &ui.clips));
            clipboard
                .set_files(std::slice::from_ref(f))
                .map_err(failed)?;
            self.keys(w, &[VK_CONTROL, VK_V], 1500).await?;
        }
        if !text.is_empty() {
            if let Some(recipient) = to {
                recipient.check(&self.0, w.id).await?;
            }
            ui.type_text(text).await?;
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        if let Some(recipient) = to {
            recipient.check(&self.0, w.id).await?;
        }
        // The keystroke may already have left the process when the
        // confirmation is interrupted. Never automatically try it twice.
        if to.is_some() {
            *ui.sent.lock() = Some((w.id, key.clone(), std::time::Instant::now()));
        }
        self.keys(w, &[VK_RETURN], 600).await?;
        drop(loan);
        *ui.sent.lock() = Some((w.id, key, std::time::Instant::now()));
        Ok(())
    }

    /// The text and the file to send. A small model often writes the path of
    /// a picture into the text («[Прикрепляю картинку: C:\\…\\кот.jpg]»)
    /// instead of `file`, or into both: such a path never goes into the chat,
    /// and a path to an existing file becomes the file.
    fn parts(&self, args: &Value) -> Result<(String, Option<PathBuf>), ToolError> {
        // The Win32 text adapter maps tabs and newlines to physical keys.
        // Validate raw values before trimming or looking for attachments.
        for name in ["contact", "text"] {
            if args.get(name).and_then(Value::as_str).is_some_and(|s| {
                s.chars().any(|c| {
                    c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
                })
            }) {
                return Err(ToolError::BadArguments(
                    "Имя и текст должны быть однострочными и без управляющих символов.".into(),
                ));
            }
        }
        let text = text_arg(args);
        let found = attachment_in(&text);
        if let Some(file) = self.file_arg(args)? {
            let caption = found.map(|(rest, _)| rest).unwrap_or(text);
            return Ok((caption, Some(file)));
        }
        match found {
            Some((rest, path)) if path.is_file() => Ok((rest, Some(path))),
            _ => Ok((text, None)),
        }
    }

    /// The file to attach: a path that exists and is a file.
    fn file_arg(&self, args: &Value) -> Result<Option<PathBuf>, ToolError> {
        let Some(raw) = args
            .get("file")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return Ok(None);
        };
        let path = crate::util::resolve_path(raw, &self.0.user_profile);
        if !path.is_file() {
            return Err(ToolError::BadArguments(format!("нет такого файла: {raw}")));
        }
        Ok(Some(path))
    }
}

#[async_trait]
impl Tool for MessengerSendTool {
    fn spec(&self) -> ToolSpec {
        spec(
            "messenger_send",
            "Текст, картинка или файл в проверенный личный чат Telegram. Использует поиск, если чат ещё не открыт. При запрете поиска недоступен. Для просмотра списка без отправки есть telegram_scroll. Аргумент chat_open требует повторной проверки заголовка.",
            json!({
                "type": "object",
                "properties": {
                    "contact": { "type": "string", "description": "Имя чата или человека, как в Telegram" },
                    "text": { "type": "string", "description": "Текст сообщения так, как его написал бы пользователь: без оговорок и обрывов распознанной речи («по- они» → «они»), со знаками препинания и заглавной буквы. Известную фразу или мем пиши в его настоящем виде («они не понимают это другое» → «Вы не понимаете, это другое»). Смысл и тон не меняй, ничего от себя не добавляй" },
                    "file": { "type": "string", "description": "Полный путь к картинке или файлу, которые нужно отправить; text тогда — подпись, можно пустую. Путь не пиши в text" },
                    "chat_open": { "type": "boolean", "description": "Указанный чат уже открыт. Проверить его перед вводом" }
                },
                "required": ["contact"]
            }),
        )
    }

    fn assess(&self, args: &Value) -> Result<Assessment, ToolError> {
        search_allowed()?;
        let contact = arg_str(args, "contact")?;
        let (text, file) = self.parts(args)?;
        if text.is_empty() && file.is_none() {
            return Err(ToolError::BadArguments(
                "нечего отправлять: нужен text или file".into(),
            ));
        }
        let quoted = format!("«{text}»");
        let target = match &file {
            Some(f) => {
                let name = f
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if text.is_empty() {
                    format!("файл {name}")
                } else {
                    format!("файл {name} с подписью {quoted}")
                }
            }
            None => quoted,
        };
        let mut assessment = Assessment::new(
            RiskLevel::High,
            format!("Написать в Telegram: {contact}"),
            target,
            "сообщение уйдёт человеку от твоего имени, отозвать его можно только вручную",
        )
        .with_scope("telegram");
        if let Some(ctx) = current() {
            let goal = ctx.goal().ok_or(ToolError::Cancelled)?;
            if goal.voice_note().is_some() {
                return Err(failed(
                    "Запрошено голосовое. Текстовое сообщение не отправлю.",
                ));
            }
            if ctx.orders.simplified() {
                if goal.background_only {
                    return Err(failed("Для отправки в Telegram нужно активное окно."));
                }
                let w = crate::telegram_desktop::unique(&self.0)?
                    .ok_or_else(|| failed("Открой Telegram для проверки получателя."))?;
                assessment.summary = if file.is_some() {
                    format!("Отправить файл в Telegram для «{contact}»?")
                } else {
                    format!("Отправить текст в Telegram для «{contact}»?")
                };
                if let Some(path) = &file {
                    assessment.target = format!("{}\n{}", path.display(), assessment.target);
                }
                return self.0.ui.bind(&w, assessment, false);
            }
        }
        Ok(assessment)
    }

    async fn run(
        &self,
        args: Value,
        _a: Approval,
        _c: CancellationToken,
    ) -> Result<ToolOutput, ToolError> {
        search_allowed()?;
        let contact = arg_str(&args, "contact")?.trim().to_string();
        let (text, file) = self.parts(&args)?;
        let what = match &file {
            Some(f) => {
                let name = f
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if text.is_empty() {
                    format!("файл «{name}»")
                } else {
                    format!("файл «{name}» с подписью «{text}»")
                }
            }
            None => format!("«{text}»"),
        };
        let w = self.telegram().ok_or_else(|| {
            failed("Telegram не открыт: открой его через open_app («телеграм») и повтори")
        })?;
        let opened = arg_bool(&args, "chat_open");
        let ui = &self.0.ui;
        let _lease = if let Some(ctx) = current() {
            let src =
                crate::observation::select(&*ui.windows, &w).map_err(|e| failed(e.to_string()))?;
            ctx.orders
                .request_window(ctx.stamp, src)
                .await
                .map_err(|_| failed("Окно Telegram не разрешено."))?;
            let step = Step::prepare(ui, w.id)?;
            step.method(!opened)?;
            if opened {
                let to = recipient(&self.0, w.id, &contact).await?;
                let _hold = step
                    .foreground("Для ввода сообщения в Telegram нужно активное окно.")
                    .await?;
                self.send_checked(&w, &text, file.as_ref(), Some(&to))
                    .await?;
                return Ok(ToolOutput::new("Нажала отправку в проверенном чате. Доставка не подтверждена. Не повторяй отправку."));
            }
            step.foreground("Для поиска в Telegram нужно активное окно.")
                .await?
        } else {
            None
        };
        if opened {
            self.send_here(&w, &text, file.as_ref()).await?;
            return Ok(ToolOutput::new(format!(
                "Отправила в открытый чат «{contact}»: {what}."
            )));
        }
        if _lease.is_none() {
            crate::sys::focus(&ui.windows, w.id).await.map_err(failed)?;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
        // Out of the chat search and the chat itself, then the search of all chats.
        self.keys(&w, &[VK_ESCAPE], 250).await?;
        self.keys(&w, &[VK_ESCAPE], 250).await?;
        self.keys(&w, &[VK_CONTROL, 0x46], 400).await?;
        self.keys(&w, &[VK_CONTROL, 0x41], 100).await?;
        self.keys(&w, &[VK_DELETE], 150).await?;
        Step::prepare(ui, w.id)?.ready(None)?;
        ui.type_text(&contact).await?;
        // Results come from the server as well: give them a moment.
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let before = if current().is_none() {
            self.header(&w).await?
        } else {
            None
        };
        self.keys(&w, &[VK_RETURN], 1200).await?;
        if current().is_some() {
            let to = recipient(&self.0, w.id, &contact).await?;
            self.send_checked(&w, &text, file.as_ref(), Some(&to))
                .await?;
            return Ok(ToolOutput::new("Нажала отправку в проверенном чате. Доставка не подтверждена. Не повторяй отправку."));
        }
        let after = self.header(&w).await?;
        // The name must come with the opened chat, not be there already.
        let was_there = before.as_deref().is_some_and(|b| header_names(b, &contact));
        match after {
            Some(header) if header_names(&header, &contact) && !was_there => {
                self.send_here(&w, &text, file.as_ref()).await?;
                Ok(ToolOutput::new(format!(
                    "Открыла чат «{contact}» (в заголовке: {}) и отправила: {what}.",
                    header.split_whitespace().collect::<Vec<_>>().join(" ")
                )))
            }
            Some(_) if was_there => Ok(ToolOutput::new(format!(
                "Открыла первый результат поиска «{contact}», но не смогла убедиться по заголовку, что открылся именно он. \
Ничего не отправила. Спроси пользователя, открылся ли чат «{contact}»; если да — вызови messenger_send ещё раз с chat_open=true."
            ))),
            Some(header) => Ok(ToolOutput::new(format!(
                "Открыла первый результат поиска «{contact}», но в заголовке чата другое: «{}». \
Ничего не отправила. Спроси пользователя, как точно называется чат.",
                header.split_whitespace().collect::<Vec<_>>().join(" ")
            ))),
            None => Ok(ToolOutput::new(format!(
                "Открыла первый результат поиска «{contact}», но проверить заголовок не могу: «Экран» выключен. \
Ничего не отправила. Спроси пользователя, открылся ли чат «{contact}»; если да — вызови messenger_send ещё раз с chat_open=true."
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{env, run};
    use std::sync::atomic::Ordering;
    use std::sync::Arc;

    fn tool() -> (MessengerSendTool, Arc<crate::testing::Fakes>) {
        let (e, f) = env();
        f.windows.lock().push(WindowInfo {
            id: 5,
            title: "Telegram (4)".into(),
            process: "Telegram.exe".into(),
        });
        let ui = crate::ui::UiEnv {
            windows: e.windows.clone(),
            ui: e.ui.clone(),
            input: e.input.clone(),
            bus: e.shared.bus.clone(),
            own_process: "mika.exe".into(),
            seen: Default::default(),
            clipboard: Some(e.clipboard.clone()),
            sent: Default::default(),
            clips: e.shared.clips.clone(),
        };
        let screen = ScreenEnv {
            ui,
            screen: e.screen.clone(),
            enabled: e.shared.screen_enabled.clone(),
            user_profile: "C:\\Users\\me".into(),
        };
        (MessengerSendTool(screen), f)
    }

    #[test]
    fn the_header_strip_is_cut_from_a_real_picture() {
        let (w, h) = (100u32, 50u32);
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, w, h);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut wr = enc.write_header().unwrap();
            wr.write_image_data(&vec![200u8; (w * h * 3) as usize])
                .unwrap();
        }
        let strip = header_strip(&png_bytes);
        let reader = png::Decoder::new(std::io::Cursor::new(&strip))
            .read_info()
            .unwrap();
        assert_eq!((reader.info().width, reader.info().height), (60, 4));
        assert_eq!(header_strip(b"not a png"), b"not a png".to_vec());
    }

    #[test]
    fn the_header_must_carry_every_word_of_the_name() {
        assert!(header_names(
            "Алексей Новиков\nбыл(а) недавно",
            "алексей новиков"
        ));
        assert!(header_names("Алёна", "Алена"));
        assert!(!header_names("Избранное", "Алексей Новиков"));
        assert!(!header_names("Алексей Петров", "Алексей Новиков"));
        assert!(!header_names("что угодно", " "));
    }

    #[tokio::test]
    async fn message_text_and_recipient_cannot_type_enter_or_tab_before_verification() {
        let (t, f) = tool();
        for field in ["contact", "text"] {
            for c in [
                '\n', '\r', '\t', '\u{0000}', '\u{001b}', '\u{2028}', '\u{2029}',
            ] {
                let mut args =
                    json!({"contact":"Алексей Новиков","text":"Привет","chat_open":true});
                args[field] = Value::String(format!("Первая{c}Вторая"));
                assert!(
                    matches!(t.assess(&args), Err(ToolError::BadArguments(_))),
                    "{field} {c:?}"
                );
                assert!(matches!(
                    t.run(args, Approval::for_tests(), CancellationToken::new())
                        .await,
                    Err(ToolError::BadArguments(_))
                ));
            }
        }
        assert!(f.typed.lock().is_empty());
    }

    #[test]
    fn sending_is_high_risk_and_names_the_person_and_text() {
        let (t, _) = tool();
        let a = t
            .assess(&json!({"contact": "Алексей", "text": "Привет"}))
            .unwrap();
        assert_eq!(a.level, RiskLevel::High);
        assert!(a.summary.contains("Алексей"));
        assert!(a.target.contains("Привет"));
    }

    #[tokio::test]
    async fn without_the_screen_it_opens_the_chat_and_sends_only_when_confirmed() {
        let (t, f) = tool();
        let out = run(&t, json!({"contact": "Алексей Новиков", "text": "Привет"}))
            .await
            .unwrap()
            .text;
        assert!(out.contains("Ничего не отправила"), "{out}");
        // Esc, Esc, Ctrl+F, Ctrl+A, Delete, the name, Enter to open: no second Enter.
        let chords = f.chords.lock().clone();
        assert_eq!(chords.first(), Some(&vec![VK_ESCAPE]));
        assert!(chords.contains(&vec![VK_CONTROL, 0x46]));
        assert_eq!(chords.iter().filter(|c| **c == vec![VK_RETURN]).count(), 1);
        assert_eq!(f.typed.lock().clone(), vec!["Алексей Новиков".to_string()]);

        let out = run(
            &t,
            json!({"contact": "Алексей Новиков", "text": "Привет", "chat_open": true}),
        )
        .await
        .unwrap()
        .text;
        assert!(out.contains("Отправила"), "{out}");
        assert_eq!(f.typed.lock().last().unwrap(), "Привет");
        // The same message again is refused.
        let again = run(
            &t,
            json!({"contact": "Алексей Новиков", "text": "Привет", "chat_open": true}),
        )
        .await;
        assert!(again.is_err());
    }

    #[tokio::test]
    async fn with_the_screen_it_checks_the_header_before_sending() {
        let (t, f) = tool();
        t.0.enabled.store(true, Ordering::Relaxed);
        *f.ocr_text.lock() = "Избранное".into();
        let out = run(&t, json!({"contact": "Алексей Новиков", "text": "Привет"}))
            .await
            .unwrap()
            .text;
        assert!(out.contains("другое"), "{out}");
        assert!(!f.typed.lock().contains(&"Привет".to_string()));

        // The query in the search box reaches the strip: the name is there before
        // and after, so nothing is sent.
        *f.ocr_text.lock() = "Алексей Новиков".into();
        let out = run(&t, json!({"contact": "Алексей Новиков", "text": "Привет"}))
            .await
            .unwrap()
            .text;
        assert!(out.contains("не смогла убедиться"), "{out}");
        assert!(!f.typed.lock().contains(&"Привет".to_string()));
        // The header changes from another chat to the person: sent.
        *f.ocr_seq.lock() = vec!["Избранное".into(), "Алексей Новиков\nбыл(а) недавно".into()];
        let out = run(&t, json!({"contact": "Алексей Новиков", "text": "Привет"}))
            .await
            .unwrap()
            .text;
        assert!(out.contains("отправила"), "{out}");
        assert_eq!(f.typed.lock().last().unwrap(), "Привет");
        assert!(t.0.enabled.load(Ordering::Relaxed));
    }

    #[tokio::test]
    async fn a_picture_goes_through_the_clipboard_with_its_caption() {
        let (t, f) = tool();
        let d = tempfile::tempdir().unwrap();
        let cat = d.path().join("кот.jpg");
        std::fs::write(&cat, b"jpg").unwrap();
        *f.clipboard.lock() = "старый текст".into();
        let args = json!({"contact": "АлкоГЕЙмеры", "file": cat.to_string_lossy(), "text": "Котик", "chat_open": true});
        let a = t.assess(&args).unwrap();
        assert!(
            a.target.contains("файл кот.jpg с подписью «Котик»"),
            "{}",
            a.target
        );
        let out = run(&t, args).await.unwrap().text;
        assert!(out.contains("файл «кот.jpg» с подписью «Котик»"), "{out}");
        assert_eq!(*f.clip_files.lock(), vec![cat.clone()]);
        let chords = f.chords.lock().clone();
        let paste = chords
            .iter()
            .position(|c| *c == vec![VK_CONTROL, VK_V])
            .unwrap();
        let enter = chords.iter().rposition(|c| *c == vec![VK_RETURN]).unwrap();
        assert!(paste < enter);
        assert_eq!(f.typed.lock().last().unwrap(), "Котик");
        // The user's own clipboard text comes back.
        assert_eq!(*f.clipboard.lock(), "старый текст");
        assert!(t
            .assess(&json!({"contact": "А", "file": "C:\\нет\\такого.jpg"}))
            .is_err());
        assert!(t.assess(&json!({"contact": "А"})).is_err());
    }

    #[tokio::test]
    async fn the_marked_clipboard_comes_back_and_her_pastes_stay_out_of_history() {
        let (t, f) = tool();
        let history = t.0.ui.clips.clone();
        *f.clip_watch.lock() = Some(history.clone());
        let d = tempfile::tempdir().unwrap();
        let cat = d.path().join("кот.jpg");
        std::fs::write(&cat, b"jpg").unwrap();
        // A password copied in a password manager: marked, out of history.
        *f.clipboard.lock() = "unrated-bloating-shrimp".into();
        *f.clip_private.lock() = true;
        let args = json!({"contact": "Аня", "file": cat.to_string_lossy(), "text": "Котик 🙂", "chat_open": true});
        run(&t, args).await.unwrap();
        assert_eq!(*f.clipboard.lock(), "unrated-bloating-shrimp");
        assert!(*f.clip_private.lock(), "the marks come back");
        assert!(history.is_empty(), "{:?}", history.find("", 5));
        assert!(history.paused(), "the history keeps quiet a little after");
    }

    #[tokio::test]
    async fn the_clipboard_comes_back_after_an_error_or_a_stop() {
        let (t, f) = tool();
        let w = t.telegram().unwrap();
        let d = tempfile::tempdir().unwrap();
        let cat = d.path().join("кот.jpg");
        std::fs::write(&cat, b"jpg").unwrap();
        *f.clipboard.lock() = "старый текст".into();
        *f.chord_error.lock() = Some(vec![VK_RETURN]);
        assert!(t.send_here(&w, "", Some(&cat)).await.is_err());
        assert_eq!(*f.clipboard.lock(), "старый текст");

        // «Стоп» while Telegram opens its sending box: the future is dropped.
        *f.chord_error.lock() = None;
        f.clip_files.lock().clear();
        let stopped = tokio::time::timeout(
            Duration::from_millis(900),
            t.send_here(&w, "Котик", Some(&cat)),
        )
        .await;
        assert!(stopped.is_err(), "stopped before the end");
        assert_eq!(
            *f.clip_files.lock(),
            vec![cat],
            "the file was in the clipboard"
        );
        assert_eq!(*f.clipboard.lock(), "старый текст");
    }

    #[tokio::test]
    async fn a_path_in_the_text_never_goes_as_the_caption_of_the_file() {
        let (t, f) = tool();
        let d = tempfile::tempdir().unwrap();
        let cat = d.path().join("кот.jpg");
        std::fs::write(&cat, b"jpg").unwrap();
        let file = cat.to_string_lossy().to_string();
        let announce = format!("[Прикрепляю картинку: {file}]");
        let args = json!({"contact": "Аня", "file": file, "text": announce, "chat_open": true});
        assert_eq!(t.assess(&args).unwrap().target, "файл кот.jpg");
        run(&t, args).await.unwrap();
        assert!(f.typed.lock().is_empty(), "{:?}", f.typed.lock());

        let args = json!({"contact": "Аня", "file": file, "text": format!("Котик {file}"), "chat_open": true});
        assert_eq!(t.parts(&args).unwrap().0, "Котик");
    }

    #[test]
    fn a_path_written_into_the_text_is_found() {
        let (rest, path) = attachment_in(
            r"[Прикрепляю картинку: C:\Users\artem\Pictures\Mika\2026-11-13T15-09-06 Милый и пушистый рыжий котёнок.jpg]",
        )
        .unwrap();
        assert_eq!(rest, "");
        assert!(
            path.ends_with("2026-11-13T15-09-06 Милый и пушистый рыжий котёнок.jpg"),
            "{path:?}"
        );
        let (rest, _) = attachment_in(r"Смотрите, какой кот! C:\Pics\кот.PNG").unwrap();
        assert_eq!(rest, "Смотрите, какой кот!");
        assert!(attachment_in("Встречаемся в 15:00 у входа").is_none());
    }

    #[tokio::test]
    async fn a_path_in_the_text_of_an_existing_file_is_sent_as_the_file() {
        let (t, f) = tool();
        let d = tempfile::tempdir().unwrap();
        let cat = d.path().join("кот.jpg");
        std::fs::write(&cat, b"jpg").unwrap();
        let text = format!("[Прикрепить файл: {}]", cat.display());
        let args = json!({"contact": "А", "text": text, "chat_open": true});
        assert!(t.assess(&args).unwrap().target.starts_with("файл кот.jpg"));
        run(&t, args).await.unwrap();
        assert_eq!(*f.clip_files.lock(), vec![cat]);
        // Nothing typed besides the paste: the announcement is not sent as text.
        assert!(f.typed.lock().is_empty(), "{:?}", f.typed.lock());
    }

    #[tokio::test]
    async fn without_telegram_it_says_to_open_it() {
        let (t, f) = tool();
        f.windows.lock().clear();
        let e = run(&t, json!({"contact": "А", "text": "Б"}))
            .await
            .unwrap_err();
        assert!(e.to_string().contains("open_app"), "{e}");
    }
}
