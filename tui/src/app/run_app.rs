use std::{io::Write, time::Duration};

use app_core::{Telegram, chats::MessageRow, send_message};
use crossterm::event::{Event, EventStream, KeyCode};
use futures::StreamExt;
use grammers_client::{message::Message, session::types::PeerId, update::Update};
use notify_rust::Notification;
use ratatui::{backend::Backend, widgets::ListState};

use crate::app::{App, AppState, audio_player::AudioMode, media_preview::MediaPreview};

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

        let mut cache_tick = tokio::time::interval_at(
            tokio::time::Instant::now() + Duration::from_secs(2),
            Duration::from_secs(2),
        );
        cache_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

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


                update = self.telegram.updates.next() => {
                    match update? {
                        Update::NewMessage(message) => {
                            self.apply_message_update(message.into_inner(), false).await;
                        }
                        Update::MessageEdited(message) => {
                            self.apply_message_update(message.into_inner(), true).await;
                        }
                        Update::MessageDeleted(deletion) => {
                            let previous = self.selected_message_key();
                            self.telegram.remove_deleted_messages(deletion.channel_id(), deletion.messages());
                            self.restore_message_selection(previous);
                        }
                        _ => (),
                    }
                    self.draw_terminal(terminal, false)?;
                }

                _ = cache_tick.tick() => {
                    // A failed write leaves the cache dirty for the next attempt.
                    let _ = self.telegram.flush_cache().await;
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
                    KeyCode::Char('j') => self.next_dialog().await,
                    // move up => select previous dialog
                    KeyCode::Char('k') if !self.telegram.dialogs.is_empty() => {
                        self.chosen_chat.select_previous()
                    }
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
                    KeyCode::Char('k') if self.has_selected_message() => {
                        self.chosen_message.as_mut().unwrap().select_previous();
                    }
                    // edit message that is chosen now
                    KeyCode::Char('e') if self.has_selected_message() => self.editing_message(),
                    // watch message that is chosen now
                    KeyCode::Char('w') => self.watch_message(),
                    // play current message, but only if it's voice message
                    KeyCode::Char('p') if self.has_selected_message() => {
                        if self.is_voice_message() {
                            self.audio_mode_next().await;
                        }
                    }
                    // play current message if it's voice message in priority, stopping all other playing
                    KeyCode::Char('P') if self.has_selected_message() => {
                        if self.is_voice_message() {
                            self.audio_on_forced().await;
                        }
                    }
                    // open searching window to find message in current chat
                    KeyCode::Char('s') => self.app_state = AppState::SearchMessageLocal,
                    // delete currently chosen message
                    KeyCode::Char('d') if self.has_selected_message() => {
                        self.delete_message().await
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
                    KeyCode::Esc | KeyCode::Char('q') => self.close_message_preview(),
                    // download media of currently watching message
                    KeyCode::Char('w') => self.download_message().await,
                    KeyCode::Char('d') => self.delete_message().await,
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
                        self.input = None;
                        self.app_state = AppState::Messages;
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

    async fn next_dialog(&mut self) {
        let Some(index) = self.chosen_chat.selected() else {
            return;
        };
        let next = index.saturating_add(1);
        if next >= self.telegram.dialogs.len() {
            let _ = self.telegram.load_next_dialogs().await;
        }
        if next < self.telegram.dialogs.len() {
            self.chosen_chat.select(Some(next));
        }
    }

    /// Get messages of chat from the chosen one
    async fn open_chat(&mut self) {
        let Some(peer) = self.selected_peer() else {
            return;
        };
        if self.telegram.load_chat(peer).await.is_err() {
            return;
        }
        if let Some(newest) = self.telegram.chat_messages(peer).first() {
            self.telegram.mark_chat_read_in_background(peer, newest.id);
        }
        self.telegram.clear_search_results();
        self.app_state = AppState::Messages;
        self.reset_message_selection();
    }

    fn close_chat(&mut self) {
        self.input = None;
        self.app_state = AppState::Dialogs;
        self.telegram.clear_search_results();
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

    async fn apply_message_update(&mut self, message: Message, edited: bool) {
        let peer = match message.peer_ref().await {
            Ok(Some(peer)) => peer,
            _ => {
                let Some(dialog) = self
                    .telegram
                    .dialogs
                    .iter()
                    .find(|dialog| dialog.id.id == message.peer_id())
                else {
                    return;
                };
                dialog.id
            }
        };
        let selected = self.chosen_chat.selected().and_then(|index| {
            self.telegram
                .dialogs
                .get(index)
                .map(|dialog| (index, dialog.id.id))
        });
        let current_chat = selected.is_some_and(|(_, id)| id == peer.id)
            && matches!(
                self.app_state,
                AppState::Messages
                    | AppState::Input
                    | AppState::EditMessage
                    | AppState::WatchingMessage
                    | AppState::SearchMessageLocal
                    | AppState::SearchResultLocal
            );
        let notify = !edited && !message.outgoing() && !current_chat;
        self.telegram
            .apply_dialog_message(&message, peer, notify, edited);
        if current_chat
            && !message.outgoing()
            && !edited
            && !matches!(
                self.app_state,
                AppState::SearchMessageLocal | AppState::SearchResultLocal
            )
        {
            self.telegram
                .mark_chat_read_in_background(peer, message.id());
        }

        if let Some((old_index, id)) = selected {
            if let Some(index) = self
                .telegram
                .dialogs
                .iter()
                .position(|dialog| dialog.id.id == id)
                && index != old_index
            {
                self.chosen_chat.select(Some(index));
            }
        } else if !self.telegram.dialogs.is_empty() {
            self.chosen_chat.select(Some(0));
        }

        if notify {
            let notification_message = message.clone();
            let client = self.telegram.client.clone();
            let chat_name = self
                .telegram
                .dialogs
                .iter()
                .find(|dialog| dialog.id.id == peer.id)
                .map(|dialog| dialog.name.clone());
            tokio::spawn(async move {
                if matches!(
                    Telegram::notifications_enabled(&client, &notification_message, peer).await,
                    Ok(true)
                ) {
                    let author = Telegram::message_author(&client, &notification_message, peer)
                        .await
                        .or(chat_name);
                    let _ = Notification::new()
                        .summary(author.as_deref().unwrap_or("New message"))
                        .body(notification_message.text())
                        .timeout(5000)
                        .show();
                }
            });
        }

        let outgoing = message.outgoing();
        let inserted = self
            .telegram
            .update_cached_message(peer, message, edited)
            .await;
        if !current_chat || matches!(self.app_state, AppState::SearchResultLocal) {
            return;
        }
        let (Ok(Some(position)), Some(selection)) = (inserted, &mut self.chosen_message) else {
            return;
        };
        if position == 0
            && !outgoing
            && matches!(self.app_state, AppState::Messages | AppState::Input)
        {
            selection.select(Some(0));
            *selection.offset_mut() = 0;
        } else {
            match selection.selected() {
                Some(index) if index >= position => {
                    selection.select(Some(index + 1));
                    if selection.offset() >= position {
                        *selection.offset_mut() += 1;
                    }
                }
                None => selection.select(Some(0)),
                _ => (),
            }
        }
    }

    fn reset_message_selection(&mut self) {
        let mut selection = ListState::default();
        selection.select((!self.visible_messages().is_empty()).then_some(0));
        self.chosen_message = Some(selection);
    }

    fn selected_message(&self) -> Option<&MessageRow> {
        self.visible_messages()
            .get(self.chosen_message?.selected()?)
    }

    fn has_selected_message(&self) -> bool {
        self.selected_message().is_some()
    }

    pub(super) fn get_message(&self) -> &MessageRow {
        self.selected_message().expect("message is selected")
    }

    fn selected_message_key(&self) -> Option<(PeerId, i32)> {
        self.selected_message().map(|row| (row.peer_id.id, row.id))
    }

    fn restore_message_selection(&mut self, previous: Option<(PeerId, i32)>) {
        let Some(selection) = self.chosen_message else {
            return;
        };
        let rows = self.visible_messages();
        let retained =
            previous.and_then(|key| rows.iter().position(|row| (row.peer_id.id, row.id) == key));
        let fallback = rows
            .len()
            .checked_sub(1)
            .map(|last| last.min(selection.selected().unwrap_or(0)));
        if previous.is_some()
            && retained.is_none()
            && matches!(
                self.app_state,
                AppState::WatchingMessage | AppState::EditMessage
            )
        {
            self.media_preview = None;
            self.app_state = AppState::Messages;
        }
        self.chosen_message
            .as_mut()
            .unwrap()
            .select(retained.or(fallback));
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
        if let Some(message) = self.selected_message() {
            self.media_preview = Some(MediaPreview::start(&self.telegram, message));
            self.app_state = AppState::WatchingMessage;
        }
    }

    fn close_message_preview(&mut self) {
        self.media_preview = None;
        self.app_state = AppState::Messages;
    }

    async fn download_message(&self) {
        let message = self.get_message();
        let _ = self.telegram.dowload_message_media(message).await;
    }

    async fn delete_message(&mut self) {
        let message = self.get_message();
        let peer = message.peer_id;
        let id = message.id;
        if self.telegram.delete_message(peer, id).await.is_ok() {
            self.restore_message_selection(Some((peer.id, id)));
        }
    }

    async fn next_message(&mut self) {
        let (Some(peer), Some(selection)) = (self.selected_peer(), self.chosen_message) else {
            return;
        };
        let next = selection
            .selected()
            .map_or(0, |index| index.saturating_add(1));
        if next >= self.telegram.chat_messages(peer).len() {
            let _ = self.telegram.load_older_messages(peer).await;
        }
        if next < self.telegram.chat_messages(peer).len() {
            self.chosen_message.as_mut().unwrap().select(Some(next));
        }
    }

    async fn global_search(&mut self) {
        let Some(input) = self.input.as_deref().filter(|input| !input.is_empty()) else {
            self.close_chat();
            return;
        };
        if self.telegram.search_all_messages(input).await.is_ok() {
            self.app_state = AppState::SearchResultGlobal;
            self.reset_message_selection();
            self.input = None;
        }
    }

    async fn local_search(&mut self) {
        let Some(peer) = self.selected_peer() else {
            return;
        };
        let Some(input) = self.input.as_deref().filter(|input| !input.is_empty()) else {
            self.app_state = AppState::Messages;
            return;
        };
        if self.telegram.search_message(input, peer).await.is_ok() {
            self.app_state = AppState::SearchResultLocal;
            self.reset_message_selection();
            self.input = None;
        }
    }
}
