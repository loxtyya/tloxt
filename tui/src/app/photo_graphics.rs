use std::{cell::Cell, io::Write};

use crossterm::terminal::window_size;
use image::{DynamicImage, imageops::FilterType};
use rasteroid::{
    Encoder, RasterEncoder,
    term_misc::{EnvIdentifiers, Wininfo},
};
use ratatui::layout::Rect;

#[derive(Default)]
pub(super) struct PhotoGraphics {
    encoder: Option<RasterEncoder>,
    pub(super) area: Cell<Option<Rect>>,
    pub(super) visible: bool,
    kitty_id: Option<u32>,
}

impl PhotoGraphics {
    pub(super) fn detect(&mut self) {
        // Rasteroid probes stdin, so run this before starting the event stream.
        // Do not change tmux settings to enable graphics.
        if std::env::var_os("TMUX").is_some() {
            return;
        }
        let encoder = RasterEncoder::auto_detect(&EnvIdentifiers::new());
        self.encoder = (encoder != RasterEncoder::Ascii).then_some(encoder);
    }

    pub(super) fn native(&self) -> bool {
        self.encoder.is_some() && pixel_geometry().is_some()
    }

    pub(super) fn erase(&mut self, out: &mut impl Write) -> std::io::Result<()> {
        if let Some(id) = self.kitty_id.take() {
            write!(out, "\x1b_Ga=d,d=I,i={id},q=2\x1b\\")?;
        }
        self.visible = false;
        Ok(())
    }

    pub(super) fn show(
        &mut self,
        photo: &DynamicImage,
        out: &mut impl Write,
    ) -> std::io::Result<bool> {
        let (Some(encoder), Some(area), Some(window)) =
            (self.encoder, self.area.get(), pixel_geometry())
        else {
            return Ok(false);
        };

        let cell_width = f64::from(window.spx_width) / f64::from(window.sc_width);
        let cell_height = f64::from(window.spx_height) / f64::from(window.sc_height);
        let max_width = (cell_width * f64::from(area.width)) as u32;
        let max_height = (cell_height * f64::from(area.height)) as u32;
        let resized = photo.resize(max_width, max_height, FilterType::Lanczos3);
        let columns = (f64::from(resized.width()) / cell_width).ceil() as u16;
        let rows = (f64::from(resized.height()) / cell_height).ceil() as u16;
        let x = area.x + area.width.saturating_sub(columns) / 2 + 1;
        let y = area.y + area.height.saturating_sub(rows) / 2 + 1;

        let mut encoded = Vec::new();
        if encoder
            .encode_image(&resized, &mut encoded, &window, None, Some((x, y)))
            .is_err()
        {
            self.encoder = None;
            return Ok(false);
        }

        if encoder == RasterEncoder::Kitty {
            self.kitty_id = kitty_image_id(&encoded);
            if self.kitty_id.is_none() {
                self.encoder = None;
                return Ok(false);
            }
        }

        out.write_all(b"\x1b7")?;
        out.write_all(&encoded)?;
        out.write_all(b"\x1b8")?;
        out.flush()?;
        self.visible = true;
        Ok(true)
    }
}

fn pixel_geometry() -> Option<Wininfo> {
    let size = window_size().ok()?;
    if size.columns == 0 || size.rows == 0 || size.width < size.columns || size.height < size.rows {
        return None;
    }
    Some(Wininfo {
        sc_width: size.columns,
        sc_height: size.rows,
        spx_width: size.width,
        spx_height: size.height,
        is_tmux: false,
        needs_inline: false,
    })
}

fn kitty_image_id(encoded: &[u8]) -> Option<u32> {
    let command = std::str::from_utf8(encoded).ok()?.split_once("\x1b_G")?.1;
    let parameters = command.split_once(';')?.0;
    parameters
        .split(',')
        .find_map(|parameter| parameter.strip_prefix("i=")?.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_id_from_rasteroid_kitty_output_for_cleanup() {
        let mut encoded = Vec::new();
        let window = Wininfo {
            sc_width: 80,
            sc_height: 24,
            spx_width: 800,
            spx_height: 480,
            is_tmux: false,
            needs_inline: false,
        };
        RasterEncoder::Kitty
            .encode_image(
                &DynamicImage::new_rgb8(20, 20),
                &mut encoded,
                &window,
                None,
                Some((5, 7)),
            )
            .unwrap();
        let id = kitty_image_id(&encoded).unwrap();
        let mut graphics = PhotoGraphics {
            visible: true,
            kitty_id: Some(id),
            ..PhotoGraphics::default()
        };
        let mut cleanup = Vec::new();
        graphics.erase(&mut cleanup).unwrap();
        assert_eq!(
            cleanup,
            format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\").as_bytes()
        );
        assert!(!graphics.visible);
    }
}
