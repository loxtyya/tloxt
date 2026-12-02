use std::{
    fmt::Display,
    time::{SystemTime, UNIX_EPOCH},
};

use grammers_client::{
    Client,
    client::DialogIter,
    message::Message,
    peer::Peer,
    tl::{self, enums::UserStatus},
};
use grammers_session::types::{PeerId, PeerKind, PeerRef};
use serde::{Deserialize, Serialize};

use crate::{AppError, AppResult, Telegram, media::is_voice_message};

pub async fn send_message(client: &Client, peer: PeerRef, message: &str) -> AppResult<()> {
    client.send_message(peer, message).await?;

    Ok(())
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Presence {
    pub kind: String,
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
        Presence {
            kind: kind.to_owned(),
            at,
        }
    }

    pub fn def() -> Self {
        Presence {
            kind: String::new(),
            at: 0,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct DialogRow {
    pub id: PeerRef,
    pub name: String,
    pub username: String,
    pub last_message: String,
    pub last_date: String,
    pub status: Option<Presence>,
    pub pinned: bool,
    pub muted: bool,
    last_message_id: Option<i32>,

    pub unread: i32,

    // id to photo
    pub photo_id: Option<i64>,

    // if private chat is contact
    pub contact: bool,
    // if bot
    pub is_bot: bool,
    pub is_channel: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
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
    #[serde(with = "crate::cache::audio_bytes")]
    pub buf: Vec<u8>,

    pub reply_to_id: Option<i32>,

    pub post: bool,
    // chanel comments
    pub comments: i32,
    // probably in the future:
    // pub buttons: Vec<Vec<InlineButton>>
}

fn cached_message_author(message: &Message) -> Option<String> {
    if let Some(signature) = message.post_author().filter(|name| !name.is_empty()) {
        return Some(signature.to_owned());
    }
    match message
        .sender()
        .or_else(|| message.post().then(|| message.peer()).flatten())?
    {
        Peer::User(user) => Some(user.full_name().to_owned()),
        sender => sender.name().map(str::to_owned),
    }
    .filter(|name| !name.is_empty())
}

impl MessageRow {
    pub async fn new(telegram: Option<&Telegram>, message: Message) -> AppResult<Self> {
        let id = message.id();
        let peer_id = message
            .peer_ref()
            .await
            .map_err(|source| AppError::MessagePeer { id, source })?
            .ok_or(AppError::MissingMessagePeer(id))?;

        let voice_message = is_voice_message(&message);

        let mut buf = Vec::new();
        let duration = if voice_message && let Some(telegram) = telegram {
            telegram.dowload_voice_message(&message, &mut buf).await?
        } else {
            // if it isn't voice message => don't dowload it
            0.0
        };

        let mut text = message.text().to_string();
        // if duration != 0.0 then it has some audio message
        if text.is_empty() && duration != 0.0 {
            text = format!("Voice Message {}", duration);
        } else if let Some(telegram) = telegram {
            text.insert_str(0, telegram.get_media_type(&message).as_str());
        }
        if text.is_empty() {
            text = "Message type not supported yet".to_string();
        }

        let date = message.date().to_string();

        let edited = message.edit_hide();
        // TODO: message editing by message.edit()
        let listened = message.media_unread();
        let outgoing = message.outgoing();

        let file_name = if let Some(telegram) = telegram {
            telegram.is_media_downloaded(&message)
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

        let sender_name = if telegram.is_some() {
            cached_message_author(&message).unwrap_or_default()
        } else {
            String::new()
        };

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

impl DialogRow {
    fn from_peer(id: PeerRef, peer: &Peer) -> Self {
        let (contact, is_bot, status, photo_id) = match peer {
            Peer::User(user) => {
                let contact = matches!(&user.raw, tl::enums::User::User(raw) if raw.contact);
                let status =
                    (!user.is_self() && !user.is_bot()).then(|| Presence::new(user.status()));
                let photo = (!user.is_self()).then(|| user.photo()).flatten();
                (
                    contact,
                    user.is_bot(),
                    status,
                    photo.map(|photo| photo.photo_id),
                )
            }
            Peer::Group(group) => (
                false,
                false,
                None,
                group.photo().map(|photo| photo.photo_id),
            ),
            Peer::Channel(channel) => (
                false,
                false,
                None,
                channel.photo().map(|photo| photo.photo_id),
            ),
            Peer::Community(community) => (
                false,
                false,
                None,
                community.photo().map(|photo| photo.photo_id),
            ),
        };

        Self {
            id,
            name: peer.name().unwrap_or("NO NAME").to_owned(),
            username: peer.username().unwrap_or("NO USERNAME").to_owned(),
            last_message: String::new(),
            last_date: String::new(),
            last_message_id: None,
            status,
            pinned: false,
            muted: false,
            unread: 0,
            photo_id,
            contact,
            is_bot,
            is_channel: matches!(peer, Peer::Channel(_)),
        }
    }

    fn set_last_message(&mut self, message: &Message) {
        self.last_message_id = Some(message.id());
        self.last_message = message.text().to_owned();
        self.last_date = message.date().to_string();
    }
}

const DIALOG_PAGE_SIZE: usize = 50;

fn mute_is_active(until: i32) -> bool {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(until).is_ok_and(|until| until > now.as_secs())
}

pub(crate) struct DialogPages {
    iter: Option<DialogIter>,
    fetched: usize,
}

impl DialogPages {
    pub(crate) fn new(client: &Client) -> Self {
        Self {
            iter: Some(client.iter_dialogs()),
            fetched: 0,
        }
    }

    async fn append_to(&mut self, rows: &mut Vec<DialogRow>) -> AppResult<()> {
        let start = rows.len();
        while rows.len() == start {
            let Some(iter) = self.iter.take() else {
                return Ok(());
            };
            let limit = self.fetched + DIALOG_PAGE_SIZE;
            let mut iter = iter.limit(limit);
            while self.fetched < limit {
                let dialog = match iter.next().await {
                    Ok(Some(dialog)) => dialog,
                    Ok(None) => return Ok(()),
                    Err(error) => {
                        self.iter = Some(iter);
                        return Err(error.into());
                    }
                };
                self.fetched += 1;
                let id = dialog.peer_ref();
                if rows.iter().any(|row| row.id.id == id.id) {
                    continue;
                }
                let mut row = DialogRow::from_peer(id, dialog.peer());
                if let tl::enums::Dialog::Dialog(raw) = &dialog.raw {
                    let tl::enums::PeerNotifySettings::Settings(settings) = &raw.notify_settings;
                    row.unread = raw.unread_count;
                    row.pinned = raw.pinned;
                    row.muted = settings.mute_until.is_some_and(mute_is_active);
                }
                if let Some(message) = &dialog.last_message {
                    row.set_last_message(message);
                }
                rows.push(row);
            }
            self.iter = Some(iter);
        }
        Ok(())
    }
}

const MESSAGE_PAGE_SIZE: usize = 50;

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct ChatHistory {
    pub(crate) messages: Vec<MessageRow>,
    pub(crate) next_offset: Option<i32>,
}

impl Telegram {
    pub async fn load_next_dialogs(&mut self) -> AppResult<()> {
        let before = self.dialogs.len();
        let result = self.dialog_pages.append_to(&mut self.dialogs).await;
        if self.dialogs.len() != before {
            self.cache.dialogs_dirty = true;
        }
        result
    }

    pub fn apply_dialog_message(
        &mut self,
        message: &Message,
        peer: PeerRef,
        unread: bool,
        edited: bool,
    ) {
        if let Some(row) = self.dialogs.iter_mut().find(|row| row.id.id == peer.id) {
            if edited {
                if row.last_message_id == Some(message.id()) {
                    row.set_last_message(message);
                    self.cache.dialogs_dirty = true;
                }
            } else if row.last_message_id.is_none_or(|id| id < message.id()) {
                row.set_last_message(message);
                self.cache.dialogs_dirty = true;
                if unread {
                    row.unread = row.unread.saturating_add(1);
                }
            }
        } else if !edited && let Some(peer_info) = message.peer() {
            let mut row = DialogRow::from_peer(peer, peer_info);
            row.set_last_message(message);
            row.unread = i32::from(unread);
            let position = self
                .dialogs
                .iter()
                .position(|row| !row.pinned)
                .unwrap_or(self.dialogs.len());
            self.dialogs.insert(position, row);
            self.cache.dialogs_dirty = true;
        }
    }

    pub async fn message_author(
        client: &Client,
        message: &Message,
        peer: PeerRef,
    ) -> Option<String> {
        if let Some(name) = cached_message_author(message) {
            return Some(name);
        }

        // Short updates can carry the sender ID without the corresponding user or chat.
        let messages = client
            .get_messages_by_id(peer, &[message.id()])
            .await
            .ok()?;
        messages
            .into_iter()
            .flatten()
            .find_map(|message| cached_message_author(&message))
    }

    pub async fn notifications_enabled(
        client: &Client,
        message: &Message,
        peer: PeerRef,
    ) -> AppResult<bool> {
        use tl::{enums::InputNotifyPeer, functions::account::GetNotifySettings};

        let source = InputNotifyPeer::Peer(tl::types::InputNotifyPeer { peer: peer.into() });
        let tl::enums::PeerNotifySettings::Settings(settings) =
            client.invoke(&GetNotifySettings { peer: source }).await?;
        if let Some(until) = settings.mute_until {
            return Ok(!mute_is_active(until));
        }

        // Short updates may omit the peer object but still carry its identity.
        let defaults = match peer.id.kind() {
            PeerKind::User => InputNotifyPeer::InputNotifyUsers,
            PeerKind::Chat => InputNotifyPeer::InputNotifyChats,
            PeerKind::Channel => {
                let broadcast = match message.peer() {
                    Some(Peer::Channel(channel)) => channel.raw.broadcast,
                    Some(_) => false,
                    None if message.post() => true,
                    None => matches!(client.resolve_peer(peer).await,
                        Ok(Peer::Channel(channel)) if channel.raw.broadcast),
                };
                if broadcast {
                    InputNotifyPeer::InputNotifyBroadcasts
                } else {
                    InputNotifyPeer::InputNotifyChats
                }
            }
        };
        let tl::enums::PeerNotifySettings::Settings(settings) =
            client.invoke(&GetNotifySettings { peer: defaults }).await?;
        Ok(!settings.mute_until.is_some_and(mute_is_active))
    }

    pub fn mark_chat_read_in_background(&mut self, peer: PeerRef, max_id: i32) {
        if let Some(dialog) = self.dialogs.iter_mut().find(|row| row.id.id == peer.id)
            && dialog.last_message_id.is_none_or(|id| id <= max_id)
            && dialog.unread != 0
        {
            dialog.unread = 0;
            self.cache.dialogs_dirty = true;
        }

        let client = self.client.clone();
        tokio::spawn(async move {
            // Bound the read receipt to messages already received by the TUI.
            if peer.id.kind() == PeerKind::Channel {
                let _ = client
                    .invoke(&tl::functions::channels::ReadHistory {
                        channel: peer.into(),
                        max_id,
                    })
                    .await;
            } else {
                let _ = client
                    .invoke(&tl::functions::messages::ReadHistory {
                        peer: peer.into(),
                        max_id,
                    })
                    .await;
            }
        });
    }

    pub fn chat_messages(&self, peer: PeerRef) -> &[MessageRow] {
        self.histories
            .get(&peer.id)
            .map_or(&[], |history| history.messages.as_slice())
    }

    pub async fn load_chat(&mut self, peer: PeerRef) -> AppResult<()> {
        if !self.histories.contains_key(&peer.id) {
            let messages = self.fetch_message_page(peer, 0).await?;
            let next_offset =
                (messages.len() == MESSAGE_PAGE_SIZE).then(|| messages[MESSAGE_PAGE_SIZE - 1].id);
            self.histories.insert(
                peer.id,
                ChatHistory {
                    messages,
                    next_offset,
                },
            );
            self.cache.dirty_histories.insert(peer.id);
        }
        Ok(())
    }

    pub async fn load_older_messages(&mut self, peer: PeerRef) -> AppResult<()> {
        let Some(offset) = self
            .histories
            .get(&peer.id)
            .and_then(|history| history.next_offset)
        else {
            return Ok(());
        };
        let older = self.fetch_message_page(peer, offset).await?;
        let history = self.histories.get_mut(&peer.id).expect("chat was loaded");
        history.next_offset =
            (older.len() == MESSAGE_PAGE_SIZE).then(|| older[MESSAGE_PAGE_SIZE - 1].id);
        history.messages.extend(older);
        history
            .messages
            .sort_by_key(|message| std::cmp::Reverse(message.id));
        history.messages.dedup_by_key(|message| message.id);
        self.cache.dirty_histories.insert(peer.id);
        Ok(())
    }

    async fn fetch_message_page(&self, peer: PeerRef, offset: i32) -> AppResult<Vec<MessageRow>> {
        let mut messages = self
            .client
            .iter_messages(peer)
            .offset_id(offset)
            .limit(MESSAGE_PAGE_SIZE);
        let mut rows = Vec::new();
        while let Some(message) = messages.next().await? {
            rows.push(MessageRow::new(Some(self), message).await?);
        }
        Ok(rows)
    }

    /// Returns the index of a newly inserted message, for adjusting the visible selection.
    pub async fn update_cached_message(
        &mut self,
        peer: PeerRef,
        message: Message,
        edited: bool,
    ) -> AppResult<Option<usize>> {
        let Some(history) = self.histories.get(&peer.id) else {
            return Ok(None);
        };
        let position = history
            .messages
            .partition_point(|row| row.id > message.id());
        let exists = history
            .messages
            .get(position)
            .is_some_and(|row| row.id == message.id());
        if edited != exists {
            return Ok(None);
        }

        let author = if message.sender().is_none() {
            Self::message_author(&self.client, &message, peer).await
        } else {
            None
        };
        let mut row = MessageRow::new(Some(self), message).await?;
        let history = self.histories.get_mut(&peer.id).expect("chat was loaded");
        if let Some(author) = author {
            row.sender_name = author;
        } else if exists && row.sender_name.is_empty() {
            row.sender_name
                .clone_from(&history.messages[position].sender_name);
        }
        self.cache.dirty_histories.insert(peer.id);
        if exists {
            history.messages[position] = row;
            Ok(None)
        } else {
            history.messages.insert(position, row);
            Ok(Some(position))
        }
    }

    pub async fn edit_message(
        &mut self,
        peer: PeerRef,
        message_id: i32,
        input: &str,
    ) -> AppResult<()> {
        self.client.edit_message(peer, message_id, input).await?;
        Ok(())
    }

    pub async fn delete_message(&mut self, peer: PeerRef, id: i32) -> AppResult<()> {
        self.client.delete_messages(peer, &[id]).await?;
        self.remove_deleted_messages(
            (peer.id.kind() == PeerKind::Channel).then(|| peer.id.bare_id_unchecked()),
            &[id],
        );
        Ok(())
    }

    pub fn remove_deleted_messages(&mut self, channel_id: Option<i64>, ids: &[i32]) {
        let matches_peer = |peer: PeerId| match channel_id {
            Some(id) => PeerId::channel(id) == Some(peer),
            None => peer.kind() != PeerKind::Channel,
        };
        for (peer, history) in &mut self.histories {
            if matches_peer(*peer) {
                let before = history.messages.len();
                history.messages.retain(|row| !ids.contains(&row.id));
                if history.messages.len() != before {
                    self.cache.dirty_histories.insert(*peer);
                }
            }
        }
        self.search_results
            .retain(|row| !(matches_peer(row.peer_id.id) && ids.contains(&row.id)));
    }

    pub fn search_results(&self) -> &[MessageRow] {
        &self.search_results
    }

    pub fn clear_search_results(&mut self) {
        self.search_results.clear();
    }

    pub async fn search_message(&mut self, target: &str, peer: PeerRef) -> AppResult<()> {
        let mut messages = self.client.search_messages(peer).query(target);
        let mut rows = Vec::new();
        while let Some(message) = messages.next().await? {
            rows.push(MessageRow::new(Some(self), message).await?);
        }
        self.search_results = rows;
        Ok(())
    }

    pub async fn search_all_messages(&mut self, target: &str) -> AppResult<()> {
        let mut messages = self.client.search_all_messages().query(target);
        let mut rows = Vec::new();
        while let Some(message) = messages.next().await? {
            rows.push(MessageRow::new(Some(self), message).await?);
        }
        self.search_results = rows;
        Ok(())
    }

    pub(crate) async fn get_message(&self, message: &MessageRow) -> AppResult<Option<Message>> {
        Ok(self
            .client
            .get_messages_by_id(message.peer_id, &[message.id])
            .await?
            .into_iter()
            .flatten()
            .next())
    }
}

impl Display for Presence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.kind.as_str() {
            "online" => write!(f, " online "),
            "offline" => match chrono::DateTime::from_timestamp(i64::from(self.at), 0) {
                Some(timestamp) => write!(
                    f,
                    " last seen at {} ",
                    timestamp
                        .with_timezone(&chrono::Local)
                        .format("%Y-%m-%d %H:%M")
                ),
                None => write!(f, " offline "),
            },
            "recently" => write!(f, " last seen recently "),
            "week" => write!(f, " last seen in a week "),
            "month" => write!(f, " last seen in a month "),
            "hidden" => write!(f, " hidden "),
            _ => write!(f, ""),
        }
    }
}
