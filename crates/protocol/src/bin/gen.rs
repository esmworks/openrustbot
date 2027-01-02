//! Writes the JSON schema and the generated Swift and Kotlin types into the repository. With `--check` it writes
//! nothing and fails when one of the files is out of date.

use std::path::{Path, PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let check = std::env::args().any(|a| a == "--check");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let schema = protocol::schema();
    let mut stale = false;
    let mut put = |path: PathBuf, text: String| -> std::io::Result<()> {
        if std::fs::read_to_string(&path).unwrap_or_default() == text {
            return Ok(());
        }
        if check {
            eprintln!("out of date: {}", path.display());
            stale = true;
        } else {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&path, text)?;
            println!("wrote {}", path.display());
        }
        Ok(())
    };
    put(root.join("crates/protocol/schema.json"), serde_json::to_string_pretty(&schema)? + "\n")?;
    put(root.join("apps/ios/OrbKit/Sources/OrbKit/Protocol.swift"), protocol::swift::swift(&schema)?)?;
    put(root.join("apps/android/kit/src/main/kotlin/com/openrustbot/kit/Protocol.kt"), protocol::kotlin::kotlin(&schema)?)?;
    if stale {
        std::process::exit(1);
    }
    Ok(())
}
