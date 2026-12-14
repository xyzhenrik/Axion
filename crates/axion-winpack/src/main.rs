//! `axion-winpack`: a packaging step for Windows that runs on the build host (any OS).
//!
//! ```text
//! axion-winpack bootstrap --bootstrap bootstrap.exe --resources axion.exe --out OUT.exe [--stack BYTES]
//! ```
//!
//! CEF's `bootstrap.exe` sets up the Chromium sandbox and then loads the client DLL named like
//! itself (see the `axion-winmain` crate), so the package ships it as `axion.exe`. This makes it
//! look and behave like Axion: the icon, version information and application manifest are taken
//! from the `--resources` file (the `axion.exe` cargo builds, which embeds them; the manifest
//! declares the supported Windows versions, per-monitor DPI awareness and long paths); the
//! bootstrap's own other resources (its error dialog and strings) stay. The main thread's stack reserve is
//! raised to `--stack` bytes (default 8 MiB, what the `axion` binary links with: Windows' 1 MiB
//! is too little for the UI's layout passes, which run on the main thread). The PE checksum is
//! recomputed. The bootstrap is unsigned, so editing it breaks no signature; signing comes after.

use std::path::PathBuf;
use std::process::ExitCode;

use editpe::{Image, ResourceDirectory, ResourceEntryName};

/// `RT_ICON`, `RT_GROUP_ICON`, `RT_VERSION`, `RT_MANIFEST`: the resources taken from
/// `--resources`.
const TAKEN: [u32; 4] = [3, 14, 16, 24];
/// The `axion` binary's `/STACK`.
const DEFAULT_STACK: u64 = 8 * 1024 * 1024;

type Error = Box<dyn std::error::Error>;

struct Args {
    bootstrap: PathBuf,
    resources: PathBuf,
    out: PathBuf,
    stack: u64,
}

fn parse_args(args: &[String]) -> Result<Args, Error> {
    let mut iter = args.iter();
    if iter.next().map(String::as_str) != Some("bootstrap") {
        return Err(
            "usage: axion-winpack bootstrap --bootstrap EXE --resources EXE --out EXE [--stack BYTES]".into(),
        );
    }
    let (mut bootstrap, mut resources, mut out, mut stack) = (None, None, None, DEFAULT_STACK);
    while let Some(flag) = iter.next() {
        let value = iter.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--bootstrap" => bootstrap = Some(PathBuf::from(value)),
            "--resources" => resources = Some(PathBuf::from(value)),
            "--out" => out = Some(PathBuf::from(value)),
            "--stack" => stack = value.parse().map_err(|e| format!("--stack {value}: {e}"))?,
            other => return Err(format!("unknown option {other}").into()),
        }
    }
    Ok(Args {
        bootstrap: bootstrap.ok_or("--bootstrap is missing")?,
        resources: resources.ok_or("--resources is missing")?,
        out: out.ok_or("--out is missing")?,
        stack,
    })
}

/// The bootstrap with the resources of `source` in `TAKEN` and the given stack reserve.
fn pack(bootstrap: &[u8], source: &[u8], stack: u64) -> Result<Vec<u8>, Error> {
    let mut image = Image::parse(bootstrap)?;
    let source = Image::parse(source)?;
    let from = source.resource_directory().ok_or("the resource file has no resources")?;
    let mut resources: ResourceDirectory = image.resource_directory().cloned().unwrap_or_default();
    for kind in TAKEN {
        let name = ResourceEntryName::ID(kind);
        let entry = from
            .root()
            .get(&name)
            .ok_or_else(|| format!("the resource file has no resource of type {kind}"))?;
        resources.root_mut().insert(name, entry.clone());
    }
    image.set_resource_directory(resources)?;
    let mut bytes = Vec::new();
    image.write_writer(&mut bytes)?;
    set_stack_reserve(&mut bytes, stack)?;
    set_checksum(&mut bytes)?;
    Ok(bytes)
}

fn read_u16(bytes: &[u8], at: usize) -> Result<u16, Error> {
    let b = bytes.get(at..at + 2).ok_or("truncated PE file")?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}

fn read_u32(bytes: &[u8], at: usize) -> Result<u32, Error> {
    let b = bytes.get(at..at + 4).ok_or("truncated PE file")?;
    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// The offset of the optional header (PE32+ only, the bootstrap is x64).
fn optional_header(bytes: &[u8]) -> Result<usize, Error> {
    let pe = read_u32(bytes, 0x3c)? as usize;
    if bytes.get(pe..pe + 4) != Some(b"PE\0\0") {
        return Err("not a PE file".into());
    }
    let optional = pe + 4 + 20;
    if read_u16(bytes, optional)? != 0x20b {
        return Err("not a PE32+ (64-bit) file".into());
    }
    Ok(optional)
}

/// `SizeOfStackReserve` (PE32+: offset 72 of the optional header).
fn set_stack_reserve(bytes: &mut [u8], stack: u64) -> Result<(), Error> {
    let at = optional_header(bytes)? + 72;
    bytes.get_mut(at..at + 8).ok_or("truncated PE file")?.copy_from_slice(&stack.to_le_bytes());
    Ok(())
}

/// The PE checksum (`CheckSumMappedFile`'s algorithm: 16-bit one's complement sum of the file
/// with the checksum field counted as zero, plus the file length).
fn set_checksum(bytes: &mut [u8]) -> Result<(), Error> {
    let at = optional_header(bytes)? + 64;
    bytes.get_mut(at..at + 4).ok_or("truncated PE file")?.copy_from_slice(&[0; 4]);
    let mut sum: u64 = 0;
    for chunk in bytes.chunks(2) {
        let word = u64::from(chunk[0]) | u64::from(chunk.get(1).copied().unwrap_or(0)) << 8;
        sum += word;
        sum = (sum & 0xffff) + (sum >> 16);
    }
    sum = (sum & 0xffff) + (sum >> 16);
    let checksum = u32::try_from(sum).map_err(|_| "checksum overflow")?.wrapping_add(bytes.len() as u32);
    bytes[at..at + 4].copy_from_slice(&checksum.to_le_bytes());
    Ok(())
}

fn run(args: &[String]) -> Result<(), Error> {
    let args = parse_args(args)?;
    let bootstrap =
        std::fs::read(&args.bootstrap).map_err(|e| format!("{}: {e}", args.bootstrap.display()))?;
    let source = std::fs::read(&args.resources).map_err(|e| format!("{}: {e}", args.resources.display()))?;
    let packed = pack(&bootstrap, &source, args.stack)?;
    std::fs::write(&args.out, packed).map_err(|e| format!("{}: {e}", args.out.display()))?;
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            // A command line tool: its errors go to stderr.
            #[allow(clippy::print_stderr)]
            {
                eprintln!("axion-winpack: {e}");
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The CEF Windows distribution's bootstrap, when it was downloaded.
    fn cef_bootstrap() -> Option<Vec<u8>> {
        let cef = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/cef");
        let version = std::fs::read_dir(&cef).ok()?.filter_map(Result::ok).find_map(|e| {
            let path = e.path().join("cef_windows_x86_64/bootstrap.exe");
            path.is_file().then_some(path)
        })?;
        std::fs::read(version).ok()
    }

    #[test]
    fn the_bootstrap_gets_the_resources_and_the_stack() {
        let Some(bootstrap) = cef_bootstrap() else {
            return; // no CEF Windows distribution here
        };
        // The bootstrap itself as the resource source: the round trip must keep a valid file.
        let packed = pack(&bootstrap, &bootstrap, DEFAULT_STACK).expect("packs");
        let image = Image::parse(packed.as_slice()).expect("still a PE file");
        let resources = image.resource_directory().expect("resources");
        let manifest = resources.get_manifest().expect("manifest");
        assert!(manifest.is_some_and(|m| m.contains("supportedOS")));
        for kind in TAKEN {
            assert!(resources.root().get(ResourceEntryName::ID(kind)).is_some(), "type {kind}");
        }
        let optional = optional_header(&packed).expect("header");
        assert_eq!(packed[optional + 72..optional + 80], DEFAULT_STACK.to_le_bytes());
        // The dialog and strings of the bootstrap stay.
        assert!(resources.root().get(ResourceEntryName::ID(5)).is_some());
        assert!(resources.root().get(ResourceEntryName::ID(6)).is_some());
    }

    #[test]
    fn the_command_line_is_read() {
        let args: Vec<String> = "bootstrap --bootstrap b.exe --resources a.exe --out o.exe --stack 4096"
            .split(' ')
            .map(String::from)
            .collect();
        let parsed = parse_args(&args).expect("parses");
        assert_eq!(parsed.stack, 4096);
        assert_eq!(parsed.out, PathBuf::from("o.exe"));
        assert!(parse_args(&args[..3]).is_err());
    }
}
