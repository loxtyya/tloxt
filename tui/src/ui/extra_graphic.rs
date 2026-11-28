use opaline::names::styles;
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    text::{Line, Span},
};

use app_core::chats::DialogRow;
use ratatui::widgets::ListItem;

use crate::THEME;

pub fn chats_widget(dialogs: &[DialogRow]) -> Vec<ListItem<'static>> {
    let mut list_items = Vec::new();

    dialogs.iter().for_each(|dialog_row| {
        let status = match &dialog_row.status {
            Some(status) => status.to_string(),
            None => "".to_string(),
        };

        // if it's pinned => another style
        // warning style for default message
        // info style for channels
        let name_style = match dialog_row.pinned {
            true => THEME.style(styles::ERROR_STYLE),
            false => match dialog_row.is_channel {
                true => THEME.style(styles::INFO_STYLE),
                false => THEME.style(styles::WARNING_STYLE),
            },
        };

        let unread_style = match dialog_row.unread {
            0 => THEME.style(styles::DIMMED),
            _ => THEME.style(styles::ERROR_STYLE),
        };

        list_items.push(ListItem::new(Line::from(vec![
            // THEME.span(styles::ERROR_STYLE, dialog_row.name.to_string()),
            Span::from(dialog_row.name.to_string()).style(name_style),
            THEME.span(styles::INFO_STYLE, format!("{}: ", status)),
            THEME.span(styles::KEYWORD, dialog_row.last_message.clone()),
            THEME.span(styles::DIMMED, format!(" at {}", dialog_row.last_date)),
            Span::from(format!(" {}", dialog_row.unread)).style(unread_style),
        ])))
    });

    list_items
}

pub(super) fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    // Cut the given rectangle into three vertical pieces
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);

    // Then cut the middle vertical piece into three width-wise pieces
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1] // Return the middle chunk
}
