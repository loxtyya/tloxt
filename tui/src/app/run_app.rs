use std::{io::Write, time::Duration};

use app_core::{chats::MessageRow, handle_update, send_message, update::UpdateHandle};
use crossterm::event::{Event, EventStream, KeyCode};
use futures::StreamExt;
use notify_rust::Notification;
use ratatui::{backend::Backend, widgets::ListState};
use tokio::sync::mpsc;

use crate::{
    app::{App, AppState, audio_player::AudioMode, media_preview::MediaPreview},
    ui::chats_widget,
};

impl App {
    /// The main function of running app that init render, handle all update and other
    pub async fn run_app<B: Backend + Write>(
        &mut self,
        terminal: &mut ratatui::Terminal<B>,
    ) -> Result<(), Box<dyn std::error::Error>>
    where
        <B as Backend>::Error: 'static,
    {
        self.photo_graphics.detect();

        // async way of getting terminal events
        let mut terminal_events = EventStream::new();
        let mut playback_tick = tokio::time::interval(Duration::from_millis(200));
        playback_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        // Канал для результатов фоновых задач (например, загрузка данных)
        let (update_tx, mut update_rx) = mpsc::channel::<UpdateHandle>(100);

        self.draw_terminal(terminal, false)?;
        while !self.should_quit {
            let playing = self.audio_player.lock().unwrap().audio_mode == AudioMode::Playing;
            tokio::select! {
                _ = async {
                    match self.media_preview.as_mut() {
                        Some(preview) => preview.changed().await,
                        None => std::future::pending::<()>().await,
                    }
                } => {
                    self.draw_terminal(terminal, false)?;
                }

                // user input
                Some(Ok(event)) = terminal_events.next() => {
                    self.handle_event(&event).await;
                    self.draw_terminal(terminal, matches!(event, Event::Resize(_, _)))?;
                }


                // updates from telegram
                update = self.telegram.updates.next() => {
                        let update = update.unwrap();

                        // spawn tokio task for handle update with client and update to work with it
                        // and with update_tx to send us the result
                        tokio::spawn(handle_update(update, update_tx.clone()));
                    }

                // updates from telegram
                Some(result) = update_rx.recv() => {
                    match result {
                        UpdateHandle::NewMessage(message) => {
                            self.update_dialogs(&message).await;

                            match self.is_current_chat(&message) {
                                // TODO: opening chat again => current chosen message clears
                                // I should make another fn for this
                                true => self.refresh_open_chat().await,
                                false => self.send_notification(&message),
                            }
                        },
                        UpdateHandle::EditedMessage(message) => {
                            // TODO: the same
                            if self.is_current_chat(&message) {
                                self.refresh_open_chat().await;
                            }
                        },
                        _ => (),
                    }
                    self.draw_terminal(terminal, false)?;
                }

                _ = playback_tick.tick(), if playing => {
                    self.audio_player.lock().unwrap().refresh();
                    self.draw_terminal(terminal, false)?;
                }
            }
        }
        Ok(())
    }

    fn draw_terminal<B: Backend + Write>(
        &mut self,
        terminal: &mut ratatui::Terminal<B>,
        resized: bool,
    ) -> Result<(), Box<dyn std::error::Error>>
    where
        B::Error: 'static,
    {
        if self.photo_graphics.visible
            && (resized || self.media_preview.is_none() || !self.photo_graphics.native())
        {
            self.photo_graphics.erase(terminal.backend_mut())?;
            terminal.clear()?;
        }

        self.photo_graphics.area.set(None);
        terminal.draw(|frame| self.draw(frame))?;
        if self.photo_graphics.area.get().is_some()
            && !self.photo_graphics.visible
            && let Some(preview) = &self.media_preview
            && let Some(shown) =
                preview.with_photo(|photo| self.photo_graphics.show(photo, terminal.backend_mut()))
            && !shown?
        {
            terminal.draw(|frame| self.draw(frame))?;
        }
        Ok(())
    }

    /// User input
    async fn handle_event(&mut self, event: &Event) {
        if let Event::Key(key) = event {
            match self.app_state {
                AppState::Dialogs => match key.code {
                    // exit app
                    KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
                    // move down => select next dialog
                    KeyCode::Char('j') => self.chosen_chat.select_next(),
                    // move up => select previous dialog
                    KeyCode::Char('k') => self.chosen_chat.select_previous(),
                    // open currently chosen dialog
                    KeyCode::Char('o') => self.open_chat().await,
                    // open menu of global searching
                    KeyCode::Char('s') => self.app_state = AppState::SearchMessageGlobal,
                    _ => (),
                },
                AppState::Messages => match key.code {
                    // exit opened dialog and returns to the dialogs menu
                    KeyCode::Char('q') | KeyCode::Esc => self.close_chat(),
                    // go to writing mode
                    KeyCode::Char('r') => match self
                        .telegram
                        .dialogs
                        .get(self.chosen_chat.selected().unwrap())
                        .unwrap()
                        .is_channel
                    {
                        true => (),
                        false => self.app_state = AppState::Input,
                    },
                    // move down => next message (!messages are going from top to bottom)
                    KeyCode::Char('j') => self.next_message().await,
                    // move up => previous message
                    KeyCode::Char('k') => self.chosen_message.as_mut().unwrap().select_previous(),
                    // edit message that is chosen now
                    KeyCode::Char('e') => self.editing_message(),
                    // watch message that is chosen now
                    KeyCode::Char('w') => self.watch_message(),
                    // play current message, but only if it's voice message
                    KeyCode::Char('p') => {
                        if self.is_voice_message() {
                            self.audio_mode_next().await;
                        }
                    }
                    // play current message if it's voice message in priority, stopping all other playing
                    KeyCode::Char('P') => {
                        if self.is_voice_message() {
                            self.audio_on_forced().await;
                        }
                    }
                    // open searching window to find message in current chat
                    KeyCode::Char('s') => self.app_state = AppState::SearchMessageLocal,
                    // delete currently chosen message
                    KeyCode::Char('d') => self.delete_message().await,
                    _ => (),
                },
                AppState::Input => match key.code {
                    KeyCode::Esc => self.app_state = AppState::Messages,
                    KeyCode::Char(value) => self.type_input(value),
                    KeyCode::Backspace => self.delete_input(),
                    KeyCode::Enter => self.send_message().await,
                    _ => (),
                },
                AppState::EditMessage => match key.code {
                    KeyCode::Esc => self.app_state = AppState::Messages,
                    KeyCode::Char(value) => self.type_input(value),
                    KeyCode::Backspace => self.delete_input(),
                    KeyCode::Enter => self.edit_message().await,
                    _ => (),
                },
                AppState::WatchingMessage => match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => self.close_message_preview().await,
                    // download media of currently watching message
                    KeyCode::Char('w') => self.download_message().await,
                    KeyCode::Char('d') => {
                        self.media_preview = None;
                        self.refresh_watched_chat = false;
                        self.delete_message().await;
                    }
                    _ => (),
                },
                AppState::SearchMessageGlobal => match key.code {
                    KeyCode::Esc => {
                        if let Some(input) = self.input.as_mut() {
                            input.clear();
                        }
                        self.app_state = AppState::Dialogs;
                    }
                    KeyCode::Enter => self.global_search().await,
                    KeyCode::Char(value) => self.type_input(value),
                    KeyCode::Backspace => self.delete_input(),
                    _ => (),
                },
                AppState::SearchMessageLocal => match key.code {
                    KeyCode::Esc => {
                        if let Some(input) = self.input.as_mut() {
                            input.clear();
                        }
                        self.app_state = AppState::Dialogs;
                    }
                    KeyCode::Enter => self.local_search().await,
                    KeyCode::Char(value) => self.type_input(value),
                    KeyCode::Backspace => self.delete_input(),
                    _ => (),
                },
                AppState::SearchResultGlobal => match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => self.close_chat(),
                    KeyCode::Char('j') => self.chosen_message.as_mut().unwrap().select_next(),
                    KeyCode::Char('k') => self.chosen_message.as_mut().unwrap().select_previous(),
                    _ => (),
                },
                AppState::SearchResultLocal => match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => self.open_chat().await,
                    KeyCode::Char('j') => self.chosen_message.as_mut().unwrap().select_next(),
                    KeyCode::Char('k') => self.chosen_message.as_mut().unwrap().select_previous(),
                    _ => (),
                },
            }
        }
    }

    /// Get messages of chat from the chosen one
    async fn open_chat(&mut self) {
        // get PeerRef from chosen DialogRow to connect to chat
        let peer = self
            .telegram
            .dialogs
            .get(self.chosen_chat.selected().unwrap())
            .unwrap()
            .id;

        let messages = self.telegram.get_chat(peer).await.unwrap();

        self.app_state = AppState::Messages;
        self.messages = Some(messages);
        let mut chosen_message = ListState::default();
        chosen_message.select(Some(0));
        self.chosen_message = Some(chosen_message);
    }

    /// Get out of chat and come back to dialogs screen
    /// Clear all loaded messages of chat
    fn close_chat(&mut self) {
        // clear the current input
        self.input = None;
        self.app_state = AppState::Dialogs;
        // clear messages of the dialog
        self.messages = None;
        self.chosen_message = None;
    }

    /// Receive char of user's input and put it in input variable in App
    fn type_input(&mut self, char: char) {
        match &mut self.input {
            Some(input) => input.push(char),
            None => self.input = Some(String::from(char)),
        }
    }

    /// Delete last char input and make input None if it was the last char
    /// Also returns to message watching in that case
    fn delete_input(&mut self) {
        match &self.app_state {
            AppState::Input | AppState::SearchMessageLocal => {
                if let Some(input) = &mut self.input {
                    input.pop();
                    if input.is_empty() {
                        self.input = None;
                        self.app_state = AppState::Messages;
                    }
                }
            }
            AppState::EditMessage => {
                self.input.as_mut().unwrap().pop();
            }
            AppState::SearchMessageGlobal => {
                if let Some(input) = &mut self.input {
                    input.pop();
                    if input.is_empty() {
                        self.input = None;
                        self.app_state = AppState::Dialogs
                    }
                }
            }
            _ => (),
        }
    }

    /// Get PeerRef to connect to send message to chosen chat
    /// Clear user's input and returns to watching messages
    /// TODO: update chat (probably it will be part of handle_update fn)
    async fn send_message(&mut self) {
        // get PeerRef by the same way as reading messages from chat (by chosen one)
        // NOTE: we get PeerRef 2 times: when loading messages and when sending message
        // Probably it would be better to store it in variable
        let peer = self
            .telegram
            .dialogs
            .get(self.chosen_chat.selected().unwrap())
            .unwrap()
            .id;

        send_message(
            &self.telegram.client,
            peer,
            self.input.clone().unwrap().as_str(),
        )
        .await
        .unwrap();

        self.input = None;
        self.app_state = AppState::Messages;
    }

    fn is_current_chat(&self, message: &MessageRow) -> bool {
        match &self.messages {
            Some(messages) => messages[0].peer_id == message.peer_id,
            None => false,
        }
    }

    fn send_notification(&mut self, message: &MessageRow) {
        if self
            .telegram
            .dialogs
            .iter()
            .any(|dialog_row| dialog_row.id == message.peer_id)
        {
            // find this dialog_row if it is and add it new unread message
            // if did't find => it's a new chat => we need to update chats
            // maybe it's to long, we should only get new chat, not updating all of them, but we
            // have what we have
            if let Some(dialog_row) = self
                .telegram
                .dialogs
                .iter_mut()
                .find(|dialog_row| dialog_row.id == message.peer_id)
            {
                // if dialog is muted app should't send notification
                if dialog_row.muted {
                    return;
                }
                dialog_row.unread += 1;
                Notification::new()
                    .summary("New message")
                    .body(&message.text)
                    .timeout(5000)
                    .show()
                    .unwrap();
            }
        }
    }

    async fn update_dialogs(&mut self, message: &MessageRow) {
        self.telegram.update_dialogs(message).await;

        // TODO: it can add new dialog and then chosen dialog may become incrrect
        let chats = chats_widget(&self.telegram.dialogs);

        self.chats = chats;
    }

    pub(super) fn get_message(&self) -> &MessageRow {
        // get the selected message
        self.messages
            .as_ref()
            .unwrap()
            .get(self.chosen_message.unwrap().selected().unwrap())
            .unwrap()
    }

    pub(super) fn get_message_mut(&mut self) -> &mut MessageRow {
        self.messages
            .as_mut()
            .unwrap()
            .get_mut(self.chosen_message.unwrap().selected().unwrap())
            .unwrap()
    }

    fn editing_message(&mut self) {
        let message = self.get_message();

        // if there's no text for this message
        if message.text == "Message type not supported yet" {
            return;
        }

        // if other user sent this message => do nothing, we can't edit it
        if !message.outgoing {
            return;
        }

        self.input = Some(message.text.clone());
        self.app_state = AppState::EditMessage;
    }

    async fn edit_message(&mut self) {
        let message = self.get_message();

        let input = self.input.as_ref().unwrap().clone();

        let _ = self
            .telegram
            .edit_message(message.peer_id, message.id, &input)
            .await;
    }

    fn is_voice_message(&self) -> bool {
        let message = self.get_message();
        message.voice_message
    }

    fn watch_message(&mut self) {
        if let Some(message) = self
            .chosen_message
            .and_then(|selection| selection.selected())
            .and_then(|index| self.messages.as_ref()?.get(index))
        {
            self.media_preview = Some(MediaPreview::start(&self.telegram, message));
            self.app_state = AppState::WatchingMessage;
        }
    }

    async fn refresh_open_chat(&mut self) {
        if matches!(self.app_state, AppState::WatchingMessage) {
            self.refresh_watched_chat = true;
        } else {
            self.open_chat().await;
        }
    }

    async fn close_message_preview(&mut self) {
        self.media_preview = None;
        self.app_state = AppState::Messages;
        if std::mem::take(&mut self.refresh_watched_chat) {
            self.open_chat().await;
        }
    }

    async fn download_message(&self) {
        let message = self.get_message();
        self.telegram.dowload_message_media(message).await;
    }

    async fn delete_message(&mut self) {
        let message = self.get_message();
        self.telegram.delete_message(message).await;
        self.open_chat().await;
    }

    async fn next_message(&mut self) {
        let messages_len = self.messages.as_ref().unwrap().len();

        if messages_len == self.chosen_message.unwrap().selected().unwrap() {
            // get PeerRef from chosen DialogRow to connect to chat
            let peer = self
                .telegram
                .dialogs
                .get(self.chosen_chat.selected().unwrap())
                .unwrap()
                .id;

            let message_id = self
                .messages
                .as_ref()
                .unwrap()
                .get(messages_len - 1)
                .unwrap()
                .id;

            self.messages
                .as_mut()
                .unwrap()
                .extend(self.telegram.get_chat_next(peer, message_id).await.unwrap());
        } else {
            self.chosen_message.as_mut().unwrap().select_next();
        }
    }

    async fn global_search(&mut self) {
        match self.input.as_ref() {
            Some(input) => {
                let result = self.telegram.global_serch_messages(input).await.unwrap();
                self.messages = Some(result);
                self.app_state = AppState::SearchResultGlobal;
                let mut chosen_message = ListState::default();
                chosen_message.select(Some(0));
                self.chosen_message = Some(chosen_message);
            }
            None => self.close_chat(),
        }

        self.input.as_mut().unwrap().clear();
    }

    async fn local_search(&mut self) {
        // get PeerRef from chosen DialogRow to connect to chat
        let peer = self
            .telegram
            .dialogs
            .get(self.chosen_chat.selected().unwrap())
            .unwrap()
            .id;

        match self.input.as_ref() {
            Some(input) => {
                let result = self.telegram.search_message(input, peer).await.unwrap();
                self.messages = Some(result);
                self.app_state = AppState::SearchResultLocal;
                let mut chosen_message = ListState::default();
                chosen_message.select(Some(0));
                self.chosen_message = Some(chosen_message);
            }
            None => self.open_chat().await,
        }

        self.input.as_mut().unwrap().clear();
    }
}
