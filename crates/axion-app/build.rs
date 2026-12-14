use std::process::Command;

fn main() {
    // cef-dll-sys copies libcef.so and its resources next to the binary; let the loader find it there.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo::rustc-link-arg-bins=-Wl,-rpath,$ORIGIN");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        // The main thread's stack: Windows gives 1 MiB by default, Linux 8 MiB; the UI's
        // layout and build passes recurse deeper than 1 MiB allows.
        println!("cargo::rustc-link-arg-bins=/STACK:8388608");
        // Application manifest (supported OS versions, DPI awareness, common controls 6).
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".into());
        let manifest = std::path::Path::new(&dir).join("windows").join("axion.exe.manifest");
        println!("cargo::rerun-if-changed={}", manifest.display());
        println!("cargo::rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo::rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
        embed_icon_and_version("axion.exe", "Axion Browser");
    }
    embed_git_describe();
}

/// `AXION_GIT_DESCRIBE`: what `git describe` says about the checkout this binary was built from
/// (shown in Settings > About). Only release tags (`v0.4.1`) count: other tags, such as
/// `pre-macos-rewrite`, must never leak into the version. Without a matching tag it is the short
/// commit hash (`gabc1234`). Empty when built outside a Git checkout (a source tarball, a package
/// build): the About page then shows the version alone.
fn embed_git_describe() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".into());
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .current_dir(&dir)
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            .filter(|text| !text.is_empty())
    };
    let describe = git(&["describe", "--tags", "--match", "v[0-9]*", "--dirty"])
        .or_else(|| {
            let hash = git(&["rev-parse", "--short=7", "HEAD"])?;
            let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some();
            Some(format!("g{hash}{}", if dirty { "-dirty" } else { "" }))
        })
        .unwrap_or_default();
    println!("cargo::rustc-env=AXION_GIT_DESCRIBE={describe}");
    // Rebuild when the checked-out commit changes (works for worktrees, where `.git` is a file).
    for path in ["HEAD", "refs"] {
        if let Ok(out) = Command::new("git").args(["rev-parse", "--git-path", path]).output()
            && out.status.success()
        {
            println!("cargo::rerun-if-changed={}", String::from_utf8_lossy(&out.stdout).trim());
        }
    }
    println!("cargo::rerun-if-changed=build.rs");
}

// The icon and version resource (Windows MSVC targets only; see the shared file).
include!("../../packaging/windows/embed_rc.rs");
