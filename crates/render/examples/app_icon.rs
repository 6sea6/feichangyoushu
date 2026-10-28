use std::{fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let directory = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("explicit icon directory required")?;
    let png = math_bank_render::svg_to_png(&fs::read(directory.join("icon.svg"))?, &[])?;
    let mut icon = vec![0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0];
    icon.extend_from_slice(&(png.len() as u32).to_le_bytes());
    icon.extend_from_slice(&22_u32.to_le_bytes());
    icon.extend_from_slice(&png);
    fs::write(directory.join("icon.ico"), icon)?;
    Ok(())
}
