use ratatui::{
    Frame,
    layout::{Constraint, Layout},
};

use crate::{
    app::App,
    ui::{bottom_chunk, middle_chunk, top_chunk},
};

impl App {
    pub fn draw(&mut self, frame: &mut Frame, animation_phase: &mut f64) {
        let chunks = Layout::vertical([
            // top chunk - name
            Constraint::Percentage(7),
            // chats
            Constraint::Percentage(83),
            // bottom chunk: current screen and hotkeys
            Constraint::Percentage(10),
        ])
        .split(frame.area());
        top_chunk(frame, &chunks, animation_phase);
        bottom_chunk(frame, self, &chunks);
        middle_chunk(frame, self, &chunks);
    }
}
