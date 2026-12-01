use app_core::chats::MessageRow;
use ogg::PacketReader;
use opus::{Channels, Decoder as OpusDecoder};
use rodio::{Source, buffer::SamplesBuffer};
use std::{num::NonZero, time::Duration};

use std::io::Cursor;

use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player};

use crate::app::App;

/// Options of current aidoplayer state
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AudioMode {
    Playing,
    Paused,
    Empty,
}

pub struct AudioPlayer {
    pub player: Player,
    pub stream: MixerDeviceSink,
    pub audio_mode: AudioMode,
    duration: Duration,
    matches_message: Option<Box<dyn Fn(&MessageRow) -> bool + Send + Sync>>,
}

impl AudioPlayer {
    pub fn new() -> Self {
        // Открываем устройство вывода
        let mut stream = DeviceSinkBuilder::open_default_sink().unwrap();
        stream.log_on_drop(false);

        // Создаём плеер
        let player = Player::connect_new(stream.mixer());

        Self {
            player,
            stream,
            audio_mode: AudioMode::Empty,
            duration: Duration::ZERO,
            matches_message: None,
        }
    }

    fn play_audio(&mut self, message: &MessageRow) -> Result<(), Box<dyn std::error::Error>> {
        let source = decode_opus_ogg_bytes(message.buf.clone())?;
        self.duration = source.total_duration().unwrap_or_default();

        self.player.stop();
        self.player = Player::connect_new(self.stream.mixer());
        self.player.append(source);
        self.audio_mode = AudioMode::Playing;

        let (peer, id) = (message.peer_id, message.id);
        self.matches_message = Some(Box::new(move |row| row.peer_id == peer && row.id == id));
        Ok(())
    }

    pub(super) fn refresh(&mut self) {
        if self.player.empty() {
            self.audio_mode = AudioMode::Empty;
            self.matches_message = None;
        }
    }

    pub(crate) fn progress(&self) -> Option<(&dyn Fn(&MessageRow) -> bool, String)> {
        let matches_message = self.matches_message.as_deref()?;
        let symbol = match self.audio_mode {
            AudioMode::Playing => "▶",
            AudioMode::Paused => "Ⅱ",
            AudioMode::Empty => return None,
        };
        let position = self.player.get_pos().min(self.duration);
        let filled = (10.0 * position.as_secs_f64() / self.duration.as_secs_f64()) as usize;
        let position = position.as_secs();
        let duration = self.duration.as_secs();
        let label = format!(
            "{symbol} {:02}:{:02}/{:02}:{:02} {}{}",
            position / 60,
            position % 60,
            duration / 60,
            duration % 60,
            "━".repeat(filled),
            "─".repeat(10 - filled),
        );
        Some((matches_message, label))
    }

    fn pause(&mut self) {
        self.player.pause();
        self.audio_mode = AudioMode::Paused;
    }

    fn resume(&mut self) {
        self.player.play();
        self.audio_mode = AudioMode::Playing;
    }
}

impl App {
    /// Turn next audio mode for this message or current playing voice message
    pub(super) async fn audio_mode_next(&self) {
        let message = self.get_message();

        let mut audio_player = self.audio_player.lock().unwrap();

        audio_player.refresh();
        match audio_player.audio_mode {
            AudioMode::Playing => audio_player.pause(),
            AudioMode::Paused => audio_player.resume(),
            AudioMode::Empty => {
                let _ = audio_player.play_audio(message);
            }
        }
    }

    /// Plays current chosen message from start even if it's already playing or if other voice
    /// message is currently playing
    pub(super) async fn audio_on_forced(&self) {
        let message = self.get_message();

        let mut audio_player = self.audio_player.lock().unwrap();
        let _ = audio_player.play_audio(message);
    }
}

pub fn decode_opus_ogg_bytes(bytes: Vec<u8>) -> Result<SamplesBuffer, Box<dyn std::error::Error>> {
    let cursor = Cursor::new(bytes);
    let mut ogg_reader = PacketReader::new(cursor);

    // Opus внутри всегда работает на 48000 Гц
    let sample_rate = 48000u32;
    let mut channels_count = 2u16;
    let mut decoder: Option<OpusDecoder> = None;
    let mut pcm_samples: Vec<f32> = Vec::new();
    // Буфер под максимальный размер фрейма Opus (120 мс при 48 кГц = 5760 сэмплов на канал)
    let mut frame_buf = vec![0f32; 5760 * 2];

    while let Some(packet) = ogg_reader.read_packet()? {
        let data = &packet.data;

        if data.starts_with(b"OpusHead") {
            channels_count = *data.get(9).unwrap_or(&2) as u16;
            let ch = if channels_count == 1 {
                Channels::Mono
            } else {
                Channels::Stereo
            };
            decoder = Some(OpusDecoder::new(sample_rate, ch)?);
        } else if data.starts_with(b"OpusTags") {
            continue;
        } else if let Some(ref mut dec) = decoder {
            let decoded_per_channel = dec.decode_float(data, &mut frame_buf, false)?;
            let total_samples = decoded_per_channel * (channels_count as usize);
            pcm_samples.extend_from_slice(&frame_buf[..total_samples]);
        }
    }

    if pcm_samples.is_empty() {
        return Err("В буфере не найдены аудиоданные Opus".into());
    }

    Ok(SamplesBuffer::new(
        NonZero::new(channels_count).ok_or("Некорректное число каналов")?,
        NonZero::new(sample_rate).unwrap(),
        pcm_samples,
    ))
}
