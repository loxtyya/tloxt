use ogg::PacketReader;
use opus::{Channels, Decoder as OpusDecoder};
use rodio::{buffer::SamplesBuffer, source::EmptyCallback};
use std::{num::NonZero, sync::Arc};
use tokio::sync::{Notify, mpsc};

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
    pub finished: Arc<Notify>,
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
            finished: Arc::new(Notify::new()),
        }
    }

    fn init_audio_player(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        Ok(())
    }

    fn play_audio(&mut self, data: Vec<u8>) -> Result<(), Box<dyn std::error::Error>> {
        let decoder = decode_opus_ogg_bytes(data).unwrap();

        let notify = Arc::clone(&self.finished);
        self.player.append(decoder);
        // set sender when audio ends
        self.player.append(EmptyCallback::new(Box::new(move || {
            notify.notify_one();
        })));

        self.audio_mode = AudioMode::Playing;

        Ok(())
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

        match audio_player.audio_mode {
            AudioMode::Playing => audio_player.pause(),
            AudioMode::Paused => audio_player.resume(),
            AudioMode::Empty => audio_player.play_audio(message.buf.clone()).unwrap(),
        }
    }

    /// Plays current chosen message from start even if it's already playing or if other voice
    /// message is currently playing
    pub(super) async fn audio_on_forced(&self) {
        let message = self.get_message();

        let mut audio_player = self.audio_player.lock().unwrap();
        audio_player.player.stop();

        audio_player.play_audio(message.buf.clone()).unwrap();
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
