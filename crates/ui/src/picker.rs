//! Floating launcher: a text box and a list that is filtered while typing. It
//! is used by the command launcher, the clipboard history and the process list.
//! Arrows to move, Enter to choose, Esc or a click outside to close.

use anyhow::Result;
use kyse_core::shortcuts::Shortcut;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SetForegroundWindow, ShowWindow, SW_HIDE, SW_SHOW};

use crate::anim::approach;
use crate::app_icons::{self, AppIcon};
use crate::gfx::{contains, rect, Align, Font, Gfx, Painter, Rect, Surface};
use crate::panel::{Field, QuickAction};
use crate::theme::{size, Palette};
use crate::widgets;

/// Which list the launcher shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerKind {
    Commands,
    Clipboard,
    Processes,
    /// Programs using a file.
    Locks,
    /// What to do with the selected text.
    Text,
    /// Named window layouts.
    Layouts,
    /// Rename several files (what is typed is the pattern).
    Rename,
    /// New rule: when it acts and what it does.
    RuleWhen,
    RuleDo,
    /// The text for a custom function that asks for it.
    Ask,
    /// What a profile does (it stays open) and its name.
    Profile,
    ProfileName,
    /// Brightness, contrast and input of each monitor.
    Monitors,
    /// Paired headphones, to connect or release them.
    Bluetooth,
    /// Pending reminders (what is typed is a new one).
    Reminders,
    /// What to convert the selected images to.
    Images,
    /// What would be tidied up in Downloads.
    Tidy,
    /// USB drives to eject.
    Eject,
    /// How long each program was used.
    AppTime,
    /// The app the Copilot key opens (what is typed is a link or a path).
    CopilotApp,
    /// The city of the weather: the app looks for the names while they are typed.
    City,
}

impl PickerKind {
    fn placeholder(self) -> &'static str {
        match self {
            PickerKind::Commands => t!("An app, a file, a sum or what to do…"),
            PickerKind::Clipboard => t!("Search what you copied…"),
            PickerKind::Processes => t!("Find a program…"),
            PickerKind::Locks => t!("Programs using it…"),
            PickerKind::Text => t!("What to do with the text…"),
            PickerKind::Layouts => t!("Find a layout or type a new name…"),
            PickerKind::Rename => t!("New name: photo #, trip *, IMG>Beach…"),
            PickerKind::RuleWhen => t!("When? Choose or type a program…"),
            PickerKind::Ask => t!("Type the text…"),
            PickerKind::Profile => t!("What does this profile do? Choose, or type what to open or say…"),
            PickerKind::ProfileName => t!("Profile name…"),
            PickerKind::Monitors => t!("Brightness, contrast or input…"),
            PickerKind::Bluetooth => t!("Find headphones…"),
            PickerKind::Reminders => t!("In 20 min take the pizza out, at 18 call Ana…"),
            PickerKind::Images => t!("What to do with the images…"),
            PickerKind::Tidy => t!("What to tidy…"),
            PickerKind::Eject => t!("Which USB drive to eject…"),
            PickerKind::AppTime => t!("Find a program…"),
            PickerKind::CopilotApp => t!("An app, or type a link or a path…"),
            PickerKind::City => t!("Type the name of your city…"),
            PickerKind::RuleDo => t!("What should I do? Choose, or type what to open or say…"),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            PickerKind::Commands | PickerKind::Monitors => t!("Enter: do it   Esc: close"),
            PickerKind::Images | PickerKind::Tidy | PickerKind::Eject => t!("Enter: do it   Esc: close"),
            PickerKind::Reminders => t!("Enter: save the new one   Del: delete   Esc: close"),
            PickerKind::AppTime => t!("Esc: close"),
            PickerKind::CopilotApp => t!("The Copilot key will open this   Enter: choose   Esc: cancel"),
            PickerKind::City => t!("Enter: choose   Esc: cancel"),
            PickerKind::Bluetooth => t!("Enter: connect or disconnect   Esc: close"),
            PickerKind::Clipboard => t!("Enter: paste   Ctrl+P: pin   Del: delete"),
            PickerKind::Processes => t!("Enter: force the program to close   Esc: exit"),
            PickerKind::Locks => t!("Enter: force it to close to release the file   Esc: exit"),
            PickerKind::Text => t!("Enter: do it   Esc: close"),
            PickerKind::Layouts => t!("Enter: arrange the windows   Del: delete   Esc: close"),
            PickerKind::Rename => t!("# number   * current name   old>new changes a part   Enter: apply"),
            PickerKind::RuleWhen => t!("New rule, 1 of 2: when   Enter: choose   Esc: cancel"),
            PickerKind::Ask => t!("Enter: do it   Esc: cancel"),
            PickerKind::Profile => t!("Enter: add or remove   Esc: done"),
            PickerKind::ProfileName => t!("Enter: save   Esc: cancel"),
            PickerKind::RuleDo => t!("What to do then   Enter: save the rule   Esc: cancel"),
        }
    }

    fn empty(self) -> &'static str {
        match self {
            PickerKind::Commands => t!("Nothing matches"),
            PickerKind::Clipboard => t!("You haven't copied any text yet (or nothing matches)"),
            PickerKind::Processes => t!("No program matches"),
            PickerKind::Locks => t!("No program matches"),
            PickerKind::City => t!("No place with that name yet"),
            PickerKind::Monitors => t!("Asking the monitors…"),
            PickerKind::Bluetooth => t!("No headphones are paired with this PC"),
            PickerKind::Text | PickerKind::Images => t!("Nothing matches"),
            PickerKind::Reminders => t!("Nothing pending: type when and what, like in 20 min take the pizza out"),
            PickerKind::Tidy => t!("Nothing to tidy: files from the last hour stay where they are"),
            PickerKind::Eject => t!("No USB drives connected"),
            PickerKind::AppTime => t!("Nothing yet: come back in a while"),
            PickerKind::Layouts => t!("There are none yet: type a name to save how they are now"),
            PickerKind::Rename => t!("There are no files"),
            PickerKind::RuleWhen | PickerKind::RuleDo | PickerKind::Profile | PickerKind::CopilotApp => t!("Nothing matches"),
            PickerKind::Ask | PickerKind::ProfileName => t!("Type something and press Enter"),
        }
    }

    /// The app sends the list according to what was typed (it isn't filtered here)
    /// and Enter applies what was typed.
    pub fn live(self) -> bool {
        self == PickerKind::Rename
    }

    /// The app also wants to know what was typed (it looks for apps and files).
    pub fn listens(self) -> bool {
        self.live() || matches!(self, PickerKind::Commands | PickerKind::City)
    }

    /// What is typed is a value, not a search.
    fn icon(self) -> char {
        match self {
            PickerKind::Ask | PickerKind::ProfileName | PickerKind::Rename => crate::glyph::EDIT,
            _ => crate::glyph::SEARCH,
        }
    }

    fn deletes(self) -> bool {
        matches!(self, PickerKind::Clipboard | PickerKind::Layouts | PickerKind::Reminders)
    }
}

/// A square thumbnail (premultiplied BGRA).
#[derive(Clone)]
pub struct Thumb {
    /// Two with the same one are the same.
    pub id: u64,
    pub side: u32,
    pub pixels: std::sync::Arc<[u8]>,
}

impl PartialEq for Thumb {
    fn eq(&self, other: &Self) -> bool {
        (self.id, self.side) == (other.id, other.side)
    }
}

impl std::fmt::Debug for Thumb {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Thumb({:x}, {})", self.id, self.side)
    }
}

impl Thumb {
    pub(crate) fn draw(&self, p: &Painter, r: Rect, opacity: f32) {
        if let Some(bitmap) = p.create_bitmap(&self.pixels, self.side) {
            p.bitmap(&bitmap, r, opacity);
        }
    }
}

impl PickerItem {
    /// An app's row, with its icon.
    pub fn of_app(self, app: impl Into<AppIcon>) -> Self {
        Self { app: app.into(), ..self }
    }
}

/// A row the app sends (clipboard or processes).
#[derive(Debug, Clone, PartialEq)]
pub struct PickerItem {
    pub icon: char,
    pub title: String,
    pub sub: String,
    /// What the app recognizes when it is chosen (index, PID…).
    pub id: u64,
    /// Pinned at the top (clipboard).
    pub pinned: bool,
    /// Instead of the icon (clipboard images).
    pub thumb: Option<Thumb>,
    /// The app it shows: its icon appears.
    pub app: AppIcon,
    /// Before (negative) or after the usual rows.
    pub rank: i8,
    /// It appears even if it doesn't contain what was typed (the result of a sum).
    pub loose: bool,
}

impl PickerItem {
    /// `id` of the "create with what was typed" row: it only appears if something
    /// is typed, and its title is followed by what was typed in quotes.
    pub const CREATE: u64 = u64::MAX;

    pub fn new(icon: char, title: impl Into<String>, sub: impl Into<String>, id: u64) -> Self {
        Self { icon, title: title.into(), sub: sub.into(), id, pinned: false, thumb: None, app: AppIcon::default(), rank: 0, loose: false }
    }
}

/// What a row does when it is chosen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Pick {
    Toggle(Field),
    Quick(QuickAction),
    Shortcut(Shortcut),
    Settings,
    Pause,
    Function(usize),
    Profile(Option<usize>),
    Item(u64),
    Create,
}

#[derive(Debug, Clone)]
pub(crate) struct Row {
    pub icon: char,
    pub title: String,
    pub sub: String,
    pub pick: Pick,
    pub pinned: bool,
    pub thumb: Option<Thumb>,
    pub app: AppIcon,
    pub rank: i8,
    pub loose: bool,
    /// Text that is searched, already folded.
    key: String,
}

impl Row {
    pub fn new(icon: char, title: impl Into<String>, sub: impl Into<String>, pick: Pick, pinned: bool) -> Self {
        let (title, sub) = (title.into(), sub.into());
        let key = crate::settings::fold(&format!("{title} {sub}"));
        Self { icon, title, sub, pick, pinned, thumb: None, app: AppIcon::default(), rank: 0, loose: false, key }
    }
}

/// What the keyboard or the mouse asks for.
pub(crate) enum Outcome {
    /// A row was chosen: the launcher has already closed.
    Chosen(PickerKind, Pick),
    /// Enter with what was typed ("create" row or `live` launcher).
    Created(PickerKind, String),
    /// Secondary action on a row (pin or delete in the clipboard).
    Secondary(PickerKind, u64, Secondary),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Secondary {
    Pin,
    Delete,
}

const W: f32 = 620.0;
/// Margin for the shadow around the card.
const SH: f32 = 24.0;
const SEARCH_H: f32 = 56.0;
const ROW_H: f32 = 52.0;
const VISIBLE: usize = 8;
const FOOT_H: f32 = 34.0;

pub(crate) struct Picker {
    pub hwnd: HWND,
    surface: Surface,
    pub open: bool,
    kind: PickerKind,
    rows: Vec<Row>,
    query: String,
    /// Indices of `rows` that match `query`.
    shown: Vec<usize>,
    selected: usize,
    first: usize,
    hover: Option<usize>,
    alpha: f32,
    window_visible: bool,
    needs_activation: bool,
    dirty: bool,
    was_animating: bool,
    pos: POINT,
    scale: f32,
    zoom: f32,
    /// Active window before opening: it goes back to it when choosing (to paste).
    previous: HWND,
}

impl Picker {
    pub fn new(hwnd: HWND) -> Result<Self> {
        Ok(Self {
            hwnd,
            surface: Surface::new(1, 1)?,
            open: false,
            kind: PickerKind::Commands,
            rows: Vec::new(),
            query: String::new(),
            shown: Vec::new(),
            selected: 0,
            first: 0,
            hover: None,
            alpha: 0.0,
            window_visible: false,
            needs_activation: false,
            dirty: false,
            was_animating: false,
            pos: POINT::default(),
            scale: 1.0,
            zoom: 1.0,
            previous: HWND::default(),
        })
    }

    pub fn kind(&self) -> Option<PickerKind> {
        self.open.then_some(self.kind)
    }

    /// Opens the launcher centered on the screen of `monitor`.
    pub fn show(&mut self, kind: PickerKind, rows: Vec<Row>, geo: &crate::screen::Geometry) -> Result<()> {
        if !self.open {
            self.previous = unsafe { GetForegroundWindow() };
        }
        self.kind = kind;
        self.rows = rows;
        self.query.clear();
        self.selected = 0;
        self.first = 0;
        self.hover = None;
        self.filter();
        self.zoom = crate::theme::text_scale();
        let s = geo.scale() * self.zoom;
        let w_px = ((W + 2.0 * SH) * s).ceil() as i32;
        let h_px = (Self::height() * s).ceil() as i32;
        if self.surface.width != w_px || self.surface.height != h_px {
            self.surface = Surface::new(w_px, h_px)?;
        }
        let m = geo.monitor;
        let x = (m.left + m.right - w_px) / 2;
        let y = m.top + (m.bottom - m.top) / 5;
        self.pos = POINT { x, y };
        self.scale = s;
        if !self.open {
            self.alpha = 0.0;
        }
        self.open = true;
        self.needs_activation = true;
        self.dirty = true;
        Ok(())
    }

    /// The app sends the list again (after pinning or deleting): what was typed is
    /// kept.
    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn replace_rows(&mut self, rows: Vec<Row>) {
        // What arrives late (the files) doesn't move the row you were on.
        let pick = |p: &Self| Some(p.rows[*p.shown.get(p.selected)?].pick);
        let was = pick(self).filter(|_| self.selected > 0);
        self.rows = rows;
        self.filter();
        if let Some(now) = was.and_then(|was| self.shown.iter().position(|&i| self.rows[i].pick == was)) {
            self.selected = now;
            self.scroll_into_view();
        }
        self.dirty = true;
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

    fn height() -> f32 {
        2.0 * SH + SEARCH_H + VISIBLE as f32 * ROW_H + FOOT_H + 8.0
    }

    fn filter(&mut self) {
        let words: Vec<String> = crate::settings::fold(&self.query).split_whitespace().map(str::to_string).collect();
        let typed = !self.query.trim().is_empty();
        // The cities already come from what was typed.
        let live = self.kind.live() || self.kind == PickerKind::City;
        self.shown = (0..self.rows.len())
            .filter(|&i| match self.rows[i].pick {
                Pick::Create => typed,
                _ => live || self.rows[i].loose || words.iter().all(|w| self.rows[i].key.contains(w.as_str())),
            })
            .collect();
        // The pinned ones first, the rest in their order.
        self.shown.sort_by_key(|&i| (!self.rows[i].pinned, self.rows[i].rank));
        self.selected = self.selected.min(self.shown.len().saturating_sub(1));
        self.scroll_into_view();
    }

    fn scroll_into_view(&mut self) {
        if self.selected < self.first {
            self.first = self.selected;
        } else if self.selected >= self.first + VISIBLE {
            self.first = self.selected + 1 - VISIBLE;
        }
        self.first = self.first.min(self.shown.len().saturating_sub(VISIBLE));
    }

    fn card(&self) -> Rect {
        // As tall as what it shows: with a huge gap just to ask for a name it seems
        // something is missing.
        let slots = self.shown.len().clamp(1, VISIBLE) as f32;
        rect(SH, SH, SH + W, SH + SEARCH_H + slots * ROW_H + FOOT_H + 8.0)
    }

    fn row_rect(&self, slot: usize) -> Rect {
        let c = self.card();
        let top = c.top + SEARCH_H + 4.0 + slot as f32 * ROW_H;
        rect(c.left + 6.0, top, c.right - 6.0, top + ROW_H)
    }

    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        let (x, y) = (x / self.scale, y / self.scale);
        (0..VISIBLE).find(|&slot| self.first + slot < self.shown.len() && contains(&self.row_rect(slot), x, y)).map(|slot| self.first + slot)
    }

    pub fn on_char(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        self.query.push(ch);
        self.rows.retain(|r| !r.loose);
        self.selected = 0;
        self.first = 0;
        self.filter();
        self.dirty = true;
    }

    pub fn on_backspace(&mut self, word: bool) {
        self.rows.retain(|r| !r.loose);
        if word {
            let trimmed = self.query.trim_end().len();
            self.query.truncate(trimmed);
            let cut = self.query.rfind(char::is_whitespace).map_or(0, |i| i + 1);
            self.query.truncate(cut);
        } else {
            self.query.pop();
        }
        self.filter();
        self.dirty = true;
    }

    /// Move the selection `delta` rows (page = ±VISIBLE).
    pub fn move_by(&mut self, delta: isize) {
        if self.shown.is_empty() {
            return;
        }
        let last = self.shown.len() as isize - 1;
        self.selected = (self.selected as isize + delta).clamp(0, last) as usize;
        self.scroll_into_view();
        self.dirty = true;
    }

    pub fn move_to(&mut self, end: bool) {
        self.selected = if end { self.shown.len().saturating_sub(1) } else { 0 };
        self.scroll_into_view();
        self.dirty = true;
    }

    pub fn on_wheel(&mut self, notches: f32) {
        let max = self.shown.len().saturating_sub(VISIBLE);
        let first = (self.first as f32 - notches * 3.0).round().clamp(0.0, max as f32) as usize;
        if first != self.first {
            self.first = first;
            self.selected = self.selected.clamp(first, first + VISIBLE - 1).min(self.shown.len().saturating_sub(1));
            self.dirty = true;
        }
    }

    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        let hover = self.row_at(x, y);
        if hover != self.hover {
            self.hover = hover;
            self.dirty = true;
        }
    }

    pub fn hovering(&self) -> bool {
        self.hover.is_some()
    }

    pub fn on_click(&mut self, x: f32, y: f32) -> Option<Outcome> {
        let index = self.row_at(x, y)?;
        self.selected = index;
        self.choose()
    }

    /// Enter: choose the selected row.
    pub fn choose(&mut self) -> Option<Outcome> {
        let outcome = if self.kind.live() {
            Outcome::Created(self.kind, self.query.trim().to_string())
        } else {
            let row = self.rows.get(*self.shown.get(self.selected)?)?;
            match row.pick {
                Pick::Create => Outcome::Created(self.kind, self.query.trim().to_string()),
                pick => Outcome::Chosen(self.kind, pick),
            }
        };
        self.close();
        // Give the focus back before the app pastes or acts.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            self.window_visible = false;
            if !self.previous.is_invalid() {
                let _ = SetForegroundWindow(self.previous);
            }
        }
        self.alpha = 0.0;
        Some(outcome)
    }

    pub fn secondary(&self, action: Secondary) -> Option<Outcome> {
        if !self.kind.deletes() || (action == Secondary::Pin && self.kind != PickerKind::Clipboard) {
            return None;
        }
        let row = self.rows.get(*self.shown.get(self.selected)?)?;
        match row.pick {
            Pick::Item(id) => Some(Outcome::Secondary(self.kind, id, action)),
            _ => None,
        }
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
            // Closed: out with its bitmap and its list (`show` brings new ones).
            if self.surface.width > 1 {
                if let Ok(surface) = Surface::new(1, 1) {
                    self.surface = surface;
                }
                self.rows = Vec::new();
                self.shown = Vec::new();
            }
            return;
        }
        if let Err(err) = gfx.frame_zoomed(&self.surface, self.zoom, |p| self.draw(p, pal)) {
            tracing::warn!("couldn't draw the launcher: {err:#}");
            return;
        }
        if let Err(err) = self.surface.present(self.hwnd, self.pos, self.alpha) {
            tracing::warn!("UpdateLayeredWindow (launcher) failed: {err:#}");
            return;
        }
        if !self.window_visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOW);
            }
            self.window_visible = true;
        }
        if self.needs_activation {
            unsafe {
                let _ = SetForegroundWindow(self.hwnd);
            }
            self.needs_activation = false;
        }
    }

    fn draw(&self, p: &Painter, pal: &Palette) {
        let card = self.card();
        widgets::shadow(p, pal, card, size::RADIUS_PANEL, 1.0);
        p.fill_round_rect(card, size::RADIUS_PANEL, pal.surface, 1.0);
        p.stroke_round_rect(card, size::RADIUS_PANEL, pal.stroke, 1.0, 1.0);

        // Search box: icon, text and cursor.
        let cy = card.top + SEARCH_H / 2.0;
        p.text(&self.kind.icon().to_string(), Font::Icon, rect(card.left + 14.0, cy - 14.0, card.left + 46.0, cy + 14.0), Align::Center, pal.text_secondary, 1.0);
        let text_l = card.left + 52.0;
        let text_r = rect(text_l, cy - 14.0, card.right - 16.0, cy + 14.0);
        if self.query.is_empty() {
            p.text(self.kind.placeholder(), Font::Title, text_r, Align::Left, pal.text_tertiary, 1.0);
            p.fill_round_rect(rect(text_l, cy - 11.0, text_l + 1.5, cy + 11.0), 0.5, pal.accent, 1.0);
        } else {
            p.text(&self.query, Font::Title, text_r, Align::Left, pal.text, 1.0);
            let caret = (text_l + p.measure(Font::Title, &self.query) + 1.0).min(card.right - 16.0);
            p.fill_round_rect(rect(caret, cy - 11.0, caret + 1.5, cy + 11.0), 0.5, pal.accent, 1.0);
        }
        p.fill_round_rect(rect(card.left, card.top + SEARCH_H, card.right, card.top + SEARCH_H + 1.0), 0.0, pal.divider, 1.0);

        if self.shown.is_empty() {
            let r = self.row_rect(0);
            p.text(self.kind.empty(), Font::Label, rect(r.left + 16.0, r.top, r.right - 16.0, r.bottom), Align::Left, pal.text_tertiary, 1.0);
        }
        for slot in 0..VISIBLE {
            let index = self.first + slot;
            let Some(&row_index) = self.shown.get(index) else { break };
            let row = &self.rows[row_index];
            let r = self.row_rect(slot);
            if index == self.selected {
                p.fill_round_rect(r, size::RADIUS_CONTROL, pal.pressed, 1.0);
                // Accent bar on the left of the chosen row.
                let mid = (r.top + r.bottom) / 2.0;
                p.fill_round_rect(rect(r.left, mid - 9.0, r.left + 3.0, mid + 9.0), 1.5, pal.accent, 1.0);
            } else if self.hover == Some(index) {
                p.fill_round_rect(r, size::RADIUS_CONTROL, pal.hover, 1.0);
            }
            let mid = (r.top + r.bottom) / 2.0;
            match &row.thumb {
                Some(thumb) => thumb.draw(p, rect(r.left + 8.0, mid - 18.0, r.left + 44.0, mid + 18.0), 1.0),
                None if app_icons::draw(p, &row.app, rect(r.left + 12.0, mid - 14.0, r.left + 40.0, mid + 14.0), 1.0) => {}
                None => p.text(&row.icon.to_string(), Font::Icon, rect(r.left + 10.0, mid - 12.0, r.left + 42.0, mid + 12.0), Align::Center, pal.text_secondary, 1.0),
            }
            let right = if row.pinned { r.right - 40.0 } else { r.right - 14.0 };
            let created;
            let title = if row.pick == Pick::Create {
                created = format!("{} «{}»", row.title, self.query.trim());
                &created
            } else {
                &row.title
            };
            if row.sub.is_empty() {
                p.text(title, Font::Label, rect(r.left + 52.0, mid - 11.0, right, mid + 11.0), Align::Left, pal.text, 1.0);
            } else {
                p.text(title, Font::Label, rect(r.left + 52.0, mid - 19.0, right, mid + 1.0), Align::Left, pal.text, 1.0);
                p.text(&row.sub, Font::Caption, rect(r.left + 52.0, mid + 1.0, right, mid + 19.0), Align::Left, pal.text_tertiary, 1.0);
            }
            if row.pinned {
                p.text(&crate::glyph::PIN.to_string(), Font::IconSmall, rect(r.right - 36.0, mid - 10.0, r.right - 12.0, mid + 10.0), Align::Center, pal.accent, 1.0);
            }
        }

        // Footer with the keys.
        let foot = rect(card.left, card.bottom - FOOT_H, card.right, card.bottom);
        p.fill_round_rect(rect(foot.left, foot.top, foot.right, foot.top + 1.0), 0.0, pal.divider, 1.0);
        p.text(self.kind.hint(), Font::Caption, rect(foot.left + 16.0, foot.top, foot.right - 16.0, foot.bottom), Align::Left, pal.text_tertiary, 1.0);
        if self.shown.len() > VISIBLE {
            let count = tf!("{} of {}", self.selected + 1, self.shown.len());
            p.text(&count, Font::Caption, rect(foot.left + 16.0, foot.top, foot.right - 16.0, foot.bottom), Align::Right, pal.text_tertiary, 1.0);
        }
    }
}

/// The panel's switches, as commands. If the tool of the same name is already
/// in the list, it isn't needed: there would be two equal rows, one that uses
/// it and another that turns it off.
pub(crate) fn add_toggles(rows: &mut Vec<Row>, cfg: &kyse_core::Config) {
    for (field, icon, label) in crate::panel::toggle_commands(cfg) {
        if rows.iter().any(|r| r.title == label) {
            continue;
        }
        let state = if field.get(cfg) { t!("On: choose to turn it off") } else { t!("Off: choose to turn it on") };
        rows.push(Row::new(icon, label, state, Pick::Toggle(field), false));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_rows_do_not_move_the_selection_and_ranks_order_them() {
        let row = |title: &str, id, rank| Row { rank, ..Row::new('x', title, "", Pick::Item(id), false) };
        let mut p = Picker::new(HWND::default()).unwrap();
        p.rows = vec![row("note one", 1, 0), row("note two", 2, 0)];
        "note".chars().for_each(|c| p.on_char(c));
        p.move_by(1);
        p.replace_rows(vec![row("note one", 1, 0), row("note two", 2, 0), row("note.txt", 3, 2), row("Notes", 4, -1)]);
        let ids: Vec<Pick> = p.shown.iter().map(|&i| p.rows[i].pick).collect();
        assert_eq!(ids, [4, 1, 2, 3].map(Pick::Item));
        assert_eq!(p.selected, 2, "it is still on “note two”");
        // A sum appears even if it doesn't contain what was typed, and goes away when
        // typing goes on.
        p.replace_rows(vec![Row { loose: true, rank: -3, ..row("42", 9, 0) }]);
        assert_eq!(p.shown.len(), 1);
        p.on_char('s');
        assert!(p.shown.is_empty());
    }

    /// Nothing is cut in any language (apart: it changes the language of the
    /// process).
    #[test]
    #[ignore]
    fn every_language_fits_the_picker() {
        use PickerKind::*;
        let mut bad = Vec::new();
        for lang in kyse_core::Language::ALL {
            kyse_core::i18n::set_language(lang);
            for kind in [Commands, Clipboard, Processes, Locks, Text, Layouts, Rename, RuleWhen, RuleDo, Ask, Profile, ProfileName, Monitors, Bluetooth, Reminders, Images, Tidy, Eject, AppTime, City] {
                for (font, text, room) in [(Font::Title, kind.placeholder(), 552.0), (Font::Caption, kind.hint(), 530.0), (Font::Label, kind.empty(), 576.0)] {
                    let w = crate::gfx::width(font, text);
                    if w > room {
                        bad.push(format!("{lang:?} {w} {text}"));
                    }
                }
            }
        }
        kyse_core::i18n::set_language(kyse_core::Language::English);
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// The picture of the launcher in the README: in target/photos
    /// (`photo_for_the_readme -- --ignored --test-threads=1`).
    #[test]
    #[ignore]
    fn picker_photo_for_the_readme() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/photos");
        std::fs::create_dir_all(&dir).unwrap();
        let mut look = kyse_core::Config::default().appearance;
        look.theme = kyse_core::UiTheme::KyseDark;
        let pal = Palette::with(&look);
        let mut gfx = Gfx::new(192.0).unwrap();
        for (language, name) in [(kyse_core::Language::Spanish, "es"), (kyse_core::Language::English, "en")] {
            kyse_core::i18n::set_language(language);
            let mut cfg = kyse_core::Config::default();
            cfg.removed.clear();
            let mut p = Picker::new(HWND::default()).unwrap();
            // The same that would appear when typing it.
            p.rows = kyse_core::shortcuts::Shortcut::ALL
                .into_iter()
                .map(|s| Row::new(crate::settings::shortcut_glyph(s), s.label(), crate::pretty_hotkey(s.get(&cfg)), Pick::Shortcut(s), false))
                .collect();
            add_toggles(&mut p.rows, &cfg);
            if name == "es" { "pantalla" } else { "screen" }.chars().for_each(|c| p.on_char(c));
            let card = p.card();
            let (w, h) = (card.right - card.left, card.bottom - card.top);
            let surface = Surface::new((w * 2.0) as i32, (h * 2.0) as i32).unwrap();
            gfx.frame(&surface, |g| g.placed(-SH, -SH, 1.0, |g| p.draw(g, &pal))).unwrap();
            surface.save(&dir.join(format!("readme-launcher-{name}.bmp")));
        }
    }

    #[test]
    fn a_tool_is_not_listed_twice() {
        let mut cfg = kyse_core::Config::default();
        cfg.removed.clear();
        let ruler = kyse_core::shortcuts::Shortcut::ScreenRuler;
        let mut rows = vec![Row::new('a', ruler.label(), "", Pick::Shortcut(ruler), false)];
        add_toggles(&mut rows, &cfg);
        assert_eq!(rows.iter().filter(|r| r.title == ruler.label()).count(), 1);
        // When off it doesn't appear as a tool, and then it can be turned on.
        let mut rows = Vec::new();
        add_toggles(&mut rows, &cfg);
        assert!(rows.iter().any(|r| r.title == ruler.label()));
        let mut names: Vec<_> = rows.iter().map(|r| r.title.clone()).collect();
        names.sort();
        let all = names.len();
        names.dedup();
        assert_eq!(names.len(), all, "switches with the same name");
    }

    fn rows() -> Vec<Row> {
        vec![
            Row::new('a', "Color picker", "Win+Alt+C", Pick::Settings, false),
            Row::new('b', "Café in use", "", Pick::Item(1), false),
            Row::new('c', "Note", "", Pick::Item(2), true),
        ]
    }

    #[test]
    fn typing_filters_without_accents_and_pins_go_first() {
        let mut p = Picker::new(HWND::default()).unwrap();
        p.rows = rows();
        p.filter();
        assert_eq!(p.shown, vec![2, 0, 1], "the pinned one at the top");
        for ch in "CAFE".chars() {
            p.on_char(ch);
        }
        assert_eq!(p.shown, vec![1]);
        p.on_backspace(true);
        assert!(p.query.is_empty());
        for ch in "color win".chars() {
            p.on_char(ch);
        }
        assert_eq!(p.shown, vec![0], "all the words");
        p.query = "zzz".into();
        p.filter();
        assert!(p.shown.is_empty());
        assert_eq!(p.selected, 0);
    }

    #[test]
    fn selection_scrolls_with_the_keyboard() {
        let mut p = Picker::new(HWND::default()).unwrap();
        p.rows = (0..20).map(|i| Row::new('x', format!("row {i}"), "", Pick::Item(i), false)).collect();
        p.filter();
        p.move_by(10);
        assert_eq!(p.selected, 10);
        assert_eq!(p.first, 10 + 1 - VISIBLE);
        p.move_to(true);
        assert_eq!((p.selected, p.first), (19, 20 - VISIBLE));
        p.move_by(-100);
        assert_eq!((p.selected, p.first), (0, 0));
    }
}
