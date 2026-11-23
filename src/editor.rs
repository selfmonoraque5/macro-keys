//! The editor: a list of the macros, and a page to edit one. Drawn on the mod's own screen
//! with the game's buttons and text fields.

use crate::macros::{LINES, MAX_DELAY_MS, MAX_MESSAGE, MAX_NAME, Macro, Mode, SLOTS, clean};
use mod_api::client::widgets::{Button, Outcome, TextField, WidgetId, Widgets};
use mod_api::{ClientHost, DrawContext, Text};

const W: f32 = 20.0;
const GAP: f32 = 4.0;
const WHITE: u32 = 0xFFFF_FFFF;
const GREY: u32 = 0xFFA0_A0A0;

enum Page {
    List { buttons: Vec<WidgetId>, done: WidgetId },
    Edit { slot: usize, name: WidgetId, mode: WidgetId, delay: WidgetId, lines: Vec<WidgetId>, back: WidgetId },
}

pub struct Editor {
    widgets: Widgets,
    page: Page,
    /// The screen size the widgets were laid out for.
    size: [f32; 2],
    /// The edited macro's mode (its button shows it).
    mode: Mode,
}

/// What the editor asks of the mod.
pub enum Ask {
    Nothing,
    /// Keep the macros (a page was left).
    Save,
    Close,
}

/// A key's name as Controls shows it, near enough: `key.keyboard.g` is G.
pub fn key_name(key: &str) -> String {
    let short = key.strip_prefix("key.keyboard.").or_else(|| key.strip_prefix("key.mouse.")).unwrap_or(key);
    match key {
        "key.keyboard.unknown" | "" => "no key".into(),
        k if k.starts_with("key.mouse.") => match short {
            "left" => "Left Button".into(),
            "right" => "Right Button".into(),
            "middle" => "Middle Button".into(),
            n => format!("Button {n}"),
        },
        _ => short
            .split('.')
            .map(|w| {
                let mut c = w.chars();
                c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn mode_label(mode: Mode) -> String {
    match mode {
        Mode::Send => "Mode: send all".into(),
        Mode::Type => "Mode: type in chat".into(),
        Mode::Cycle => "Mode: one per press".into(),
    }
}

impl Editor {
    pub fn new(macros: &[Macro; SLOTS], keys: &[String; SLOTS], size: [f32; 2]) -> Self {
        let (widgets, page) = Self::list_page(size, macros, keys);
        Editor { widgets, page, size, mode: Mode::Send }
    }

    fn list(&mut self, macros: &[Macro; SLOTS], keys: &[String; SLOTS]) {
        (self.widgets, self.page) = Self::list_page(self.size, macros, keys);
    }

    /// The list of macros: two columns of buttons, and Done.
    fn list_page(size: [f32; 2], macros: &[Macro; SLOTS], keys: &[String; SLOTS]) -> (Widgets, Page) {
        let [w, h] = size;
        let mut widgets = Widgets::new();
        let col = 150.0;
        let left = (w / 2.0 - col - GAP / 2.0).floor();
        let rows = SLOTS / 2;
        let top = (h / 2.0 - (rows as f32 * (W + GAP) + W + GAP) / 2.0).max(32.0).floor();
        let mut buttons = Vec::new();
        for (i, m) in macros.iter().enumerate() {
            let (c, r) = (i / rows, i % rows);
            let title = if m.name.is_empty() { m.messages().first().map_or_else(|| "empty".to_owned(), |s| s.to_string()) } else { m.name.clone() };
            let label = format!("{}. {} [{}]", i + 1, title, key_name(&keys[i]));
            let rect = [left + c as f32 * (col + GAP), top + r as f32 * (W + GAP), col, W];
            buttons.push(widgets.add_button(Button::new(rect, Text::literal(&label))));
        }
        let done = widgets.add_button(Button::new([(w / 2.0 - 100.0).floor(), top + rows as f32 * (W + GAP) + GAP, 200.0, W], Text::literal("Done")));
        (widgets, Page::List { buttons, done })
    }

    fn edit(&mut self, slot: usize, m: &Macro) {
        let [w, h] = self.size;
        let mut widgets = Widgets::new();
        let width = 300.0f32.min(w - 20.0);
        let left = (w / 2.0 - width / 2.0).floor();
        let label = 60.0;
        let field = width - label;
        let top = (h / 2.0 - ((LINES + 3) as f32 * (W + GAP)) / 2.0).max(28.0).floor();
        let row = |r: usize| top + r as f32 * (W + GAP);
        let mut name_field = TextField::new([left + label, row(0), field, W], MAX_NAME);
        name_field.set_value(&m.name);
        name_field.message = "Name".into();
        let name = widgets.add_text_field(name_field);
        let mode = widgets.add_button(Button::new([left + label, row(1), field - 84.0, W], Text::literal(&mode_label(m.mode))));
        let mut delay_field = TextField::new([left + width - 80.0, row(1), 80.0, W], 5);
        delay_field.set_value(&m.delay_ms.to_string());
        delay_field.message = "Delay in milliseconds".into();
        let delay = widgets.add_text_field(delay_field);
        let mut lines = Vec::new();
        for i in 0..LINES {
            let mut f = TextField::new([left + label, row(2 + i), field, W], MAX_MESSAGE);
            f.set_value(m.lines.get(i).map_or("", String::as_str));
            f.message = format!("Message {}", i + 1);
            lines.push(widgets.add_text_field(f));
        }
        let back = widgets.add_button(Button::new([(w / 2.0 - 100.0).floor(), row(2 + LINES) + GAP, 200.0, W], Text::literal("Done")));
        self.widgets = widgets;
        self.mode = m.mode;
        self.page = Page::Edit { slot, name, mode, delay, lines, back };
        self.hint();
    }

    /// The grey hint in an empty first line, gone once something is typed.
    fn hint(&mut self) {
        let Page::Edit { lines, .. } = &self.page else { return };
        let Some(first) = lines.first().copied() else { return };
        if let Some(f) = self.widgets.text_field_mut(first) {
            f.suggestion = f.value().is_empty().then(|| "/command or chat message".into());
        }
    }

    /// The edited macro as the fields have it, if a macro is being edited.
    fn edited(&self) -> Option<(usize, Macro)> {
        let Page::Edit { slot, name, delay, lines, .. } = &self.page else { return None };
        let text = |id: &WidgetId| self.widgets.text_field(*id).map_or(String::new(), |f| f.value().to_owned());
        let delay_ms = text(delay).trim().parse::<u32>().map_or(0, |d| d.min(MAX_DELAY_MS));
        let lines = lines.iter().map(|l| clean(&text(l), MAX_MESSAGE)).collect::<Vec<_>>();
        // Keep the lines in place, empty ones only dropped at the end.
        let last = lines.iter().rposition(|l| !l.trim().is_empty()).map_or(0, |i| i + 1);
        Some((*slot, Macro { name: clean(&text(name), MAX_NAME).trim_end().to_owned(), mode: self.mode, delay_ms, lines: lines[..last].to_vec() }))
    }

    /// Writes the edited macro into `macros`; true if one was being edited.
    pub fn store(&self, macros: &mut [Macro; SLOTS]) -> bool {
        match self.edited() {
            Some((slot, m)) => {
                macros[slot] = m;
                true
            }
            None => false,
        }
    }

    /// Lays the widgets out again when the window changed size.
    pub fn resize(&mut self, size: [f32; 2], macros: &mut [Macro; SLOTS], keys: &[String; SLOTS]) {
        if size == self.size {
            return;
        }
        self.store(macros);
        self.size = size;
        match self.page {
            Page::List { .. } => self.list(macros, keys),
            Page::Edit { slot, .. } => self.edit(slot, &macros[slot].clone()),
        }
    }

    pub fn draw(&mut self, draw: &mut dyn DrawContext, host: &dyn ClientHost, mouse: [f32; 2], keys: &[String; SLOTS]) {
        let [w, _] = self.size;
        draw.fill([0.0, 0.0, self.size[0], self.size[1]], 0xA010_1010);
        let center = |draw: &mut dyn DrawContext, text: &str, y: f32, argb: u32| {
            let tw = draw.text_width(text);
            draw.text(text, [((w - tw) / 2.0).floor(), y], argb, true);
        };
        match &self.page {
            Page::List { buttons, .. } => {
                let top = buttons.first().and_then(|b| self.widgets.button(*b)).map_or(32.0, |b| b.rect[1]);
                center(draw, "Macro Keys", top - 24.0, WHITE);
                center(draw, "Set each macro's key in Options > Controls > Macro Keys", top - 13.0, GREY);
            }
            Page::Edit { slot, name, lines, .. } => {
                let Some(first) = self.widgets.text_field(*name) else { return };
                let [left, top, ..] = first.rect;
                let left = left - 60.0;
                center(draw, &format!("Macro {} - key: {}", slot + 1, key_name(&keys[*slot])), top - 14.0, WHITE);
                draw.text("Name", [left, top + 6.0], GREY, true);
                draw.text("Mode", [left, top + W + GAP + 6.0], GREY, true);
                for (i, l) in lines.iter().enumerate() {
                    if let Some(f) = self.widgets.text_field(*l) {
                        draw.text(&format!("Line {}", i + 1), [left, f.rect[1] + 6.0], GREY, true);
                    }
                }
                let hint = match self.mode {
                    Mode::Send => "Sends every line in order, the delay (ms) apart.",
                    Mode::Type => "Opens the chat with line 1 typed: finish it and press Enter.",
                    Mode::Cycle => "Sends the next line each press, then starts over.",
                };
                if let Some(b) = self.widgets.button(match &self.page {
                    Page::Edit { back, .. } => *back,
                    _ => return,
                }) {
                    center(draw, hint, b.rect[1] + W + 4.0, GREY);
                }
            }
        }
        let _ = self.widgets.draw(draw, host, mouse);
    }

    pub fn press(&mut self, host: &dyn ClientHost, at: [f32; 2], button: i32, modifiers: u32, macros: &mut [Macro; SLOTS], keys: &[String; SLOTS]) -> (bool, Ask) {
        let outcome = self.widgets.mouse_pressed(host, at, button, modifiers);
        (outcome.handled(), self.outcome(outcome, macros, keys))
    }

    pub fn release(&mut self, button: i32) -> bool {
        self.widgets.mouse_released(button).handled()
    }

    pub fn drag(&mut self, host: &dyn ClientHost, at: [f32; 2], button: i32) -> bool {
        self.widgets.mouse_dragged(host, at, button).handled()
    }

    pub fn key(&mut self, host: &dyn ClientHost, key: &str, modifiers: u32, macros: &mut [Macro; SLOTS], keys: &[String; SLOTS]) -> (bool, Ask) {
        // Escape on a macro's page goes back to the list (and keeps it); on the list, it closes.
        if key == "key.keyboard.escape" {
            if self.store(macros) {
                self.list(macros, keys);
                return (true, Ask::Save);
            }
            return (false, Ask::Nothing);
        }
        let outcome = self.widgets.key_pressed(host, key, modifiers);
        self.hint();
        (outcome.handled(), self.outcome(outcome, macros, keys))
    }

    pub fn char(&mut self, host: &dyn ClientHost, c: char) -> bool {
        // The delay takes digits only.
        if let Page::Edit { delay, .. } = &self.page
            && self.widgets.focused() == Some(*delay)
            && !c.is_ascii_digit()
        {
            return true;
        }
        let handled = self.widgets.char_typed(host, c).handled();
        self.hint();
        handled
    }

    fn outcome(&mut self, outcome: Outcome, macros: &mut [Macro; SLOTS], keys: &[String; SLOTS]) -> Ask {
        let Outcome::Pressed(id) = outcome else { return Ask::Nothing };
        match &self.page {
            Page::List { buttons, done } => {
                if id == *done {
                    return Ask::Close;
                }
                if let Some(slot) = buttons.iter().position(|b| *b == id) {
                    let m = macros[slot].clone();
                    self.edit(slot, &m);
                }
                Ask::Nothing
            }
            Page::Edit { mode, back, .. } => {
                if id == *mode {
                    self.mode = self.mode.next();
                    if let Some(b) = self.widgets.button_mut(*mode) {
                        b.label = Text::literal(&mode_label(self.mode));
                    }
                    Ask::Nothing
                } else if id == *back {
                    self.store(macros);
                    self.list(macros, keys);
                    Ask::Save
                } else {
                    Ask::Nothing
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::key_name;

    #[test]
    fn key_names_read_as_controls_shows_them() {
        assert_eq!(key_name("key.keyboard.g"), "G");
        assert_eq!(key_name("key.keyboard.keypad.1"), "Keypad 1");
        assert_eq!(key_name("key.keyboard.left.shift"), "Left Shift");
        assert_eq!(key_name("key.mouse.4"), "Button 4");
        assert_eq!(key_name("key.keyboard.unknown"), "no key");
    }
}
