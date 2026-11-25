use grammers_client::Client;
use grammers_client::update::Update;
use tokio::sync::mpsc;

use crate::chats::MessageRow;

pub enum UpdateHandle {
    NewMessage(MessageRow),
    EditedMessage(MessageRow),
    Other(String),
}

pub async fn handle_update(client: Client, update: Update, sender: mpsc::Sender<UpdateHandle>) {
    match update {
        Update::NewMessage(message) => {
            sender.send(new_message(message).await).await.unwrap();
        }
        Update::MessageEdited(message) => sender.send(edited_message(message).await).await.unwrap(),
        _ => {
            sender
                .send(UpdateHandle::Other("".to_string()))
                .await
                .unwrap();
        }
    }
}

async fn new_message(message: grammers_client::update::Message) -> UpdateHandle {
    let message_row = MessageRow::new(None, message.into_inner()).await.unwrap();
    UpdateHandle::NewMessage(message_row)
}

async fn edited_message(message: grammers_client::update::Message) -> UpdateHandle {
    let message_row = MessageRow::new(None, message.into_inner()).await.unwrap();
    UpdateHandle::EditedMessage(message_row)
}
