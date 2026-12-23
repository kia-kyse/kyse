//! Floating card that doesn't steal the focus: the QR code to send files to the
//! phone and the shortcut cheat sheet (shown while Ctrl is held).

use anyhow::Result;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE};

use crate::anim::approach;
use crate::gfx::{contains, rect, rgba, Align, Font, Gfx, Painter, Rect, Surface};
use crate::theme::{size, Palette};
use crate::widgets;

/// A QR code with what it shares.
#[derive(Debug, Clone, PartialEq)]
pub struct QrView {
    pub title: String,
    pub sub: String,
    pub url: String,
    /// Side in modules, and dark modules, row by row.
    pub size: usize,
    pub modules: Vec<bool>,
}

/// Shortcuts of the app in front, in groups.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetView {
    pub app: String,
    pub groups: Vec<SheetGroup>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SheetGroup {
    pub title: String,
    /// Keys ("Ctrl+T") and what they do.
    pub keys: Vec<(String, String)>,
}

pub(crate) enum CardAction {
    StopSharing,
}

enum Content {
    Qr(QrView),
    Sheet(SheetView),
}

const SH: f32 = 24.0;
const PAD: f32 = 24.0;
const QR_W: f32 = 340.0;
const QR_SIDE: f32 = 236.0;
const BUTTON_H: f32 = 36.0;
const SHEET_COL: f32 = 360.0;
const KEYS_W: f32 = 128.0;
const LINE_H: f32 = 26.0;
const GROUP_GAP: f32 = 14.0;
const SHEET_HEAD: f32 = 64.0;

pub(crate) struct Card {
    pub hwnd: HWND,
    surface: Surface,
    content: Option<Content>,
    pub open: bool,
    alpha: f32,
    window_visible: bool,
    dirty: bool,
    was_animating: bool,
    pos: POINT,
    scale: f32,
    zoom: f32,
    /// Size of the card in DIPs (without the shadow).
    w: f32,
    h: f32,
    hover_button: bool,
}

impl Card {
    pub fn new(hwnd: HWND) -> Result<Self> {
        Ok(Self {
            hwnd,
            surface: Surface::new(1, 1)?,
            content: None,
            open: false,
            alpha: 0.0,
            window_visible: false,
            dirty: false,
            was_animating: false,
            pos: POINT::default(),
            scale: 1.0,
            zoom: 1.0,
            w: 0.0,
            h: 0.0,
            hover_button: false,
        })
    }

    pub fn showing_qr(&self) -> bool {
        self.open && matches!(self.content, Some(Content::Qr(_)))
    }

    pub fn showing_sheet(&self) -> bool {
        self.open && matches!(self.content, Some(Content::Sheet(_)))
    }

    pub fn show_qr(&mut self, view: QrView, geo: &crate::screen::Geometry) -> Result<()> {
        let sub_h = if view.sub.is_empty() { 0.0 } else { 22.0 };
        let h = PAD + 28.0 + sub_h + 16.0 + QR_SIDE + 12.0 + 20.0 + 16.0 + BUTTON_H + PAD;
        self.content = Some(Content::Qr(view));
        self.place(QR_W, h, geo, false)
    }

    pub fn show_sheet(&mut self, view: SheetView, geo: &crate::screen::Geometry) -> Result<()> {
        let columns = sheet_columns(&view.groups);
        let tallest = columns.iter().map(|c| column_height(&view.groups, c)).fold(0.0f32, f32::max);
        let w = PAD * 2.0 + SHEET_COL * columns.len().max(1) as f32 + 24.0 * (columns.len().max(1) - 1) as f32;
        let h = SHEET_HEAD + tallest + PAD;
        self.content = Some(Content::Sheet(view));
        self.place(w, h, geo, true)
    }

    fn place(&mut self, w: f32, h: f32, geo: &crate::screen::Geometry, centered: bool) -> Result<()> {
        self.zoom = crate::theme::text_scale();
        self.scale = geo.scale() * self.zoom;
        self.w = w;
        self.h = h;
        let w_px = ((w + 2.0 * SH) * self.scale).ceil() as i32;
        let h_px = ((h + 2.0 * SH) * self.scale).ceil() as i32;
        if self.surface.width != w_px || self.surface.height != h_px {
            self.surface = Surface::new(w_px, h_px)?;
        }
        let m = geo.work;
        let x = (m.left + m.right - w_px) / 2;
        let y = if centered { (m.top + m.bottom - h_px) / 2 } else { m.top + (m.bottom - m.top) / 6 };
        self.pos = POINT { x, y };
        self.open = true;
        self.hover_button = false;
        self.dirty = true;
        Ok(())
    }

    pub fn close(&mut self) {
        if self.open {
            self.open = false;
            self.dirty = true;
        }
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    fn card(&self) -> Rect {
        rect(SH, SH, SH + self.w, SH + self.h)
    }

    fn button(&self) -> Rect {
        let c = self.card();
        rect(c.left + PAD, c.bottom - PAD - BUTTON_H, c.right - PAD, c.bottom - PAD)
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        let over = self.showing_qr() && contains(&self.button(), x / self.scale, y / self.scale);
        if over != self.hover_button {
            self.hover_button = over;
            self.dirty = true;
        }
    }

    pub fn hovering(&self) -> bool {
        self.hover_button
    }

    pub fn on_click(&mut self, x: f32, y: f32) -> Option<CardAction> {
        if self.showing_qr() && contains(&self.button(), x / self.scale, y / self.scale) {
            self.close();
            return Some(CardAction::StopSharing);
        }
        None
    }

    pub fn tick(&mut self, dt: f32) -> Option<u32> {
        if !self.open && !self.window_visible {
            return None;
        }
        let moving = approach(&mut self.alpha, if self.open { 1.0 } else { 0.0 }, dt, if self.open { 18.0 } else { 26.0 });
        moving.then_some(16)
    }

    pub fn render_if_needed(&mut self, gfx: &mut Gfx, interval: Option<u32>, pal: &Palette) {
        if interval.is_some() || self.was_animating || self.dirty {
            self.render(gfx, pal);
        }
        self.was_animating = interval.is_some();
        self.dirty = false;
    }

    fn render(&mut self, gfx: &mut Gfx, pal: &Palette) {
        if !self.open && self.alpha <= 0.002 {
            if self.window_visible {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                self.window_visible = false;
            }
            if self.surface.width > 1 {
                if let Ok(surface) = Surface::new(1, 1) {
                    self.surface = surface;
                }
            }
            return;
        }
        if let Err(err) = gfx.frame_zoomed(&self.surface, self.zoom, |p| self.draw(p, pal)) {
            tracing::warn!("no pude dibujar la tarjeta: {err:#}");
            return;
        }
        if let Err(err) = self.surface.present(self.hwnd, self.pos, self.alpha) {
            tracing::warn!("UpdateLayeredWindow (tarjeta) falló: {err:#}");
            return;
        }
        if !self.window_visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.window_visible = true;
        }
    }

    fn draw(&self, p: &Painter, pal: &Palette) {
        let card = self.card();
        widgets::shadow(p, pal, card, size::RADIUS_PANEL, 1.0);
        p.fill_round_rect(card, size::RADIUS_PANEL, pal.surface, 1.0);
        p.stroke_round_rect(card, size::RADIUS_PANEL, pal.stroke, 1.0, 1.0);
        match &self.content {
            Some(Content::Qr(view)) => self.draw_qr(p, pal, view),
            Some(Content::Sheet(view)) => self.draw_sheet(p, pal, view),
            None => {}
        }
    }

    fn draw_qr(&self, p: &Painter, pal: &Palette, view: &QrView) {
        let c = self.card();
        let (l, r) = (c.left + PAD, c.right - PAD);
        let mut y = c.top + PAD;
        p.text(&view.title, Font::Title, rect(l, y, r, y + 28.0), Align::Center, pal.text, 1.0);
        y += 28.0;
        if !view.sub.is_empty() {
            p.text(&view.sub, Font::Caption, rect(l, y, r, y + 22.0), Align::Center, pal.text_secondary, 1.0);
            y += 22.0;
        }
        y += 16.0;
        // Always a white background (readers expect dark modules on light).
        let mid = (c.left + c.right) / 2.0;
        let box_r = rect(mid - QR_SIDE / 2.0, y, mid + QR_SIDE / 2.0, y + QR_SIDE);
        p.fill_round_rect(box_r, size::RADIUS_CONTROL, rgba(1.0, 1.0, 1.0, 1.0), 1.0);
        if view.size > 0 {
            // Four modules of margin around it, as the standard requires.
            let cell = QR_SIDE / (view.size + 8) as f32;
            let left = box_r.left + 4.0 * cell;
            let top = box_r.top + 4.0 * cell;
            let ink = rgba(0.0, 0.0, 0.0, 1.0);
            for row in 0..view.size {
                // Consecutive runs of the row in a single rectangle.
                let mut col = 0;
                while col < view.size {
                    if !view.modules[row * view.size + col] {
                        col += 1;
                        continue;
                    }
                    let start = col;
                    while col < view.size && view.modules[row * view.size + col] {
                        col += 1;
                    }
                    let x0 = left + start as f32 * cell;
                    let x1 = left + col as f32 * cell;
                    let y0 = top + row as f32 * cell;
                    p.fill_round_rect(rect(x0, y0, x1 + 0.3, y0 + cell + 0.3), 0.0, ink, 1.0);
                }
            }
        }
        y += QR_SIDE + 12.0;
        p.text(&view.url, Font::Caption, rect(l, y, r, y + 20.0), Align::Center, pal.text_tertiary, 1.0);

        let b = self.button();
        let fill = if self.hover_button { pal.hover } else { pal.control };
        p.fill_round_rect(b, size::RADIUS_CONTROL, fill, 1.0);
        p.stroke_round_rect(b, size::RADIUS_CONTROL, pal.stroke, 1.0, 1.0);
        p.text(t!("Dejar de compartir"), Font::Label, b, Align::Center, pal.text, 1.0);
    }

    fn draw_sheet(&self, p: &Painter, pal: &Palette, view: &SheetView) {
        let c = self.card();
        let (l, r) = (c.left + PAD, c.right - PAD);
        p.text(&tf!("Atajos de {}", view.app), Font::Title, rect(l, c.top + 18.0, r, c.top + 46.0), Align::Left, pal.text, 1.0);
        p.text(t!("Suelta Ctrl para cerrar"), Font::Caption, rect(l, c.top + 18.0, r, c.top + 46.0), Align::Right, pal.text_tertiary, 1.0);
        p.fill_round_rect(rect(c.left, c.top + SHEET_HEAD - 8.0, c.right, c.top + SHEET_HEAD - 7.0), 0.0, pal.divider, 1.0);
        for (ci, column) in sheet_columns(&view.groups).iter().enumerate() {
            let x = l + ci as f32 * (SHEET_COL + 24.0);
            let mut y = c.top + SHEET_HEAD;
            for &gi in column {
                let group = &view.groups[gi];
                p.text(&group.title, Font::Section, rect(x, y, x + SHEET_COL, y + LINE_H), Align::Left, pal.text_secondary, 1.0);
                y += LINE_H;
                for (keys, what) in &group.keys {
                    let chip_w = (p.measure(Font::Caption, keys) + 14.0).min(KEYS_W);
                    let chip = rect(x, y + 3.0, x + chip_w, y + LINE_H - 3.0);
                    p.fill_round_rect(chip, 4.0, pal.control, 1.0);
                    p.stroke_round_rect(chip, 4.0, pal.stroke, 1.0, 1.0);
                    p.text(keys, Font::Caption, chip, Align::Center, pal.text, 1.0);
                    p.text(what, Font::Caption, rect(x + KEYS_W + 10.0, y, x + SHEET_COL, y + LINE_H), Align::Left, pal.text, 1.0);
                    y += LINE_H;
                }
                y += GROUP_GAP;
            }
        }
    }
}

/// Splits the groups into one, two or three columns of similar height.
fn sheet_columns(groups: &[SheetGroup]) -> Vec<Vec<usize>> {
    let total: usize = groups.iter().map(|g| g.keys.len() + 1).sum();
    let count = match total {
        0..=14 => 1,
        15..=34 => 2,
        _ => 3,
    };
    let target = total.div_ceil(count);
    let mut columns: Vec<Vec<usize>> = vec![Vec::new()];
    let mut filled = 0;
    for (i, g) in groups.iter().enumerate() {
        let lines = g.keys.len() + 1;
        if filled > 0 && filled + lines > target && columns.len() < count {
            columns.push(Vec::new());
            filled = 0;
        }
        columns.last_mut().unwrap().push(i);
        filled += lines;
    }
    columns
}

fn column_height(groups: &[SheetGroup], column: &[usize]) -> f32 {
    column.iter().map(|&i| (groups[i].keys.len() + 1) as f32 * LINE_H + GROUP_GAP).sum::<f32>() - GROUP_GAP
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(n: usize) -> SheetGroup {
        SheetGroup { title: "G".into(), keys: (0..n).map(|i| (format!("Ctrl+{i}"), "x".into())).collect() }
    }

    #[test]
    fn sheet_splits_into_balanced_columns() {
        assert_eq!(sheet_columns(&[group(5)]).len(), 1);
        let cols = sheet_columns(&[group(8), group(8), group(8)]);
        assert_eq!(cols.len(), 2);
        assert_eq!(cols.iter().map(Vec::len).sum::<usize>(), 3);
        let cols = sheet_columns(&[group(10), group(10), group(10), group(10)]);
        assert_eq!(cols.len(), 3);
    }
}
