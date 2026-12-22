use std::path::Path;

const KEYS: [&str; 2] = ["FVM_GOOGLE_CLIENT_ID", "FVM_GOOGLE_CLIENT_SECRET"];

fn main() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.env");
    println!("cargo::rerun-if-changed={}", path.display());
    let entries = match dotenvy::from_path_iter(&path) {
        Ok(entries) => entries,
        Err(dotenvy::Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
            println!(
                "cargo::error=.env is missing at the repository root. Create it with {} and {} for \
                 the built-in Google OAuth client, or leave it empty to build without one.",
                KEYS[0], KEYS[1]
            );
            return;
        }
        Err(error) => {
            println!("cargo::error=.env cannot be read: {error}");
            return;
        }
    };
    let mut values: [Option<String>; 2] = [None, None];
    for entry in entries {
        let (key, value) = match entry {
            Ok(entry) => entry,
            Err(dotenvy::Error::LineParse(..)) => {
                println!("cargo::error=.env has a line that is not in the form KEY=value.");
                return;
            }
            Err(error) => {
                println!("cargo::error=.env cannot be read: {error}");
                return;
            }
        };
        if let Some(index) = KEYS.iter().position(|&name| name == key) {
            values[index] = Some(value);
        }
    }
    match values {
        [None, None] => {
            println!(
                "cargo::warning=.env has neither {} nor {}; building without a built-in Google \
                 OAuth client.",
                KEYS[0], KEYS[1]
            );
            for key in KEYS {
                println!("cargo::rustc-env={key}=");
            }
        }
        [Some(id), Some(secret)] if !id.is_empty() && !secret.is_empty() => {
            println!("cargo::rustc-env={}={id}", KEYS[0]);
            println!("cargo::rustc-env={}={secret}", KEYS[1]);
        }
        _ => println!(
            "cargo::error=.env must hold both {} and {} with values, or neither.",
            KEYS[0], KEYS[1]
        ),
    }
}
