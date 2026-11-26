use std::sync::Arc;

use app_core::{Telegram, chats::MessageRow, handle_update, send_message, update::UpdateHandle};
use crossterm::event::{Event, EventStream, KeyCode};
use futures::StreamExt;
use notify_rust::Notification;
use ratatui::{backend::Backend, widgets::ListState};
use tokio::sync::mpsc;

use crate::{
    app::{App, AppState},
    ui::chats_widget,
};

impl App {
    /// The main function of running app that init render, handle all update and other
    pub async fn run_app<B: Backend>(
        &mut self,
        terminal: &mut ratatui::Terminal<B>,
    ) -> Result<(), Box<dyn std::error::Error>>
    where
        <B as Backend>::Error: 'static,
    {
        // async way of getting terminal events
        let mut terminal_events = EventStream::new();
        // tick like fps, just update the screen

        // animation phase for tittle text, probably there will be more animation in future
        let mut animation_phase: f64 = 0.0;

        // Канал для результатов фоновых задач (например, загрузка данных)
        let (update_tx, mut update_rx) = mpsc::channel::<UpdateHandle>(100);

        terminal.draw(|frame| self.draw(frame, &mut animation_phase))?;
        let audio_finished = Arc::clone(&self.audio_player.lock().unwrap().finished);
        while !self.should_quit {
            tokio::select! {
                // user input
                Some(Ok(event)) = terminal_events.next() => {
                    self.handle_event(&event).await;
                    terminal.draw(|frame| self.draw(frame, &mut animation_phase))?;
                }


                // updates from telegram
                update = self.telegram.updates.next() => {
                        let update = update.unwrap();
                        let client = self.telegram.client.clone();

                        // spawn tokio task for handle update with client and update to work with it
                        // and with update_tx to send us the result
                        tokio::spawn(handle_update(client, update, update_tx.clone()));
                    }

                // updates from telegram
                Some(result) = update_rx.recv() => {
                    match result {
                        UpdateHandle::NewMessage(message) => {
                            self.update_dialogs(&message).await;

                            match self.is_current_chat(&message) {
                                // TODO: opening chat again => current chosen message clears
                                // I should make another fn for this
                                true => self.open_chat().await,
                                false => self.send_notification(&message),
                            }
                        },
                        UpdateHandle::EditedMessage(message) => {
                            // TODO: the same
                            if self.is_current_chat(&message) {
                                self.open_chat().await;
                            }
                        },
                        _ => (),
                    }
                    terminal.draw(|frame| self.draw(frame, &mut animation_phase))?;
                }

                // audio ends
                _ = audio_finished.notified() => {
                    self.audio_player.lock().unwrap().audio_mode = crate::app::audio_player::AudioMode::Empty;
                }
            }
        }
        Ok(())
    }

    /// User input
    async fn handle_event(&mut self, event: &Event) {
        if let Event::Key(key) = event {
            match self.app_state {
                AppState::Dialogs => match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
                    KeyCode::Char('j') => self.chosen_chat.select_next(),
                    KeyCode::Char('k') => self.chosen_chat.select_previous(),
                    KeyCode::Char('o') => self.open_chat().await,
                    _ => (),
                },
                AppState::Messages => match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => self.close_chat(),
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
                    KeyCode::Char('j') => self.next_message().await,
                    KeyCode::Char('k') => self.chosen_message.as_mut().unwrap().select_previous(),
                    KeyCode::Char('e') => self.editing_message(),
                    KeyCode::Char('w') => self.app_state = AppState::WatchingMessage,
                    KeyCode::Char('p') => {
                        if self.is_voice_message() {
                            self.audio_mode_next().await;
                        }
                    }
                    KeyCode::Char('P') => {
                        if self.is_voice_message() {
                            self.audio_on_forced().await;
                        }
                    }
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
                    KeyCode::Esc | KeyCode::Char('q') => self.app_state = AppState::Messages,
                    KeyCode::Char('w') => self.download_message().await,
                    KeyCode::Char('d') => self.delete_message().await,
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
            AppState::Input => {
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
}
