#![allow(dead_code)]

pub(crate) mod audio_player;
mod media_preview;
mod photo_graphics;
mod render;
mod run_app;

use std::sync::Mutex;

use app_core::{Telegram, chats::MessageRow};
use grammers_client::session::types::PeerRef;
use ratatui::widgets::ListState;

use crate::app::audio_player::AudioPlayer;

pub enum AppState {
    // when user it watching only dialogs
    Dialogs,
    // when user choosed some dialog and wathes it's messages
    Messages,
    // input when user is writing in messages state
    Input,
    // when editing the existring message
    EditMessage,
    // when watching the message, to focus it or to have ability to download it's media
    WatchingMessage,
    // when searching for a message globally
    SearchMessageGlobal,
    SearchResultGlobal,
    // when searching for a message locally
    SearchMessageLocal,
    SearchResultLocal,
}

pub struct App {
    pub app_state: AppState,

    pub telegram: Telegram,
    pub should_quit: bool,

    pub chosen_chat: ListState,
    pub chosen_message: Option<ListState>,
    pub input: Option<String>,

    pub audio_player: Mutex<AudioPlayer>,
    media_preview: Option<media_preview::MediaPreview>,
    photo_graphics: photo_graphics::PhotoGraphics,
}

impl App {
    pub fn new(telegram: Telegram) -> Self {
        let mut chosen_chat = ListState::default();
        chosen_chat.select((!telegram.dialogs.is_empty()).then_some(0));
        App {
            app_state: AppState::Dialogs,
            telegram,
            should_quit: false,
            chosen_chat,
            chosen_message: None,
            input: None,
            audio_player: Mutex::new(AudioPlayer::new()),
            media_preview: None,
            photo_graphics: Default::default(),
        }
    }

    pub(crate) fn draw_media_preview(
        &self,
        frame: &mut ratatui::Frame,
        area: ratatui::layout::Rect,
    ) -> bool {
        self.media_preview
            .as_ref()
            .is_some_and(|preview| preview.draw(frame, area, &self.photo_graphics))
    }

    fn selected_peer(&self) -> Option<PeerRef> {
        self.chosen_chat
            .selected()
            .and_then(|index| self.telegram.dialogs.get(index))
            .map(|dialog| dialog.id)
    }

    pub(crate) fn visible_messages(&self) -> &[MessageRow] {
        match self.app_state {
            AppState::SearchResultGlobal | AppState::SearchResultLocal => {
                self.telegram.search_results()
            }
            _ => self
                .selected_peer()
                .map_or(&[], |peer| self.telegram.chat_messages(peer)),
        }
    }
}
