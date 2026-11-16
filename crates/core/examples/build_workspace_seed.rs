//! Builds a compact workspace seed archive for bundling into installers.

use math_bank_core::{Workspace, WorkspaceConfig};
use std::path::PathBuf;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().skip(1).map(PathBuf::from).collect::<Vec<_>>();
    if args.len() != 2 || args.iter().any(|path| !path.is_absolute()) {
        return Err("Expected <absolute-workspace-dir> <absolute-new-seed-zip>".into());
    }
    let workspace = Workspace::open(WorkspaceConfig::new(&args[0])?)?;
    let summary = workspace.build_seed_archive(&args[1])?;
    println!("{}", serde_json::to_string_pretty(&summary)?);
    Ok(())
}
