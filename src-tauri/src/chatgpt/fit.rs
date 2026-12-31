//! A picture ChatGPT made, at the exact size somebody needs (`size` of
//! `image_save` and `image_create`): ChatGPT chooses one near what it is asked
//! for, and a post, a cover or a page takes one size.
//!
//! It is scaled, its proportions kept, until it covers that size, and what
//! stands over is cut off, as much on one side as on the other. A file written
//! anew no longer carries what ChatGPT signed it with, so it says itself that it
//! was made by AI, where the programs that show a picture's origin look
//! ([`MADE_BY_AI`]).

use std::io::Cursor;

use png::{BitDepth, ColorType, Decoder, Encoder, Info, Limits, Transformations};

/// The smallest and the largest side, of a picture and of what is made of it.
pub const SIDES: std::ops::RangeInclusive<u32> = 16..=4096;
/// Lanczos' window: how many pixels on each side make one.
const REACH: f64 = 3.0;
/// The IPTC's word for a picture a trained model made, as XMP in a PNG.
const MADE_BY_AI: &str = "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\
    <x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\
    <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
    <rdf:Description rdf:about=\"\" \
    xmlns:Iptc4xmpExt=\"http://iptc.org/std/Iptc4xmpExt/2008-02-29/\" \
    Iptc4xmpExt:DigitalSourceType=\
    \"http://cv.iptc.org/newscodes/digitalsourcetype/trainedAlgorithmicMedia\"/>\
    </rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>";

/// A width and a height in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl std::fmt::Display for Size {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}x{}", self.width, self.height)
    }
}

impl Size {
    /// `1200x630`, also with `×` and spaces; `None`: that is none, or one of its
    /// sides is not in [`SIDES`].
    pub fn parse(text: &str) -> Option<Self> {
        let (w, h) = text.split_once(['x', 'X', '×'])?;
        let side = |s: &str| s.trim().parse().ok().filter(|n| SIDES.contains(n));
        Some(Self {
            width: side(w)?,
            height: side(h)?,
        })
    }

    /// Its proportions in words, for whoever draws a picture of that size.
    pub fn proportions(&self) -> String {
        let (w, h) = (self.width, self.height);
        let shape = match w.cmp(&h) {
            std::cmp::Ordering::Greater => "landscape",
            std::cmp::Ordering::Less => "portrait",
            std::cmp::Ordering::Equal => "square",
        };
        format!("Its shape: {shape}, {w} by {h} pixels.")
    }
}

/// A picture made to a size.
#[derive(Clone, Debug, PartialEq)]
pub struct Fitted {
    /// The file: a PNG.
    pub bytes: Vec<u8>,
    /// How large it is, and was.
    pub is: Size,
    pub was: Size,
    /// How many times as large its pixels are now.
    pub scaled: f64,
    /// How much of its width and of its height was cut off, in its own pixels.
    pub cut: (u32, u32),
}

impl Fitted {
    /// The size it has now and what was done for it, for whoever asked.
    pub fn told(&self) -> String {
        let mut did = Vec::new();
        if self.scaled > 1.005 {
            did.push(format!(
                "scaled up {:.2} times, so no sharper than it was",
                self.scaled
            ));
        } else if self.scaled < 0.995 {
            did.push(format!("scaled down to {:.0} %", self.scaled * 100.0));
        }
        let cut = |n: u32, of: &str| format!("{n} pixels of its {of} cut off, half on each side");
        did.extend((self.cut.0 > 1).then(|| cut(self.cut.0, "width")));
        did.extend((self.cut.1 > 1).then(|| cut(self.cut.1, "height")));
        match did.is_empty() {
            true => format!("{}, as ChatGPT made it", self.is),
            false => format!("{}: made from {}, {}", self.is, self.was, did.join(", ")),
        }
    }
}

/// `picture` (a PNG) at exactly `to`, or why not. One that has that size stays
/// the very file it is.
pub fn fit(picture: &[u8], to: Size) -> Result<Fitted, String> {
    let bad = |e: png::DecodingError| format!("This picture cannot be read: {e}");
    if !picture.starts_with(b"\x89PNG") {
        return Err("Only a PNG picture can be given a size.".into());
    }
    let limits = Limits {
        bytes: 256 * 1024 * 1024,
    };
    let mut decoder = Decoder::new_with_limits(Cursor::new(picture), limits);
    decoder.set_transformations(Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(bad)?;
    let (width, height) = reader.info().size();
    let was = Size { width, height };
    if was == to {
        return Ok(Fitted {
            bytes: picture.to_vec(),
            is: to,
            was,
            scaled: 1.0,
            cut: (0, 0),
        });
    }
    if width == 0 || height == 0 || width.max(height) > *SIDES.end() {
        return Err(format!(
            "This picture is {was}: one with a side above {} cannot be given a size.",
            SIDES.end()
        ));
    }
    let size = reader
        .output_buffer_size()
        .ok_or("This picture is too large.")?;
    let mut pixels = vec![0u8; size];
    let read = reader.next_frame(&mut pixels).map_err(bad)?;
    let channels = read.color_type.samples();
    // The part of it that has the wanted proportions, from its middle.
    let (w, h) = (f64::from(width), f64::from(height));
    let scaled = f64::max(f64::from(to.width) / w, f64::from(to.height) / h);
    let part = |side: f64, to: u32| (f64::from(to) / scaled).min(side);
    let (pw, ph) = (part(w, to.width), part(h, to.height));
    let across = axis(width, pw, to.width);
    let down = axis(height, ph, to.height);
    let alpha = matches!(read.color_type, ColorType::Rgba | ColorType::GrayscaleAlpha);
    let bytes = resample(
        &pixels,
        read.line_size,
        channels,
        alpha,
        height as usize,
        &across,
        &down,
    );
    let colours = reader.info();
    let info = {
        let mut i = Info::with_size(to.width, to.height);
        i.color_type = read.color_type;
        i.bit_depth = BitDepth::Eight;
        i.srgb = colours.srgb;
        i.icc_profile = colours.icc_profile.clone();
        i.source_gamma = colours.gamma();
        i.source_chromaticities = colours.chromaticities();
        i
    };
    Ok(Fitted {
        bytes: written(info, &bytes).map_err(|e| format!("Could not write the picture: {e}"))?,
        is: to,
        was,
        scaled,
        cut: ((w - pw).round() as u32, (h - ph).round() as u32),
    })
}

fn written(info: Info<'_>, pixels: &[u8]) -> Result<Vec<u8>, png::EncodingError> {
    let mut out = Vec::new();
    let mut encoder = Encoder::with_info(&mut out, info)?;
    encoder.add_itxt_chunk("XML:com.adobe.xmp".into(), MADE_BY_AI.into())?;
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    Ok(out)
}

/// For each of `to` pixels along a side of `side`, of which the middle `part`
/// is shown: the first pixel it is made of, and how much each of them counts.
pub(super) fn axis(side: u32, part: f64, to: u32) -> Vec<(usize, Vec<f32>)> {
    let step = part / f64::from(to);
    let from = (f64::from(side) - part) / 2.0;
    // Smaller than it was: each one is made of as many as it stands for.
    let wide = step.max(1.0);
    let last = i64::from(side) - 1;
    let one = |i: u32| {
        let middle = from + (f64::from(i) + 0.5) * step - 0.5;
        let (lo, hi) = (middle - REACH * wide, middle + REACH * wide);
        let (lo, hi) = (lo.ceil() as i64, hi.floor() as i64);
        let first = lo.clamp(0, last);
        let mut counts = vec![0f32; (hi.clamp(0, last) - first + 1) as usize];
        // Beyond its edge its last pixel goes on.
        for j in lo..=hi {
            let at = (j.clamp(0, last) - first) as usize;
            counts[at] += lanczos((j as f64 - middle) / wide) as f32;
        }
        let all: f32 = counts.iter().sum();
        counts.iter_mut().for_each(|c| *c /= all);
        (first as usize, counts)
    };
    (0..to).map(one).collect()
}

fn lanczos(x: f64) -> f64 {
    let at = std::f64::consts::PI * x;
    match x.abs() {
        a if a < 1e-9 => 1.0,
        a if a >= REACH => 0.0,
        _ => REACH * at.sin() * (at / REACH).sin() / (at * at),
    }
}

/// `pixels` (lines of `line` bytes, `channels` for each pixel, the last of them
/// its opacity with `alpha`) made of `across` and `down`.
pub(super) fn resample(
    pixels: &[u8],
    line: usize,
    channels: usize,
    alpha: bool,
    lines: usize,
    across: &[(usize, Vec<f32>)],
    down: &[(usize, Vec<f32>)],
) -> Vec<u8> {
    // What cannot be seen has no colour to give its neighbours.
    let seen = |px: &[u8]| match alpha {
        true => f32::from(px[channels - 1]) / 255.0,
        false => 1.0,
    };
    let wide = across.len() * channels;
    let mut rows = vec![0f32; wide * lines];
    for (y, row) in rows.chunks_exact_mut(wide).enumerate() {
        let from = &pixels[y * line..];
        for ((first, counts), out) in across.iter().zip(row.chunks_exact_mut(channels)) {
            for (k, count) in counts.iter().enumerate() {
                let px = &from[(first + k) * channels..][..channels];
                let of = count * seen(px);
                for (c, o) in out.iter_mut().enumerate() {
                    let opacity = alpha && c + 1 == channels;
                    *o += f32::from(px[c]) * if opacity { *count } else { of };
                }
            }
        }
    }
    let mut out = Vec::with_capacity(wide * down.len());
    let mut row = vec![0f32; wide];
    for (first, counts) in down {
        row.fill(0.0);
        for (k, count) in counts.iter().enumerate() {
            let from = &rows[(first + k) * wide..][..wide];
            row.iter_mut().zip(from).for_each(|(o, v)| *o += v * count);
        }
        for px in row.chunks_exact(channels) {
            let seen = if alpha { px[channels - 1] / 255.0 } else { 1.0 };
            for (c, v) in px.iter().enumerate() {
                let opacity = alpha && c + 1 == channels;
                let v = match (opacity, seen > 0.0) {
                    (true, _) => *v,
                    (false, true) => v / seen,
                    (false, false) => 0.0,
                };
                out.push(v.round().clamp(0.0, 255.0) as u8);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture whose pixel at `x`, `y` is `at(x, y)`.
    fn picture(size: (u32, u32), color: ColorType, at: impl Fn(u32, u32) -> Vec<u8>) -> Vec<u8> {
        let mut info = Info::with_size(size.0, size.1);
        info.color_type = color;
        info.bit_depth = BitDepth::Eight;
        let all = (0..size.1).flat_map(|y| (0..size.0).map(move |x| (x, y)));
        let pixels: Vec<u8> = all.flat_map(|(x, y)| at(x, y)).collect();
        let mut out = Vec::new();
        let encoder = Encoder::with_info(&mut out, info).unwrap();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&pixels).unwrap();
        writer.finish().unwrap();
        out
    }

    /// Its size and its pixels, line by line.
    fn read(png: &[u8]) -> (Size, Vec<Vec<u8>>) {
        let mut reader = Decoder::new(Cursor::new(png)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let i = reader.next_frame(&mut pixels).unwrap();
        let size = Size {
            width: i.width,
            height: i.height,
        };
        let px = pixels.chunks_exact(i.color_type.samples());
        (size, px.map(<[u8]>::to_vec).collect())
    }

    fn size(text: &str) -> Size {
        Size::parse(text).unwrap()
    }

    #[test]
    fn a_size_is_a_width_and_a_height_in_pixels() {
        let post = Size {
            width: 1200,
            height: 630,
        };
        for text in ["1200x630", " 1200 × 630 ", "1200X630"] {
            assert_eq!(Size::parse(text), Some(post), "{text}");
        }
        for text in [
            "", "1200", "1200x", "1200x0", "15x630", "5000x630", "-2x3", "16:9",
        ] {
            assert_eq!(Size::parse(text), None, "{text}");
        }
        assert_eq!(
            post.proportions(),
            "Its shape: landscape, 1200 by 630 pixels."
        );
        assert!(size("630x1200").proportions().contains("portrait"));
        assert!(size("64x64").proportions().contains("square"));
    }

    #[test]
    fn a_picture_covers_the_size_and_loses_what_stands_over_evenly() {
        // Red to the left, green in the middle, blue to the right.
        let stripes = |x: u32, _: u32| match x {
            0..30 => vec![255, 0, 0],
            30..90 => vec![0, 255, 0],
            _ => vec![0, 0, 255],
        };
        let wide = picture((120, 40), ColorType::Rgb, stripes);
        let made = fit(&wide, size("80x80")).unwrap();
        let (is, px) = read(&made.bytes);
        assert_eq!(is, size("80x80"));
        // 40 of its 120 columns are shown, those from its middle.
        assert_eq!((made.scaled, made.cut), (2.0, (80, 0)));
        assert!(px.iter().all(|p| *p == [0, 255, 0]), "{:?}", px[0]);
        assert_eq!(
            made.told(),
            "80x80: made from 120x40, scaled up 2.00 times, so no sharper than it was, 80 pixels \
             of its width cut off, half on each side"
        );

        // Smaller, in its own proportions: all of it, its colours where they were.
        let made = fit(&wide, size("60x20")).unwrap();
        let (is, px) = read(&made.bytes);
        assert_eq!((is, made.cut), (size("60x20"), (0, 0)));
        assert_eq!(
            (&px[2], &px[30], &px[57]),
            (&vec![255, 0, 0], &vec![0, 255, 0], &vec![0, 0, 255])
        );
        assert_eq!(made.told(), "60x20: made from 120x40, scaled down to 50 %");
    }

    #[test]
    fn what_cannot_be_seen_colours_nothing() {
        // Nothing (black, as programs write it) beside a white that is seen.
        let half = |x: u32, _: u32| match x < 20 {
            true => vec![0, 0, 0, 0],
            false => vec![255, 255, 255, 255],
        };
        let made = fit(&picture((40, 40), ColorType::Rgba, half), size("100x100"));
        let (_, px) = read(&made.unwrap().bytes);
        let part = px.iter().filter(|p| (1..255).contains(&p[3])).count();
        assert!(part > 0, "an edge between them");
        for p in px.iter().filter(|p| p[3] > 0) {
            assert_eq!(p[..3], [255, 255, 255], "no grey seam: {p:?}");
        }
    }

    #[test]
    fn a_picture_says_that_ai_made_it_unless_it_is_the_file_it_was() {
        let grey = picture((32, 32), ColorType::Grayscale, |_, _| vec![90]);
        let same = fit(&grey, size("32x32")).unwrap();
        assert_eq!(same.bytes, grey);
        assert_eq!(same.told(), "32x32, as ChatGPT made it");
        let made = fit(&grey, size("64x64")).unwrap();
        let mut reader = Decoder::new(Cursor::new(&made.bytes)).read_info().unwrap();
        reader.finish().unwrap();
        let told = &reader.info().utf8_text;
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].keyword, "XML:com.adobe.xmp");
        assert!(told[0]
            .get_text()
            .unwrap()
            .contains("trainedAlgorithmicMedia"));

        assert!(fit(b"\xff\xd8\xff a photo", size("64x64")).is_err());
        assert!(fit(b"\x89PNG\r\n\x1a\n rest", size("64x64")).is_err());
    }
}
