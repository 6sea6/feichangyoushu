//! Render read-only SVG sources with the application's own SVG parser.
use std::path::PathBuf;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).map(PathBuf::from).collect::<Vec<_>>();
    if args.len() < 2 || args.iter().any(|p| !p.is_absolute()) {
        return Err("Expected absolute source-list JSON, output directory, optional fonts".into());
    }
    let paths: Vec<PathBuf> = serde_json::from_slice(&std::fs::read(&args[0])?)?;
    let fonts = args[2..].iter().map(std::fs::read).collect::<Result<Vec<_>, _>>()?;
    std::fs::create_dir_all(&args[1])?;
    for path in paths {
        if !path.is_absolute() { return Err("Source path must be absolute".into()); }
        let target = args[1].join(path.file_stem().ok_or("Missing name")?).with_extension("png");
        if target.exists() { return Err("Preview target already exists".into()); }
        let png = math_bank_render::svg_to_png(&std::fs::read(path)?, &fonts)?;
        std::fs::write(&target, png)?;
        println!("{}", target.display());
    }
    Ok(())
}
