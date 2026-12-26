//! Animated GIF export (`draw/gif/GifExporter.java`, `GifSequenceWriter.java`).
//!
//! The original records one full circuit frame per simulation `STEP` event
//! (500 ms delay, looping forever, white background) and writes a GIF89a
//! animation. This module contains a self-contained GIF89a encoder (median-cut
//! palette + LZW) and helpers that rasterize SVG frames with `resvg` so the
//! CLI and GUI can share the same encoder.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;

use crate::png_export::font_db;

/// Default frame delay used by `Main.ExportGifAction` (500 ms).
pub const DEFAULT_GIF_DELAY_MS: u16 = 500;
/// Netscape loop count for continuous looping.
pub const GIF_LOOP_FOREVER: u16 = 0;
/// Maximum GIF logical screen dimension.
const MAX_GIF_DIMENSION: u32 = u16::MAX as u32;
/// GIF palette size (8-bit global colour table).
const PALETTE_SIZE: usize = 256;
/// LZW minimum code size for an 8-bit palette.
const LZW_MIN_CODE_SIZE: u8 = 8;
/// Maximum LZW code value (12-bit codes).
const LZW_MAX_CODE: u16 = 4096;
/// Maximum number of pixels sampled when building a quantized palette.
const PALETTE_SAMPLE_LIMIT: usize = 1_000_000;
/// Comment written by the Java `GifSequenceWriter`.
const GIF_COMMENT: &[u8] = b"Created by MAH";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifExportError {
    pub message: String,
}

impl GifExportError {
    pub fn new(message: impl Into<String>) -> Self {
        GifExportError {
            message: message.into(),
        }
    }
}

impl fmt::Display for GifExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for GifExportError {}

/// One full RGBA frame (straight alpha, row-major, 4 bytes per pixel).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl GifFrame {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, GifExportError> {
        if width == 0 || height == 0 {
            return Err(GifExportError::new("Invalid GIF frame dimensions."));
        }
        if width > MAX_GIF_DIMENSION || height > MAX_GIF_DIMENSION {
            return Err(GifExportError::new("GIF frame dimensions exceed 65535."));
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| GifExportError::new("GIF frame dimensions overflow."))?;
        if rgba.len() != expected {
            return Err(GifExportError::new(format!(
                "GIF frame buffer has {} bytes, expected {expected}.",
                rgba.len()
            )));
        }
        Ok(GifFrame {
            width,
            height,
            rgba,
        })
    }

    /// Creates an opaque white frame (the background used by `GifExporter`).
    pub fn white(width: u32, height: u32) -> Result<Self, GifExportError> {
        let len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| GifExportError::new("GIF frame dimensions overflow."))?;
        let mut rgba = vec![255u8; len];
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        Self::new(width, height, rgba)
    }

    /// Builds a frame from a `tiny-skia` pixmap (premultiplied RGBA).
    pub fn from_pixmap(pixmap: &resvg::tiny_skia::Pixmap) -> Result<Self, GifExportError> {
        Self::new(pixmap.width(), pixmap.height(), pixmap.data().to_vec())
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.width || y >= self.height {
            return [0, 0, 0, 0];
        }
        let index = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[index],
            self.rgba[index + 1],
            self.rgba[index + 2],
            self.rgba[index + 3],
        ]
    }
}

/// Streaming GIF writer mirroring `GifSequenceWriter`: frames are collected
/// until [`Self::finish`] builds the global palette and writes the animation.
#[derive(Clone, Debug)]
pub struct GifSequenceWriter {
    width: u32,
    height: u32,
    delay_ms: u16,
    loop_continuously: bool,
    frames: Vec<GifFrame>,
}

impl GifSequenceWriter {
    pub fn new(
        width: u32,
        height: u32,
        delay_ms: u16,
        loop_continuously: bool,
    ) -> Result<Self, GifExportError> {
        if width == 0 || height == 0 {
            return Err(GifExportError::new("Invalid GIF frame dimensions."));
        }
        if width > MAX_GIF_DIMENSION || height > MAX_GIF_DIMENSION {
            return Err(GifExportError::new("GIF frame dimensions exceed 65535."));
        }
        Ok(GifSequenceWriter {
            width,
            height,
            delay_ms,
            loop_continuously,
            frames: Vec::new(),
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    pub fn write_frame(&mut self, frame: &GifFrame) -> Result<(), GifExportError> {
        if frame.width != self.width || frame.height != self.height {
            return Err(GifExportError::new(
                "GIF frame dimensions do not match the sequence.",
            ));
        }
        self.frames.push(frame.clone());
        Ok(())
    }

    pub fn finish(self) -> Result<Vec<u8>, GifExportError> {
        encode_gif(&self.frames, self.delay_ms, self.loop_continuously)
    }
}

/// Encodes `frames` as a looping GIF89a animation.
pub fn encode_gif(
    frames: &[GifFrame],
    delay_ms: u16,
    loop_continuously: bool,
) -> Result<Vec<u8>, GifExportError> {
    let first = frames
        .first()
        .ok_or_else(|| GifExportError::new("No GIF frames given."))?;
    let width = first.width;
    let height = first.height;
    for frame in frames {
        if frame.width != width || frame.height != height {
            return Err(GifExportError::new(
                "GIF frame dimensions do not match the sequence.",
            ));
        }
    }

    let palette = build_palette(frames);
    let mut out = Vec::new();
    out.extend_from_slice(b"GIF89a");
    // Logical Screen Descriptor: global colour table, 8-bit colour resolution,
    // 256 entries, background index 0, square pixels.
    push_u16(&mut out, width as u16);
    push_u16(&mut out, height as u16);
    out.push(0xF7);
    out.push(0);
    out.push(0);
    for color in &palette {
        out.extend_from_slice(color);
    }

    // NETSCAPE2.0 looping extension.
    out.extend_from_slice(&[0x21, 0xFF, 0x0B]);
    out.extend_from_slice(b"NETSCAPE2.0");
    let loop_count = if loop_continuously {
        GIF_LOOP_FOREVER
    } else {
        1
    };
    out.extend_from_slice(&[0x03, 0x01]);
    push_u16(&mut out, loop_count);
    out.push(0x00);

    // Comment extension ("Created by MAH").
    out.extend_from_slice(&[0x21, 0xFE, GIF_COMMENT.len() as u8]);
    out.extend_from_slice(GIF_COMMENT);
    out.push(0x00);

    let delay_cs = delay_ms / 10;
    let mut index_cache: HashMap<u32, u8> = HashMap::new();
    for frame in frames {
        // Graphic Control Extension: disposal none, no transparency.
        out.extend_from_slice(&[0x21, 0xF9, 0x04, 0x00]);
        push_u16(&mut out, delay_cs);
        out.push(0x00);
        out.push(0x00);

        // Image Descriptor: full frame, no local colour table.
        out.push(0x2C);
        push_u16(&mut out, 0);
        push_u16(&mut out, 0);
        push_u16(&mut out, width as u16);
        push_u16(&mut out, height as u16);
        out.push(0x00);

        let indices = frame_to_indices(frame, &palette, &mut index_cache);
        out.push(LZW_MIN_CODE_SIZE);
        write_lzw(&mut out, &indices);
        out.push(0x00);
    }
    out.push(0x3B);
    Ok(out)
}

/// Encodes frames and writes the GIF to `path`.
pub fn write_gif(
    path: &Path,
    frames: &[GifFrame],
    delay_ms: u16,
    loop_continuously: bool,
) -> Result<(), GifExportError> {
    let bytes = encode_gif(frames, delay_ms, loop_continuously)?;
    std::fs::write(path, bytes)
        .map_err(|e| GifExportError::new(format!("Error writing to GIF file! {e}")))
}

/// Rasterizes one SVG frame onto a white background (like `GifExporter`).
pub fn render_svg_frame(svg: &str, scale: f32) -> Result<GifFrame, GifExportError> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(GifExportError::new("Invalid GIF scale."));
    }
    let opt = resvg::usvg::Options {
        fontdb: font_db(),
        ..Default::default()
    };
    let tree = resvg::usvg::Tree::from_str(svg, &opt)
        .map_err(|e| GifExportError::new(format!("Invalid SVG: {e}")))?;
    let size = tree.size();
    let width = (size.width() * scale).round().max(1.0) as u32;
    let height = (size.height() * scale).round().max(1.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| GifExportError::new("Invalid GIF dimensions."))?;
    pixmap.fill(resvg::tiny_skia::Color::WHITE);
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    GifFrame::from_pixmap(&pixmap)
}

/// Renders a sequence of SVG documents and encodes them as an animated GIF.
pub fn render_svg_frames_to_gif(
    svgs: &[String],
    scale: f32,
    delay_ms: u16,
    loop_continuously: bool,
) -> Result<Vec<u8>, GifExportError> {
    let mut frames = Vec::with_capacity(svgs.len());
    for svg in svgs {
        frames.push(render_svg_frame(svg, scale)?);
    }
    encode_gif(&frames, delay_ms, loop_continuously)
}

/// Renders SVG frames and writes the animated GIF to `path`.
pub fn write_svg_frames_gif(
    path: &Path,
    svgs: &[String],
    scale: f32,
    delay_ms: u16,
    loop_continuously: bool,
) -> Result<(), GifExportError> {
    let bytes = render_svg_frames_to_gif(svgs, scale, delay_ms, loop_continuously)?;
    std::fs::write(path, bytes)
        .map_err(|e| GifExportError::new(format!("Error writing to GIF file! {e}")))
}

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn composite_over_white(rgba: [u8; 4]) -> [u8; 3] {
    let alpha = rgba[3] as u32;
    if alpha == 255 {
        return [rgba[0], rgba[1], rgba[2]];
    }
    if alpha == 0 {
        return [255, 255, 255];
    }
    let inv = 255 - alpha;
    let blend = |c: u8| ((c as u32 * alpha + 255 * inv + 127) / 255) as u8;
    [blend(rgba[0]), blend(rgba[1]), blend(rgba[2])]
}

fn pack_rgb(rgb: [u8; 3]) -> u32 {
    ((rgb[0] as u32) << 16) | ((rgb[1] as u32) << 8) | rgb[2] as u32
}

fn build_palette(frames: &[GifFrame]) -> Vec<[u8; 3]> {
    let total_pixels: usize = frames
        .iter()
        .map(|f| (f.width as usize) * (f.height as usize))
        .sum();
    let stride = (total_pixels / PALETTE_SAMPLE_LIMIT).max(1);
    let mut counts: HashMap<u32, u32> = HashMap::new();
    let mut sampled: Vec<[u8; 3]> = Vec::new();
    let mut seen = 0usize;
    for frame in frames {
        for pixel in frame.rgba.as_chunks::<4>().0 {
            if seen.is_multiple_of(stride) {
                let rgb = composite_over_white([pixel[0], pixel[1], pixel[2], pixel[3]]);
                *counts.entry(pack_rgb(rgb)).or_insert(0) += 1;
                sampled.push(rgb);
            }
            seen += 1;
        }
    }
    if counts.len() <= PALETTE_SIZE {
        let mut colors: Vec<[u8; 3]> = counts.keys().map(|&k| unpack_rgb(k)).collect();
        colors.sort_unstable();
        return pad_palette(colors);
    }
    let mut boxes = vec![ColorBox::new(sampled)];
    while boxes.len() < PALETTE_SIZE {
        let Some(index) = boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| b.colors.len() > 1)
            .max_by_key(|(_, b)| b.range())
            .map(|(i, _)| i)
        else {
            break;
        };
        let box_to_split = boxes.swap_remove(index);
        let (a, b) = box_to_split.split();
        boxes.push(a);
        boxes.push(b);
    }
    let mut colors: Vec<[u8; 3]> = boxes.iter().map(|b| b.average()).collect();
    colors.sort_unstable();
    colors.dedup();
    pad_palette(colors)
}

fn unpack_rgb(packed: u32) -> [u8; 3] {
    [
        ((packed >> 16) & 0xFF) as u8,
        ((packed >> 8) & 0xFF) as u8,
        (packed & 0xFF) as u8,
    ]
}

fn pad_palette(mut colors: Vec<[u8; 3]>) -> Vec<[u8; 3]> {
    if colors.is_empty() {
        colors.push([0, 0, 0]);
    }
    colors.resize(PALETTE_SIZE, [0, 0, 0]);
    colors
}

struct ColorBox {
    colors: Vec<[u8; 3]>,
}

impl ColorBox {
    fn new(colors: Vec<[u8; 3]>) -> Self {
        ColorBox { colors }
    }

    fn range(&self) -> u32 {
        let mut min = [255u8; 3];
        let mut max = [0u8; 3];
        for c in &self.colors {
            for i in 0..3 {
                min[i] = min[i].min(c[i]);
                max[i] = max[i].max(c[i]);
            }
        }
        let r = (max[0] - min[0]) as u32;
        let g = (max[1] - min[1]) as u32;
        let b = (max[2] - min[2]) as u32;
        r * r + g * g + b * b
    }

    fn split(mut self) -> (ColorBox, ColorBox) {
        let mut min = [255u8; 3];
        let mut max = [0u8; 3];
        for c in &self.colors {
            for i in 0..3 {
                min[i] = min[i].min(c[i]);
                max[i] = max[i].max(c[i]);
            }
        }
        let mut channel = 0usize;
        let mut best = 0u8;
        for i in 0..3 {
            let span = max[i] - min[i];
            if span > best {
                best = span;
                channel = i;
            }
        }
        self.colors.sort_unstable_by_key(|c| c[channel]);
        let mid = self.colors.len() / 2;
        let right = self.colors.split_off(mid);
        (ColorBox::new(self.colors), ColorBox::new(right))
    }

    fn average(&self) -> [u8; 3] {
        if self.colors.is_empty() {
            return [0, 0, 0];
        }
        let mut sum = [0u32; 3];
        for c in &self.colors {
            for i in 0..3 {
                sum[i] += c[i] as u32;
            }
        }
        let n = self.colors.len() as u32;
        [
            ((sum[0] + n / 2) / n) as u8,
            ((sum[1] + n / 2) / n) as u8,
            ((sum[2] + n / 2) / n) as u8,
        ]
    }
}

fn nearest_palette_index(palette: &[[u8; 3]], rgb: [u8; 3]) -> u8 {
    let mut best = 0usize;
    let mut best_dist = u32::MAX;
    for (i, c) in palette.iter().enumerate() {
        let dr = rgb[0] as i32 - c[0] as i32;
        let dg = rgb[1] as i32 - c[1] as i32;
        let db = rgb[2] as i32 - c[2] as i32;
        let dist = (dr * dr + dg * dg + db * db) as u32;
        if dist < best_dist {
            best_dist = dist;
            best = i;
            if dist == 0 {
                break;
            }
        }
    }
    best as u8
}

fn frame_to_indices(
    frame: &GifFrame,
    palette: &[[u8; 3]],
    cache: &mut HashMap<u32, u8>,
) -> Vec<u8> {
    let mut out = Vec::with_capacity((frame.width * frame.height) as usize);
    for pixel in frame.rgba.as_chunks::<4>().0 {
        let rgb = composite_over_white([pixel[0], pixel[1], pixel[2], pixel[3]]);
        let key = pack_rgb(rgb);
        let index = *cache
            .entry(key)
            .or_insert_with(|| nearest_palette_index(palette, rgb));
        out.push(index);
    }
    out
}

struct BitWriter<'a> {
    out: &'a mut Vec<u8>,
    block: Vec<u8>,
    acc: u32,
    bits: u32,
}

impl<'a> BitWriter<'a> {
    fn new(out: &'a mut Vec<u8>) -> Self {
        BitWriter {
            out,
            block: Vec::with_capacity(255),
            acc: 0,
            bits: 0,
        }
    }

    fn write(&mut self, code: u16, size: u8) {
        self.acc |= (code as u32) << self.bits;
        self.bits += size as u32;
        while self.bits >= 8 {
            self.block.push((self.acc & 0xFF) as u8);
            self.acc >>= 8;
            self.bits -= 8;
            if self.block.len() == 255 {
                self.flush_block();
            }
        }
    }

    fn flush_block(&mut self) {
        if !self.block.is_empty() {
            self.out.push(self.block.len() as u8);
            self.out.extend_from_slice(&self.block);
            self.block.clear();
        }
    }

    fn finish(mut self) {
        if self.bits > 0 {
            self.block.push((self.acc & 0xFF) as u8);
            self.acc = 0;
            self.bits = 0;
        }
        self.flush_block();
    }
}

fn write_lzw(out: &mut Vec<u8>, indices: &[u8]) {
    let clear_code = 1u16 << LZW_MIN_CODE_SIZE;
    let eoi_code = clear_code + 1;
    let mut code_size = LZW_MIN_CODE_SIZE + 1;
    let mut next_code = eoi_code + 1;
    let mut dict: HashMap<(u16, u8), u16> = HashMap::new();
    let mut writer = BitWriter::new(out);
    writer.write(clear_code, code_size);
    let Some((&first, rest)) = indices.split_first() else {
        writer.write(eoi_code, code_size);
        writer.finish();
        return;
    };
    let mut prefix = first as u16;
    for &byte in rest {
        let key = (prefix, byte);
        if let Some(&code) = dict.get(&key) {
            prefix = code;
        } else {
            writer.write(prefix, code_size);
            if next_code < LZW_MAX_CODE {
                dict.insert(key, next_code);
                next_code += 1;
                if next_code == (1u16 << code_size) && code_size < 12 {
                    code_size += 1;
                }
            } else {
                writer.write(clear_code, code_size);
                dict.clear();
                next_code = eoi_code + 1;
                code_size = LZW_MIN_CODE_SIZE + 1;
            }
            prefix = byte as u16;
        }
    }
    writer.write(prefix, code_size);
    writer.write(eoi_code, code_size);
    writer.finish();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: u32, height: u32, color: [u8; 4]) -> GifFrame {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for _ in 0..width * height {
            rgba.extend_from_slice(&color);
        }
        GifFrame::new(width, height, rgba).unwrap()
    }

    type ParsedGif = (u16, u16, Vec<(u8, Vec<u8>)>, u16, bool);

    fn parse_gif(bytes: &[u8]) -> ParsedGif {
        assert_eq!(&bytes[..6], b"GIF89a");
        let width = u16::from_le_bytes([bytes[6], bytes[7]]);
        let height = u16::from_le_bytes([bytes[8], bytes[9]]);
        let packed = bytes[10];
        assert_eq!(packed & 0x80, 0x80, "global colour table flag");
        let gct_size = 1usize << ((packed & 0x07) + 1);
        let mut pos = 13 + gct_size * 3;
        let mut frames = Vec::new();
        let mut delay = 0u16;
        let mut loop_forever = false;
        let mut pending_delay = 0u16;
        while pos < bytes.len() {
            match bytes[pos] {
                0x21 => {
                    let label = bytes[pos + 1];
                    pos += 2;
                    if label == 0xF9 {
                        let block_size = bytes[pos] as usize;
                        let data = &bytes[pos + 1..pos + 1 + block_size];
                        pending_delay = u16::from_le_bytes([data[1], data[2]]);
                        pos += 1 + block_size;
                        assert_eq!(bytes[pos], 0);
                        pos += 1;
                    } else if label == 0xFF {
                        let block_size = bytes[pos] as usize;
                        let app = &bytes[pos + 1..pos + 1 + block_size];
                        pos += 1 + block_size;
                        if app == b"NETSCAPE2.0" {
                            let sub_size = bytes[pos] as usize;
                            let sub = &bytes[pos + 1..pos + 1 + sub_size];
                            if sub[0] == 1 {
                                loop_forever = u16::from_le_bytes([sub[1], sub[2]]) == 0;
                            }
                            pos += 1 + sub_size;
                        }
                        while bytes[pos] != 0 {
                            pos += 1 + bytes[pos] as usize;
                        }
                        pos += 1;
                    } else {
                        while bytes[pos] != 0 {
                            pos += 1 + bytes[pos] as usize;
                        }
                        pos += 1;
                    }
                }
                0x2C => {
                    pos += 1;
                    let w = u16::from_le_bytes([bytes[pos + 4], bytes[pos + 5]]);
                    let h = u16::from_le_bytes([bytes[pos + 6], bytes[pos + 7]]);
                    let img_packed = bytes[pos + 8];
                    pos += 9;
                    if img_packed & 0x80 != 0 {
                        let lct = 1usize << ((img_packed & 0x07) + 1);
                        pos += lct * 3;
                    }
                    let min_code_size = bytes[pos];
                    pos += 1;
                    let mut data = Vec::new();
                    while bytes[pos] != 0 {
                        let len = bytes[pos] as usize;
                        data.extend_from_slice(&bytes[pos + 1..pos + 1 + len]);
                        pos += 1 + len;
                    }
                    pos += 1;
                    assert_eq!((w, h), (width, height));
                    delay = pending_delay;
                    frames.push((min_code_size, data));
                }
                0x3B => break,
                other => panic!("unexpected GIF block 0x{other:02X} at {pos}"),
            }
        }
        (width, height, frames, delay, loop_forever)
    }

    fn decode_lzw(min_code_size: u8, data: &[u8]) -> Vec<u8> {
        let clear_code = 1u16 << min_code_size;
        let eoi_code = clear_code + 1;
        let mut code_size = min_code_size + 1;
        let mut next_code = eoi_code + 1;
        let mut dict: Vec<Vec<u8>> = Vec::new();
        let reset_dict = |dict: &mut Vec<Vec<u8>>| {
            dict.clear();
            for i in 0..clear_code {
                dict.push(vec![i as u8]);
            }
            dict.push(Vec::new());
            dict.push(Vec::new());
        };
        reset_dict(&mut dict);
        let mut out = Vec::new();
        let mut bit_pos = 0usize;
        let mut prev: Option<u16> = None;
        loop {
            let mut code = 0u16;
            for i in 0..code_size {
                let byte = data.get(bit_pos / 8).copied().unwrap_or(0);
                let bit = (byte >> (bit_pos % 8)) & 1;
                code |= (bit as u16) << i;
                bit_pos += 1;
            }
            if code == clear_code {
                reset_dict(&mut dict);
                code_size = min_code_size + 1;
                next_code = eoi_code + 1;
                prev = None;
                continue;
            }
            if code == eoi_code {
                break;
            }
            let entry = if (code as usize) < dict.len() {
                dict[code as usize].clone()
            } else if let Some(p) = prev {
                let mut e = dict[p as usize].clone();
                e.push(dict[p as usize][0]);
                e
            } else {
                panic!("invalid LZW code {code}");
            };
            out.extend_from_slice(&entry);
            if let Some(p) = prev
                && next_code < 4096
            {
                let mut new_entry = dict[p as usize].clone();
                new_entry.push(entry[0]);
                dict.push(new_entry);
                next_code += 1;
                if next_code == (1u16 << code_size) && code_size < 12 {
                    code_size += 1;
                }
            }
            prev = Some(code);
        }
        out
    }

    #[test]
    fn encodes_header_dimensions_frames_and_metadata() {
        let frames = vec![frame(4, 3, [255, 0, 0, 255]), frame(4, 3, [0, 0, 255, 255])];
        let bytes = encode_gif(&frames, DEFAULT_GIF_DELAY_MS, true).unwrap();
        let (w, h, parsed, delay, loop_forever) = parse_gif(&bytes);
        assert_eq!((w, h), (4, 3));
        assert_eq!(parsed.len(), 2);
        assert_eq!(delay, 50);
        assert!(loop_forever);
        assert_eq!(bytes.last(), Some(&0x3B));
        assert!(bytes.windows(GIF_COMMENT.len()).any(|w| w == GIF_COMMENT));
    }

    #[test]
    fn lzw_roundtrip_preserves_pixels() {
        let mut rgba = Vec::new();
        for y in 0..8u32 {
            for x in 0..8u32 {
                let color = match (x + y) % 4 {
                    0 => [255, 0, 0, 255],
                    1 => [0, 255, 0, 255],
                    2 => [0, 0, 255, 255],
                    _ => [255, 255, 255, 255],
                };
                rgba.extend_from_slice(&color);
            }
        }
        let frame = GifFrame::new(8, 8, rgba).unwrap();
        let bytes = encode_gif(std::slice::from_ref(&frame), 100, false).unwrap();
        let (_, _, parsed, delay, loop_forever) = parse_gif(&bytes);
        assert_eq!(delay, 10);
        assert!(!loop_forever);
        assert_eq!(parsed.len(), 1);
        let indices = decode_lzw(parsed[0].0, &parsed[0].1);
        assert_eq!(indices.len(), 64);
        let palette_start = 13;
        for (i, &index) in indices.iter().enumerate() {
            let p = palette_start + index as usize * 3;
            let rgb = [bytes[p], bytes[p + 1], bytes[p + 2]];
            let expected = frame.pixel((i % 8) as u32, (i / 8) as u32);
            assert_eq!(rgb, [expected[0], expected[1], expected[2]]);
        }
    }

    #[test]
    fn rejects_invalid_frames() {
        assert!(encode_gif(&[], 500, true).is_err());
        let a = frame(2, 2, [0, 0, 0, 255]);
        let b = frame(3, 2, [0, 0, 0, 255]);
        assert!(encode_gif(&[a, b], 500, true).is_err());
        assert!(GifFrame::new(0, 1, Vec::new()).is_err());
        assert!(GifFrame::new(1, 1, vec![0; 3]).is_err());
        assert!(
            GifSequenceWriter::new(2, 2, 500, true)
                .unwrap()
                .write_frame(&frame(3, 2, [0; 4]))
                .is_err()
        );
    }

    #[test]
    fn sequence_writer_encodes_frames() {
        let mut writer = GifSequenceWriter::new(2, 2, 500, true).unwrap();
        writer.write_frame(&frame(2, 2, [255, 0, 0, 255])).unwrap();
        writer.write_frame(&frame(2, 2, [0, 255, 0, 255])).unwrap();
        assert_eq!(writer.frame_count(), 2);
        let bytes = writer.finish().unwrap();
        let (w, h, parsed, _, _) = parse_gif(&bytes);
        assert_eq!((w, h), (2, 2));
        assert_eq!(parsed.len(), 2);
    }

    #[test]
    fn renders_svg_frames_to_gif() {
        let red = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10" viewBox="0 0 20 10"><rect x="0" y="0" width="20" height="10" fill="#ff0000"/></svg>"##.to_string();
        let blue = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10" viewBox="0 0 20 10"><rect x="0" y="0" width="20" height="10" fill="#0000ff"/></svg>"##.to_string();
        let bytes = render_svg_frames_to_gif(&[red, blue], 1.0, 500, true).unwrap();
        let (w, h, parsed, delay, loop_forever) = parse_gif(&bytes);
        assert_eq!((w, h), (20, 10));
        assert_eq!(parsed.len(), 2);
        assert_eq!(delay, 50);
        assert!(loop_forever);
        let palette_start = 13;
        let first = decode_lzw(parsed[0].0, &parsed[0].1);
        let p = palette_start + first[0] as usize * 3;
        assert_eq!([bytes[p], bytes[p + 1], bytes[p + 2]], [255, 0, 0]);
        let second = decode_lzw(parsed[1].0, &parsed[1].1);
        let p = palette_start + second[0] as usize * 3;
        assert_eq!([bytes[p], bytes[p + 1], bytes[p + 2]], [0, 0, 255]);
    }

    #[test]
    fn writes_gif_file() {
        let dir = std::env::temp_dir().join(format!(
            "digital_rs_gif_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out.gif");
        let frames = vec![frame(3, 2, [10, 20, 30, 255])];
        write_gif(&out, &frames, 500, true).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        let (w, h, parsed, _, _) = parse_gif(&bytes);
        assert_eq!((w, h), (3, 2));
        assert_eq!(parsed.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
