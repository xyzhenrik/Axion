//! A lint over the sources: every icon-only kit button (`ui.button(..).icon(..)` without a
//! `.label(..)`, `toolbar_button`, `media_button`, `round_button`) says on hover what it does
//! (`.tooltip(..)`), unless it is marked `.no_tooltip()`. Reads `axion-app/src` and the kit's
//! controls.

use std::path::{Path, PathBuf};

/// The constructors of icon-only buttons (`button` only with `.icon(..)` and no label).
const CONSTRUCTORS: [&str; 4] = ["button", "toolbar_button", "media_button", "round_button"];

/// The text from `at` to the end of its statement or argument (`;` or `,` at its own depth, or
/// the bracket that closes around it).
fn statement(src: &str, at: usize) -> &str {
    let mut depth = 0i32;
    for (i, c) in src[at..].char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth -= 1;
                if depth < 0 {
                    return &src[at..at + i];
                }
            }
            ';' | ',' if depth == 0 => return &src[at..at + i],
            _ => {}
        }
    }
    &src[at..]
}

/// The name a `let NAME = …` binds when the statement at `at` is one.
fn bound_name(src: &str, at: usize) -> Option<&str> {
    let line_start = src[..at].rfind(['\n', '{', ';']).map_or(0, |i| i + 1);
    let head = src[line_start..at].trim_start();
    let rest = head.strip_prefix("let ")?;
    let rest = rest.strip_prefix("mut ").unwrap_or(rest);
    let (name, _) = rest.split_once('=')?;
    let name = name.trim();
    name.chars().all(|c| c.is_alphanumeric() || c == '_').then_some(name)
}

/// Icon-only buttons without a tooltip in `src` (line numbers, the statement's start).
fn missing(src: &str) -> Vec<(usize, String)> {
    // Code only: tests build buttons of their own.
    let code = src.find("#[cfg(test)]").map_or(src, |i| &src[..i]);
    let mut out = Vec::new();
    for name in CONSTRUCTORS {
        let pattern = format!(".{name}(");
        let mut from = 0;
        while let Some(found) = code[from..].find(&pattern) {
            let at = from + found + 1;
            from = at;
            let line_start = code[..at].rfind('\n').map_or(0, |i| i + 1);
            if code[line_start..at].trim_start().starts_with("//") {
                continue;
            }
            let s = statement(code, at);
            let icon_only = match name {
                "button" => s.contains(".icon(") && !s.contains(".label("),
                _ => !s.contains(".label(") && !s.contains(".text_only()"),
            };
            if !icon_only || s.contains(".tooltip(") || s.contains(".no_tooltip()") {
                continue;
            }
            // `let b = ui.button(..)…;` then `b.tooltip(..)` further on.
            let later = bound_name(code, at).is_some_and(|var| {
                let rest = &code[at + s.len()..];
                let window = &rest[..rest.len().min(1200)];
                window.contains(&format!("{var}.tooltip(")) || window.contains(&format!("{var}.no_tooltip()"))
            });
            if !later {
                let line = code[..at].matches('\n').count() + 1;
                out.push((line, s.lines().next().unwrap_or_default().to_owned()));
            }
        }
    }
    out
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn icon_only_buttons_have_tooltips() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&root.join("src"), &mut files);
    sources(&root.join("../axion-kit/src/controls"), &mut files);
    assert!(files.len() > 20, "the sources were not found");
    let mut problems = Vec::new();
    for file in files {
        let src = std::fs::read_to_string(&file).expect("read a source file");
        for (line, text) in missing(&src) {
            problems.push(format!("{}:{line}: {text}", file.display()));
        }
    }
    assert!(
        problems.is_empty(),
        "icon-only buttons without .tooltip(..) (or .no_tooltip()):\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_lint_sees_buttons() {
    let src = r#"
        ui.button("a").icon(Icon::X).on_click(m);
        ui.button("b").icon(Icon::X).tooltip("B").on_click(m);
        ui.button("c").label("C").icon(Icon::X);
        let d = ui.toolbar_button("d", Icon::X);
        let d = d.tooltip("D");
        ui.media_button("e", Icon::X, size).no_tooltip();
        ui.round_button("f", Icon::X, size).on_click(m);
    "#;
    let found: Vec<usize> = missing(src).into_iter().map(|(line, _)| line).collect();
    assert_eq!(found, vec![2, 8]);
}
