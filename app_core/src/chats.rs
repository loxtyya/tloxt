use std::fmt::{Display, write};

use grammers_client::{
    Client, InvocationError,
    message::Message,
    peer::Peer,
    tl::{self, enums::UserStatus},
};
use grammers_session::types::PeerRef;

use crate::{AppResult, Telegram};

#[derive(Debug)]
pub struct Presence {
    pub kind: &'static str,
    pub at: i32,
}

impl Presence {
    fn new(status: &UserStatus) -> Self {
        let (kind, at) = match status {
            UserStatus::Online(online) => ("online", online.expires),
            UserStatus::Offline(offline) => ("offline", offline.was_online),
            UserStatus::Recently(_) => ("recently", 0),
            UserStatus::LastWeek(_) => ("week", 0),
            UserStatus::LastMonth(_) => ("month", 0),
            UserStatus::Empty => ("hidden", 0),
        };
        Presence { kind, at }
    }

    pub fn def() -> Self {
        Presence { kind: "", at: 0 }
    }
}

pub struct DialogRow {
    pub id: PeerRef,
    pub name: String,
    pub username: String,
    pub last_message: String,
    pub last_date: String,
    pub status: Option<Presence>,
    pub pinned: bool,

    pub unread: i32,

    // id to photo
    pub photo_id: Option<i64>,

    // if private chat is contact
    pub contact: bool,
    // if bot
    pub is_bot: bool,
    pub is_channel: bool,
}

#[derive(Debug)]
pub struct MessageRow {
    pub id: i32,
    pub peer_id: PeerRef,

    pub sender_name: String,

    pub text: String,
    pub date: String,

    // kind of the messate, may be "text" or something else
    // need it to understand what to write
    // pub kind: String,
    pub edited: bool,
    pub listened: bool,
    pub outgoing: bool,

    // if it's an image user may wish to download it
    pub file_name: Option<String>,

    // // for audio messages and video
    // pub duration: i32,
    //
    // // as I understand it's audio message
    // pub wave_form: Vec<u8>,
    pub reply_to_id: Option<i32>,

    pub post: bool,
    // chanel comments
    pub comments: i32,
    // probably in the future:
    // pub buttons: Vec<Vec<InlineButton>>
}

impl MessageRow {
    pub async fn new(telegram: Option<&Telegram>, message: Message) -> AppResult<Self> {
        // NOTE: mark_as_read takes to much time so it's commented for a while
        // if we are looking at this messag it meand that we have read it
        // message.mark_as_read().await;

        let id = message.id();
        let peer_id = message.peer_ref().await?.unwrap();

        let mut text = message.text().to_string();
        if text.is_empty() {
            text = String::from("Message type not supported yet")
        }
        let date = message.date().to_string();

        let edited = message.edit_hide();
        // TODO: message editing by message.edit()
        let listened = message.media_unread();
        let outgoing = message.outgoing();

        // download media to the path set by telegram struct or do nothing if no telegram struct
        let file_name = match telegram {
            Some(telegram) => match message.media() {
                Some(_) => {
                    let mut dowload_path = telegram.download_path().await;
                    if message.download_media(&dowload_path).await.is_err() {
                        dowload_path.clear();
                    }
                    Some(dowload_path)
                }
                None => None,
            },
            None => None,
        };
        // let file_name = None;

        let reply_to_id = message.reply_to_message_id();

        let post = message.post();

        // if it's a post then replyes for this message are it's comments
        let comments = match post {
            true => message.reply_count().unwrap_or(0),
            false => 0,
        };

        let mut sender_name = String::new();
        if !post && telegram.is_some() {
            sender_name = match message.sender().unwrap() {
                Peer::User(user) => user.full_name().to_string(),
                other => other.name().unwrap_or_default().to_owned(),
            };
        }

        Ok(MessageRow {
            id,
            peer_id,
            sender_name,
            text,
            date,
            edited,
            listened,
            outgoing,
            file_name,
            reply_to_id,
            post,
            comments,
        })
    }
}

impl Telegram {
    pub async fn get_dialogs(client: &Client) -> AppResult<Vec<DialogRow>> {
        // iterating over all chats of client
        let mut dialogs = client.iter_dialogs();

        let mut dialog_rows = vec![];
        while let Some(dialog) = dialogs.next().await? {
            let peer = dialog.peer();

            let (unread, pinned) = match &dialog.raw {
                tl::enums::Dialog::Dialog(raw) => (raw.unread_count, raw.pinned),
                _ => (0, false),
            };

            let (contact, is_bot) = match peer {
                Peer::User(user) => match &user.raw {
                    tl::enums::User::User(raw) => (raw.contact, raw.bot),
                    _ => (false, false),
                },
                _ => (false, false),
            };

            let (last_message, last_date) = match dialog.last_message.is_some() {
                true => (
                    dialog.last_message.clone().unwrap().text().to_owned(),
                    dialog.last_message.clone().unwrap().date().to_string(),
                ),

                false => (String::new(), String::new()),
            };

            let status = match peer {
                grammers_client::peer::Peer::User(user) if !user.is_self() && !user.is_bot() => {
                    Some(Presence::new(user.status()))
                }
                _ => None,
            };

            let photo_id = match peer {
                Peer::User(user) if user.is_self() => None,
                Peer::User(user) => user.photo().map(|photo| photo.photo_id),
                Peer::Group(group) => group.photo().map(|photo| photo.photo_id),
                Peer::Channel(channel) => channel.photo().map(|photo| photo.photo_id),
                _ => None,
            };

            let is_channel = matches!(peer, Peer::Channel(_));

            dialog_rows.push(DialogRow {
                id: dialog.peer_ref(),
                name: peer.name().unwrap_or("NO NAME").to_owned(),
                username: peer.username().unwrap_or("NO USERNAME").to_owned(),
                last_message,
                last_date,
                status,
                pinned,
                unread,
                photo_id,
                contact,
                is_bot,
                is_channel,
            });
        }

        Ok(dialog_rows)
    }

    /// Updates dialogs when a new message sent (because it can be a new dialog)
    pub async fn update_dialogs(&mut self, message: &MessageRow) {
        // if a message is from some existing chat => update the last message from chat
        // else => update all dialogs, because it's a new dialog
        if self
            .dialogs
            .iter()
            .any(|dialog_row| dialog_row.id == message.peer_id)
        {
            let dialog_row = self
                .dialogs
                .iter_mut()
                .find(|dialog_row| dialog_row.id == message.peer_id)
                .unwrap();
            dialog_row.last_message = message.text.clone();
            dialog_row.last_date = message.date.clone();
        } else {
            self.dialogs = Telegram::get_dialogs(&self.client).await.unwrap();
        }
    }

    pub async fn get_chat(&self, peer: PeerRef, client: &Client) -> AppResult<Vec<MessageRow>> {
        let mut messages = client.iter_messages(peer).limit(50);

        let mut message_vec = vec![];

        while let Some(message) = messages.next().await? {
            message_vec.push(MessageRow::new(Some(self), message).await.unwrap());
        }

        Ok(message_vec)
    }

    pub async fn edit_message(&mut self, peer: PeerRef, message_id: i32, input: &str) {
        match self.client.edit_message(peer, message_id, input).await {
            Ok(_) => {}
            Err(InvocationError::Rpc(err)) if err.name == "MESSAGE_NOT_MODIFIED" => {
                // Сообщение уже имеет текст "test", ничего делать не нужно
            }
            Err(e) => {
                eprintln!("Ошибка при редактировании сообщения: {e}");
            }
        }
    }

    async fn download_path(&self) -> String {
        //TODO: random download_path
        let mut download_path = self.config.media_download_path.clone();
        download_path.push_str("test/");

        download_path
    }
}

impl Display for Presence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.kind {
            "online" => write!(f, " online "),
            "offline" => write!(f, " last seen at {} ", self.at),
            "recently" => write!(f, " last seen recently "),
            "week" => write!(f, " last seen in a week "),
            "month" => write!(f, " last seen in a month "),
            "hidden" => write!(f, " hidden "),
            _ => write!(f, ""),
        }
    }
}
