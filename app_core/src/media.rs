use grammers_client::{media::Media, message::Message, tl};
use mime_guess::Mime;

use crate::{AppResult, Telegram, chats::MessageRow};

impl Telegram {
    /// Download media from the message or do nothing is there is no media
    pub async fn dowload_message_media(&self, message: &MessageRow) -> AppResult<()> {
        let Some(message) = self.get_message(message).await? else {
            return Ok(());
        };
        match message.media() {
            Some(Media::Document(_)) if is_voice_message(&message) => {
                message
                    .download_media(self.get_audio_path(message.id()))
                    .await?;
            }
            Some(Media::Document(_)) | None => (),
            Some(media) => {
                message
                    .download_media(self.get_media_path(message.id(), &media))
                    .await?;
            }
        }
        Ok(())
    }

    /// Downloads voice data and returns its duration.
    pub(crate) async fn dowload_voice_message(
        &self,
        message: &Message,
        buf: &mut Vec<u8>,
    ) -> AppResult<f64> {
        let Some(Media::Document(doc)) = message.media() else {
            return Ok(0.0);
        };
        let mut download = self.client.iter_download(&doc);
        while let Some(chunk) = download.next().await? {
            buf.extend_from_slice(&chunk);
        }
        Ok(doc.duration().unwrap_or_default())
    }

    /// Gets media type to show user
    pub(crate) fn get_media_type(&self, message: &Message) -> String {
        let mut media_type = String::new();

        if let Some(media) = message.media() {
            match media {
                Media::Photo(_) => media_type.push_str("[Photo]"),
                Media::Sticker(_) => media_type.push_str("[Sticker]"),
                Media::Document(doc) => {
                    if let Some(tl::enums::Document::Document(doc)) = &doc.raw.document {
                        doc.attributes.iter().for_each(|attr| {
                            if let tl::enums::DocumentAttribute::Video(video) = attr {
                                if video.round_message {
                                    media_type.push_str("[Round message]");
                                } else {
                                    media_type.push_str("[Video]")
                                }
                            }
                        });
                    }
                }
                Media::Contact(_) => media_type.push_str("[Contact]"),
                _ => (),
            }
        }

        // if media_type.is_empty() {
        //     media_type.push_str("[Document]");
        // }

        media_type
    }

    pub(crate) fn get_audio_path(&self, id: i32) -> String {
        let mut download_path = self.config.media_download_path.clone();
        download_path.push_str(format!("audio_message_{}.ogg", id).as_str());

        download_path
    }

    pub(crate) fn is_media_downloaded(&self, message: &Message) -> Option<String> {
        let media = message.media()?;
        let path = self.get_media_path(message.id(), &media);
        std::fs::File::open(&path).ok().map(|_| path)
    }

    fn get_media_path(&self, message_id: i32, media: &Media) -> String {
        format!(
            "{}message_{}{}",
            self.config.media_download_path,
            message_id,
            get_file_extention(media)
        )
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

fn get_file_extention(media: &Media) -> String {
    match media {
        Media::Photo(_) => ".jpg".to_string(),
        Media::Sticker(sticker) => get_mime_extension(sticker.document.mime_type()),
        Media::Document(doc) => get_mime_extension(doc.mime_type()),
        Media::Contact(_) => ".vcf".to_string(),
        _ => String::new(),
    }
}

fn get_mime_extension(mime_type: Option<&str>) -> String {
    mime_type
        .and_then(|value| value.parse::<Mime>().ok())
        .map(|mime| format!(".{}", mime.subtype()))
        .unwrap_or_default()
}
