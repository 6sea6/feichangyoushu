//! Keep MinGW linker arguments ASCII while Cargo caches remain inside the project.
//! Rust metadata can canonicalize a mapped drive back to the Chinese project path.
use std::{env, fs, path::PathBuf, process::{Command, ExitCode}};

fn remap(value: &str, root: &str, alias: &str) -> String {
    value
        .replace(&root.replace('\\', "\\\\"), &alias.replace('\\', "\\\\"))
        .replace(root, alias)
        .replace(&root.replace('\\', "/"), &alias.replace('\\', "/"))
}

fn run() -> Result<i32, Box<dyn std::error::Error>> {
    let root = env::var("MATH_BANK_LINK_ROOT")?;
    let alias = env::var("MATH_BANK_LINK_ALIAS")?;
    let linker = env::var("MATH_BANK_GNU_LINKER")?;
    let mut arguments = Vec::new();
    let mut temporary = Vec::<PathBuf>::new();
    let result = (|| {
        for argument in env::args().skip(1) {
            let response = argument.strip_prefix('@').map(|path| ("@", path))
                .or_else(|| argument.strip_prefix("-Wl,@").map(|path| ("-Wl,@", path)));
            if let Some((prefix, path)) = response {
                let contents = fs::read_to_string(path)?;
                let target = PathBuf::from(format!("{alias}\\.build\\gnu-link-{}-{}.rsp", std::process::id(), temporary.len()));
                fs::write(&target, remap(&contents, &root, &alias))?;
                arguments.push(format!("{prefix}{}", target.display()));
                temporary.push(target);
            } else {
                arguments.push(remap(&argument, &root, &alias));
            }
        }
        Ok(Command::new(linker).args(arguments).status()?.code().unwrap_or(1))
    })();
    for path in temporary { let _ = fs::remove_file(path); }
    result
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code as u8),
        Err(error) => { eprintln!("MinGW development linker: {error}"); ExitCode::FAILURE }
    }
}
