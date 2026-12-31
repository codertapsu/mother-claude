//! A picture file as a ChatGPT conversation can look at it (`image_show`).
//!
//! Its own viewer hands on the whole file, and Codex drops what is more than one
//! answer of its may hold (*output limit reached*): of a large picture nothing
//! arrives. So it gets a smaller copy — a JPEG of [`SIDE`] pixels on its longer
//! side and [`BYTES`] at most — and may ask for a part of it, to see more there.

use std::io::Cursor;

use jpeg_encoder::{ColorType as Colours, Encoder};
use png::{ColorType, Decoder, Limits, Transformations};
use serde::Deserialize;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

use super::fit::{axis, resample, Size};

/// The longer side of what it is shown, at most.
const SIDE: u32 = 1280;
/// … and its bytes: with room for others in the same answer.
const BYTES: usize = 220 * 1024;
/// How well it is kept: the first that fits.
const QUALITIES: [u8; 4] = [84, 72, 58, 44];
/// The largest file that is read, and the most pixels one is made of.
pub const FILE_MAX: u64 = 64 * 1024 * 1024;
const PIXELS_MAX: u64 = 80_000_000;
/// … and on a side: what a JPEG can say, and nothing that is all length.
const LONGEST: u32 = 65_535;
/// The least of a part on each side.
const PART_MIN: u32 = 16;

/// A part of a picture, in its own pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Part {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// What is shown of a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub jpeg: Vec<u8>,
    /// How large that is, and the picture itself.
    pub is: Size,
    pub was: Size,
    /// The part of it that is shown; none: all of it.
    pub part: Option<Part>,
}

/// A picture's pixels, three bytes each, line by line.
struct Pixels {
    size: Size,
    rgb: Vec<u8>,
}

/// The picture `file`, or `part` of it, as it is shown; else why it cannot be.
pub fn shown(file: &[u8], part: Option<Part>) -> Result<Shown, String> {
    let read = match crate::claude::uievents::sniff_image(file) {
        Some("image/png") => from_png(file),
        Some("image/jpeg") => from_jpeg(file),
        Some("image/webp") => from_webp(file),
        _ => Err("it is no PNG, JPEG or WebP picture".into()),
    };
    let whole = read?;
    let was = whole.size;
    let part = part.map(|p| within(p, was)).transpose()?;
    let of = match part {
        Some(p) => cut(&whole, p),
        None => whole,
    };
    let mut side = SIDE;
    loop {
        let small = scaled(&of, side);
        let mut last = Vec::new();
        for quality in QUALITIES {
            last = written(&small, quality)?;
            if last.len() <= BYTES {
                break;
            }
        }
        // (A smaller one of whatever is still too much: a page of noise.)
        if last.len() <= BYTES || side <= 320 {
            return Ok(Shown {
                jpeg: last,
                is: small.size,
                was,
                part,
            });
        }
        side = side * 3 / 4;
    }
}

/// A picture of that size is read: not one that would take the memory.
fn readable(width: u32, height: u32) -> Result<Size, String> {
    let pixels = u64::from(width) * u64::from(height);
    match pixels {
        0 => Err("it is empty".into()),
        p if p > PIXELS_MAX || width.max(height) > LONGEST => Err(format!(
            "it is {width} x {height} pixels, more than can be read here"
        )),
        _ => Ok(Size { width, height }),
    }
}

/// How the camera was held that took a JPEG, as its EXIF (`tiff`) says: 1 to 8,
/// 1 being upright, or nothing said.
fn held(tiff: &[u8]) -> u16 {
    let little = match tiff.get(..4) {
        Some(b"II*\0") => true,
        Some(b"MM\0*") => false,
        _ => return 1,
    };
    let short = |at: usize| {
        let b = [*tiff.get(at)?, *tiff.get(at + 1)?];
        Some(match little {
            true => u16::from_le_bytes(b),
            false => u16::from_be_bytes(b),
        })
    };
    let long = |at: usize| {
        let (a, b) = (u32::from(short(at)?), u32::from(short(at + 2)?));
        let v = if little { a | b << 16 } else { a << 16 | b };
        usize::try_from(v).ok()
    };
    let said = || {
        let first = long(4)?;
        let entries = usize::from(short(first)?);
        let entry = |i: usize| first + 2 + i * 12;
        let is = |at: &usize| short(*at) == Some(0x0112);
        short((0..entries).map(entry).find(is)? + 8)
    };
    said().filter(|v| (1..=8).contains(v)).unwrap_or(1)
}

/// `of` as it was seen: turned and mirrored as its camera was `held`.
fn upright(of: Pixels, held: u16) -> Pixels {
    if held == 1 {
        return of;
    }
    let (w, h) = (of.size.width as usize, of.size.height as usize);
    let (width, height) = match held {
        5..=8 => (h, w),
        _ => (w, h),
    };
    let mut rgb = Vec::with_capacity(of.rgb.len());
    for y in 0..height {
        for x in 0..width {
            let (from_x, from_y) = match held {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            let at = (from_y * w + from_x) * 3;
            rgb.extend_from_slice(&of.rgb[at..at + 3]);
        }
    }
    let size = Size {
        width: width as u32,
        height: height as u32,
    };
    Pixels { size, rgb }
}

/// `pixels` of `channels` bytes — grey or colours, then its opacity — on white.
fn on_white(pixels: &[u8], line: usize, size: Size, channels: usize) -> Vec<u8> {
    let (w, h) = (size.width as usize, size.height as usize);
    let mut rgb = Vec::with_capacity(w * h * 3);
    for row in pixels.chunks(line).take(h) {
        for px in row.chunks_exact(channels).take(w) {
            let (colours, opacity) = match channels {
                1 => ([px[0]; 3], 255),
                2 => ([px[0]; 3], px[1]),
                3 => ([px[0], px[1], px[2]], 255),
                _ => ([px[0], px[1], px[2]], px[3]),
            };
            let over = |c: u8| {
                let (c, a) = (u32::from(c), u32::from(opacity));
                ((c * a + 255 * (255 - a) + 127) / 255) as u8
            };
            rgb.extend(colours.map(over));
        }
    }
    rgb
}

fn from_png(file: &[u8]) -> Result<Pixels, String> {
    let bad = |e: png::DecodingError| format!("it cannot be read: {e}");
    let limits = Limits {
        bytes: PIXELS_MAX as usize * 4,
    };
    let mut decoder = Decoder::new_with_limits(Cursor::new(file), limits);
    decoder.set_transformations(Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(bad)?;
    let (width, height) = reader.info().size();
    let size = readable(width, height)?;
    let room = reader.output_buffer_size().ok_or("it is too large")?;
    let mut pixels = vec![0u8; room];
    let read = reader.next_frame(&mut pixels).map_err(bad)?;
    let channels = match read.color_type {
        ColorType::Grayscale => 1,
        ColorType::GrayscaleAlpha => 2,
        ColorType::Rgb => 3,
        ColorType::Rgba => 4,
        ColorType::Indexed => return Err("its colours cannot be read".into()),
    };
    Ok(Pixels {
        size,
        rgb: on_white(&pixels, read.line_size, size, channels),
    })
}

fn from_jpeg(file: &[u8]) -> Result<Pixels, String> {
    let bad = |e: &dyn std::fmt::Debug| format!("it cannot be read: {e:?}");
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(file), options);
    decoder.decode_headers().map_err(|e| bad(&e))?;
    let info = decoder.info().ok_or("it does not say its size")?;
    let size = readable(u32::from(info.width), u32::from(info.height))?;
    let rgb = decoder.decode().map_err(|e| bad(&e))?;
    if rgb.len() != size.width as usize * size.height as usize * 3 {
        return Err("its colours cannot be read".into());
    }
    let held = decoder.exif().map_or(1, |tiff| held(tiff));
    Ok(upright(Pixels { size, rgb }, held))
}

fn from_webp(file: &[u8]) -> Result<Pixels, String> {
    let bad = |e: image_webp::DecodingError| format!("it cannot be read: {e}");
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(file)).map_err(bad)?;
    // (Never an animated one: of a crafted frame the decoder ends in a panic, and
    // Mother Claude with it.)
    if decoder.is_animated() {
        return Err("it is an animated picture, and only a still one can be shown".into());
    }
    let (width, height) = decoder.dimensions();
    let size = readable(width, height)?;
    let channels = if decoder.has_alpha() { 4 } else { 3 };
    let room = decoder.output_buffer_size().ok_or("it is too large")?;
    let mut pixels = vec![0u8; room];
    decoder.read_image(&mut pixels).map_err(bad)?;
    let line = width as usize * channels;
    Ok(Pixels {
        size,
        rgb: on_white(&pixels, line, size, channels),
    })
}

/// `part` as far as it is in a picture of `size`.
fn within(part: Part, size: Size) -> Result<Part, String> {
    let width = part.width.min(size.width.saturating_sub(part.x));
    let height = part.height.min(size.height.saturating_sub(part.y));
    if width < PART_MIN || height < PART_MIN {
        return Err(format!(
            "that part is not in it: it is {} x {} pixels, and a part at least {PART_MIN} on each \
             side",
            size.width, size.height
        ));
    }
    Ok(Part {
        width,
        height,
        ..part
    })
}

fn cut(whole: &Pixels, part: Part) -> Pixels {
    let line = whole.size.width as usize * 3;
    let (x, y) = (part.x as usize * 3, part.y as usize);
    let (w, h) = (part.width as usize * 3, part.height as usize);
    let rows = whole.rgb.chunks_exact(line).skip(y).take(h);
    Pixels {
        size: Size {
            width: part.width,
            height: part.height,
        },
        rgb: rows.flat_map(|row| &row[x..x + w]).copied().collect(),
    }
}

/// `of` with its longer side at most `side`: never larger than it is.
fn scaled(of: &Pixels, side: u32) -> Pixels {
    let Size { width, height } = of.size;
    let longer = width.max(height);
    if longer <= side {
        return Pixels {
            size: of.size,
            rgb: of.rgb.clone(),
        };
    }
    let to = |s: u32| {
        let exact = f64::from(s) * f64::from(side) / f64::from(longer);
        (exact.round() as u32).max(1)
    };
    let size = Size {
        width: to(width),
        height: to(height),
    };
    let across = axis(width, f64::from(width), size.width);
    let down = axis(height, f64::from(height), size.height);
    let line = width as usize * 3;
    let rgb = resample(&of.rgb, line, 3, false, height as usize, &across, &down);
    Pixels { size, rgb }
}

fn written(of: &Pixels, quality: u8) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    // (Both fit: neither is above `SIDE`.)
    let (width, height) = (of.size.width as u16, of.size.height as u16);
    Encoder::new(&mut out, quality)
        .encode(&of.rgb, width, height, Colours::Rgb)
        .map_err(|e| format!("it could not be made smaller: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PNG whose pixel at `x`, `y` is `at(x, y)`: colours and opacity.
    fn png_of(size: (u32, u32), at: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, size.0, size.1);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let all = (0..size.1).flat_map(|y| (0..size.0).map(move |x| (x, y)));
        let pixels: Vec<u8> = all.flat_map(|(x, y)| at(x, y)).collect();
        writer.write_image_data(&pixels).unwrap();
        writer.finish().unwrap();
        out
    }

    /// The colour of a shown picture at `x`, `y`.
    fn colour(s: &Shown, x: u32, y: u32) -> [u8; 3] {
        let p = from_jpeg(&s.jpeg).unwrap();
        assert_eq!(p.size, s.is);
        let at = ((y * p.size.width + x) * 3) as usize;
        [p.rgb[at], p.rgb[at + 1], p.rgb[at + 2]]
    }

    fn near(is: [u8; 3], wanted: [u8; 3]) -> bool {
        is.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 12)
    }

    const RED: [u8; 4] = [220, 30, 30, 255];
    const BLUE: [u8; 4] = [20, 40, 200, 255];

    #[test]
    fn a_large_picture_is_shown_whole_and_smaller() {
        let halves = png_of((3000, 1500), |x, _| if x < 1500 { RED } else { BLUE });
        let s = shown(&halves, None).unwrap();
        assert_eq!((s.was.width, s.was.height), (3000, 1500));
        assert_eq!((s.is.width, s.is.height), (SIDE, SIDE / 2));
        assert!(s.jpeg.len() <= BYTES && s.jpeg.starts_with(b"\xff\xd8\xff"));
        assert!(near(colour(&s, 100, 100), [220, 30, 30]));
        assert!(near(colour(&s, 1200, 600), [20, 40, 200]));
        // One that is small already stays as large as it is.
        let small = png_of((200, 90), |_, _| RED);
        let s = shown(&small, None).unwrap();
        assert_eq!((s.is, s.part), (s.was, None));
    }

    #[test]
    fn a_part_of_it_is_shown_as_large_as_it_can_be() {
        let corner = png_of((2000, 2000), |x, y| {
            if x >= 1600 && y >= 1700 {
                BLUE
            } else {
                RED
            }
        });
        let part = |x, y, width, height| {
            let part = Part {
                x,
                y,
                width,
                height,
            };
            shown(&corner, Some(part))
        };
        let s = part(1600, 1700, 400, 300).unwrap();
        assert_eq!((s.is.width, s.is.height), (400, 300), "its own pixels");
        assert!(near(colour(&s, 200, 150), [20, 40, 200]));
        // What stands over is left out; what is outside is said.
        let s = part(1900, 1900, 5000, 5000).unwrap();
        assert_eq!((s.is.width, s.is.height), (100, 100));
        for (x, y) in [(2000, 0), (0, 1995), (u32::MAX, 0)] {
            let e = part(x, y, 100, 100).unwrap_err();
            assert!(e.contains("it is 2000 x 2000 pixels"), "{e}");
        }
    }

    #[test]
    fn every_kind_of_picture_is_read_and_what_is_seen_through_is_white() {
        let glass = png_of((64, 64), |x, _| match x {
            0..=31 => [0, 0, 0, 0],
            _ => [0, 0, 0, 128],
        });
        let s = shown(&glass, None).unwrap();
        assert!(near(colour(&s, 8, 32), [255, 255, 255]));
        assert!(near(colour(&s, 56, 32), [127, 127, 127]));
        // A JPEG is what this writes itself; a WebP.
        let again = shown(&s.jpeg, None).unwrap();
        assert!(near(colour(&again, 56, 32), [127, 127, 127]));
        let mut webp = Vec::new();
        let rgba: Vec<u8> = std::iter::repeat_n(BLUE, 48 * 48).flatten().collect();
        image_webp::WebPEncoder::new(&mut webp)
            .encode(&rgba, 48, 48, image_webp::ColorType::Rgba8)
            .unwrap();
        let s = shown(&webp, None).unwrap();
        assert!(near(colour(&s, 24, 24), [20, 40, 200]));
        // A grey one.
        let mut grey = Vec::new();
        let mut encoder = png::Encoder::new(&mut grey, 40, 40);
        encoder.set_color(ColorType::Grayscale);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[90; 1600]).unwrap();
        writer.finish().unwrap();
        let s = shown(&grey, None).unwrap();
        assert!(near(colour(&s, 20, 20), [90, 90, 90]));
    }

    /// A photo says how its camera was held; it is shown as it was seen.
    #[test]
    fn a_photo_is_shown_upright() {
        // Two pixels wide, three high: its red channel numbers them.
        let of = || Pixels {
            size: Size {
                width: 2,
                height: 3,
            },
            rgb: (1..=6).flat_map(|n| [n, 0, 0]).collect(),
        };
        let seen = |held: u16| {
            let p = upright(of(), held);
            let numbers: Vec<u8> = p.rgb.iter().step_by(3).copied().collect();
            (p.size.width, numbers)
        };
        assert_eq!(seen(1), (2, vec![1, 2, 3, 4, 5, 6]));
        assert_eq!(seen(2), (2, vec![2, 1, 4, 3, 6, 5]));
        assert_eq!(seen(3), (2, vec![6, 5, 4, 3, 2, 1]));
        assert_eq!(seen(4), (2, vec![5, 6, 3, 4, 1, 2]));
        assert_eq!(seen(5), (3, vec![1, 3, 5, 2, 4, 6]));
        assert_eq!(seen(6), (3, vec![5, 3, 1, 6, 4, 2]));
        assert_eq!(seen(7), (3, vec![6, 4, 2, 5, 3, 1]));
        assert_eq!(seen(8), (3, vec![2, 4, 6, 1, 3, 5]));
        // Its tag is the second of two, in the one order of bytes; alone in the
        // other.
        let little: &[u8] = &[
            b'I', b'I', 42, 0, 8, 0, 0, 0, 2, 0, 0x0f, 1, 2, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0x12, 1, 3,
            0, 1, 0, 0, 0, 6, 0, 0, 0,
        ];
        assert_eq!(held(little), 6);
        let big: &[u8] = &[
            b'M', b'M', 0, 42, 0, 0, 0, 8, 0, 1, 1, 0x12, 0, 3, 0, 0, 0, 1, 0, 8, 0, 0,
        ];
        assert_eq!(held(big), 8);
        // Cut off before it, or nonsense: as it is.
        for n in 0..little.len() - 4 {
            assert_eq!(held(&little[..n]), 1, "{n}");
        }
        assert_eq!(held(b"II*\0\xff\xff\xff\xff"), 1);
        let mut odd = big.to_vec();
        odd[19] = 77;
        assert_eq!(held(&odd), 1);
    }

    #[test]
    fn however_much_is_in_it_it_stays_small() {
        // Noise: nothing a JPEG could leave out.
        let mut seed = 7u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        let bytes: Vec<u8> = (0..1600 * 1600 * 4).map(|_| noise()).collect();
        let wild = png_of((1600, 1600), |x, y| {
            let at = ((y * 1600 + x) * 4) as usize;
            [bytes[at], bytes[at + 1], bytes[at + 2], 255]
        });
        let s = shown(&wild, None).unwrap();
        assert!(s.jpeg.len() <= BYTES, "{}", s.jpeg.len());
        assert!(s.is.width >= 320);
    }

    #[test]
    fn what_is_no_picture_says_so() {
        for not in [&b"hello"[..], b"", b"GIF89a....", b"\x89PNG\r\n\x1a\nnot"] {
            assert!(shown(not, None).is_err());
        }
        // Nor one that would take all the memory: refused by what it says, by its
        // pixels and by its length alone.
        for (w, h) in [(9_000, 9_000), (1, 65_536), (70_000, 2)] {
            assert!(readable(w, h).unwrap_err().contains("more than"), "{w}");
        }
        assert!(readable(65_535, 1_000).is_ok() && readable(0, 5).is_err());
    }

    /// A frame of an animated WebP that is smaller than the picture in it: the
    /// decoder ends in a panic, and all of Mother Claude would end with it.
    #[test]
    fn an_animated_picture_is_refused_before_it_is_read() {
        let chunk = |name: &[u8; 4], data: &[u8]| {
            let mut out = name.to_vec();
            out.extend((data.len() as u32).to_le_bytes());
            out.extend(data);
            out.resize(out.len() + data.len() % 2, 0);
            out
        };
        // Its canvas is one pixel; the still picture in its frame has 16 by 16.
        let vp8 = {
            let mut whole = Vec::new();
            let mut encoder = image_webp::WebPEncoder::new(&mut whole);
            let mut params = image_webp::EncoderParams::default();
            params.use_lossy = true;
            encoder.set_params(params);
            let rgb = [90u8; 16 * 16 * 3];
            encoder
                .encode(&rgb, 16, 16, image_webp::ColorType::Rgb8)
                .unwrap();
            let at = whole.windows(4).position(|w| w == b"VP8 ").unwrap();
            whole[at..].to_vec()
        };
        let mut frame = vec![0; 16];
        frame.extend(chunk(b"ALPH", &[0, 255]));
        frame.extend(vp8);
        let mut body = b"WEBP".to_vec();
        body.extend(chunk(b"VP8X", &[0b0001_0010, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        body.extend(chunk(b"ANIM", &[0; 6]));
        body.extend(chunk(b"ANMF", &frame));
        let file = chunk(b"RIFF", &body);
        let mut decoder = image_webp::WebPDecoder::new(Cursor::new(&file[..])).unwrap();
        assert!(decoder.is_animated());
        let mut out = vec![0; decoder.output_buffer_size().unwrap()];
        let read = std::panic::AssertUnwindSafe(|| decoder.read_image(&mut out).is_ok());
        assert!(
            std::panic::catch_unwind(read).is_err(),
            "the decoder copes with it now: animated ones may be shown"
        );
        let e = shown(&file, None).unwrap_err();
        assert!(e.contains("animated"), "{e}");
    }
}
