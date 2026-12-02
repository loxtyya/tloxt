#![allow(dead_code)]

pub(crate) mod audio_player;
mod media_preview;
mod photo_graphics;
mod render;
mod run_app;

use std::sync::Mutex;

use app_core::chats::DialogRow;
use app_core::{Telegram, chats::MessageRow};
use ratatui::widgets::{ListItem, ListState};

use crate::app::audio_player::AudioPlayer;
use crate::ui::chats_widget;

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

    // vec of chats interface and current choosed chat
    pub chats: Vec<ListItem<'static>>,
    pub chosen_chat: ListState,

    // only if some chat is opened
    pub messages: Option<Vec<MessageRow>>,
    pub messages_widget: Option<Vec<ListItem<'static>>>,
    pub chosen_message: Option<ListState>,
    // if some chat is opened and current app state is input
    pub input: Option<String>,

    pub audio_player: Mutex<AudioPlayer>,
    media_preview: Option<media_preview::MediaPreview>,
    photo_graphics: photo_graphics::PhotoGraphics,
    refresh_watched_chat: bool,
}

impl App {
    pub fn new(telegram: Telegram) -> Self {
        let chats = chats_widget(&telegram.dialogs);
        let mut chosen_chat = ListState::default();
        chosen_chat.select(Some(0));
        App {
            app_state: AppState::Dialogs,
            telegram,
            should_quit: false,
            chats,
            chosen_chat,
            messages: None,
            messages_widget: None,
            chosen_message: None,
            input: None,
            audio_player: Mutex::new(AudioPlayer::new()),
            media_preview: None,
            photo_graphics: Default::default(),
            refresh_watched_chat: false,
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

    pub fn get_dialogs(&self) -> &[DialogRow] {
        &self.telegram.dialogs
    }
}
