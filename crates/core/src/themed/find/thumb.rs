//! Small pictures of what was found, and telling when two are the same.

use std::path::{Path, PathBuf};

use image::{
    codecs::jpeg::JpegEncoder,
    imageops::{self, FilterType},
    DynamicImage, Rgba, RgbaImage,
};

use crate::{imagesize::ImageSize, verify, Error, Result};

/// A picture's file, which goes when nothing shows it any more.
#[derive(Debug)]
pub struct PictureFile {
    path: PathBuf,
    /// As measured, where it was.
    pub size: Option<ImageSize>,
}

impl PictureFile {
    pub(super) fn at(path: PathBuf) -> Self {
        Self { path, size: None }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for PictureFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The longest side of a small picture: enough for a sharp one on a
/// high-density screen.
const LONGEST: u32 = 400;
const QUALITY: u8 = 85;

/// What a picture looks like, coarsely enough to be the same after it's been
/// resized or saved again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Look {
    /// Where each of 8 rows of 9 patches gets darker to the right.
    darker: u64,
    /// Its width over its height.
    pub aspect: f32,
}

/// How many of the 64 may differ.
const MOST_DIFFERENT: u32 = 6;
const ASPECT_TOLERANCE: f32 = 0.03;
/// With fewer than this many patches darker than the last, or lighter, it's too
/// plain to tell.
const LEAST_DETAIL: u32 = 8;

impl Look {
    fn of(image: &DynamicImage) -> Self {
        let small = imageops::resize(&image.to_luma8(), 9, 8, FilterType::Triangle);
        let darker = small
            .rows()
            .flat_map(|row| {
                let row: Vec<u8> = row.map(|pixel| pixel.0[0]).collect();
                row.windows(2).map(|pair| pair[0] > pair[1]).collect::<Vec<_>>()
            })
            .fold(0, |bits, darker| bits << 1 | u64::from(darker));
        Self {
            darker,
            aspect: image.width() as f32 / image.height().max(1) as f32,
        }
    }

    pub fn is_same(&self, other: &Self) -> bool {
        let is_plain = |look: &Self| look.darker.count_ones() < LEAST_DETAIL;
        !is_plain(self)
            && !is_plain(other)
            && (self.aspect / other.aspect - 1.0).abs() <= ASPECT_TOLERANCE
            && (self.darker ^ other.darker).count_ones() <= MOST_DIFFERENT
    }
}

/// Saves a small JPEG of the picture at `from` to `to`, and says how it looks.
pub(super) fn shrink(from: &Path, to: &Path) -> Result<Look> {
    let image = verify::open(from)?;
    let image = if image.width().max(image.height()) > LONGEST {
        image.thumbnail(LONGEST, LONGEST)
    } else {
        image
    };
    let image = if image.color().has_alpha() {
        on_white(&image)
    } else {
        image
    };
    let file = std::io::BufWriter::new(std::fs::File::create(to)?);
    image
        .to_rgb8()
        .write_with_encoder(JpegEncoder::new_with_quality(file, QUALITY))
        .map_err(|e| Error::Other(e.to_string()))?;
    Ok(Look::of(&image))
}

/// A cut-out figure, as wikis have, would be on black.
fn on_white(image: &DynamicImage) -> DynamicImage {
    let mut page = RgbaImage::from_pixel(image.width(), image.height(), Rgba([255; 4]));
    imageops::overlay(&mut page, &image.to_rgba8(), 0, 0);
    page.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Blocks of grey, different for each `seed`.
    fn painting(width: u32, height: u32, seed: u32) -> DynamicImage {
        image::RgbImage::from_fn(width, height, |x, y| {
            let (column, row) = (x * 9 / width, y * 8 / height);
            let grey = (column * 7 + row * 13 + seed).wrapping_mul(2_654_435_761) >> 24;
            image::Rgb([grey as u8; 3])
        })
        .into()
    }

    #[test]
    fn knows_a_picture_at_another_size() {
        let look = |width, height, seed| Look::of(&painting(width, height, seed));
        assert!(look(900, 800, 1).is_same(&look(450, 400, 1)));
        assert!(!look(900, 800, 1).is_same(&look(900, 800, 2)));
        // The same, squeezed.
        assert!(!look(900, 800, 1).is_same(&look(450, 800, 1)));
        let blank = Look::of(&DynamicImage::new_rgb8(90, 80));
        assert!(!blank.is_same(&blank));
    }

    #[test]
    fn shrinks_a_cut_out_onto_white() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a.png"), dir.path().join("a.jpg"));
        RgbaImage::from_pixel(1200, 600, Rgba([200, 0, 0, 0]))
            .save(&from)
            .unwrap();
        shrink(&from, &to).unwrap();
        let small = image::open(&to).unwrap().to_rgb8();
        assert_eq!(small.dimensions(), (400, 200));
        assert!(small.get_pixel(10, 10).0.iter().all(|&channel| channel > 250));

        std::fs::write(&from, "not a picture").unwrap();
        assert!(shrink(&from, &to).is_err());
    }
}
