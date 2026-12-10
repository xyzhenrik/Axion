//! Generates `src/generated.rs` from `icons.txt`, `custom.txt` and the vendored `svg/` files.
//! Our own "hero" glyphs (`@Name` blocks in custom.txt) are expanded to filled outlines here, in
//! the same 256-unit box and three weights as Phosphor's.
//!
//! `cargo run -p axion-icons --bin gen-icons` writes the file; `--check` only compares and
//! exits non-zero when the checked-in file is stale. Any missing slug, missing weight file or
//! unexpected SVG shape aborts with a message: nothing is guessed.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use kurbo::{Affine, BezPath, Circle, PathEl, RoundedRect, Shape as _, Stroke, StrokeOpts};

const WEIGHTS: [(&str, &str); 3] = [("Regular", ""), ("Bold", "-bold"), ("Fill", "-fill")];

/// Stroke width of a hero glyph per weight (as in `WEIGHTS`), in its 24-unit box. The fill
/// weight strokes a little heavier than regular so open parts match the solid ones.
const HERO_WIDTHS: [f64; 3] = [1.7, 2.35, 1.9];
/// The weights' letters in custom.txt, as in `WEIGHTS`.
const HERO_LETTERS: [char; 3] = ['r', 'b', 'f'];
/// Hero box (24) to Phosphor box (256).
const HERO_SCALE: f64 = 256.0 / 24.0;
/// Curve tolerance of the stroked outlines, in the 24-unit box.
const TOLERANCE: f64 = 0.01;

fn main() -> ExitCode {
    let check = std::env::args().any(|a| a == "--check");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let generated = match generate(&root) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("gen-icons: {e}");
            return ExitCode::FAILURE;
        }
    };
    let target = root.join("src/generated.rs");
    if check {
        if std::fs::read_to_string(&target).ok().as_deref() == Some(generated.as_str()) {
            return ExitCode::SUCCESS;
        }
        eprintln!(
            "gen-icons: src/generated.rs is out of date; run `cargo run -p axion-icons --bin gen-icons`"
        );
        return ExitCode::FAILURE;
    }
    if let Err(e) = std::fs::write(&target, generated) {
        eprintln!("gen-icons: cannot write {}: {e}", target.display());
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

struct Glyph {
    slug: String,
    variant: String,
    /// (d, even_odd) per weight.
    paths: Vec<(String, bool)>,
}

struct Custom {
    variant: String,
    kind: String,
    param: String,
    d: String,
}

/// One line of a hero glyph.
struct Part {
    weights: String,
    op: String,
    shape: String,
}

fn generate(root: &Path) -> Result<String, String> {
    let manifest = read(&root.join("icons.txt"))?;
    let mut slugs: Vec<&str> =
        manifest.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    slugs.sort_unstable();
    if let Some(w) = slugs.windows(2).find(|w| w[0] == w[1]) {
        return Err(format!("icons.txt lists `{}` twice", w[0]));
    }

    let mut glyphs = Vec::new();
    for slug in slugs {
        if !slug.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            return Err(format!("`{slug}` is not a Phosphor slug"));
        }
        let mut paths = Vec::new();
        for (weight, suffix) in WEIGHTS {
            let file = root.join("svg").join(weight.to_lowercase()).join(format!("{slug}{suffix}.svg"));
            if !file.is_file() {
                return Err(format!(
                    "icon `{slug}` has no {weight} file {}: wrong slug, or run tools/vendor-icons.sh",
                    file.display()
                ));
            }
            paths.push(parse_svg(&read(&file)?).map_err(|e| format!("{}: {e}", file.display()))?);
        }
        glyphs.push(Glyph { slug: slug.to_owned(), variant: pascal(slug), paths });
    }

    let mut customs = Vec::new();
    let mut heroes: Vec<(String, Vec<Part>)> = Vec::new();
    for line in read(&root.join("custom.txt"))?.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('@') {
            heroes.push((name.into(), Vec::new()));
            continue;
        }
        if let Some((_, parts)) = heroes.last_mut() {
            let mut fields = line.splitn(3, ' ');
            let (Some(weights), Some(op), Some(shape)) = (fields.next(), fields.next(), fields.next()) else {
                return Err(format!("custom.txt: cannot parse `{line}`"));
            };
            if !weights.chars().all(|c| HERO_LETTERS.contains(&c)) {
                return Err(format!("custom.txt: unknown weight in `{line}`"));
            }
            parts.push(Part { weights: weights.into(), op: op.into(), shape: shape.into() });
            continue;
        }
        let mut parts = line.splitn(4, ' ');
        let (Some(variant), Some(kind), Some(param), Some(d)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(format!("custom.txt: cannot parse `{line}`"));
        };
        if !matches!(kind, "stroke" | "solid") || param.parse::<f32>().is_err() {
            return Err(format!("custom.txt: bad kind or number in `{line}`"));
        }
        customs.push(Custom { variant: variant.into(), kind: kind.into(), param: param.into(), d: d.into() });
    }

    let first_hero = glyphs.len();
    for (name, parts) in heroes {
        let mut paths = Vec::new();
        for weight in 0..WEIGHTS.len() {
            let d = outline(&parts, weight).map_err(|e| format!("custom.txt, @{name}: {e}"))?;
            paths.push((d, false));
        }
        glyphs.push(Glyph { slug: kebab(&name), variant: name, paths });
    }

    let mut all: Vec<(&str, String, &str)> = Vec::new();
    for (i, g) in glyphs.iter().enumerate() {
        all.push((&g.variant, g.slug.clone(), if i < first_hero { "phosphor" } else { "hero" }));
    }
    for c in &customs {
        all.push((&c.variant, kebab(&c.variant), "custom"));
    }
    for (i, a) in all.iter().enumerate() {
        if all[..i].iter().any(|b| b.0 == a.0 || b.1 == a.1) {
            return Err(format!("duplicate icon `{}`", a.0));
        }
    }

    let mut out = String::new();
    out.push_str(
        "// @generated by `cargo run -p axion-icons --bin gen-icons` from icons.txt, custom.txt and svg/.\n",
    );
    out.push_str("// Do not edit; run the generator instead.\n\n");
    out.push_str("use crate::{GlyphPath, Weight};\n\n");
    out.push_str("/// How a glyph is drawn. `Stroke` and `Solid` are in a 24-unit box.\n");
    out.push_str("#[derive(Clone, Copy, Debug, PartialEq)]\npub enum Shape {\n");
    out.push_str("    /// An outline in Phosphor\'s 256-unit box (Phosphor icons and our hero glyphs), filled.\n    Fill(GlyphPath),\n");
    out.push_str("    /// Stroked this many units wide with round caps.\n    Stroke { d: &'static str, width: f32 },\n");
    out.push_str("    /// Filled, then rounded by a stroke this many units wide around it.\n    Solid { d: &'static str, rounding: f32 },\n}\n\n");
    out.push_str("#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]\n#[non_exhaustive]\npub enum Icon {\n");
    for (variant, ..) in &all {
        writeln!(out, "    {variant},").ok();
    }
    out.push_str("}\n\nimpl Icon {\n    pub const ALL: &'static [Icon] = &[\n");
    for (variant, ..) in &all {
        writeln!(out, "        Icon::{variant},").ok();
    }
    out.push_str(
        "    ];\n\n    /// The Phosphor slug (`caret-left`), or a kebab-cased name for a custom glyph.\n",
    );
    out.push_str("    pub const fn slug(self) -> &'static str {\n        match self {\n");
    for (variant, slug, _) in &all {
        writeln!(out, "            Icon::{variant} => \"{slug}\",").ok();
    }
    out.push_str("        }\n    }\n\n    /// Whether this is a Phosphor icon, not one of our own glyphs.\n");
    out.push_str("    pub const fn is_phosphor(self) -> bool {\n        !matches!(self");
    let own: Vec<&str> = all.iter().filter(|a| a.2 != "phosphor").map(|a| a.0).collect();
    for (i, variant) in own.iter().enumerate() {
        out.push_str(if i == 0 { ", " } else { " | " });
        write!(out, "Icon::{variant}").ok();
    }
    if own.is_empty() {
        out.push_str(", _");
    }
    out.push_str(")\n    }\n\n    pub fn from_slug(slug: &str) -> Option<Icon> {\n        Icon::ALL.iter().copied().find(|i| i.slug() == slug)\n    }\n\n");
    out.push_str(
        "    /// The drawing for a weight (the window-button glyphs have one look whatever the weight).\n",
    );
    out.push_str("    pub const fn shape(self, weight: Weight) -> Shape {\n        match (self, weight) {\n");
    for g in &glyphs {
        for ((w, _), (d, even_odd)) in WEIGHTS.iter().zip(&g.paths) {
            writeln!(
                out,
                "            (Icon::{}, Weight::{w}) => Shape::Fill(GlyphPath {{ d: {d:?}, even_odd: {even_odd} }}),",
                g.variant
            )
            .ok();
        }
    }
    for c in &customs {
        let v = &c.variant;
        match c.kind.as_str() {
            "stroke" => writeln!(
                out,
                "            (Icon::{v}, _) => Shape::Stroke {{ d: {:?}, width: {} }},",
                c.d,
                f(&c.param)
            ),
            _ => writeln!(
                out,
                "            (Icon::{v}, _) => Shape::Solid {{ d: {:?}, rounding: {} }},",
                c.d,
                f(&c.param)
            ),
        }
        .ok();
    }
    out.push_str("        }\n    }\n}\n");
    Ok(out)
}

/// The filled outline (non-zero rule, 256-unit box) of a hero glyph in one weight: ink winds
/// positively and knockouts negatively.
fn outline(parts: &[Part], weight: usize) -> Result<String, String> {
    // A glyph without its own fill drawing uses the bold one.
    let weight = if weight == 2 && !parts.iter().any(|p| p.weights.contains('f')) { 1 } else { weight };
    let mut out = BezPath::new();
    for part in parts.iter().filter(|p| p.weights.contains(HERO_LETTERS[weight])) {
        let shape = shape(&part.shape)?;
        let (op, width) = match part.op.split_once('=') {
            Some((op, w)) => (op, w.parse::<f64>().map_err(|e| format!("width `{w}`: {e}"))?),
            None => (part.op.as_str(), HERO_WIDTHS[weight]),
        };
        let (stroked, ink) = match op {
            "line" => (true, true),
            "cutline" => (true, false),
            "fill" => (false, true),
            "cut" => (false, false),
            _ => return Err(format!("unknown op `{op}`")),
        };
        // Each subpath is outlined and wound on its own, so crossing strokes unite.
        for sub in subpaths(&shape) {
            let sub = if stroked {
                kurbo::stroke(sub.iter(), &Stroke::new(width), &StrokeOpts::default(), TOLERANCE)
            } else {
                sub
            };
            out.extend(oriented(sub, ink));
        }
    }
    if out.elements().is_empty() {
        return Err(format!("no drawing for {}", WEIGHTS[weight].0));
    }
    out.apply_affine(Affine::scale(HERO_SCALE));
    Ok(svg(&out))
}

fn shape(text: &str) -> Result<BezPath, String> {
    let numbers = |rest: &str| -> Result<Vec<f64>, String> {
        rest.split_whitespace().map(|n| n.parse().map_err(|e| format!("`{n}`: {e}"))).collect()
    };
    if let Some(rest) = text.strip_prefix("rect ") {
        let &[x, y, w, h, r] = numbers(rest)?.as_slice() else {
            return Err(format!("`{text}` needs X Y W H R"));
        };
        Ok(RoundedRect::new(x, y, x + w, y + h, r).to_path(TOLERANCE))
    } else if let Some(rest) = text.strip_prefix("circle ") {
        let &[x, y, r] = numbers(rest)?.as_slice() else {
            return Err(format!("`{text}` needs X Y R"));
        };
        Ok(Circle::new((x, y), r).to_path(TOLERANCE))
    } else {
        BezPath::from_svg(text).map_err(|e| format!("`{text}`: {e}"))
    }
}

fn subpaths(path: &BezPath) -> Vec<BezPath> {
    let mut out: Vec<BezPath> = Vec::new();
    for &el in path.elements() {
        match out.last_mut() {
            Some(last) if !matches!(el, PathEl::MoveTo(_)) => last.push(el),
            _ => out.push(std::iter::once(el).collect()),
        }
    }
    out
}

/// The path wound so its signed area is positive (ink) or negative (knockout).
fn oriented(path: BezPath, ink: bool) -> BezPath {
    if (path.area() > 0.0) == ink { path } else { path.reverse_subpaths() }
}

/// Compact SVG path data with two decimals.
fn svg(path: &BezPath) -> String {
    let n = |v: f64| {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    };
    let p = |q: kurbo::Point| format!("{} {}", n(q.x), n(q.y));
    let mut d = String::new();
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(a) => write!(d, "M{}", p(a)),
            PathEl::LineTo(a) => write!(d, "L{}", p(a)),
            PathEl::QuadTo(a, b) => write!(d, "Q{} {}", p(a), p(b)),
            PathEl::CurveTo(a, b, c) => write!(d, "C{} {} {}", p(a), p(b), p(c)),
            PathEl::ClosePath => write!(d, "Z"),
        }
        .ok();
    }
    d
}

/// A number as a Rust float literal.
fn f(s: &str) -> String {
    let v: f32 = s.parse().unwrap_or(0.0);
    format!("{v:?}")
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
}

fn pascal(slug: &str) -> String {
    slug.split('-')
        .map(|part| {
            let mut c = part.chars();
            c.next().map(|h| h.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
        })
        .collect()
}

fn kebab(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The joined path data of a Phosphor SVG and whether it asks for the even-odd fill rule.
fn parse_svg(svg: &str) -> Result<(String, bool), String> {
    if !svg.contains("viewBox=\"0 0 256 256\"") {
        return Err("viewBox is not 0 0 256 256".into());
    }
    for tag in [
        "<circle",
        "<rect",
        "<line",
        "<polygon",
        "<polyline",
        "<ellipse",
        "<g ",
        "<use",
        "<mask",
        "<clipPath",
        "<defs",
    ] {
        if svg.contains(tag) {
            return Err(format!("unsupported element {tag}"));
        }
    }
    if svg.contains("transform=") || svg.contains("opacity=") || svg.contains("stroke") {
        return Err("transform, opacity and stroke attributes are not supported".into());
    }
    let even_odd = svg.contains("fill-rule=\"evenodd\"");
    let mut d = String::new();
    let mut rest = svg;
    while let Some(at) = rest.find("<path") {
        rest = &rest[at..];
        let end = rest.find('>').ok_or("unterminated <path")?;
        let tag = &rest[..end];
        let start = tag.find(" d=\"").ok_or("<path> without d")? + 4;
        let len = tag[start..].find('"').ok_or("unterminated d attribute")?;
        d.push_str(&tag[start..start + len]);
        rest = &rest[end..];
    }
    if d.is_empty() {
        return Err("no <path>".into());
    }
    Ok((d, even_odd))
}
