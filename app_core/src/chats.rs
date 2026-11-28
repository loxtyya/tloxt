use std::{
    fmt::Display,
    time::{SystemTime, UNIX_EPOCH},
};

use grammers_client::{
    Client,
    message::Message,
    peer::Peer,
    tl::{self, enums::UserStatus},
};
use grammers_session::types::PeerRef;

use crate::{AppResult, Telegram};

pub async fn send_message(client: &Client, peer: PeerRef, message: &str) -> AppResult<()> {
    client.send_message(peer, message).await?;

    Ok(())
}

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
    pub muted: bool,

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
    pub voice_message: bool,

    // if it's an image user may wish to download it
    pub file_name: Option<String>,

    // for audio messages and video
    pub duration: f64,
    pub buf: Vec<u8>,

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

        let voice_message = is_voice_message(&message);

        let mut buf = Vec::new();
        let duration = if voice_message && let Some(telegram) = telegram {
            telegram.dowload_voice_message(&message, &mut buf).await
        } else {
            // if it isn't voice message => don't dowload it
            0.0
        };

        let mut text = message.text().to_string();
        // if duration != 0.0 then it has some audio message
        if text.is_empty() && duration != 0.0 {
            text = format!("Voice Message {}", duration);
        } else if text.is_empty() {
            text = String::from("Message type not supported yet")
        }
        let date = message.date().to_string();

        let edited = message.edit_hide();
        // TODO: message editing by message.edit()
        let listened = message.media_unread();
        let outgoing = message.outgoing();

        let file_name = if let Some(telegram) = telegram {
            if telegram.is_media_downloaded(&message) {
                telegram.get_media_path(&message)
            } else {
                None
            }
        } else {
            None
        };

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
            voice_message,
            file_name,
            duration,
            buf,
            reply_to_id,
            post,
            comments,
        })
    }
}

impl Telegram {
    /// Get dialogs from telegram server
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

            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs() as i32;

            let muted = match &dialog.raw {
                tl::enums::Dialog::Dialog(dialog) => match &dialog.notify_settings {
                    tl::enums::PeerNotifySettings::Settings(s) => {
                        s.mute_until.map_or(false, |until| until > now)
                    }
                },
                _ => false,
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
                muted,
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

    pub async fn get_chat(&self, peer: PeerRef) -> AppResult<Vec<MessageRow>> {
        let mut messages = self.client.iter_messages(peer).limit(50);

        let mut message_vec = vec![];

        while let Some(message) = messages.next().await? {
            message_vec.push(MessageRow::new(Some(self), message).await.unwrap());
        }

        Ok(message_vec)
    }

    pub async fn get_chat_next(&self, peer: PeerRef, id: i32) -> AppResult<Vec<MessageRow>> {
        let mut messages = self.client.iter_messages(peer).offset_id(id).limit(50);

        let mut message_vec = vec![];

        while let Some(message) = messages.next().await? {
            message_vec.push(MessageRow::new(Some(self), message).await.unwrap());
        }

        Ok(message_vec)
    }

    pub async fn edit_message(&mut self, peer: PeerRef, message_id: i32, input: &str) {
        let _ = self.client.edit_message(peer, message_id, input).await;
    }

    pub async fn dowload_message_media(&self, message: &MessageRow) {
        let message = match self.get_message(message).await {
            Some(message) => message,
            None => return,
        };
        match message.media() {
            Some(grammers_client::media::Media::Document(_)) => {
                if is_voice_message(&message) {
                    message
                        .download_media(self.get_audio_path(message.id()))
                        .await
                        .unwrap();
                }
            }
            Some(grammers_client::media::Media::Photo(_)) => {
                message
                    .download_media(self.get_photo_path(message.id()))
                    .await
                    .unwrap();
            }
            _ => (),
        }
    }

    pub async fn delete_message(&self, message: &MessageRow) {
        let message = match self.get_message(message).await {
            Some(message) => message,
            None => return,
        };

        message.delete().await.unwrap();
    }

    pub async fn search_message(&self, target: &str, peer: PeerRef) -> AppResult<Vec<MessageRow>> {
        let mut messages = self.client.search_messages(peer).query(target);

        let mut message_vec = vec![];

        while let Some(message) = messages.next().await? {
            message_vec.push(MessageRow::new(Some(self), message).await.unwrap());
        }

        Ok(message_vec)
    }

    pub async fn global_serch_messages(&self, target: &str) -> AppResult<Vec<MessageRow>> {
        let mut messages = self.client.search_all_messages().query(target);

        let mut message_vec = vec![];

        while let Some(message) = messages.next().await? {
            message_vec.push(MessageRow::new(Some(self), message).await.unwrap());
        }

        Ok(message_vec)
    }

    async fn get_message(&self, message: &MessageRow) -> Option<Message> {
        let message = self
            .client
            .get_messages_by_id(message.peer_id, &[message.id])
            .await;
        if let Ok(message) = message
            && let Some(Some(message)) = message.first()
        {
            return Some(message.to_owned());
        }
        None
    }

    /// Gets message and buffers where voice message will be written
    /// Returns duration of voice message
    async fn dowload_voice_message(&self, message: &Message, buf: &mut Vec<u8>) -> f64 {
        if let Some(grammers_client::media::Media::Document(doc)) = message.media() {
            let mut download = self.client.iter_download(&doc);

            while let Some(chunk) = download.next().await.unwrap() {
                buf.extend_from_slice(&chunk);
            }
            return doc.duration().unwrap();
        }
        0.0
    }

    fn get_audio_path(&self, id: i32) -> String {
        let mut download_path = self.config.media_download_path.clone();
        download_path.push_str(format!("audio_message_{}.ogg", id).as_str());

        download_path
    }

    fn get_photo_path(&self, id: i32) -> String {
        let mut download_path = self.config.media_download_path.clone();
        download_path.push_str(format!("photo_{}.jpg", id).as_str());
        download_path
    }

    // TODO:
    fn is_media_downloaded(&self, _message: &Message) -> bool {
        false
    }

    fn get_media_path(&self, _message: &Message) -> Option<String> {
        None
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

/// Checks if the message's media is voice message
fn is_voice_message(message: &Message) -> bool {
    if let Some(grammers_client::media::Media::Document(doc)) = message.media() {
        match &doc.raw.document {
            Some(tl::enums::Document::Document(d)) => d.attributes.iter().any(|attr| {
                matches!(
                    attr,
                    tl::enums::DocumentAttribute::Audio(audio) if audio.voice
                )
            }),
            _ => false,
        }
    } else {
        false
    }
}
