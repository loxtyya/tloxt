use ogg::PacketReader;
use opus::{Channels, Decoder as OpusDecoder};
use rodio::buffer::SamplesBuffer;
use std::num::NonZero;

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
    player: Option<Player>,
    stream: Option<MixerDeviceSink>,
    audio_mode: AudioMode,
}

impl AudioPlayer {
    pub fn new() -> Self {
        Self {
            player: None,
            stream: None,
            audio_mode: AudioMode::Empty,
        }
    }

    pub fn play_audio(&mut self, data: Vec<u8>) -> Result<(), Box<dyn std::error::Error>> {
        // Открываем устройство вывода
        let stream = DeviceSinkBuilder::open_default_sink()?;

        // Создаём плеер
        let player = Player::connect_new(stream.mixer());

        let decoder = decode_opus_ogg_bytes(data).unwrap();

        player.append(decoder);

        self.stream = Some(stream);
        self.player = Some(player);
        self.audio_mode = AudioMode::Playing;

        Ok(())
    }

    fn pause(&mut self) {
        if let Some(player) = &self.player {
            player.pause();
            self.audio_mode = AudioMode::Paused;
        }
    }

    fn resume(&mut self) {
        if let Some(player) = &self.player {
            player.play();
            self.audio_mode = AudioMode::Playing;
        }
    }
}

impl App {
    pub(super) async fn audio_mode_next(&self) {
        let message = self.get_message();

        let mut audio_player = self.audio_player.lock().unwrap();

        match audio_player.audio_mode {
            AudioMode::Playing => audio_player.pause(),
            AudioMode::Paused => audio_player.resume(),
            AudioMode::Empty => audio_player.play_audio(message.buf.clone()).unwrap(),
        }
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
