//! A small modal form: text, secret, choice and yes/no fields.

use ratatui::{
    Frame,
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Rect,
    style::{Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph, Wrap},
};
use sshh_core::Secret;
use zeroize::Zeroizing;

pub enum Kind {
    Text,
    Secret,
    Choice(Vec<String>),
    Bool,
}

pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    text: Zeroizing<String>,
    pub index: usize,
    /// Shown only when the choice field `.0` has one of these values.
    pub only_if: Option<(&'static str, &'static [usize])>,
}

impl Field {
    fn base(key: &'static str, label: &'static str, kind: Kind) -> Self {
        Self {
            key,
            label,
            kind,
            text: Zeroizing::new(String::new()),
            index: 0,
            only_if: None,
        }
    }
    pub fn text(key: &'static str, label: &'static str, value: &str) -> Self {
        let mut f = Self::base(key, label, Kind::Text);
        f.text = Zeroizing::new(value.to_owned());
        f
    }
    pub fn secret(key: &'static str, label: &'static str) -> Self {
        Self::base(key, label, Kind::Secret)
    }
    pub fn choice(
        key: &'static str,
        label: &'static str,
        options: Vec<String>,
        index: usize,
    ) -> Self {
        let mut f = Self::base(key, label, Kind::Choice(options));
        f.index = index;
        f
    }
    pub fn flag(key: &'static str, label: &'static str, value: bool) -> Self {
        let mut f = Self::base(key, label, Kind::Bool);
        f.index = usize::from(value);
        f
    }
    pub fn only_if(mut self, key: &'static str, values: &'static [usize]) -> Self {
        self.only_if = Some((key, values));
        self
    }
}

pub enum FormResult {
    Editing,
    Cancel,
    Submit,
}

pub struct Form {
    pub title: String,
    pub fields: Vec<Field>,
    focus: usize,
    pub error: Option<String>,
}

impl Form {
    pub fn new(title: impl Into<String>, fields: Vec<Field>) -> Self {
        Self {
            title: title.into(),
            fields,
            focus: 0,
            error: None,
        }
    }

    fn field(&self, key: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.key == key)
    }

    pub fn text(&self, key: &str) -> &str {
        self.field(key).map_or("", |f| f.text.as_str())
    }

    pub fn secret(&self, key: &str) -> Secret {
        Secret::new(self.text(key))
    }

    pub fn index(&self, key: &str) -> usize {
        self.field(key).map_or(0, |f| f.index)
    }

    pub fn flag(&self, key: &str) -> bool {
        self.index(key) == 1
    }

    #[cfg(test)]
    pub fn set(&mut self, key: &str, value: &str) {
        if let Some(f) = self.fields.iter_mut().find(|f| f.key == key) {
            f.text = Zeroizing::new(value.to_owned());
        }
    }

    fn visible(&self, i: usize) -> bool {
        self.fields[i]
            .only_if
            .is_none_or(|(key, values)| values.contains(&self.index(key)))
    }

    fn step(&mut self, forward: bool) {
        let n = self.fields.len();
        for _ in 0..n {
            self.focus = (self.focus + if forward { 1 } else { n - 1 }) % n;
            if self.visible(self.focus) {
                break;
            }
        }
    }

    pub fn paste(&mut self, pasted: &str) {
        if let Some(f) = self.fields.get_mut(self.focus)
            && matches!(f.kind, Kind::Text | Kind::Secret)
        {
            f.text.extend(pasted.chars().filter(|c| !c.is_control()));
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> FormResult {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => return FormResult::Cancel,
            KeyCode::Enter => return FormResult::Submit,
            KeyCode::Tab | KeyCode::Down => self.step(true),
            KeyCode::BackTab | KeyCode::Up => self.step(false),
            code => {
                let Some(field) = self.fields.get_mut(self.focus) else {
                    return FormResult::Editing;
                };
                let options = match &field.kind {
                    Kind::Choice(o) => o.len(),
                    Kind::Bool => 2,
                    _ => 0,
                };
                match code {
                    KeyCode::Right | KeyCode::Char(' ') if options > 0 => {
                        field.index = (field.index + 1) % options;
                    }
                    KeyCode::Left if options > 0 => {
                        field.index = (field.index + options - 1) % options;
                    }
                    KeyCode::Char('u') if control => field.text.clear(),
                    KeyCode::Char(c) if options == 0 && !control => field.text.push(c),
                    KeyCode::Backspace => {
                        field.text.pop();
                    }
                    _ => {}
                }
            }
        }
        FormResult::Editing
    }

    pub fn draw(&self, frame: &mut Frame, area: Rect) {
        let mut lines = Vec::new();
        let mut focused_line = 0;
        for (i, field) in self.fields.iter().enumerate() {
            if !self.visible(i) {
                continue;
            }
            let focused = i == self.focus;
            let value = match &field.kind {
                Kind::Text => field.text.to_string(),
                Kind::Secret => "•".repeat(field.text.chars().count()),
                Kind::Choice(o) => format!("‹ {} ›", o.get(field.index).map_or("", String::as_str)),
                Kind::Bool => if field.index == 1 { "[x]" } else { "[ ]" }.into(),
            };
            let mut label = Span::raw(format!("{:<26}", field.label));
            if focused {
                label = label.add_modifier(Modifier::BOLD | Modifier::REVERSED);
                focused_line = lines.len();
            }
            let cursor = if focused && matches!(field.kind, Kind::Text | Kind::Secret) {
                "▏"
            } else {
                ""
            };
            lines.push(Line::from(vec![
                label,
                Span::raw(" "),
                Span::raw(value),
                Span::raw(cursor),
            ]));
        }
        lines.push(Line::raw(""));
        if let Some(error) = &self.error {
            lines.push(Line::styled(error.clone(), Style::new().red().bold()));
        }
        lines.push(Line::raw("Enter confirm · Esc cancel · Tab/↑↓ field · ←→ choice").dim());
        let height = (lines.len() as u16 + 2).min(area.height);
        let width = area.width.saturating_sub(4).min(90);
        let popup = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        let scroll = (focused_line as u16 + 3).saturating_sub(height);
        frame.render_widget(Clear, popup);
        frame.render_widget(
            Paragraph::new(lines)
                .scroll((scroll, 0))
                .wrap(Wrap { trim: false })
                .block(Block::bordered().title(format!(" {} ", self.title))),
            popup,
        );
    }
}
