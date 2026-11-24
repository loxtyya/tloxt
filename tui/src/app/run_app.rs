use std::time::Duration;

use app_core::{Telegram, handle_update, send_message};
use crossterm::event::{Event, EventStream, KeyCode};
use futures::StreamExt;
use ratatui::{backend::Backend, widgets::ListState};
use tokio::{sync::mpsc, time::interval};

use crate::app::{App, AppState};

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
        let mut tick = interval(Duration::from_millis(10));

        // animation phase for tittle text, probably there will be more animation in future
        let mut animation_phase: f64 = 0.0;

        // Канал для результатов фоновых задач (например, загрузка данных)
        let (update_tx, mut update_rx) = mpsc::channel::<String>(100);

        while !self.should_quit {
            tokio::select! {
                // user input
                Some(Ok(event)) = terminal_events.next() => {
                    self.handle_event(&event).await;
                }

                // tick every 50 milisec to update screen
                _ = tick.tick() => {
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
                    KeyCode::Char('j') => self.chosen_message.as_mut().unwrap().select_next(),
                    KeyCode::Char('k') => self.chosen_message.as_mut().unwrap().select_previous(),
                    _ => (),
                },
                AppState::Input => match key.code {
                    KeyCode::Esc => self.close_chat(),
                    KeyCode::Char(value) => self.type_input(value),
                    KeyCode::Backspace => self.delete_input(),
                    KeyCode::Enter => self.send_message().await,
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

        let messages = Telegram::get_chat(&self.telegram, peer, &self.telegram.client)
            .await
            .unwrap();

        self.app_state = AppState::Messages;
        self.messages = Some(messages);
        let mut chosen_message = ListState::default();
        chosen_message.select(Some(0));
        self.chosen_message = Some(chosen_message);
    }

    /// Get out of chat and come back to dialogs screen
    /// Clear all loaded messages of chat
    fn close_chat(&mut self) {
        self.app_state = AppState::Dialogs;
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
        if let Some(input) = &mut self.input {
            input.pop();
            if input.is_empty() {
                self.input = None;
                self.app_state = AppState::Messages;
            }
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
}
