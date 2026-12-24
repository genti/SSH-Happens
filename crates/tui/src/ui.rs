//! Drawing.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, Clear, List, ListItem, ListState, Paragraph, Wrap},
};

use crate::app::{App, Modal, Row, View};

fn item(row: &Row) -> ListItem<'_> {
    let line = match row {
        Row::Folder {
            name, depth, open, ..
        } => Line::from(vec![
            Span::raw("  ".repeat(*depth)),
            Span::raw(if *open { "▾ " } else { "▸ " }),
            Span::raw(name.as_str()).bold(),
        ]),
        Row::Session {
            name,
            detail,
            depth,
            favorite,
            ..
        } => Line::from(vec![
            Span::raw("  ".repeat(*depth)),
            Span::raw(if *favorite { "★ " } else { "• " }),
            Span::raw(name.as_str()),
            Span::raw(format!("  {detail}")).dim(),
        ]),
        Row::Profile { name, detail, .. } => Line::from(vec![
            Span::raw(name.as_str()).bold(),
            Span::raw(format!("  {detail}")).dim(),
        ]),
    };
    ListItem::new(line)
}

fn popup(frame: &mut Frame, area: Rect, title: &str, text: &str) {
    let width = area.width.saturating_sub(4).min(80);
    let inner = usize::from(width.saturating_sub(2).max(1));
    let lines: usize = text
        .lines()
        .map(|l| l.chars().count().div_ceil(inner).max(1))
        .sum();
    let height = u16::try_from(lines + 2)
        .unwrap_or(u16::MAX)
        .min(area.height);
    let rect = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Paragraph::new(text)
            .wrap(Wrap { trim: false })
            .block(Block::bordered().title(format!(" {title} "))),
        rect,
    );
}

pub fn draw(frame: &mut Frame, app: &mut App) {
    let [head, body, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    let vault = if app.db().is_unlocked() {
        "unlocked"
    } else {
        "LOCKED"
    };
    let view = match app.view {
        View::Sessions => "Sessions",
        View::Profiles => "Profiles",
    };
    let search = if app.searching || !app.search.is_empty() {
        format!("  /{}{}", app.search, if app.searching { "▏" } else { "" })
    } else {
        String::new()
    };
    let running = if app.running.is_empty() {
        String::new()
    } else {
        format!("  · {} RDP clients", app.running.len())
    };
    frame.render_widget(
        Line::from(format!(
            " SSH Happens · {view} · vault {vault}{running}{search}"
        ))
        .style(Style::new().add_modifier(Modifier::REVERSED)),
        head,
    );

    let block = Block::bordered();
    app.list_area = block.inner(body);
    let empty = app.rows.is_empty();
    let list = List::new(app.rows.iter().map(item))
        .block(block)
        .highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    let mut state = ListState::default().with_offset(app.offset);
    state.select((!empty).then_some(app.selected));
    frame.render_stateful_widget(list, body, &mut state);
    app.offset = state.offset();
    if empty {
        frame.render_widget(
            Paragraph::new("Empty. Press a to add, ? for help.").dim(),
            app.list_area,
        );
    }
    frame.render_widget(Line::from(format!(" {}", app.status)), foot);

    let area = frame.area();
    match &app.modal {
        Some(Modal::Form { form, .. }) => form.draw(frame, area),
        Some(Modal::Confirm { text, .. }) => {
            popup(
                frame,
                area,
                "Confirm",
                &format!("{text}\n\ny = yes · n = no"),
            );
        }
        Some(Modal::Message(text)) => popup(frame, area, "Info (Esc closes)", text),
        Some(Modal::Generated(g)) => popup(
            frame,
            area,
            "Generated password",
            &format!(
                "{}\n\nentropy: {:.0} bits\nc copy · r regenerate · Esc closes",
                g.value.expose(),
                g.entropy_bits
            ),
        ),
        None => {}
    }
}
