//! Scaffold for the `no_inline_animation_literals` lint (docs/swiftui-layer.md 3.7): app code gets
//! animations from named tokens, never from `Spring::` / `Animation::` constructors. The workspace
//! scan is enabled by WP7 once the call sites are migrated; until then only the matcher is tested.

/// 1-based line numbers of `source` that build a spring or animation inline. Comments and
/// string-free doc lines are skipped.
pub fn inline_animation_literals(source: &str) -> Vec<usize> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| {
            let code = line.trim_start();
            !code.starts_with("//") && (code.contains("Spring::") || code.contains("Animation::"))
        })
        .map(|(i, _)| i + 1)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_constructors_but_not_comments() {
        let src = "let a = 1;\nlet s = Spring::new(0.5, 0.0);\n// Animation::smooth() in a comment\nx.set(1.0, Animation::snappy());\n";
        assert_eq!(inline_animation_literals(src), vec![2, 4]);
    }
}
