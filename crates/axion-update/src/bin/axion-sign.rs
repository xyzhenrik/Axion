//! `axion-sign`: signs and checks release files (ed25519). Used by `tools/package.sh`.
//!
//! ```text
//! axion-sign sign   [--key FILE] FILE [--out FILE]   # writes FILE.sig (hex), key: $AXION_SIGNING_KEY
//! axion-sign public [--key FILE]                     # prints the public key to pin in the binary
//! axion-sign verify --public HEX FILE [SIG]          # checks FILE against FILE.sig
//! ```
//!
//! The key file holds the 32-byte seed as 64 hex characters (for example
//! `head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n' > release.key`). It stays outside the
//! repository; this tool never creates one.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use axion_update::signature::{Verification, public_key_hex, sign, signing_key_from_hex};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("axion-sign: {message}");
            ExitCode::FAILURE
        }
    }
}

fn option(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

/// The arguments that are not options or their values.
fn positional(args: &[String]) -> Vec<&String> {
    let mut out = Vec::new();
    let mut skip = false;
    for arg in args {
        if skip {
            skip = false;
        } else if arg.starts_with("--") {
            skip = true;
        } else {
            out.push(arg);
        }
    }
    out
}

fn key(args: &[String]) -> Result<ed25519_dalek::SigningKey, String> {
    let path = option(args, "--key")
        .or_else(|| std::env::var("AXION_SIGNING_KEY").ok().filter(|v| !v.is_empty()))
        .ok_or("no signing key: pass --key FILE or set AXION_SIGNING_KEY to the key file's path")?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("reading {path}: {e}"))?;
    signing_key_from_hex(&text).map_err(|e| e.to_string())
}

fn sig_path(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".sig");
    PathBuf::from(name)
}

fn run(args: &[String]) -> Result<(), String> {
    let Some((command, rest)) = args.split_first() else {
        return Err("usage: axion-sign sign|public|verify (see the source's header)".into());
    };
    match command.as_str() {
        "public" => {
            println!("{}", public_key_hex(&key(rest)?));
            Ok(())
        }
        "sign" => {
            let file = positional(rest).first().map(PathBuf::from).ok_or("sign: which file?")?;
            let message = std::fs::read(&file).map_err(|e| format!("reading {}: {e}", file.display()))?;
            let signature = sign(&key(rest)?, &message);
            let out = option(rest, "--out").map(PathBuf::from).unwrap_or_else(|| sig_path(&file));
            std::fs::write(&out, format!("{signature}\n"))
                .map_err(|e| format!("writing {}: {e}", out.display()))?;
            eprintln!("axion-sign: wrote {}", out.display());
            Ok(())
        }
        "verify" => {
            let public = option(rest, "--public").ok_or("verify: --public HEX is required")?;
            let files = positional(rest);
            let file = PathBuf::from(files.first().ok_or("verify: which file?")?);
            let signature_file = files.get(1).map(PathBuf::from).unwrap_or_else(|| sig_path(&file));
            let message = std::fs::read(&file).map_err(|e| format!("reading {}: {e}", file.display()))?;
            let signature = std::fs::read_to_string(&signature_file)
                .map_err(|e| format!("reading {}: {e}", signature_file.display()))?;
            Verification::with_keys(true, true, &[&public])
                .and_then(|v| v.verify(&message, &signature))
                .map_err(|e| e.to_string())?;
            eprintln!("axion-sign: signature is valid");
            Ok(())
        }
        other => Err(format!("unknown command {other:?}")),
    }
}
