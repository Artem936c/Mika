//! Drag only between two previously read, named controls of the same grant.
//! A physical gesture is reported separately from its application-level effect.
use super::*;

pub struct UiDragTool(pub UiEnv);

fn pair(args: &Value) -> Result<(u32, u32), ToolError> {
    let from = index_arg(args, "from")?.unwrap_or(0);
    let to = index_arg(args, "to")?.unwrap_or(0);
    if from == 0 || to == 0 || from == to {
        return Err(ToolError::BadArguments(
            "Нужны разные номера источника и цели из одного чтения окна.".into(),
        ));
    }
    Ok((from, to))
}

fn endpoints(nodes: &[UiNode], from: u32, to: u32) -> Result<[UiNode; 2], ToolError> {
    let one = |n| {
        let Some(control) = nodes
            .iter()
            .find(|v| v.n == n && v.enabled && !v.name.trim().is_empty())
        else {
            return Err(failed(
                "Нужны два доступных элемента с подписями. Перечитай окно.",
            ));
        };
        if consequential(&control.name)
            || matches!(
                control.role.to_ascii_lowercase().as_str(),
                "window" | "edit" | "password" | "passwordbox"
            )
        {
            return Err(failed(
                "Эта цель не поддерживает безопасное перетаскивание.",
            ));
        }
        Ok(control.clone())
    };
    Ok([one(from)?, one(to)?])
}

impl UiDragTool {
    fn selection(&self, args: &Value) -> Result<(WindowInfo, [UiNode; 2]), ToolError> {
        let (a, b) = pair(args)?;
        let ctx = current().ok_or(ToolError::Cancelled)?;
        let goal = ctx.goal().ok_or(ToolError::Cancelled)?;
        if !goal.permits_tool("ui_drag") || goal.background_only {
            return Err(failed("Поручение не разрешает перетаскивание мышью."));
        }
        let w = self.0.target(args)?;
        if is_chat(&w.process) {
            return Err(failed(
                "Нельзя передавать вложения перетаскиванием в мессенджере.",
            ));
        }
        let tree = self
            .0
            .previous(w.id)
            .ok_or_else(|| failed("Сначала прочитай выбранное окно."))?;
        Ok((w, endpoints(&tree, a, b)?))
    }
}

async fn rectangles(env: &UiEnv, id: u64, [a, b]: &[UiNode; 2]) -> Result<[Rect; 2], ToolError> {
    let (from, to) = (a.n, b.n);
    let ui = env.ui.clone();
    let pair = tokio::task::spawn_blocking(captured(move || {
        Ok::<_, String>([ui.rect(id, from)?, ui.rect(id, to)?])
    }))
    .await
    .map_err(|e| failed(e.to_string()))?
    .map_err(failed)?;
    let [first, last] = pair;
    if pair.iter().any(|v| {
        v.w <= 0 || v.h <= 0 || v.x.checked_add(v.w).is_none() || v.y.checked_add(v.h).is_none()
    }) || first.center() == last.center()
    {
        return Err(failed("Не удалось разделить источник и цель на экране."));
    }
    Ok(pair)
}

#[async_trait]
impl Tool for UiDragTool {
    fn spec(&self) -> ToolSpec {
        spec("ui_drag","Перетащить элемент from в область to. Оба номера с подписями из одного ui_read в разрешённом окне. Не применять для отправки, удаления или переноса между программами. Сверь результат по состоянию окна перед ответом.",props(&[
            ("from",json!({"type":"integer","minimum":1,"description":"Номер перетаскиваемого элемента"})),
            ("to",json!({"type":"integer","minimum":1,"description":"Номер области назначения"})),
        ],&["from","to"]))
    }
    fn assess(&self, args: &Value) -> Result<Assessment, ToolError> {
        let (w, [source, destination]) = self.selection(args)?;
        self.0.act(
            &w,
            "Перетащить мышью",
            format!(
                "«{}» → «{}» · {}",
                truncate(&source.name, 60),
                truncate(&destination.name, 60),
                label(&w)
            ),
            true,
        )
    }
    async fn run(
        &self,
        args: Value,
        _approval: Approval,
        cancel: CancellationToken,
    ) -> Result<ToolOutput, ToolError> {
        let (w, original) = self.selection(&args)?;
        let id = w.id;
        let step = Step::prepare(&self.0, id)?;
        let [source, destination] = &original;
        for node in &original {
            step.method(search_label(&node.name))?;
            step.node(node.n, true).await?;
        }
        let verify = || {
            let current = self.0.previous(id).ok_or(ToolError::Cancelled)?;
            if endpoints(&current, source.n, destination.n)? != original {
                return Err(failed(
                    "Источник или цель изменились. Прочитай окно заново.",
                ));
            }
            if cancel.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            step.verify()
        };
        verify()?;
        let [start, end] = rectangles(&self.0, id, &original).await?;
        let before = self.0.foreign_windows();
        self.0.show_target(id, start)?;
        {
            let _lease = step
                .foreground("Нужно переместить указатель между двумя элементами одного окна.")
                .await?;
            step.same_node(source.n, start).await?;
            step.same_node(destination.n, end).await?;
            verify()?;
            if rectangles(&self.0, id, &original).await? != [start, end] {
                return Err(failed("Цель сдвинулась. Перетаскивание отменено."));
            }
            let hit = Hit::new(start.center(), Some((source.n, start)));
            step.pointer(
                hit,
                Motion::Drag(end.center()),
                Some((destination.n, end)),
                &cancel,
            )
            .await?;
        }
        step.verify()?;
        let report = self.0.outcome(&w, &before).await;
        Ok(ToolOutput::new(format!("Выполнила жест, кнопка отпущена. Сверь перенос по состоянию программы. Не повторяй жест при неопределённом результате.\n{report}")))
    }
}
