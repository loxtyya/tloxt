use opaline::{Theme, names::styles};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::Style,
    text::{Line, Span},
};

use app_core::chats::DialogRow;
use ratatui::widgets::ListItem;

use crate::THEME;

const COLORED_TEXT_ANIM_SPEED: f64 = 1.5;

// for a while it's used only for tittle text
pub(super) fn colored_text(animation_phase: &mut f64, text: &str) -> Line<'static> {
    let theme = Theme::default();
    let gradient = theme.get_gradient("aurora").unwrap();

    let base_style = Style::default().add_modifier(ratatui::style::Modifier::BOLD);

    let text_len = text.chars().count() as f64;

    *animation_phase += COLORED_TEXT_ANIM_SPEED * 0.01;

    if *animation_phase > 1.0 {
        *animation_phase = 0.0;
    }

    let spans: Vec<Span> = text
        .chars()
        .enumerate()
        .map(|(i, c)| {
            // Позиция символа в тексте (0.0 ... 1.0)
            let char_pos_in_text = i as f64 / text_len;

            // Ключевой момент: смещаем позицию на фазу анимации.
            // Используем остаток от деления (%), чтобы значение "завернулось".
            let gradient_pos = (char_pos_in_text + *animation_phase) % 1.0;

            // Получаем цвет из градиента в этой позиции
            let color = gradient.at(gradient_pos as f32);

            // Создаем Span с нужным символом и цветом
            Span::styled(c.to_string(), base_style.fg(color.into()))
        })
        .collect();

    Line::from(spans)
}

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
        list_items.push(ListItem::new(Line::from(vec![
            // THEME.span(styles::ERROR_STYLE, dialog_row.name.to_string()),
            Span::from(dialog_row.name.to_string()).style(name_style),
            THEME.span(styles::INFO_STYLE, format!("{}: ", status)),
            THEME.span(styles::KEYWORD, dialog_row.last_message.clone()),
            THEME.span(styles::DIMMED, format!(" at {}", dialog_row.last_date)),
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
