//! Workspace lint (docs/swiftui-layer.md 3.7): UI code gets its animations from named tokens
//! (`axion_ui::Anim`, config `motion.curves.*`), never from an inline `Spring::` / `Animation::`
//! constructor. The scan is switched on per crate as its call sites are migrated; `axion-motion`
//! and `axion-liquid` define springs and are never scanned.

use std::fs;
use std::path::{Path, PathBuf};

/// Crates whose non-test sources must be free of inline animation literals.
const ENFORCED: &[&str] = &["axion-ui"];

/// Files that may construct animations: the one place tokens become `Animation`s.
const ALLOWED: &[&str] = &["axion-ui/src/motion.rs"];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The non-test part of a source file: everything before its first `#[cfg(test)]`.
fn production_code(source: &str) -> &str {
    source.split("#[cfg(test)]").next().unwrap_or(source)
}

fn is_test_file(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n == "tests.rs" || n.ends_with("_tests.rs"))
}

#[test]
fn no_inline_animation_literals() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut violations = Vec::new();
    let mut scanned = 0;
    for name in ENFORCED {
        let mut files = Vec::new();
        rust_files(&crates.join(name).join("src"), &mut files);
        for file in files {
            let relative = file.strip_prefix(&crates).unwrap_or(&file).to_string_lossy().replace('\\', "/");
            if is_test_file(&file) || ALLOWED.contains(&relative.as_str()) {
                continue;
            }
            let Ok(source) = fs::read_to_string(&file) else { continue };
            scanned += 1;
            for line in axion_motion::lint::inline_animation_literals(production_code(&source)) {
                violations.push(format!("{relative}:{line}"));
            }
        }
    }
    assert!(scanned > 10, "the scan found the sources ({scanned})");
    assert!(
        violations.is_empty(),
        "inline Spring::/Animation:: literals (use a named `Anim` token / motion.curves.*): {violations:#?}"
    );
}

#[test]
fn the_scan_would_catch_a_literal() {
    let source = "fn f() {\n    let s = KitSpring::new(0.15, 0.0);\n}\n#[cfg(test)]\nmod t { fn g() { Spring::new(1.0, 0.0); } }\n";
    assert_eq!(axion_motion::lint::inline_animation_literals(production_code(source)), vec![2]);
}
