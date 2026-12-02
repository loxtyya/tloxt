use grammers_client::update::Update;
use tokio::sync::mpsc;

use crate::{AppError, AppResult, chats::MessageRow};

pub enum UpdateHandle {
    NewMessage(MessageRow),
    EditedMessage(MessageRow),
    Other(String),
}

pub async fn handle_update(update: Update, sender: mpsc::Sender<UpdateHandle>) -> AppResult<()> {
    let update = match update {
        Update::NewMessage(message) => {
            UpdateHandle::NewMessage(MessageRow::new(None, message.into_inner()).await?)
        }
        Update::MessageEdited(message) => {
            UpdateHandle::EditedMessage(MessageRow::new(None, message.into_inner()).await?)
        }
        _ => UpdateHandle::Other(String::new()),
    };
    sender
        .send(update)
        .await
        .map_err(|_| AppError::UpdateReceiverClosed)
}
