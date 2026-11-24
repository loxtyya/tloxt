use ratatui::{
    Frame,
    layout::{Constraint, Layout},
};

use crate::{
    app::{App, AppState},
    ui::{bottom_chunk, middle_chunk, middle_chunk_chat, top_chunk},
};

impl App {
    pub fn draw(&mut self, frame: &mut Frame, animation_phase: &mut f64) {
        let chunks = Layout::vertical([
            // top chunk - name
            Constraint::Percentage(10),
            // chats
            Constraint::Percentage(80),
            // bottom chunk: current screen and hotkeys
            Constraint::Percentage(10),
        ])
        .split(frame.area());
        top_chunk(frame, &chunks, animation_phase);
        bottom_chunk(frame, &chunks, self);
        // there are 2 var of middle chunk:
        // 1. only dialogs
        // 2. some dialog is opened => messages
        match self.app_state {
            AppState::Dialogs => {
                middle_chunk(frame, self, &chunks);
            }
            AppState::Messages | AppState::Input => {
                middle_chunk_chat(frame, self, &chunks);
            }
        }
    }
}
