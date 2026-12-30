//! A temporary, explicitly armed window indicator. No action tool gets this
//! capability. The anchor, labels and window metadata stay in the local order.
use crate::observation::{clip, probe, FrameId, ObserveError, WindowScope};
use crate::sys::{Rect, ToolEnv};
use mika_core::target_grid::{Area, Guide, Mode, Tag};
use mika_core::work_order::{current, OrderContext, WindowSource};
use serde::Serialize;
use std::sync::{atomic::Ordering, Arc};
use tokio_util::sync::CancellationToken;
pub mod hub;
mod value;
pub use value::{Indicator, Reading, Stage, Unit};
#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, ObserveError>;

#[derive(Debug, Copy, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case", tag = "state", content = "reading")]
pub enum FieldObservation {
    Value(Reading),
    NeedsField,
    Stopped,
}

#[derive(Clone, Serialize)]
pub struct Selection {
    pub generation: u64,
    pub display: u8,
    pub fields: Vec<Unit>,
}

/// Not a window handle or reusable selector. Invalid outside its original binding.
pub struct Anchor {
    owner: Arc<()>,
    key: value::Key,
    crop: Option<[f64; 4]>,
}

struct Shown {
    generation: u64,
    fields: Vec<Indicator>,
    frame: FrameId,
}

pub struct FieldBinding {
    owner: Arc<()>,
    env: ToolEnv,
    ctx: OrderContext,
    source: WindowSource,
    stop: CancellationToken,
    shown: Option<Shown>,
}

fn area(r: Rect) -> Area {
    Area {
        x: r.x,
        y: r.y,
        w: r.w,
        h: r.h,
    }
}

impl Drop for FieldBinding {
    fn drop(&mut self) {
        self.close();
    }
}

impl FieldBinding {
    pub fn new(env: &ToolEnv, source: WindowSource) -> Result<Self> {
        let ctx = current().ok_or(ObserveError::Unconfirmed)?;
        if source.process.eq_ignore_ascii_case(&crate::own_process())
            || source.id.pid == std::process::id()
            || !ctx.orders.is_field_source(ctx.stamp, &source)
            || probe(&*env.windows, source.id.handle).as_ref() != Some(&source)
        {
            return Err(ObserveError::Unconfirmed);
        }
        Ok(Self {
            owner: Arc::new(()),
            env: env.clone(),
            stop: ctx.control_lifetime(),
            ctx,
            source,
            shown: None,
        })
    }

    pub fn dismiss(&mut self) {
        if let Some(shown) = self.shown.take() {
            self.ctx.orders.targets.dismiss(shown.generation);
        }
    }

    fn close(&mut self) {
        self.stop.cancel();
        self.dismiss();
    }

    fn check(&self) -> Result<()> {
        if self.stop.is_cancelled()
            || !current().is_some_and(|c| self.ctx.same_order(&c))
            || !self
                .ctx
                .orders
                .is_field_source(self.ctx.stamp, &self.source)
        {
            return Err(ObserveError::Unconfirmed);
        }
        Ok(())
    }

    fn frame(&mut self) -> Result<(WindowScope, FrameId)> {
        self.check()?;
        let env = &self.env;
        let Some(fresh) = probe(&*env.windows, self.source.id.handle) else {
            self.close();
            return Err(ObserveError::Changed);
        };
        if fresh != self.source {
            if !self
                .ctx
                .orders
                .move_field(self.ctx.stamp, &self.source, &fresh)
            {
                self.close();
                return Err(ObserveError::Changed);
            }
            self.source = fresh;
        }
        let scope = WindowScope::field(env, self.source.clone());
        let frame = scope.verify()?;
        if !area(frame.bounds).valid() {
            return Err(ObserveError::InvalidFrame);
        }
        Ok((scope, frame))
    }

    fn fields(&mut self) -> Result<(FrameId, Vec<Indicator>)> {
        let (scope, frame) = self.frame()?;
        let fields = self.env.ui.indicators(self.source.id.handle);
        self.check()?;
        scope.unchanged(&frame)?;
        let mut fields = fields.map_err(|_| ObserveError::Unavailable)?;
        fields.retain(|f| area(f.bounds).valid() && clip(f.bounds, frame.bounds) == Some(f.bounds));
        fields.sort_by_key(|f| (f.bounds.y, f.bounds.x));
        Ok((frame, fields))
    }

    /// Only geometry on the click-through layer, no names, field values or
    /// clickable marks. Numbering never modifies a UIA action snapshot.
    pub fn number(&mut self) -> Result<Selection> {
        self.dismiss();
        let book = self.ctx.orders.targets.clone();
        let revision = book.revision();
        let (frame, mut fields) = self.fields()?;
        let mut guide = self.guide(Mode::Fields)?;
        let display = guide.frame.display.id;
        let m = guide.frame.display.bounds;
        let monitor = Rect {
            x: m.x,
            y: m.y,
            w: m.w,
            h: m.h,
        };
        let windows = &*self.env.windows;
        fields.retain(|item| {
            let (x, y) = area(item.bounds).center();
            clip(item.bounds, monitor) == Some(item.bounds)
                && windows.owns_point(self.source.id.handle, x, y)
        });
        if fields.len() > 99 {
            return Err(ObserveError::Unavailable);
        }
        if fields.is_empty() {
            return Ok(Selection {
                generation: 0,
                display,
                fields: vec![],
            });
        }
        guide.frame.tags = fields
            .iter()
            .enumerate()
            .map(|(n, item)| Tag {
                n: (n + 1) as u8,
                area: area(item.bounds),
            })
            .collect();
        let units = fields.iter().map(|v| v.key.unit).collect();
        let generation = self.show(revision, guide, fields, frame)?;
        Ok(Selection {
            generation,
            display,
            fields: units,
        })
    }

    fn guide(&self, mode: Mode) -> Result<Guide> {
        let windows = &*self.env.windows;
        let (n, monitor) = windows
            .monitor_bounds()
            .into_iter()
            .enumerate()
            .find(|(_, r)| [r.x, r.y, r.w, r.h] == self.source.display)
            .ok_or(ObserveError::Moved)?;
        let scale = windows.monitor_scale(monitor);
        if !(0.5..=8.).contains(&scale) || n >= 64 {
            return Err(ObserveError::InvalidFrame);
        }
        let display = (n + 1) as u8;
        let layout = crate::target_grid::layout(windows, monitor);
        let mut guide = Guide::grid(display, area(monitor), scale, layout);
        guide.source = Some(self.source.clone());
        guide.frame.mode = mode;
        Ok(guide)
    }

    fn show(
        &mut self,
        revision: u64,
        guide: Guide,
        fields: Vec<Indicator>,
        frame: FrameId,
    ) -> Result<u64> {
        self.check()?;
        if !crate::target_grid::unchanged(&*self.env.windows, &guide) {
            return Err(ObserveError::Moved);
        }
        let generation = self
            .ctx
            .orders
            .targets
            .publish(revision, guide, self.stop.child_token())
            .ok_or(ObserveError::Moved)?;
        self.shown = Some(Shown {
            generation,
            fields,
            frame,
        });
        Ok(generation)
    }

    /// An explicit local crop request opens the rubber band only on the
    /// visible part of this window. No pixels are read during selection.
    pub fn show_crop(&mut self) -> Result<u64> {
        self.pixels_enabled()?;
        self.dismiss();
        let revision = self.ctx.orders.targets.revision();
        let (_, frame) = self.frame()?;
        let mut guide = self.guide(Mode::Fragment)?;
        let m = guide.frame.display.bounds;
        let monitor = Rect {
            x: m.x,
            y: m.y,
            w: m.w,
            h: m.h,
        };
        let visible = self
            .env
            .windows
            .bounds(self.source.id.handle)
            .ok_or(ObserveError::Hidden)?;
        let bounds = clip(visible, frame.bounds)
            .and_then(|r| clip(r, monitor))
            .ok_or(ObserveError::Hidden)?;
        if bounds.w < 60 || bounds.h < 42 {
            return Err(ObserveError::Hidden);
        }
        guide.frame.tags.push(Tag {
            n: 1,
            area: area(bounds),
        });
        self.show(revision, guide, vec![], frame)
    }

    pub fn choose_crop(&mut self, generation: u64, [x0, y0, x1, y1]: [f64; 4]) -> Result<Anchor> {
        let guide = self.confirmed(generation)?;
        if guide.frame.mode != Mode::Fragment
            || ![x0, y0, x1, y1].iter().all(|n| (0.0..=1.0).contains(n))
        {
            return Err(ObserveError::InvalidFrame);
        }
        let view = guide.frame.tags[0].area;
        let (_, frame) = self.frame()?;
        if !self.shown.as_ref().is_some_and(|s| s.frame == frame) {
            return Err(ObserveError::Moved);
        }
        let b = frame.bounds;
        let x = |f: f64| (f64::from(view.x - b.x) + f * f64::from(view.w)) / f64::from(b.w);
        let y = |f: f64| (f64::from(view.y - b.y) + f * f64::from(view.h)) / f64::from(b.h);
        let fractions = [x(x0), y(y0), x(x1), y(y1)];
        let r = region(b, fractions).ok_or(ObserveError::InvalidFrame)?;
        for dx in [0, r.w / 2, r.w - 1] {
            for dy in [0, r.h / 2, r.h - 1] {
                if !self.env.windows.owns_point(
                    self.source.id.handle,
                    b.x + r.x + dx,
                    b.y + r.y + dy,
                ) {
                    return Err(ObserveError::Hidden);
                }
            }
        }
        self.confirmed(generation)?;
        // Repeat the layout check in the capture itself.
        let key = self.crop(fractions, Some(&frame))?.key;
        self.dismiss();
        Ok(Anchor {
            owner: self.owner.clone(),
            key,
            crop: Some(fractions),
        })
    }

    fn confirmed(&self, generation: u64) -> Result<Arc<Guide>> {
        self.check()?;
        let book = &self.ctx.orders.targets;
        book.current()
            .filter(|g| {
                g.frame.generation == generation
                    && book.presented(generation)
                    && self
                        .shown
                        .as_ref()
                        .is_some_and(|s| s.generation == generation)
                    && crate::target_grid::unchanged(&*self.env.windows, g)
            })
            .ok_or(ObserveError::Moved)
    }

    pub fn choose(&mut self, generation: u64, number: u8) -> Result<Anchor> {
        self.confirmed(generation)?;
        let (frame, items) = self.fields()?;
        let shown = self.shown.as_ref().ok_or(ObserveError::Moved)?;
        if shown.frame != frame {
            return Err(ObserveError::Moved);
        }
        let item = shown
            .fields
            .get(usize::from(number).wrapping_sub(1))
            .ok_or(ObserveError::Unavailable)?;
        let (x, y) = area(item.bounds).center();
        if unique(&items, &item.key)?.bounds != item.bounds
            || !self.env.windows.owns_point(self.source.id.handle, x, y)
        {
            return Err(ObserveError::Moved);
        }
        self.confirmed(generation)?;
        let anchor = Anchor {
            owner: self.owner.clone(),
            key: item.key.clone(),
            crop: None,
        };
        self.dismiss();
        Ok(anchor)
    }

    fn pixels_enabled(&self) -> Result<()> {
        self.check()?;
        self.env
            .shared
            .screen_enabled
            .load(Ordering::Acquire)
            .then_some(())
            .ok_or(ObserveError::Unconfirmed)
    }

    fn crop(&mut self, fractions: [f64; 4], expected: Option<&FrameId>) -> Result<Indicator> {
        self.pixels_enabled()?;
        let (scope, frame) = self.frame()?;
        if expected.is_some_and(|expected| &frame != expected) {
            return Err(ObserveError::Moved);
        }
        let part = region(frame.bounds, fractions).ok_or(ObserveError::InvalidFrame)?;
        let png = self
            .env
            .screen
            .fragment(self.source.id.handle, frame.bounds, part);
        self.pixels_enabled()?;
        scope.unchanged(&frame)?;
        let png = png.map_err(|_| ObserveError::InvalidFrame)?;
        let r = png::Decoder::new(std::io::Cursor::new(&png))
            .read_info()
            .map_err(|_| ObserveError::InvalidFrame)?;
        if r.info().width != part.w as u32 || r.info().height != part.h as u32 {
            return Err(ObserveError::InvalidFrame);
        }
        self.pixels_enabled()?;
        let line = self.env.screen.ocr(&png);
        self.pixels_enabled()?;
        scope.unchanged(&frame)?;
        Indicator::crop(&line.map_err(|_| ObserveError::Unavailable)?, part)
            .ok_or(ObserveError::Unavailable)
    }

    #[cfg(test)]
    fn select_crop(&mut self, fractions: [f64; 4]) -> Result<Anchor> {
        let key = self.crop(fractions, None)?.key;
        self.dismiss();
        Ok(Anchor {
            owner: self.owner.clone(),
            key,
            crop: Some(fractions),
        })
    }

    fn read(&mut self, anchor: &Anchor) -> Result<Reading> {
        if !Arc::ptr_eq(&self.owner, &anchor.owner) {
            return Err(ObserveError::Unconfirmed);
        }
        if let Some(crop) = anchor.crop {
            let item = self.crop(crop, None)?;
            return (item.key == anchor.key)
                .then_some(item.value)
                .ok_or(ObserveError::Unavailable);
        }
        let (_, items) = self.fields()?;
        Ok(unique(&items, &anchor.key)?.value)
    }

    pub fn observe_field(&mut self, anchor: &Anchor) -> FieldObservation {
        match self.read(anchor) {
            Ok(value) => FieldObservation::Value(value),
            Err(ObserveError::Unavailable | ObserveError::Moved | ObserveError::InvalidFrame) => {
                FieldObservation::NeedsField
            }
            Err(_) => {
                self.close();
                FieldObservation::Stopped
            }
        }
    }
}

fn unique<'a>(items: &'a [Indicator], key: &value::Key) -> Result<&'a Indicator> {
    let mut matching = items.iter().filter(|item| &item.key == key);
    let one = matching.next().ok_or(ObserveError::Unavailable)?;
    if matching.next().is_some() {
        return Err(ObserveError::Unavailable);
    }
    Ok(one)
}

/// Round inward. Never include even one pixel outside the user's selection.
fn region(b: Rect, [x0, y0, x1, y1]: [f64; 4]) -> Option<Rect> {
    if ![x0, y0, x1, y1].iter().all(|v| (0.0..=1.0).contains(v))
        || x0 >= x1
        || y0 >= y1
        || (x0 == 0. && y0 == 0. && x1 == 1. && y1 == 1.)
        || !area(b).valid()
    {
        return None;
    }
    let x = (x0 * f64::from(b.w)).ceil() as i32;
    let y = (y0 * f64::from(b.h)).ceil() as i32;
    let w = (x1 * f64::from(b.w)).floor() as i32 - x;
    let h = (y1 * f64::from(b.h)).floor() as i32 - y;
    ((8..=4096).contains(&w) && (6..=4096).contains(&h)).then_some(Rect { x, y, w, h })
}
