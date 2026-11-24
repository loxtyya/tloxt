pub mod extra;

use std::rc::Rc;

use opaline::names::{styles, tokens};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    text::Line,
    widgets::{Block, List, ListItem, Paragraph},
};

use crate::{
    THEME,
    app::{App, AppState},
    ui::extra::colored_text,
};

/// Top chunk is "tloxt" - app name
pub fn top_chunk(frame: &mut Frame, chunks: &Rc<[Rect]>, animation_phase: &mut f64) {
    let block = Block::bordered().style(THEME.style(styles::UNFOCUSED_BORDER));

    let app_name = Paragraph::new(colored_text(animation_phase, "TLOXT"))
        .centered()
        .block(block);

    frame.render_widget(app_name, chunks[0]);
}

pub fn middle_chunk(frame: &mut Frame, app: &mut App, chunks: &Rc<[Rect]>) {
    // app.chats are listitems vec, creating list from them
    let list = List::new(app.chats.clone())
        .highlight_symbol("> ")
        .highlight_style(THEME.style("selected"))
        .block(Block::bordered().style(THEME.style(styles::FOCUSED_BORDER)));
    frame.render_stateful_widget(list, chunks[1], &mut app.chosen_chat);
}

pub fn bottom_chunk(frame: &mut Frame, chunks: &Rc<[Rect]>, app: &App) {
    // AppState (20%) | HotKeys (80%)
    let chunks_hor = Layout::horizontal([Constraint::Percentage(20), Constraint::Percentage(80)])
        .split(chunks[2]);

    let appstate: &str;
    let hotkeys: &str;
    match app.app_state {
        AppState::Dialogs => {
            appstate = "Dialog viewing";
            hotkeys = "<Q or Esc> to exit <O> to open chat";
        }
        AppState::Messages => {
            appstate = "Chat viewing";
            hotkeys = "<Q or Esc> to exit <R> to write";
        }
        AppState::Input => {
            appstate = "Message writing";
            hotkeys = "<Esc> to exit <BackSpace> to delete char";
        }
    }

    let appstate = Paragraph::new(THEME.line(styles::INFO_STYLE, appstate))
        .centered()
        .block(Block::bordered().style(THEME.style(styles::UNFOCUSED_BORDER)));

    let hotkeys = Paragraph::new(THEME.line(styles::INFO_STYLE, hotkeys))
        .centered()
        .block(Block::bordered().style(THEME.style(styles::UNFOCUSED_BORDER)));

    frame.render_widget(appstate, chunks_hor[0]);
    frame.render_widget(hotkeys, chunks_hor[1]);
}

pub fn middle_chunk_chat(frame: &mut Frame, app: &mut App, chunks: &Rc<[Rect]>) {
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
        list_items.push(ListItem::new(Line::from(THEME.span(
            tokens::TEXT_PRIMARY,
            format!("{} at {}", message.text, message.date),
        ))));
    });
    let list = List::new(list_items)
        .highlight_symbol("> ")
        .highlight_style(THEME.style("selected"))
        .block(Block::bordered().style(THEME.style(styles::FOCUSED_BORDER)));

    // if it's channel app chould have only messages and no field for writing
    match dialog.is_channel {
        false => {
            let chunks_chat =
                Layout::vertical([Constraint::Percentage(80), Constraint::Percentage(20)])
                    .split(chunks_hor[1]);

            frame.render_stateful_widget(list, chunks_chat[0], &mut app.chosen_message.unwrap());

            let user_input = Paragraph::new(THEME.line(
                styles::CURSOR_LINE,
                match &app.input {
                    Some(input) => input.as_str(),
                    None => "",
                },
            ))
            .block(Block::bordered().style(THEME.style(styles::FOCUSED_BORDER)));
            frame.render_widget(user_input, chunks_chat[1]);
        }
        true => {
            frame.render_stateful_widget(list, chunks_hor[1], &mut app.chosen_message.unwrap());
        }
    }
}
