use std::rc::Rc;

use opaline::names::styles;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    text::Line,
    widgets::{Block, List, ListItem, Paragraph},
};

use crate::{
    THEME,
    app::{App, AppState},
};

pub(super) fn middle_chunk_chat(frame: &mut Frame, app: &mut App, chunks: &Rc<[Rect]>) {
    // Dialog(30%) | Messages(70%)
    let chunks_hor = Layout::horizontal([Constraint::Percentage(30), Constraint::Percentage(70)])
        .split(chunks[1]);

    // list of dialogs
    let list = List::new(app.chats.clone())
        .highlight_symbol("> ")
        .highlight_style(THEME.style("selected"))
        .block(Block::bordered().style(THEME.style(styles::UNFOCUSED_BORDER)));
    frame.render_stateful_widget(list, chunks_hor[0], &mut app.chosen_chat);

    let dialog = app
        .telegram
        .dialogs
        .get(app.chosen_chat.selected().unwrap())
        .unwrap();

    // messages list, should be in any case
    let mut list_items = Vec::new();
    app.messages.as_ref().unwrap().iter().for_each(|message| {
        list_items.push(ListItem::new(Line::from(vec![
            THEME.span(styles::INFO_STYLE, &message.sender_name),
            THEME.span(styles::KEYWORD, format!(": {}", message.text)),
            THEME.span(styles::DIMMED, format!(" at {}", message.date)),
        ])));
    });
    let list = List::new(list_items)
        .highlight_symbol("> ")
        .highlight_style(THEME.style("selected"))
        .block(Block::bordered().style(THEME.style(styles::FOCUSED_BORDER)));

    let chunks_chat = Layout::vertical([Constraint::Percentage(10), Constraint::Percentage(90)])
        .split(chunks_hor[1]);

    // name of the chat if format [Name Status]
    let status = match &dialog.status {
        Some(status) => status.to_string(),
        None => "".to_string(),
    };
    let chat_name =
        Paragraph::new(THEME.line(styles::INFO_STYLE, format!("{}{}", dialog.name, status)))
            .block(Block::bordered().style(THEME.style(styles::WARNING_STYLE)));
    frame.render_widget(chat_name, chunks_chat[0]);

    // if it's channel app chould have only messages and no field for writing
    match dialog.is_channel {
        false => {
            let chunks_user_chat =
                Layout::vertical([Constraint::Percentage(90), Constraint::Percentage(10)])
                    .split(chunks_chat[1]);

            frame.render_stateful_widget(
                list,
                chunks_user_chat[0],
                &mut app.chosen_message.unwrap(),
            );

            let mut user_input_block = Block::bordered();
            match app.app_state {
                AppState::Messages => {
                    user_input_block = user_input_block.style(THEME.style(styles::FOCUSED_BORDER))
                }
                AppState::Input | AppState::EditMessage => {
                    user_input_block = user_input_block.style(THEME.style(styles::ACTIVE_SELECTED))
                }
                _ => (),
            };

            let user_input = Paragraph::new(THEME.line(
                styles::CURSOR_LINE,
                match &app.input {
                    Some(input) => input.as_str(),
                    None => "",
                },
            ))
            .block(user_input_block);
            frame.render_widget(user_input, chunks_user_chat[1]);
        }
        true => {
            frame.render_stateful_widget(list, chunks_chat[1], &mut app.chosen_message.unwrap());
        }
    }
}

pub(super) fn middle_chunk_dialogs(frame: &mut Frame, app: &mut App, chunks: &Rc<[Rect]>) {
    // app.chats are listitems vec, creating list from them
    let list = List::new(app.chats.clone())
        .highlight_symbol("> ")
        .highlight_style(THEME.style("selected"))
        .block(Block::bordered().style(THEME.style(styles::FOCUSED_BORDER)));
    frame.render_stateful_widget(list, chunks[1], &mut app.chosen_chat);
}
