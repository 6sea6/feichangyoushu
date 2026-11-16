//! Generates a multi-resolution Windows `.ico` from `icon.svg`.

use resvg::{tiny_skia, usvg};
use std::{fs, path::PathBuf};

const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

fn encode_dib_frame(pixmap: &tiny_skia::Pixmap, size: u32) -> Vec<u8> {
    let width = size as usize;
    let xor_len = width * width * 4;
    let and_stride = ((width + 31) / 32) * 4;
    let and_len = and_stride * width;

    let mut frame = Vec::with_capacity(40 + xor_len + and_len);
    // BITMAPINFOHEADER (40 bytes)
    frame.extend_from_slice(&40_u32.to_le_bytes());
    frame.extend_from_slice(&(size as i32).to_le_bytes());
    frame.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    frame.extend_from_slice(&1_u16.to_le_bytes());
    frame.extend_from_slice(&32_u16.to_le_bytes());
    frame.extend_from_slice(&0_u32.to_le_bytes());
    frame.extend_from_slice(&((xor_len + and_len) as u32).to_le_bytes());
    frame.extend_from_slice(&0_i32.to_le_bytes());
    frame.extend_from_slice(&0_i32.to_le_bytes());
    frame.extend_from_slice(&0_u32.to_le_bytes());
    frame.extend_from_slice(&0_u32.to_le_bytes());

    let pixels = pixmap.pixels();
    for y in (0..width).rev() {
        for x in 0..width {
            let rgba = pixels[y * width + x].demultiply();
            frame.push(rgba.blue());
            frame.push(rgba.green());
            frame.push(rgba.red());
            frame.push(rgba.alpha());
        }
    }

    for y in (0..width).rev() {
        let row_start = frame.len();
        frame.resize(row_start + and_stride, 0);
        for x in 0..width {
            if pixels[y * width + x].alpha() == 0 {
                frame[row_start + (x / 8)] |= 1 << (7 - (x % 8));
            }
        }
    }

    frame
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let directory = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("explicit icon directory required")?;
    let svg = fs::read(directory.join("icon.svg"))?;
    let tree = usvg::Tree::from_data(&svg, &usvg::Options::default())?;
    let src_size = tree.size();

    let mut frames = Vec::with_capacity(SIZES.len());
    for &size in &SIZES {
        let mut pixmap =
            tiny_skia::Pixmap::new(size, size).ok_or("failed to allocate icon pixmap")?;
        let transform = tiny_skia::Transform::from_scale(
            size as f32 / src_size.width(),
            size as f32 / src_size.height(),
        );
        resvg::render(&tree, transform, &mut pixmap.as_mut());
        let payload = if size >= 256 {
            pixmap.encode_png()?
        } else {
            encode_dib_frame(&pixmap, size)
        };
        frames.push((size, payload));
    }

    let mut icon = Vec::new();
    icon.extend_from_slice(&[0, 0, 1, 0]);
    icon.extend_from_slice(&(frames.len() as u16).to_le_bytes());

    let mut offset = 6 + frames.len() * 16;
    for (size, payload) in &frames {
        let dim = if *size >= 256 { 0_u8 } else { *size as u8 };
        icon.push(dim);
        icon.push(dim);
        icon.push(0);
        icon.push(0);
        icon.extend_from_slice(&1_u16.to_le_bytes());
        icon.extend_from_slice(&32_u16.to_le_bytes());
        icon.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        icon.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += payload.len();
    }
    for (_, payload) in frames {
        icon.extend_from_slice(&payload);
    }

    fs::write(directory.join("icon.ico"), icon)?;
    Ok(())
}
