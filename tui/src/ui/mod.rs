mod extra_graphic;
mod main_graphic;

pub use extra_graphic::chats_widget;

use std::rc::Rc;

use opaline::names::styles;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    widgets::{Block, Paragraph},
};

use crate::{
    THEME,
    app::{App, AppState},
    ui::main_graphic::{middle_chunk_chat, middle_chunk_dialogs, middle_chunk_search},
};

/// Top chunk is "tloxt" - app name
pub fn top_chunk(frame: &mut Frame, chunks: &Rc<[Rect]>) {
    let block = Block::bordered().style(THEME.style(styles::UNFOCUSED_BORDER));

    let app_name = Paragraph::new(THEME.line(styles::INFO_STYLE, "TLOXT"))
        .centered()
        .block(block);

    frame.render_widget(app_name, chunks[0]);
}

pub fn middle_chunk(frame: &mut Frame, app: &mut App, chunks: &Rc<[Rect]>) {
    match app.app_state {
        AppState::Dialogs => middle_chunk_dialogs(frame, app, chunks),
        AppState::Messages
        | AppState::Input
        | AppState::EditMessage
        | AppState::WatchingMessage
        | AppState::SearchResultLocal
        | AppState::SearchResultGlobal => middle_chunk_chat(frame, app, chunks),
        AppState::SearchMessageLocal | AppState::SearchMessageGlobal => {
            middle_chunk_search(frame, app, chunks)
        }
    }
}

pub fn bottom_chunk(frame: &mut Frame, app: &App, chunks: &Rc<[Rect]>) {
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
        AppState::Input | AppState::EditMessage => {
            appstate = "Message writing";
            hotkeys = "<Esc> to exit <BackSpace> to delete char";
        }
        // TODO:
        AppState::WatchingMessage
        | AppState::SearchMessageGlobal
        | AppState::SearchResultLocal
        | AppState::SearchResultGlobal
        | AppState::SearchMessageLocal => {
            appstate = "Watching message";
            hotkeys = "<Q or Esc> to exit <D> to delete <W> to download message";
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
