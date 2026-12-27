//! Decoding a picture within a memory budget. Every crate that decodes a document's or the
//! clipboard's pictures goes through [`probe`] (or [`probe_dib`]): the header gives the format and
//! size, and the decode is refused before anything is allocated when its peak would pass the
//! budget. The peak counts what a decoder holds beside its output (a progressive JPEG's
//! coefficients, #3644), and a picture whose decoder can't be held to a budget is not decoded at
//! all (a TIFF with JPEG strips, #3645).

use std::borrow::Cow;
use std::io::Cursor;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat};

use crate::Spin;

/// Why a picture isn't decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Not a raster picture EasyWriter decodes (a metafile, SVG or other bytes).
    NotAPicture,
    /// A kind of picture that is never decoded, because its decoder can't be held to a budget.
    Unsupported(&'static str),
    /// Decoding it would take more memory than the budget.
    TooLarge { width: u32, height: u32 },
    /// The header or the data is damaged.
    Broken(String),
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::NotAPicture => {
                f.write_str("not a supported picture (PNG, JPEG, GIF, WebP, BMP or TIFF)")
            }
            Refusal::Unsupported(what) => f.write_str(what),
            Refusal::TooLarge { width, height } => {
                write!(f, "the picture is too large ({width} × {height} pixels)")
            }
            Refusal::Broken(why) => write!(f, "the picture is damaged ({why})"),
        }
    }
}

impl std::error::Error for Refusal {}

fn broken(e: image::ImageError) -> Refusal {
    Refusal::Broken(e.to_string())
}

/// What a picture's header says: its format, its size and the memory decoding it takes. Reading
/// it allocates no pixels.
#[derive(Clone, Debug)]
pub struct Probe<'a> {
    bytes: Cow<'a, [u8]>,
    /// A DIB: a BMP without its file header, as the Windows clipboard holds one.
    dib: bool,
    pub format: ImageFormat,
    pub width: u32,
    pub height: u32,
    peak: u64,
}

/// TIFF compressions decoded within the caller's limits: none, CCITT Group 4, LZW, Deflate (both
/// codes) and PackBits. The `tiff` crate decodes a JPEG strip (7) with a decoder of its own and
/// default limits, whatever size the TIFF declares, so such a TIFF is not decoded (#3645).
const TIFF_COMPRESSIONS: [u16; 6] = [1, 4, 5, 8, 32946, 32773];

/// Read a picture's header: PNG, JPEG, GIF, WebP, BMP or TIFF.
pub fn probe(bytes: &[u8]) -> Result<Probe<'_>, Refusal> {
    let format = image::guess_format(bytes).map_err(|_| Refusal::NotAPicture)?;
    let held = match format {
        ImageFormat::Png | ImageFormat::Gif | ImageFormat::WebP | ImageFormat::Bmp => 0,
        ImageFormat::Jpeg => jpeg_coefficients(bytes),
        ImageFormat::Tiff => {
            if !tiff_compression(bytes).is_some_and(|c| TIFF_COMPRESSIONS.contains(&c)) {
                return Err(Refusal::Unsupported(
                    "TIFF pictures with JPEG or an unknown compression can't be read",
                ));
            }
            0
        }
        _ => return Err(Refusal::NotAPicture),
    };
    let decoder = image::ImageReader::with_format(Cursor::new(bytes), format)
        .into_decoder()
        .map_err(broken)?;
    let (width, height, peak) = measure(&decoder, held)?;
    Ok(Probe {
        bytes: Cow::Borrowed(bytes),
        dib: false,
        format,
        width,
        height,
        peak,
    })
}

/// Read a DIB's header: a BMP without its 14-byte file header, as the Windows clipboard holds
/// one (`CF_DIB`, `CF_DIBV5`). Its layout is first made the one the decoder reads (see
/// [`dib_layout`]).
pub fn probe_dib(dib: Vec<u8>) -> Result<Probe<'static>, Refusal> {
    let dib = dib_layout(dib);
    let (width, height, peak) = {
        let decoder =
            image::codecs::bmp::BmpDecoder::new_without_file_header(Cursor::new(dib.as_slice()))
                .map_err(broken)?;
        measure(&decoder, 0)?
    };
    Ok(Probe {
        bytes: Cow::Owned(dib),
        dib: true,
        format: ImageFormat::Bmp,
        width,
        height,
        peak,
    })
}

/// A decoder's size and the peak bytes of decoding it, `held` bytes kept beside its output.
fn measure(decoder: &impl ImageDecoder, held: u64) -> Result<(u32, u32, u64), Refusal> {
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 {
        return Err(Refusal::Broken("it has no pixels".into()));
    }
    let native = u64::from(decoder.color_type().bytes_per_pixel());
    let peak =
        peak_bytes(width, height, native, held).ok_or(Refusal::TooLarge { width, height })?;
    Ok((width, height, peak))
}

impl Probe<'_> {
    /// Bytes decoding takes at its peak.
    pub fn peak_bytes(&self) -> u64 {
        self.peak
    }

    /// Whether decoding fits `budget` bytes.
    pub fn fits(&self, budget: u64) -> bool {
        self.peak <= budget
    }

    /// Decode, refused before anything is allocated when the peak would pass `budget` bytes. The
    /// decoder is held to the header's size and to `budget` as well.
    pub fn decode(&self, budget: u64) -> Result<DynamicImage, Refusal> {
        if !self.fits(budget) {
            return Err(Refusal::TooLarge {
                width: self.width,
                height: self.height,
            });
        }
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(self.width);
        limits.max_image_height = Some(self.height);
        limits.max_alloc = Some(budget);
        if self.dib {
            let mut decoder =
                image::codecs::bmp::BmpDecoder::new_without_file_header(Cursor::new(&*self.bytes))
                    .map_err(broken)?;
            decoder.set_limits(limits).map_err(broken)?;
            return DynamicImage::from_decoder(decoder).map_err(broken);
        }
        let mut reader = image::ImageReader::with_format(Cursor::new(&*self.bytes), self.format);
        reader.limits(limits);
        reader.decode().map_err(broken)
    }
}

/// [`probe`], then [`Probe::decode`] within `budget` bytes.
pub fn decode(bytes: &[u8], budget: u64) -> Result<DynamicImage, Refusal> {
    probe(bytes)?.decode(budget)
}

// The image crate's reader and encoders are generic over the stream, and a release build compiles a generic into every crate
// that calls it (rustc shares generics between crates in debug builds only): six crates calling `ImageReader` put six copies
// of every decoder in the .wasm, about 1.8 MB with their tables (docs/plans/engine/bench.log, engine-size-2). The engine's crates read and write
// pictures through the functions below instead, so each decoder and encoder is compiled once, here.

/// A reader over `bytes` held to `limits`: of `format`, or of the format the bytes start with when it is None, as
/// `ImageReader::new(..).with_guessed_format()` finds it.
fn reader(
    bytes: &[u8],
    format: Option<ImageFormat>,
    limits: image::Limits,
) -> image::ImageResult<image::ImageReader<Cursor<&[u8]>>> {
    let mut r = match format {
        Some(f) => image::ImageReader::with_format(Cursor::new(bytes), f),
        None => image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?,
    };
    r.limits(limits);
    Ok(r)
}

/// `ImageReader::into_decoder` over `bytes` (see [`reader`]): the header read, no pixels.
pub fn decoder(
    bytes: &[u8],
    format: Option<ImageFormat>,
    limits: image::Limits,
) -> image::ImageResult<Box<dyn ImageDecoder + '_>> {
    Ok(Box::new(reader(bytes, format, limits)?.into_decoder()?))
}

/// `ImageReader::decode` of `bytes` (see [`reader`]).
pub fn read(
    bytes: &[u8],
    format: Option<ImageFormat>,
    limits: image::Limits,
) -> image::ImageResult<DynamicImage> {
    reader(bytes, format, limits)?.decode()
}

/// The pixel size the header of `bytes` gives, in the format they start with and with the default limits.
pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    reader(bytes, None, image::Limits::default())
        .ok()?
        .into_dimensions()
        .ok()
}

/// The media extension of an encoded image by its magic bytes, as the picture probe accepted it (TIFF included when its
/// compression is one the `image` crate decodes within limits). Bytes that start with no magic read as "png". Word and the deck
/// editor both name a stored picture by it.
pub fn image_ext(bytes: &[u8]) -> &'static str {
    match bytes.get(..4) {
        Some([0x89, b'P', b'N', b'G']) => "png",
        Some([0xff, 0xd8, ..]) => "jpeg",
        Some([b'G', b'I', b'F', _]) => "gif",
        Some([b'R', b'I', b'F', b'F']) => "webp",
        Some([b'B', b'M', ..]) => "bmp",
        Some([b'I', b'I', 0x2a, 0x00]) | Some([b'M', b'M', 0x00, 0x2a]) => "tiff",
        _ => "png",
    }
}

/// `img` as PNG bytes, as `DynamicImage::write_to` writes them.
pub fn png(img: &DynamicImage) -> image::ImageResult<Vec<u8>> {
    png_with(img, None)
}

/// [`png`], with the colour profile `icc` in the file.
fn png_with(img: &DynamicImage, icc: Option<Vec<u8>>) -> image::ImageResult<Vec<u8>> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    let mut w = Cursor::new(&mut out);
    let mut encoder = image::codecs::png::PngEncoder::new(&mut w);
    if let Some(icc) = icc {
        encoder
            .set_icc_profile(icc)
            .map_err(image::ImageError::Unsupported)?;
    }
    img.write_with_encoder(encoder)?;
    Ok(out)
}

/// RGB8 pixels as JPEG bytes at `quality` (1 to 100). The writer is of [`png`]'s type, which is also the one
/// `DynamicImage::write_to` gives the encoders, so the JPEG encoder is the same compiled copy.
pub fn jpeg(rgb: &[u8], width: u32, height: u32, quality: u8) -> image::ImageResult<Vec<u8>> {
    jpeg_with(rgb, width, height, quality, None)
}

/// [`jpeg`], with the colour profile `icc` in the file.
fn jpeg_with(
    rgb: &[u8],
    width: u32,
    height: u32,
    quality: u8,
    icc: Option<Vec<u8>>,
) -> image::ImageResult<Vec<u8>> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    let mut w = Cursor::new(&mut out);
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, quality);
    if let Some(icc) = icc {
        encoder
            .set_icc_profile(icc)
            .map_err(image::ImageError::Unsupported)?;
    }
    encoder.write_image(rgb, width, height, image::ExtendedColorType::Rgb8)?;
    Ok(out)
}

/// JPEG quality of a compressed photo, as the DOM editor's Compress Pictures gives it.
const JPEG_QUALITY: u8 = 85;

/// JPEG quality of a photo turned upright.
const UPRIGHT_QUALITY: u8 = 92;

/// A compressed picture: its bytes, its extension ("jpeg" or "png") and the crop over it, each side a fraction of the picture.
pub type Compressed = (Vec<u8>, &'static str, [f32; 4]);

/// Whether Delete cropped areas cuts a picture cropped by `crop` (left, top, right, bottom, each a fraction of the picture): it
/// cuts only a picture cropped inward on some side and outward on none.
pub fn deletes_cropped(crop: [f32; 4], delete_cropped: bool) -> bool {
    delete_cropped && crop.iter().all(|c| *c >= 0.0) && crop.iter().any(|c| *c > 0.0)
}

/// Compress Pictures on source `img` (stored as `bytes`, cropped by `crop`, drawn `w` points wide): resampled to `ppi` pixels per
/// inch of its drawn size, and with its cropped areas deleted when `cut`. A `ppi` under 1 keeps the pixels and one over 2400 is
/// 2400. A photo goes back as a JPEG and a picture with clear pixels as a PNG; None when nothing would change or it would not get
/// smaller. Its callers pass no picture [`decode`] refuses (a metafile, an SVG) and no raster fallback of an icon's SVG, so no
/// vector picture is rasterised.
pub fn compress(
    bytes: &[u8],
    img: DynamicImage,
    crop: [f32; 4],
    w: f32,
    ppi: Option<f32>,
    cut: bool,
) -> image::ImageResult<Option<Compressed>> {
    let ppi = ppi.filter(|v| *v >= 1.0).map(|v| v.min(2400.0));
    let (iw, ih) = (img.width(), img.height());
    let (img, crop) = if cut {
        let px = |f: f32, len: u32| {
            ((f.clamp(0.0, 1.0) * len as f32).round() as u32).min(len.saturating_sub(1))
        };
        let (x0, y0) = (px(crop[0], iw), px(crop[1], ih));
        let (x1, y1) = (
            (iw - px(crop[2], iw)).max(x0 + 1),
            (ih - px(crop[3], ih)).max(y0 + 1),
        );
        (img.crop_imm(x0, y0, x1 - x0, y1 - y0), [0.0; 4])
    } else {
        (img, crop)
    };
    // The drawn width shows the part the crop leaves: the pixels the whole picture needs for it at `ppi` (points are 72 to
    // the inch), never more than it has.
    let shown = (1.0 - crop[0] - crop[2]).max(0.05);
    let want = ppi.map(|ppi| ((w / shown / 72.0 * ppi).round().max(1.0) as u32).min(img.width()));
    let img = match want {
        Some(nw) if nw < img.width() => {
            let nh = ((img.height() as f32 * nw as f32 / img.width() as f32).round() as u32).max(1);
            img.resize_exact(nw, nh, image::imageops::FilterType::Lanczos3)
        }
        _ if !cut => return Ok(None),
        _ => img,
    };
    let (out, ext) = written(&img)?;
    if !cut && out.len() >= bytes.len() {
        return Ok(None);
    }
    Ok(Some((out, ext, crop)))
}

/// `img` as a picture's bytes with their extension: a PNG when a pixel is clear, else a JPEG.
fn written(img: &DynamicImage) -> image::ImageResult<(Vec<u8>, &'static str)> {
    if img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p.0[3] < 255) {
        return Ok((png(img)?, "png"));
    }
    let rgb = img.to_rgb8();
    Ok((jpeg(&rgb, rgb.width(), rgb.height(), JPEG_QUALITY)?, "jpeg"))
}

/// The picture `bytes` scaled down to a longest side of `side` pixels at its own ratio, with its extension, decoded within
/// `budget` bytes; None when no side is longer than that. An animated GIF becomes its first frame.
pub fn within(
    bytes: &[u8],
    side: u32,
    budget: u64,
) -> Result<Option<(Vec<u8>, &'static str)>, Refusal> {
    let head = probe(bytes)?;
    let longest = head.width.max(head.height);
    if longest <= side {
        return Ok(None);
    }
    let scaled = |len: u32| {
        let len = f64::from(len) * f64::from(side) / f64::from(longest);
        (len.round() as u32).max(1)
    };
    let (w, h) = (scaled(head.width), scaled(head.height));
    let img = head
        .decode(budget)?
        .resize_exact(w, h, image::imageops::FilterType::Lanczos3);
    written(&img).map(Some).map_err(broken)
}

/// The picture `bytes` with the turn its file notes (the EXIF orientation) applied to its pixels, in a file without the note: a
/// JPEG for a JPEG or a WebP with no clear pixel, else a PNG. None when there is nothing to turn, and when the picture cannot be
/// turned: an animated one, whose still would lose the rest, and one that cannot be decoded within
/// [`MAX_DECODED_BYTES`](crate::MAX_DECODED_BYTES). The caller then keeps the bytes it has.
///
/// Super stores pictures upright. A file a person adds is turned here once, where it enters, and nothing that measures, decodes
/// or paints a stored picture looks at the note: a picture inside an Office file has the note and its frame's turn side by side,
/// so following the note there would turn it twice.
pub fn upright(bytes: &[u8]) -> Option<Vec<u8>> {
    let head = probe(bytes).ok()?;
    let (turn, icc) = {
        let mut file = decoder(bytes, Some(head.format), image::Limits::default()).ok()?;
        let turn = file.orientation().ok()?;
        if turn == Orientation::NoTransforms || animated(bytes, head.format) {
            return None;
        }
        (turn, file.icc_profile().ok().flatten())
    };
    // The pixels written are RGB, which the profile of a grey or a CMYK picture does not describe. An ICC header names its colour
    // space at bytes 16 to 19.
    let icc = icc.filter(|icc| icc.get(16..20).is_some_and(|space| space == b"RGB "));
    let mut img = eight_bit(head.decode(crate::MAX_DECODED_BYTES).ok()?);
    img.apply_orientation(turn);
    match head.format {
        ImageFormat::Jpeg | ImageFormat::WebP if !img.color().has_alpha() => {
            let (width, height) = (img.width(), img.height());
            jpeg_with(img.as_bytes(), width, height, UPRIGHT_QUALITY, icc)
        }
        _ => png_with(&img, icc),
    }
    .ok()
}

/// The turn a picture file notes: its pixels mirrored left to right when `mirrored`, then turned `quarters` quarter turns clockwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    mirrored: bool,
    quarters: u8,
}

impl Turn {
    /// Whether the picture's width is its height once turned.
    pub fn swaps_sides(self) -> bool {
        self.quarters % 2 == 1
    }

    /// What belongs to the left, top, right and bottom of the picture as its pixels lie, by the sides of the turned picture.
    pub fn sides(self, mut sides: [f32; 4]) -> [f32; 4] {
        if self.mirrored {
            sides.swap(0, 2);
        }
        sides.rotate_right(self.quarters.into());
        sides
    }

    /// Where a point of the picture as its pixels lie is on the turned picture, both measured `size` across and down.
    pub fn point(self, [x, y]: [i32; 2], size: i32) -> [i32; 2] {
        let x = if self.mirrored { size - x } else { x };
        (0..self.quarters).fold([x, y], |[x, y], _| [size - y, x])
    }
}

/// The turn the picture file `stored` notes, when a frame turned by `spin` holds exactly that turn: how Office places a photo, whose
/// pixels it leaves as they lie. A picture stored [`upright`] in that frame's place needs the frame without the turn. None when the
/// file notes no turn or the frame is turned otherwise.
pub fn turn_in_frame(stored: &[u8], spin: Spin) -> Option<Turn> {
    let turn = |mirrored, quarters| Turn { mirrored, quarters };
    let noted = match decoder(stored, None, image::Limits::default())
        .ok()?
        .orientation()
        .ok()?
    {
        Orientation::NoTransforms => return None,
        Orientation::FlipHorizontal => turn(true, 0),
        Orientation::Rotate180 => turn(false, 2),
        Orientation::FlipVertical => turn(true, 2),
        // The image crate names the mirror after the turn, and a frame is mirrored before it is turned.
        Orientation::Rotate90FlipH => turn(true, 3),
        Orientation::Rotate90 => turn(false, 1),
        Orientation::Rotate270FlipH => turn(true, 1),
        Orientation::Rotate270 => turn(false, 3),
    };
    let quarters = (0..4u8).find(|q| f32::from(*q) * 90.0 == crate::normalize_degrees(spin.deg))?;
    // A flip top to bottom is one left to right and a half turn.
    let half = if spin.flip_v { 2 } else { 0 };
    (noted == turn(spin.flip_h != spin.flip_v, (quarters + half) % 4)).then_some(noted)
}

/// `img` as RGBA8 when a pixel is clear, else as RGB8.
fn eight_bit(img: DynamicImage) -> DynamicImage {
    if !img.color().has_alpha() {
        return img.into_rgb8().into();
    }
    let rgba = img.into_rgba8();
    let clear = rgba.pixels().any(|p| p.0[3] < 255);
    let img = DynamicImage::ImageRgba8(rgba);
    if clear { img } else { img.into_rgb8().into() }
}

/// Whether the PNG or WebP `bytes` is animated. Its decoder reads the stream [`reader`] gives it, so it is the same compiled copy.
fn animated(bytes: &[u8], format: ImageFormat) -> bool {
    let stream = Cursor::new(bytes);
    match format {
        ImageFormat::Png => image::codecs::png::PngDecoder::new(stream)
            .and_then(|png| png.is_apng())
            .unwrap_or(false),
        ImageFormat::WebP => {
            image::codecs::webp::WebPDecoder::new(stream).is_ok_and(|webp| webp.has_animation())
        }
        _ => false,
    }
}

/// Bytes decoding a `width` × `height` picture holds at its peak: the decoder's output (`native`
/// bytes a pixel) beside what the decoder keeps while it decodes (`held`), then the output beside
/// its RGBA8 conversion, then that beside a premultiplied copy. None on overflow.
fn peak_bytes(width: u32, height: u32, native: u64, held: u64) -> Option<u64> {
    let pixels = u64::from(width).checked_mul(u64::from(height))?;
    let decoding = pixels.checked_mul(native)?.checked_add(held)?;
    let converting = pixels.checked_mul(native.checked_add(4)?)?;
    let premultiplying = pixels.checked_mul(8)?;
    Some(decoding.max(converting).max(premultiplying))
}

/// Bytes of DCT coefficients a progressive JPEG's decoder keeps for the whole picture while it
/// reads the scans: zune-jpeg holds an `i16` per coefficient of every component, in whole MCUs.
/// 0 for a baseline JPEG, decoded an MCU row at a time. Each frame header before the first scan
/// counts and the largest wins; headers this can't follow are charged as the costliest frame.
fn jpeg_coefficients(bytes: &[u8]) -> u64 {
    let mut at = 2;
    let mut most = 0u64;
    loop {
        if bytes.get(at) != Some(&0xff) {
            return worst_coefficients(bytes).max(most);
        }
        while bytes.get(at) == Some(&0xff) {
            at += 1;
        }
        let Some(&code) = bytes.get(at) else {
            return worst_coefficients(bytes).max(most);
        };
        at += 1;
        match code {
            // Markers without a length: start of image, TEM, restarts.
            0xd8 | 0x01 | 0xd0..=0xd7 => continue,
            // End of image, start of scan: every frame header is behind.
            0xd9 | 0xda => return most,
            _ => {}
        }
        let len = match (bytes.get(at), bytes.get(at + 1)) {
            (Some(&hi), Some(&lo)) => usize::from(u16::from_be_bytes([hi, lo])),
            _ => 0,
        };
        let Some(segment) = bytes.get(at + 2..at + len).filter(|_| len >= 2) else {
            return worst_coefficients(bytes).max(most);
        };
        // SOF2, SOF6, SOF10 and SOF14 are the progressive frames.
        if matches!(code, 0xc2 | 0xc6 | 0xca | 0xce) {
            let Some(held) = frame_coefficients(segment) else {
                return worst_coefficients(bytes).max(most);
            };
            most = most.max(held);
        }
        at += len;
    }
}

/// [`jpeg_coefficients`] of one progressive frame header (after its length): the components'
/// blocks per MCU (horizontal × vertical sampling) times the MCUs that cover the picture.
fn frame_coefficients(sof: &[u8]) -> Option<u64> {
    let height = u64::from(u16::from_be_bytes([*sof.get(1)?, *sof.get(2)?]));
    let width = u64::from(u16::from_be_bytes([*sof.get(3)?, *sof.get(4)?]));
    let n = usize::from(*sof.get(5)?);
    let sampling: Vec<(u64, u64)> = sof
        .get(6..6 + 3 * n)?
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[_, s, _]| (u64::from(s >> 4).clamp(1, 4), u64::from(s & 15).clamp(1, 4)))
        .collect();
    let (h_max, v_max) = sampling
        .iter()
        .fold((1, 1), |(h, v), &(a, b)| (h.max(a), v.max(b)));
    let mcus = width
        .div_ceil(8 * h_max)
        .checked_mul(height.div_ceil(8 * v_max))?;
    sampling.iter().try_fold(0u64, |sum, &(h, v)| {
        sum.checked_add(mcus.checked_mul(2 * 64 * h * v)?)
    })
}

/// The coefficients of the costliest progressive frame of the size the image crate reads from
/// `bytes`: four components, each sampled 4 × 4, in MCUs of 32 pixels a side.
fn worst_coefficients(bytes: &[u8]) -> u64 {
    let Ok((w, h)) =
        image::ImageReader::with_format(Cursor::new(bytes), ImageFormat::Jpeg).into_dimensions()
    else {
        return 0;
    };
    let mcus = u64::from(w).div_ceil(32) * u64::from(h).div_ceil(32);
    mcus.saturating_mul(2 * 64 * 16 * 4)
}

/// The compression of a classic TIFF's first image (the one the image crate decodes): 1 when the
/// tag is missing. None when the header can't be read.
fn tiff_compression(bytes: &[u8]) -> Option<u16> {
    let le = match bytes.get(..4)? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let u16_at = |at: usize| -> Option<u16> {
        let b = [*bytes.get(at)?, *bytes.get(at.checked_add(1)?)?];
        Some(if le {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let u32_at = |at: usize| -> Option<u32> {
        let b: [u8; 4] = bytes.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    let ifd = usize::try_from(u32_at(4)?).ok()?;
    for i in 0..usize::from(u16_at(ifd)?) {
        let entry = ifd.checked_add(2)?.checked_add(i.checked_mul(12)?)?;
        if u16_at(entry)? != 259 {
            continue;
        }
        if u32_at(entry.checked_add(4)?)? != 1 {
            return None;
        }
        return match u16_at(entry.checked_add(2)?)? {
            3 => u16_at(entry.checked_add(8)?),
            4 => u16::try_from(u32_at(entry.checked_add(8)?)?).ok(),
            _ => None,
        };
    }
    Some(1)
}

/// A DIB with a V4 or V5 header in the layout the decoder reads. A 32-bit one whose alpha mask
/// is set but whose compression says `BI_RGB` is marked `BI_BITFIELDS` (with the usual colour
/// masks when it gives none), so its alpha is kept as Windows programs mean it; arboard makes the
/// same change. Bit fields then need the colour masks after the header too, where Windows puts a
/// copy and the decoder skips them; a DIB without that copy (arboard writes one) gets it.
fn dib_layout(mut dib: Vec<u8>) -> Vec<u8> {
    let u32_at = |d: &[u8], at: usize| {
        d.get(at..at + 4)
            .and_then(|b| b.try_into().ok())
            .map(u32::from_le_bytes)
    };
    let Some(size) = u32_at(&dib, 0)
        .filter(|&s| s >= 108)
        .and_then(|s| usize::try_from(s).ok())
    else {
        return dib;
    };
    let put = |d: &mut Vec<u8>, at: usize, v: u32| {
        if let Some(b) = d.get_mut(at..at + 4) {
            b.copy_from_slice(&v.to_le_bytes());
        }
    };
    if dib.get(14..16) == Some(&[32, 0])
        && u32_at(&dib, 16) == Some(0)
        && u32_at(&dib, 52) == Some(0xff00_0000)
    {
        put(&mut dib, 16, 3);
        if (40..52).step_by(4).all(|at| u32_at(&dib, at) == Some(0)) {
            put(&mut dib, 40, 0x00ff_0000);
            put(&mut dib, 44, 0x0000_ff00);
            put(&mut dib, 48, 0x0000_00ff);
        }
    }
    if u32_at(&dib, 16) == Some(3)
        && size <= dib.len()
        && let Some(masks) = dib.get(40..52).map(<[u8]>::to_vec)
        && dib.get(size..size + 12) != Some(masks.as_slice())
    {
        dib.splice(size..size, masks);
    }
    dib
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(img: impl Into<DynamicImage>, format: ImageFormat) -> Vec<u8> {
        let mut out = Vec::new();
        img.into()
            .write_to(&mut Cursor::new(&mut out), format)
            .unwrap();
        out
    }

    /// A PNG whose header declares `w` × `h` pixels, with no pixel data.
    fn png_header(w: u32, h: u32) -> Vec<u8> {
        let mut png = encode(image::RgbaImage::new(1, 1), ImageFormat::Png);
        png[16..20].copy_from_slice(&w.to_be_bytes());
        png[20..24].copy_from_slice(&h.to_be_bytes());
        // The IHDR CRC covers the chunk type and data.
        let crc = crc32(&png[12..29]);
        png[29..33].copy_from_slice(&crc.to_be_bytes());
        png
    }

    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in data {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 == 1 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }

    /// Each magic doc-edit's `image_ext` knew, and its answer for bytes with none.
    #[test]
    fn image_ext_names_each_magic_and_reads_unknown_bytes_as_png() {
        let cases: [(&[u8], &str); 8] = [
            (&[0x89, b'P', b'N', b'G', 0x0d, 0x0a], "png"),
            (&[0xff, 0xd8, 0xff, 0xe0], "jpeg"),
            (b"GIF89a", "gif"),
            (b"RIFF   WEBP", "webp"),
            (b"BM6   ", "bmp"),
            (&[b'I', b'I', 0x2a, 0x00, 8, 0], "tiff"),
            (&[b'M', b'M', 0x00, 0x2a, 0, 8], "tiff"),
            (b"%PDF-1.7", "png"),
        ];
        for (bytes, want) in cases {
            assert_eq!(image_ext(bytes), want, "{bytes:?}");
        }
        assert_eq!(image_ext(&[0x89, b'P']), "png", "fewer than four bytes");
        assert_eq!(image_ext(&[]), "png", "no bytes");
    }

    #[test]
    fn small_pictures_decode_and_peaks_count_every_buffer() {
        let png = encode(
            image::RgbaImage::from_pixel(16, 8, image::Rgba([1, 2, 3, 4])),
            ImageFormat::Png,
        );
        let p = probe(&png).unwrap();
        assert_eq!((p.format, p.width, p.height), (ImageFormat::Png, 16, 8));
        assert_eq!(
            p.peak_bytes(),
            16 * 8 * 8,
            "RGBA8: the decode beside its premultiplied copy"
        );
        assert!(p.fits(1024) && !p.fits(1023));
        assert_eq!(
            p.decode(1 << 20).unwrap().to_rgba8().get_pixel(3, 3).0,
            [1, 2, 3, 4]
        );
        assert_eq!(
            p.decode(1023),
            Err(Refusal::TooLarge {
                width: 16,
                height: 8
            })
        );
        assert_eq!(
            peak_bytes(16, 8, 8, 0),
            Some(16 * 8 * 12),
            "RGBA16 beside its RGBA8 conversion"
        );
        assert_eq!(
            peak_bytes(16, 8, 3, 16 * 8 * 8),
            Some(16 * 8 * 11),
            "coefficients beside the RGB output"
        );
        assert_eq!(peak_bytes(u32::MAX, u32::MAX, 8, 0), None);
        for bytes in [&b"not a picture"[..], b"", b"\x89PNG"] {
            assert!(probe(bytes).is_err(), "{bytes:?}");
        }
    }

    /// The shared readers and writers give what the image crate's own calls gave their callers.
    #[test]
    fn shared_readers_and_writers_match_the_image_crate() {
        use image::ImageEncoder;
        let rgba = image::RgbaImage::from_fn(9, 5, |x, y| {
            image::Rgba([x as u8 * 20, y as u8 * 40, 7, 200])
        });
        let mut direct = Vec::new();
        rgba.write_to(&mut Cursor::new(&mut direct), ImageFormat::Png)
            .unwrap();
        let png = png(&DynamicImage::ImageRgba8(rgba.clone())).unwrap();
        assert_eq!(
            png, direct,
            "an RGBA image's PNG, as ImageBuffer::write_to wrote it"
        );
        assert_eq!(dimensions(&png), Some((9, 5)));
        assert_eq!(dimensions(b"not a picture"), None);
        assert_eq!(
            read(&png, None, image::Limits::default())
                .unwrap()
                .to_rgba8(),
            rgba
        );
        assert!(
            decoder(&png, Some(ImageFormat::Png), image::Limits::default())
                .unwrap()
                .color_type()
                .has_alpha()
        );
        let rgb = DynamicImage::ImageRgba8(rgba).to_rgb8();
        let mut direct = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut direct, 85)
            .write_image(&rgb, 9, 5, image::ExtendedColorType::Rgb8)
            .unwrap();
        assert_eq!(jpeg(&rgb, 9, 5, 85).unwrap(), direct);
    }

    #[test]
    fn a_huge_header_is_refused_before_decoding() {
        let png = png_header(60_000, 60_000);
        let p = probe(&png).unwrap();
        assert_eq!((p.width, p.height), (60_000, 60_000));
        assert!(!p.fits(crate::MAX_DECODED_BYTES));
        assert_eq!(
            decode(&png, crate::MAX_DECODED_BYTES).unwrap_err(),
            Refusal::TooLarge {
                width: 60_000,
                height: 60_000
            }
        );
    }

    /// A baseline JPEG turned progressive in its headers (SOF2, a DC-only first scan), `w` × `h`
    /// with its three components unsubsampled.
    fn progressive_header(w: u16, h: u16) -> Vec<u8> {
        let mut jpeg = encode(
            image::RgbImage::from_pixel(16, 16, image::Rgb([200, 30, 30])),
            ImageFormat::Jpeg,
        );
        let sof = jpeg.windows(2).position(|m| m == [0xff, 0xc0]).unwrap();
        jpeg[sof + 1] = 0xc2;
        jpeg[sof + 5..sof + 7].copy_from_slice(&h.to_be_bytes());
        jpeg[sof + 7..sof + 9].copy_from_slice(&w.to_be_bytes());
        assert_eq!(jpeg[sof + 9], 3);
        for c in 0..3 {
            jpeg[sof + 11 + 3 * c] = 0x11;
        }
        let sos = jpeg.windows(2).position(|m| m == [0xff, 0xda]).unwrap();
        let n = usize::from(jpeg[sos + 4]);
        jpeg[sos + 6 + 2 * n] = 0;
        jpeg
    }

    #[test]
    fn progressive_jpeg_coefficients_are_charged() {
        let jpeg = progressive_header(2048, 2048);
        let p = probe(&jpeg).unwrap();
        assert_eq!((p.width, p.height), (2048, 2048));
        // RGB output (3 bytes a pixel) beside 2 bytes a coefficient of three full-size components:
        // 9 bytes a pixel, more than the 8 two RGBA buffers take.
        assert_eq!(p.peak_bytes(), 2048 * 2048 * 9);
        assert!(!p.fits(2048 * 2048 * 8));
        // Baseline: decoded an MCU row at a time, nothing held.
        let baseline = encode(image::RgbImage::new(64, 64), ImageFormat::Jpeg);
        assert_eq!(probe(&baseline).unwrap().peak_bytes(), 64 * 64 * 8);
    }

    #[test]
    fn coefficients_follow_sampling_and_mcu_padding() {
        // P, height, width, components (id, sampling, table).
        let sof = |w: u16, h: u16, comps: &[u8]| {
            let mut s = vec![8];
            s.extend(h.to_be_bytes());
            s.extend(w.to_be_bytes());
            s.push((comps.len() / 3) as u8);
            s.extend(comps);
            s
        };
        // Four components, no subsampling: 2 bytes a coefficient, 8 a pixel.
        assert_eq!(
            frame_coefficients(&sof(
                64,
                64,
                &[1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0, 4, 0x11, 0]
            )),
            Some(64 * 64 * 8)
        );
        // 4:2:0: MCUs of 16 × 16 holding 4 + 1 + 1 blocks; a 1-pixel-wide picture still takes one.
        assert_eq!(
            frame_coefficients(&sof(1, 16, &[1, 0x22, 0, 2, 0x11, 0, 3, 0x11, 0])),
            Some(128 * 6)
        );
        let mut short = sof(1, 16, &[1, 0x22, 0, 2, 0x11, 0]);
        short[5] = 3;
        assert_eq!(
            frame_coefficients(&short),
            None,
            "three components declared, two there"
        );
        // A marker walk over SOI, an APP0 segment, SOF2, then the scan.
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc2];
        let f = sof(64, 64, &[1, 0x11, 0]);
        jpeg.extend(((f.len() + 2) as u16).to_be_bytes());
        jpeg.extend(&f);
        jpeg.extend([0xff, 0xda]);
        assert_eq!(jpeg_coefficients(&jpeg), 64 * 64 * 2);
    }

    /// A little-endian TIFF header whose first IFD holds just a compression tag.
    fn tiff_with_compression(compression: u16) -> Vec<u8> {
        let mut t = b"II*\0".to_vec();
        t.extend(8u32.to_le_bytes());
        t.extend(1u16.to_le_bytes());
        t.extend(259u16.to_le_bytes());
        t.extend(3u16.to_le_bytes());
        t.extend(1u32.to_le_bytes());
        t.extend(u32::from(compression).to_le_bytes());
        t.extend(0u32.to_le_bytes());
        t
    }

    #[test]
    fn tiffs_with_jpeg_strips_are_never_decoded() {
        assert_eq!(tiff_compression(&tiff_with_compression(7)), Some(7));
        assert!(matches!(
            probe(&tiff_with_compression(7)),
            Err(Refusal::Unsupported(_))
        ));
        assert!(
            matches!(
                probe(&tiff_with_compression(6)),
                Err(Refusal::Unsupported(_))
            ),
            "old-style JPEG"
        );
        let mut be = b"MM\0*\0\0\0\x08\0\x01\x01\x03\0\x03\0\0\0\x01\0\x07\0\0".to_vec();
        assert_eq!(
            tiff_compression(&be),
            Some(7),
            "big-endian: the short is left-justified"
        );
        be.truncate(12);
        assert_eq!(tiff_compression(&be), None, "cut short");
        // An uncompressed TIFF reads as before.
        let tiff = encode(
            image::RgbImage::from_pixel(5, 3, image::Rgb([9, 8, 7])),
            ImageFormat::Tiff,
        );
        assert_eq!(tiff_compression(&tiff), Some(1));
        assert_eq!(
            decode(&tiff, 1 << 20).unwrap().to_rgb8().get_pixel(4, 2).0,
            [9, 8, 7]
        );
    }

    /// A BITMAPV5HEADER DIB of 32-bit pixels, bottom-up, with `alpha_mask`: `BI_RGB`, or with
    /// `bitfields` the usual masks and `BI_BITFIELDS`, their copy after the header when `copy`.
    fn dib(
        w: i32,
        h: i32,
        alpha_mask: u32,
        bitfields: bool,
        copy: bool,
        pixels: &[[u8; 4]],
    ) -> Vec<u8> {
        let mut d = vec![0u8; 124];
        d[0..4].copy_from_slice(&124u32.to_le_bytes());
        d[4..8].copy_from_slice(&w.to_le_bytes());
        d[8..12].copy_from_slice(&h.to_le_bytes());
        d[12..14].copy_from_slice(&1u16.to_le_bytes());
        d[14..16].copy_from_slice(&32u16.to_le_bytes());
        d[52..56].copy_from_slice(&alpha_mask.to_le_bytes());
        if bitfields {
            d[16..20].copy_from_slice(&3u32.to_le_bytes());
            for (at, m) in [(40, 0x00ff_0000u32), (44, 0x0000_ff00), (48, 0x0000_00ff)] {
                d[at..at + 4].copy_from_slice(&m.to_le_bytes());
            }
            if copy {
                let masks = d[40..52].to_vec();
                d.extend(masks);
            }
        }
        for p in pixels {
            d.extend(p);
        }
        d
    }

    #[test]
    fn clipboard_dibs_keep_their_alpha_in_every_layout() {
        // BGRA in memory: a half-transparent red pixel and an opaque blue one.
        let px = [[0, 0, 255, 128], [255, 0, 0, 255]];
        // `BI_RGB` with an alpha mask (Windows programs); bit fields without the masks' copy
        // after the header (arboard), and with it (Windows).
        for (bitfields, copy) in [(false, false), (true, false), (true, true)] {
            let p = probe_dib(dib(2, 1, 0xff00_0000, bitfields, copy, &px)).unwrap();
            assert_eq!((p.format, p.width, p.height), (ImageFormat::Bmp, 2, 1));
            let rgba = p.decode(1 << 20).unwrap().to_rgba8();
            assert_eq!(
                rgba.get_pixel(0, 0).0,
                [255, 0, 0, 128],
                "{bitfields} {copy}"
            );
            assert_eq!(
                rgba.get_pixel(1, 0).0,
                [0, 0, 255, 255],
                "{bitfields} {copy}"
            );
        }
        // Without an alpha mask, `BI_RGB` pixels are opaque.
        let p = probe_dib(dib(2, 1, 0, false, false, &px)).unwrap();
        assert_eq!(
            p.decode(1 << 20).unwrap().to_rgba8().get_pixel(0, 0).0,
            [255, 0, 0, 255]
        );
    }

    #[test]
    fn huge_or_damaged_clipboard_dibs_are_refused() {
        let p = probe_dib(dib(60_000, 60_000, 0xff00_0000, false, false, &[])).unwrap();
        assert_eq!((p.width, p.height), (60_000, 60_000));
        assert!(!p.fits(crate::MAX_DECODED_BYTES));
        assert!(matches!(
            p.decode(crate::MAX_DECODED_BYTES),
            Err(Refusal::TooLarge { .. })
        ));
        assert!(probe_dib(vec![0; 8]).is_err());
        // Cut short or lying about its header: no pixels come out, and nothing panics.
        let mut short = dib(2, 1, 0xff00_0000, true, false, &[]);
        short.truncate(100);
        let mut lying = dib(2, 1, 0xff00_0000, true, false, &[[0; 4], [0; 4]]);
        lying[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
        for d in [short, lying] {
            assert!(probe_dib(d).and_then(|p| p.decode(1 << 20)).is_err());
        }
    }

    /// A `w` by `h` PNG of noise.
    fn noise(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([
                (x * 7 % 251) as u8,
                (y * 13 % 241) as u8,
                ((x ^ y) % 255) as u8,
            ])
        });
        png(&DynamicImage::ImageRgb8(img)).unwrap()
    }

    fn compressed(
        bytes: &[u8],
        crop: [f32; 4],
        w: f32,
        ppi: Option<f32>,
        cut: bool,
    ) -> Option<(u32, u32, &'static str, [f32; 4])> {
        let img = decode(bytes, crate::MAX_DECODED_BYTES).unwrap();
        compress(bytes, img, crop, w, ppi, cut)
            .unwrap()
            .map(|(out, ext, crop)| {
                let (w, h) = dimensions(&out).unwrap();
                assert_eq!(image_ext(&out), ext, "the bytes are the extension's");
                (w, h, ext, crop)
            })
    }

    #[test]
    fn compress_resamples_to_the_resolution_of_the_drawn_width() {
        // One inch drawn at 96 ppi.
        assert_eq!(
            compressed(&noise(400, 300), [0.0; 4], 72.0, Some(96.0), false),
            Some((96, 72, "jpeg", [0.0; 4]))
        );
    }

    #[test]
    fn compress_deletes_the_cropped_areas_and_zeroes_the_crop() {
        // The right half, 200 by 300, drawn one inch wide at 96 ppi.
        assert_eq!(
            compressed(
                &noise(400, 300),
                [0.5, 0.0, 0.0, 0.0],
                72.0,
                Some(96.0),
                true
            ),
            Some((96, 144, "jpeg", [0.0; 4]))
        );
    }

    #[test]
    fn compress_leaves_a_picture_already_under_the_resolution() {
        let bytes = noise(400, 300);
        for ppi in [Some(960.0), None, Some(0.5)] {
            assert_eq!(
                compressed(&bytes, [0.0; 4], 72.0, ppi, false),
                None,
                "{ppi:?}"
            );
        }
    }

    #[test]
    fn a_picture_with_clear_pixels_stays_a_png() {
        let mut img = image::RgbaImage::from_fn(400, 300, |x, y| {
            image::Rgba([
                (x * 7 % 251) as u8,
                (y * 13 % 241) as u8,
                ((x ^ y) % 255) as u8,
                255,
            ])
        });
        img.put_pixel(10, 10, image::Rgba([0, 0, 0, 0]));
        let bytes = png(&DynamicImage::ImageRgba8(img)).unwrap();
        assert_eq!(
            compressed(&bytes, [0.0; 4], 72.0, Some(48.0), false),
            Some((48, 36, "png", [0.0; 4]))
        );
    }

    #[test]
    fn deletes_cropped_only_inward_crops() {
        assert!(deletes_cropped([0.1, 0.0, 0.0, 0.0], true));
        assert!(!deletes_cropped([0.1, 0.0, 0.0, 0.0], false));
        assert!(
            !deletes_cropped([-0.1, 0.0, 0.2, 0.0], true),
            "outward on one side"
        );
        assert!(!deletes_cropped([0.0; 4], true), "not cropped");
    }

    #[test]
    fn a_picture_past_the_side_is_scaled_with_its_ratio_and_one_within_it_is_left() {
        let budget = crate::MAX_DECODED_BYTES;
        let photo = |w, h| {
            image::RgbImage::from_fn(w, h, |x, y| {
                image::Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, 90])
            })
        };
        let scaled = |bytes: &[u8]| {
            within(bytes, 100, budget).unwrap().map(|(out, ext)| {
                let img = decode(&out, budget).unwrap();
                (img.width(), img.height(), ext, image_ext(&out))
            })
        };
        let wide = encode(photo(300, 200), ImageFormat::Png);
        assert_eq!(scaled(&wide), Some((100, 67, "jpeg", "jpeg")));
        let tall = encode(photo(3, 900), ImageFormat::Jpeg);
        assert_eq!(scaled(&tall), Some((1, 100, "jpeg", "jpeg")), "at least 1");
        assert_eq!(scaled(&encode(photo(100, 40), ImageFormat::Png)), None);
        let mut clear = image::RgbaImage::from_pixel(200, 50, image::Rgba([9, 9, 9, 255]));
        for x in 0..40 {
            for y in 0..50 {
                clear.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
            }
        }
        let clear = encode(clear, ImageFormat::Png);
        assert_eq!(scaled(&clear), Some((100, 25, "png", "png")));
        assert_eq!(
            within(b"<svg xmlns='http://www.w3.org/2000/svg'/>", 100, budget).err(),
            Some(Refusal::NotAPicture)
        );
        assert_eq!(
            within(&png_header(20_000, 20_000), 100, budget).err(),
            Some(Refusal::TooLarge {
                width: 20_000,
                height: 20_000
            })
        );
        assert!(
            matches!(within(&wide[..20], 100, budget), Err(Refusal::Broken(_))),
            "a header cut short is no small picture"
        );
    }

    /// The colour of the test photo at (x, y), 40 by 60 px when it is upright: red above, then blue on the left and green on the
    /// right.
    fn scene(x: u32, y: u32) -> [u8; 3] {
        match (x, y) {
            (_, 0..20) => [255, 0, 0],
            (0..20, _) => [0, 0, 255],
            _ => [0, 255, 0],
        }
    }

    /// Where the pixel stored at (c, r) shows when the orientation is `n`, as the EXIF standard defines the eight values.
    fn shown_at(n: u8, c: u32, r: u32) -> (u32, u32) {
        let (right, bottom) = (39, 59);
        match n {
            1 => (c, r),
            2 => (right - c, r),
            3 => (right - c, bottom - r),
            4 => (c, bottom - r),
            5 => (r, c),
            6 => (right - r, c),
            7 => (right - r, bottom - c),
            8 => (r, bottom - c),
            _ => panic!("no orientation {n}"),
        }
    }

    /// The test photo's pixels as a file with orientation `n` holds them.
    fn lying(n: u8) -> image::RgbImage {
        let (w, h) = if n < 5 { (40, 60) } else { (60, 40) };
        image::RgbImage::from_fn(w, h, |c, r| {
            let (x, y) = shown_at(n, c, r);
            image::Rgb(scene(x, y))
        })
    }

    /// An EXIF block whose one entry is the orientation `n`.
    fn note(n: u8) -> Vec<u8> {
        let mut block = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
        block.extend([n, 0, 0, 0, 0, 0, 0]);
        block
    }

    /// `img` as a file of `format` (JPEG, PNG or WebP) with orientation `n` and the colour profile `icc`.
    fn noted(
        img: impl Into<DynamicImage>,
        format: ImageFormat,
        n: u8,
        icc: Option<&[u8]>,
    ) -> Vec<u8> {
        use image::ImageEncoder;
        fn write(img: &DynamicImage, mut to: impl ImageEncoder, n: u8, icc: Option<&[u8]>) {
            to.set_exif_metadata(note(n)).unwrap();
            if let Some(icc) = icc {
                to.set_icc_profile(icc.to_vec()).unwrap();
            }
            to.write_image(
                img.as_bytes(),
                img.width(),
                img.height(),
                img.color().into(),
            )
            .unwrap();
        }
        let img = img.into();
        let mut out = Vec::new();
        match format {
            ImageFormat::Jpeg => write(
                &img,
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95),
                n,
                icc,
            ),
            ImageFormat::Png => write(&img, image::codecs::png::PngEncoder::new(&mut out), n, icc),
            ImageFormat::WebP => write(
                &img,
                image::codecs::webp::WebPEncoder::new_lossless(&mut out),
                n,
                icc,
            ),
            _ => panic!("{format:?} is written elsewhere"),
        }
        out
    }

    /// `img` as a TIFF with orientation `n`: the encoder's file with a second copy of its directory, the tag added, at its end.
    fn noted_tiff(img: image::RgbImage, n: u8) -> Vec<u8> {
        let mut tiff = encode(img, ImageFormat::Tiff);
        assert_eq!(&tiff[..4], b"II*\0");
        let at = u32::from_le_bytes(tiff[4..8].try_into().unwrap()) as usize;
        let count = usize::from(u16::from_le_bytes([tiff[at], tiff[at + 1]]));
        let mut entries: Vec<[u8; 12]> = tiff[at + 2..at + 2 + 12 * count]
            .as_chunks::<12>()
            .0
            .to_vec();
        entries.push([0x12, 1, 3, 0, 1, 0, 0, 0, n, 0, 0, 0]);
        entries.sort_by_key(|e| u16::from_le_bytes([e[0], e[1]]));
        if tiff.len() % 2 == 1 {
            tiff.push(0);
        }
        let end = u32::try_from(tiff.len()).unwrap();
        tiff[4..8].copy_from_slice(&end.to_le_bytes());
        tiff.extend(u16::try_from(entries.len()).unwrap().to_le_bytes());
        tiff.extend(entries.concat());
        tiff.extend([0; 4]);
        tiff
    }

    /// The orientation the file `bytes` gives, as EXIF numbers it.
    fn orientation(bytes: &[u8]) -> u8 {
        decoder(bytes, None, image::Limits::default())
            .unwrap()
            .orientation()
            .unwrap()
            .to_exif()
    }

    /// Whether two colours are the same but for what JPEG loses.
    fn near(a: [u8; 3], b: [u8; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 12)
    }

    #[test]
    fn probe_dimensions_and_decode_answer_the_pixels_as_they_lie() {
        let files = [
            include_bytes!("../tests/fixtures/photo-turn-6.jpg").to_vec(),
            noted(lying(6), ImageFormat::Png, 6, None),
            noted(lying(6), ImageFormat::WebP, 6, None),
            noted_tiff(lying(6), 6),
        ];
        for file in files {
            let format = image::guess_format(&file).unwrap();
            assert_eq!(orientation(&file), 6, "{format:?}");
            let head = probe(&file).unwrap();
            assert_eq!((head.width, head.height), (60, 40), "{format:?}");
            assert_eq!(dimensions(&file), Some((60, 40)), "{format:?}");
            let img = decode(&file, crate::MAX_DECODED_BYTES).unwrap().to_rgb8();
            assert_eq!(img.dimensions(), (60, 40), "{format:?}");
            for (at, want) in [
                ((10, 20), [255, 0, 0]),
                ((40, 30), [0, 0, 255]),
                ((40, 10), [0, 255, 0]),
            ] {
                let got = img.get_pixel(at.0, at.1).0;
                assert!(near(got, want), "{format:?} {at:?}: {got:?}");
            }
        }
    }

    /// Whether `img` shows the test photo upright.
    fn shows_the_scene(img: &image::RgbImage) -> bool {
        img.dimensions() == (40, 60)
            && [(20, 10), (10, 40), (30, 40)]
                .into_iter()
                .all(|(x, y)| near(img.get_pixel(x, y).0, scene(x, y)))
    }

    fn decoded(bytes: &[u8]) -> DynamicImage {
        decode(bytes, crate::MAX_DECODED_BYTES).unwrap()
    }

    #[test]
    fn each_of_the_eight_orientations_is_stored_upright_and_without_its_note() {
        for n in 1..=8 {
            let file = noted(lying(n), ImageFormat::Jpeg, n, None);
            assert_eq!(orientation(&file), n);
            let stored = match upright(&file) {
                Some(turned) => {
                    assert_eq!(image_ext(&turned), "jpeg", "{n}");
                    let note = decoder(&turned, None, image::Limits::default())
                        .unwrap()
                        .exif_metadata()
                        .unwrap();
                    assert_eq!(note, None, "{n}");
                    turned
                }
                None => {
                    assert_eq!(n, 1, "only a photo that lies as it is shown is left");
                    file
                }
            };
            assert!(shows_the_scene(&decoded(&stored).to_rgb8()), "{n}");
        }
    }

    /// Each of the eight orientations against each frame that quarter turns and flips make: the turn is found exactly when the frame
    /// shows every corner pixel where the orientation says, and then it takes a side's crop and a point there too.
    #[test]
    fn a_frame_holds_the_noted_turn_when_it_shows_the_pixels_where_the_note_says() {
        for n in 1..=8 {
            let file = noted(lying(n), ImageFormat::Jpeg, n, None);
            let (w, h) = if n < 5 { (40, 60) } else { (60, 40) };
            let mut held = 0;
            for (deg, flip_h, flip_v) in [0.0, 90.0, 180.0, 270.0].into_iter().flat_map(|deg| {
                [(false, false), (true, false), (false, true), (true, true)]
                    .map(|(flip_h, flip_v)| (deg, flip_h, flip_v))
            }) {
                let spin = Spin::new(deg, flip_h, flip_v);
                // A pixel's place on the page from the centre of the frame, which is the centre of the upright photo.
                let shown = |(c, r): (u32, u32)| {
                    let (x, y) = spin.apply(
                        0.0,
                        0.0,
                        c as f32 + 0.5 - w as f32 / 2.0,
                        r as f32 + 0.5 - h as f32 / 2.0,
                    );
                    ((x + 19.5).round() as i32, (y + 29.5).round() as i32)
                };
                let as_noted = [(0, 0), (w - 1, 0), (0, h - 1)].into_iter().all(|(c, r)| {
                    let (x, y) = shown_at(n, c, r);
                    shown((c, r)) == (x as i32, y as i32)
                });
                let turn = turn_in_frame(&file, spin);
                assert_eq!(turn.is_some(), as_noted && n != 1, "{n}: {spin:?}");
                let Some(turn) = turn else { continue };
                held += 1;
                assert_eq!(turn.swaps_sides(), n >= 5, "{n}");
                // The middle of the stored left side, and that side cropped.
                let (x, y) = spin.apply(0.5, 0.5, 0.0, 0.5);
                let at = [x, y].map(|v| (v * 100.0).round() as i32);
                assert_eq!(turn.point([0, 50], 100), at, "{n}");
                let side = [[0, 50], [50, 0], [100, 50], [50, 100]]
                    .iter()
                    .position(|middle| *middle == at)
                    .unwrap();
                let mut cropped = [0.0; 4];
                cropped[side] = 0.25;
                assert_eq!(turn.sides([0.25, 0.0, 0.0, 0.0]), cropped, "{n}");
            }
            assert_eq!(held, if n == 1 { 0 } else { 2 }, "{n}");
        }
        let file = noted(lying(6), ImageFormat::Jpeg, 6, None);
        assert_eq!(turn_in_frame(&file, Spin::new(89.0, false, false)), None);
    }

    #[test]
    fn a_png_a_webp_and_a_tiff_with_a_turn_are_stored_upright() {
        // 7 mirrors as well as turns, so a wrong order of the two shows.
        for (file, ext) in [
            (noted(lying(7), ImageFormat::Png, 7, None), "png"),
            (noted(lying(7), ImageFormat::WebP, 7, None), "jpeg"),
            (noted_tiff(lying(7), 7), "png"),
        ] {
            assert_eq!(orientation(&file), 7);
            let from = image_ext(&file);
            let turned = upright(&file).expect(from);
            assert_eq!(image_ext(&turned), ext, "{from}");
            assert_eq!(orientation(&turned), 1, "{from}");
            assert!(shows_the_scene(&decoded(&turned).to_rgb8()), "{from}");
        }
    }

    #[test]
    fn a_picture_with_nothing_to_turn_and_bytes_that_do_not_decode_are_left_alone() {
        let photo = noted(lying(6), ImageFormat::Png, 6, None);
        assert!(upright(&photo).is_some(), "the whole file is turned");
        let mut huge = png_header(60_000, 60_000);
        // The note goes behind the signature (8 bytes) and the IHDR chunk (25).
        huge.splice(33..33, png_chunk(b"eXIf", &note(6)));
        assert_eq!(orientation(&huge), 6);
        for (what, bytes) in [
            ("no note", encode(lying(1), ImageFormat::Jpeg)),
            ("the note 1", noted(lying(1), ImageFormat::Jpeg, 1, None)),
            (
                "an unknown note",
                noted(lying(1), ImageFormat::Jpeg, 9, None),
            ),
            ("a GIF", encode(lying(1), ImageFormat::Gif)),
            ("cut short", photo[..photo.len() / 2].to_vec()),
            ("too large to decode", huge),
            (
                "an SVG",
                b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec(),
            ),
            ("no bytes", Vec::new()),
        ] {
            assert_eq!(upright(&bytes), None, "{what}");
        }
    }

    #[test]
    fn a_turned_photo_keeps_its_rgb_profile_and_its_clear_pixels() {
        let profile = |space: &[u8; 4]| {
            let mut icc = vec![7; 132];
            icc[16..20].copy_from_slice(space);
            icc
        };
        let kept = |bytes: &[u8]| {
            decoder(bytes, None, image::Limits::default())
                .unwrap()
                .icc_profile()
                .unwrap()
        };
        let rgb = profile(b"RGB ");
        for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
            let file = noted(lying(6), format, 6, Some(&rgb));
            let turned = upright(&file).unwrap();
            assert_eq!(kept(&turned).as_ref(), Some(&rgb), "{format:?}");
        }
        let grey = DynamicImage::ImageRgb8(lying(6)).to_luma8();
        let file = noted(grey, ImageFormat::Jpeg, 6, Some(&profile(b"GRAY")));
        assert!(kept(&file).is_some());
        assert_eq!(kept(&upright(&file).unwrap()), None, "RGB pixels now");

        // One clear pixel stored at (50, 5) shows at (39 - 5, 50).
        let mut pixels = DynamicImage::ImageRgb8(lying(6)).to_rgba8();
        pixels.put_pixel(50, 5, image::Rgba([1, 2, 3, 4]));
        for format in [ImageFormat::Png, ImageFormat::WebP] {
            let turned = upright(&noted(pixels.clone(), format, 6, None)).unwrap();
            assert_eq!(image_ext(&turned), "png", "{format:?}");
            let shown = decoded(&turned).to_rgba8();
            assert_eq!(shown.get_pixel(34, 50).0, [1, 2, 3, 4], "{format:?}");
            assert_eq!(shown.get_pixel(10, 40).0, [0, 0, 255, 255], "{format:?}");
        }
    }

    fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let named = [kind, data].concat();
        let len = u32::try_from(data.len()).unwrap();
        [&len.to_be_bytes()[..], &named, &crc32(&named).to_be_bytes()].concat()
    }

    fn riff_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let len = u32::try_from(data.len()).unwrap();
        let mut out = [&kind[..], &len.to_le_bytes(), data].concat();
        if data.len() % 2 == 1 {
            out.push(0);
        }
        out
    }

    /// An animated PNG of two frames, each the photo as orientation 6 stores it, with that note.
    fn animated_png() -> Vec<u8> {
        let still = encode(lying(6), ImageFormat::Png);
        let (mut at, mut data) = (8, Vec::new());
        while at < still.len() {
            let len = u32::from_be_bytes(still[at..at + 4].try_into().unwrap()) as usize;
            if &still[at + 4..at + 8] == b"IDAT" {
                data.extend(&still[at + 8..at + 8 + len]);
            }
            at += 12 + len;
        }
        // Its place in the sequence, 60 by 40 px at (0, 0), a tenth of a second, nothing disposed or blended.
        let frame = |sequence: u8| {
            let mut control = vec![0, 0, 0, sequence, 0, 0, 0, 60, 0, 0, 0, 40];
            control.extend([0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 10, 0, 0]);
            png_chunk(b"fcTL", &control)
        };
        [
            still[..33].to_vec(),
            png_chunk(b"eXIf", &note(6)),
            png_chunk(b"acTL", &[0, 0, 0, 2, 0, 0, 0, 0]),
            frame(0),
            png_chunk(b"IDAT", &data),
            frame(1),
            png_chunk(b"fdAT", &[&[0, 0, 0, 2], data.as_slice()].concat()),
            png_chunk(b"IEND", &[]),
        ]
        .concat()
    }

    /// An animated WebP of the same two frames with the same note.
    fn animated_webp() -> Vec<u8> {
        // A still's one chunk follows the 12 bytes that name the file.
        let still = encode(lying(6), ImageFormat::WebP);
        // At (0, 0), 60 by 40 px (each less one), a tenth of a second, not blended (2).
        let mut frame = vec![0, 0, 0, 0, 0, 0, 59, 0, 0, 39, 0, 0, 100, 0, 0, 2];
        frame.extend(&still[12..]);
        let body = [
            b"WEBP".to_vec(),
            // The flags say that there is an EXIF chunk (8) and an animation (2).
            riff_chunk(b"VP8X", &[8 | 2, 0, 0, 0, 59, 0, 0, 39, 0, 0]),
            riff_chunk(b"ANIM", &[0; 6]),
            riff_chunk(b"ANMF", &frame),
            riff_chunk(b"ANMF", &frame),
            riff_chunk(b"EXIF", &note(6)),
        ]
        .concat();
        riff_chunk(b"RIFF", &body)
    }

    #[test]
    fn an_animated_png_and_an_animated_webp_with_a_turn_are_left_alone() {
        for file in [animated_png(), animated_webp()] {
            let ext = image_ext(&file);
            assert_eq!(orientation(&file), 6, "{ext}");
            assert_eq!(decoded(&file).to_rgb8(), lying(6), "{ext}: it reads");
            assert_eq!(upright(&file), None, "{ext}");
        }
    }

    #[test]
    fn a_vector_picture_is_never_decoded() {
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg' width='400' height='300'/>";
        let mut emf = vec![1, 0, 0, 0];
        emf.extend([0; 36]);
        emf.extend(b" EMF");
        for bytes in [&svg[..], &emf] {
            assert_eq!(
                decode(bytes, crate::MAX_DECODED_BYTES).err(),
                Some(Refusal::NotAPicture)
            );
        }
    }
}
