use std::{error::Error, io, path::Path, process::Stdio};

use super::photo_graphics::PhotoGraphics;

use ansi_to_tui::IntoText;
use app_core::{Telegram, chats::MessageRow};
use grammers_client::{client::Client, media::Media};
use image::{DynamicImage, ImageReader, RgbImage, imageops::FilterType};
use ratatui::{Frame, layout::Rect, widgets::Paragraph};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
    sync::watch,
    task::JoinHandle,
};

type PreviewError = Box<dyn Error + Send + Sync>;

enum PreviewFrame {
    Loading,
    NoMedia,
    Photo(DynamicImage),
    VideoFrame(DynamicImage),
    Error(String),
}

pub(super) struct MediaPreview {
    frame: watch::Receiver<PreviewFrame>,
    task: JoinHandle<()>,
}

impl MediaPreview {
    pub(super) fn start(telegram: &Telegram, row: &MessageRow) -> Self {
        let client: Client = telegram.client.clone();
        let (peer, id) = (row.peer_id, row.id);
        let (sender, frame) = watch::channel(PreviewFrame::Loading);
        let task = tokio::spawn(async move {
            let result = async {
                let messages = client.get_messages_by_id(peer, &[id]).await?;
                let Some(media) = messages
                    .into_iter()
                    .flatten()
                    .next()
                    .and_then(|msg| msg.media())
                else {
                    return Ok(None);
                };
                let video = match &media {
                    Media::Photo(_) => false,
                    Media::Document(document) => match document.mime_type() {
                        Some(mime) if mime.starts_with("video/") => true,
                        Some(mime) if mime.starts_with("image/") => false,
                        _ => return Ok(None),
                    },
                    _ => return Ok(None),
                };
                let file = tempfile::NamedTempFile::new()?;
                client.download_media(&media, file.path()).await?;
                Ok::<_, PreviewError>(Some((file, video)))
            }
            .await;

            let (file, video) = match result {
                Ok(Some(media)) => media,
                Ok(None) => {
                    let _ = sender.send(PreviewFrame::NoMedia);
                    return;
                }
                Err(error) => {
                    let _ = sender.send(PreviewFrame::Error(error.to_string()));
                    return;
                }
            };

            let result = if video {
                play_video(file.path(), &sender).await
            } else {
                load_photo(file.path(), &sender).await
            };
            if let Err(error) = result {
                let _ = sender.send(PreviewFrame::Error(error.to_string()));
            }
            // Keep the download until the viewer closes, including after playback ends.
            sender.closed().await;
            drop(file);
        });
        Self { frame, task }
    }

    pub(super) async fn changed(&mut self) {
        if self.frame.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }

    pub(super) fn with_photo<T>(&self, f: impl FnOnce(&DynamicImage) -> T) -> Option<T> {
        match &*self.frame.borrow() {
            PreviewFrame::Photo(image) => Some(f(image)),
            _ => None,
        }
    }

    pub(super) fn draw(&self, frame: &mut Frame, area: Rect, graphics: &PhotoGraphics) -> bool {
        match &*self.frame.borrow() {
            PreviewFrame::NoMedia => false,
            PreviewFrame::Loading => {
                frame.render_widget(Paragraph::new("Loading media…").centered(), area);
                true
            }
            PreviewFrame::Error(error) => {
                frame.render_widget(
                    Paragraph::new(format!("Preview unavailable: {error}"))
                        .wrap(ratatui::widgets::Wrap { trim: true }),
                    area,
                );
                true
            }
            PreviewFrame::Photo(_) if !area.is_empty() && graphics.native() => {
                graphics.area.set(Some(area));
                true
            }
            PreviewFrame::Photo(image) | PreviewFrame::VideoFrame(image) => {
                if area.is_empty() {
                    return true;
                }
                // A terminal cell contains two vertically stacked pixels.
                let resized = image.resize(
                    area.width.into(),
                    u32::from(area.height) * 2,
                    FilterType::Triangle,
                );
                let mut output = Vec::new();
                if rasteroid::ascii_encoder::encode_image(&resized, &mut output, None, None).is_ok()
                    && let Ok(text) = output.into_text()
                {
                    let height = resized.height().div_ceil(2) as u16;
                    let centered = Rect::new(
                        area.x,
                        area.y + (area.height - height) / 2,
                        area.width,
                        height,
                    );
                    frame.render_widget(Paragraph::new(text).centered(), centered);
                }
                true
            }
        }
    }
}

impl Drop for MediaPreview {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn load_photo(path: &Path, sender: &watch::Sender<PreviewFrame>) -> Result<(), PreviewError> {
    let bytes = tokio::fs::read(path).await?;
    let image = tokio::task::spawn_blocking(move || {
        ImageReader::new(io::Cursor::new(bytes))
            .with_guessed_format()?
            .decode()
    })
    .await??;
    let _ = sender.send(PreviewFrame::Photo(image));
    Ok(())
}

async fn play_video(path: &Path, sender: &watch::Sender<PreviewFrame>) -> Result<(), PreviewError> {
    let mut ffmpeg = Command::new("ffmpeg")
        .args(["-nostdin", "-loglevel", "error", "-re", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-an",
            "-vf",
            "fps=12,scale=480:480:force_original_aspect_ratio=decrease",
            "-c:v",
            "ppm",
            "-f",
            "image2pipe",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| io::Error::new(error.kind(), format!("FFmpeg: {error}")))?;
    let mut output = BufReader::new(ffmpeg.stdout.take().expect("FFmpeg stdout is piped"));
    let mut header = String::new();
    let mut has_frame = false;

    // FFmpeg emits each PPM frame as: P6, dimensions, max channel value, then RGB data.
    loop {
        header.clear();
        if output.read_line(&mut header).await? == 0 {
            break;
        }
        if header.trim_end() != "P6" {
            return Err("Invalid video frame header".into());
        }

        header.clear();
        output.read_line(&mut header).await?;
        let mut dimensions = header.split_whitespace();
        let width: u32 = dimensions.next().ok_or("Missing frame width")?.parse()?;
        let height: u32 = dimensions.next().ok_or("Missing frame height")?.parse()?;
        header.clear();
        output.read_line(&mut header).await?;
        if !(1..=480).contains(&width) || !(1..=480).contains(&height) || header.trim_end() != "255"
        {
            return Err("Invalid video frame dimensions or color depth".into());
        }

        let mut pixels = vec![0; (width * height * 3) as usize];
        output.read_exact(&mut pixels).await?;
        let image = RgbImage::from_raw(width, height, pixels).ok_or("Invalid video frame data")?;
        if sender.send(PreviewFrame::VideoFrame(image.into())).is_err() {
            return Ok(());
        }
        has_frame = true;
    }
    if !ffmpeg.wait().await?.success() || !has_frame {
        return Err("FFmpeg could not decode the video".into());
    }
    Ok(())
}
