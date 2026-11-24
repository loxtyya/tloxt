use opaline::Theme;
use ratatui::{
    style::Style,
    text::{Line, Span},
};

use app_core::chats::DialogRow;
use opaline::names::tokens;
use ratatui::widgets::ListItem;

use crate::THEME;

const COLORED_TEXT_ANIM_SPEED: f64 = 1.5;

// for a while it's used only for tittle text
pub fn colored_text(animation_phase: &mut f64, text: &str) -> Line<'static> {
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
        list_items.push(ListItem::new(Line::from(THEME.span(
            tokens::TEXT_PRIMARY,
            format!(
                "{} {:?}: {}",
                dialog_row.name, dialog_row.status, dialog_row.last_message
            ),
        ))))
    });

    list_items
}
