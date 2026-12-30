//! A selection is a range, not a clipboard snapshot. Reading it must not
//! synthesize Ctrl+C (in terminals it can interrupt a running program).
use super::Direct;
use mika_core::work_order::WindowSource;

use crate::selection_ref::validate_selection;
pub use crate::selection_ref::SelectionRef as SelectedText;

use crate::{cliphist::ClipLoan, desktop_route::Step};
use mika_core::work_order::{captured, current};
const CHANGED: &str = "Выделение или окно изменилось. Выдели текст заново.";
const PROTECTED: &str = "Не удалось подтвердить, что выделение находится в обычном текстовом поле.";

impl Direct {
    /// Bind metadata to the physical shortcut, before an async worker can
    /// wait behind another command. No field or pixels are read here.
    pub fn selection_target(&self) -> Result<WindowSource, String> {
        let w = self.front().map_err(|_| CHANGED)?;
        crate::observation::select(&*self.ui.windows, &w).map_err(|_| CHANGED.to_owned())
    }

    fn selection_step(&self, source: &WindowSource) -> Result<Step<'_>, String> {
        let ctx = current().ok_or(CHANGED)?;
        if !ctx.orders.allow_source(ctx.stamp, source.clone()) {
            return Err(CHANGED.into());
        }
        Step::prepare(&self.ui, source.id.handle).map_err(|_| CHANGED.into())
    }

    fn range(&self, source: &WindowSource, previous: Option<u64>) -> Result<(u64, String), String> {
        let check = || {
            if self.selection_target()? != *source {
                return Err(CHANGED.to_owned());
            }
            crate::desktop_route::verified(&*self.ui.windows, source.id.handle)
                .map_err(|_| CHANGED.to_owned())
        };
        check()?;
        self.typing_target().map_err(|_| PROTECTED)?;
        check()?;
        let (key, text) = self.ui.ui.selected_text(source.id.handle, previous)?;
        check()?;
        if previous.is_some_and(|p| p != key) || key == 0 {
            return Err(CHANGED.into());
        }
        if text.trim().is_empty() {
            return Err("Выдели текст в исходном окне.".into());
        }
        if text.chars().count() > 8000 || text.contains('\0') {
            return Err("Выдели фрагмент до 8 000 символов.".into());
        }
        Ok((key, text))
    }

    pub async fn read_selection(&self, source: WindowSource) -> Result<SelectedText, String> {
        let clipboard_revision = self.ui.clipboard.as_ref().and_then(|c| c.sequence());
        let step = self.selection_step(&source)?;
        self.keys_up().await.map_err(|_| CHANGED)?;
        step.verify().map_err(|_| CHANGED)?;
        let this = self.clone();
        let expected = source.clone();
        let (key, text) =
            tokio::task::spawn_blocking(captured(move || this.range(&expected, None)))
                .await
                .map_err(|_| CHANGED)??;
        step.verify().map_err(|_| CHANGED)?;
        Ok(SelectedText {
            source,
            text,
            key,
            clipboard_revision,
        })
    }

    pub async fn paste_selection(
        &self,
        selection: &SelectedText,
        text: &str,
    ) -> Result<(), String> {
        self.paste_selection_if(selection, text, || true).await
    }

    /// A visual command may be revised while its foreground prompt is open.
    /// Revalidate the owner's review before every externally visible step,
    /// including on a worker that has outlived its calling future.
    pub async fn paste_selection_if(
        &self,
        selection: &SelectedText,
        text: &str,
        permit: impl Fn() -> bool + Send + 'static,
    ) -> Result<(), String> {
        if !permit() {
            return Err(CHANGED.into());
        }
        if text.trim().is_empty() || text.contains('\0') || text.chars().count() > 24000 {
            return Err("Нет результата для вставки.".into());
        }
        let step = self.selection_step(&selection.source)?;
        let _lease = step
            .foreground("Чтобы заменить выделенный фрагмент, нужно вернуться в исходное окно.")
            .await
            .map_err(|e| e.to_string())?
            .ok_or(CHANGED)?;
        self.keys_up().await.map_err(|_| CHANGED)?;
        step.ready(None).map_err(|_| CHANGED)?;
        if !permit() {
            return Err(CHANGED.into());
        }
        let this = self.clone();
        let original = selection.clone();
        let text = text.to_owned();
        tokio::task::spawn_blocking(captured(move || {
            let guard = Step::prepare(&this.ui, original.source.id.handle).map_err(|_| CHANGED)?;
            let ready = || {
                if !permit() {
                    return Err(CHANGED.to_owned());
                }
                guard.ready(None).map_err(|_| CHANGED.to_owned())
            };
            ready()?;
            let clipboard = this
                .ui
                .clipboard
                .as_ref()
                .ok_or("Буфер обмена недоступен.")?;
            let reread = |clipboard_revision: Option<u32>| {
                ready()?;
                let (key, text) = this.range(&original.source, Some(original.key))?;
                let source = this.selection_target()?;
                if !validate_selection(
                    &original,
                    &SelectedText {
                        key,
                        text,
                        source,
                        clipboard_revision,
                    },
                ) {
                    return Err(CHANGED.to_string());
                }
                ready()
            };
            let revision = original.clipboard_revision.ok_or(CHANGED)?;
            reread(clipboard.sequence())?;
            let loan = ClipLoan::stage(clipboard.clone(), &this.ui.clips, revision, &text)?;
            // Other apps and clipboard managers may react to the staging
            // write. Check the field, document, range and payload once more.
            if !loan.owns_staged_text() || clipboard.get()? != text {
                return Err(CHANGED.into());
            }
            reread(Some(revision))?;
            if !loan.owns_staged_text() || this.ui.input.modifiers_down() {
                return Err(CHANGED.into());
            }
            ready()?;
            // From here an external effect is possible even if SendInput reports
            // a partial failure. Never re-send, and don't keep the clipboard
            // on loan while waiting for the provider to answer.
            let unverified = || {
                "Не смогла подтвердить вставку. Проверь исходное поле. Повторять не буду."
                    .to_string()
            };
            this.ui
                .input
                .chord(&[0x11, 0x56])
                .map_err(|_| unverified())?;
            std::thread::sleep(std::time::Duration::from_millis(400));
            drop(loan);
            let current = || {
                ready().is_ok()
                    && this
                        .selection_target()
                        .is_ok_and(|now| now == original.source)
            };
            if !current()
                || !this
                    .ui
                    .ui
                    .confirms_paste(original.source.id.handle, original.key, &text)
                || !current()
            {
                return Err(unverified());
            }
            Ok(())
        }))
        .await
        .map_err(|_| CHANGED)?
    }
}
#[cfg(test)]
mod tests {
    use super::super::tests::{direct, notepad};
    use super::*;
    use crate::testing::Fakes;
    use mika_core::{
        confirm::{Answer, Confirmations, DecidedBy},
        state::StateHandle,
        work_order::WorkOrders,
        EventBus,
    };
    use std::sync::Arc;
    fn setup() -> (Direct, Arc<Fakes>, WorkOrders, Arc<Confirmations>) {
        let (d, f) = direct();
        f.windows.lock().push(notepad());
        f.window_bounds.lock().insert(7, crate::testing::FAKE_RECT);
        *f.selected_range.lock() = Some((81, "вот текст".into()));
        *f.clipboard.lock() = "моё".into();
        let bus = EventBus::new(32);
        let questions = Confirmations::new(bus.clone(), StateHandle::new(bus.clone()));
        let orders = WorkOrders::new(bus).with_confirmations(questions.clone());
        (d.with_orders(orders.clone()), f, orders, questions)
    }
    #[tokio::test]
    async fn selection_does_not_copy_the_wrong_field_or_a_truncated_value() {
        for case in [
            "password", "unknown", "empty", "oversize", "changed", "valid",
        ] {
            let (d, f, orders, _) = setup();
            let source = d.selection_target().unwrap();
            match case {
                "password" => *f.focused_password.lock() = true,
                "unknown" => *f.password_unknown.lock() = true,
                "empty" => *f.selected_range.lock() = Some((81, " ".into())),
                "oversize" => *f.selected_range.lock() = Some((81, "ф".repeat(8001))),
                "changed" => f.foreground.lock().as_mut().unwrap().title = "Другой документ".into(),
                _ => {}
            }
            assert!(d.read_selection(source.clone()).await.is_err());
            let read = orders
                .local_control("Выделение", d.read_selection(source))
                .await
                .unwrap();
            if case == "valid" {
                assert_eq!(read.unwrap().text, "вот текст");
            } else {
                assert!(read.is_err(), "{case}");
            }
            assert!(f.chords.lock().is_empty());
            assert!(f.focused.lock().is_empty());
            assert_eq!(*f.clipboard.lock(), "моё");
        }
    }

    #[tokio::test]
    async fn selection_changed_blocks_replace_during_clipboard_loan() {
        for what in ["selection", "before", "during", "after"] {
            let (d, f, orders, questions) = setup();
            let sel = orders
                .local_control("Выделение", d.read_selection(d.selection_target().unwrap()))
                .await
                .unwrap()
                .unwrap();
            *f.foreground.lock() = None;
            let respond = async {
                while questions.pending().is_none() {
                    tokio::task::yield_now().await;
                }
                let confirm = questions.pending().unwrap();
                match what {
                    "selection" => *f.after_put_range.lock() = Some((82, "вот текст".into())),
                    "before" => {
                        *f.clipboard.lock() = "из другого окна".into();
                        *f.clipboard_sequence.lock() += 1;
                    }
                    "during" => *f.after_put_copy.lock() = Some("из другого окна".into()),
                    _ => {}
                }
                questions
                    .answer(confirm.id, Answer::Once, DecidedBy::Button)
                    .unwrap();
                if what == "after" {
                    *f.pasted_range.lock() = Some((81, "изменено".into()));
                    while f.chords.lock().is_empty() {
                        tokio::task::yield_now().await;
                    }
                    *f.clipboard.lock() = "из другого окна".into();
                    *f.clipboard_sequence.lock() += 1;
                }
            };
            let action = orders.local_control("Вставка", d.paste_selection(&sel, "изменено"));
            let (done, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
                tokio::join!(action, respond)
            })
            .await
            .unwrap();
            assert_eq!(matches!(done, Some(Ok(()))), what == "after", "{what}");
            assert_eq!(f.chords.lock().len(), usize::from(what == "after"));
            assert_eq!(
                f.clipboard.lock().as_str(),
                if what == "selection" {
                    "моё"
                } else {
                    "из другого окна"
                }
            );
            if what == "before" {
                assert_eq!(*f.clipboard_sequence.lock(), 1);
            }
        }
    }

    #[tokio::test]
    async fn selection_paste_waits_for_focus_and_verifies_the_original_range() {
        for case in [
            "deny",
            "stop",
            "changed",
            "moved",
            "password",
            "title",
            "valid",
            "ignored",
            "other_range",
            "partial",
            "version",
        ] {
            let (d, f, orders, questions) = setup();
            let sel = orders
                .local_control("Выделение", d.read_selection(d.selection_target().unwrap()))
                .await
                .unwrap()
                .unwrap();
            *f.foreground.lock() = None;
            let revoked = tokio_util::sync::CancellationToken::new();
            let permit = revoked.clone();
            let respond = async {
                while questions.pending().is_none() {
                    tokio::task::yield_now().await;
                }
                let prompt = questions.pending().unwrap();
                assert_eq!(prompt.tool, "desktop_focus");
                assert!(f.focused.lock().is_empty() && f.chords.lock().is_empty());
                match case {
                    "stop" => {
                        assert_eq!(orders.stop_control(), 1);
                        return;
                    }
                    "changed" => *f.selected_range.lock() = Some((81, "уже другое".into())),
                    "version" => revoked.cancel(),
                    "moved" => *f.selected_range.lock() = Some((82, "вот текст".into())),
                    "password" => *f.focused_password.lock() = true,
                    "title" => f.windows.lock()[0].title = "Новое окно".into(),
                    _ => {}
                }
                questions
                    .answer(
                        prompt.id,
                        if case == "deny" {
                            Answer::Deny
                        } else {
                            Answer::Once
                        },
                        DecidedBy::Button,
                    )
                    .unwrap();
            };
            *f.pasted_range.lock() = match case {
                "valid" => Some((81, "ответ".into())),
                "other_range" => Some((82, "ответ".into())),
                "partial" => Some((81, "отв".into())),
                _ => None,
            };
            let action = orders.local_control(
                "Вставка",
                d.paste_selection_if(&sel, "ответ", move || !permit.is_cancelled()),
            );
            let (done, ()) = tokio::time::timeout(std::time::Duration::from_secs(3), async {
                tokio::join!(action, respond)
            })
            .await
            .unwrap();
            assert_eq!(
                matches!(done, Some(Ok(()))),
                case == "valid",
                "{case} {done:?}"
            );
            assert_eq!(
                f.chords.lock().len(),
                usize::from(matches!(
                    case,
                    "valid" | "ignored" | "other_range" | "partial"
                )),
                "{case}"
            );
            if matches!(case, "ignored" | "other_range" | "partial") {
                assert!(
                    matches!(&done, Some(Err(message)) if message.contains("проверь") || message.contains("Проверь")),
                    "{done:?}"
                );
                assert_eq!(*f.clipboard.lock(), "моё");
            }
            if case == "valid" {
                assert_eq!(*f.chords.lock(), [vec![0x11, 0x56]]);
            }
            if matches!(case, "stop" | "deny" | "title") {
                assert!(f.focused.lock().is_empty());
            }
            assert_eq!(*f.clipboard.lock(), "моё");
            assert!(orders.active().is_empty());
        }
    }
}
