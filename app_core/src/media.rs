use grammers_client::{message::Message, tl};

use crate::{Telegram, chats::MessageRow};

impl Telegram {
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

    /// Gets message and buffers where voice message will be written
    /// Returns duration of voice message
    pub(crate) async fn dowload_voice_message(&self, message: &Message, buf: &mut Vec<u8>) -> f64 {
        if let Some(grammers_client::media::Media::Document(doc)) = message.media() {
            let mut download = self.client.iter_download(&doc);

            while let Some(chunk) = download.next().await.unwrap() {
                buf.extend_from_slice(&chunk);
            }
            return doc.duration().unwrap();
        }
        0.0
    }

    pub(crate) fn get_audio_path(&self, id: i32) -> String {
        let mut download_path = self.config.media_download_path.clone();
        download_path.push_str(format!("audio_message_{}.ogg", id).as_str());

        download_path
    }

    pub(crate) fn get_photo_path(&self, id: i32) -> String {
        let mut download_path = self.config.media_download_path.clone();
        download_path.push_str(format!("photo_{}.jpg", id).as_str());
        download_path
    }

    // TODO:
    pub(crate) fn is_media_downloaded(&self, _message: &Message) -> bool {
        false
    }

    pub(crate) fn get_media_path(&self, _message: &Message) -> Option<String> {
        None
    }
}

/// Checks if the message's media is voice message
pub(crate) fn is_voice_message(message: &Message) -> bool {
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
