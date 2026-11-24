//! Chromium flags on the command line: feature lists (`--enable-features`, `--disable-features`)
//! from the flags page join the ones Axion turns on itself instead of replacing them.

use cef::*;

/// Whether the switch holds a comma separated feature list that is merged, not replaced.
pub(super) fn is_feature_list(name: &str) -> bool {
    matches!(name, "enable-features" | "disable-features")
}

/// `existing` followed by `added`, without empty entries or duplicates.
pub(super) fn merge_feature_list(existing: &str, added: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for feature in existing.split(',').chain(added.split(',')) {
        let feature = feature.trim();
        if !feature.is_empty() && !out.contains(&feature) {
            out.push(feature);
        }
    }
    out.join(",")
}

/// Adds `value`'s features to the command line's list switch `name` (creating it).
pub(super) fn append_feature_switch(command_line: &mut CommandLine, name: &str, value: &str) {
    let key: CefString = name.into();
    let existing = if command_line.has_switch(Some(&key)) == 1 {
        CefString::from(&command_line.switch_value(Some(&key))).to_string()
    } else {
        String::new()
    };
    let merged = merge_feature_list(&existing, value);
    command_line.append_switch_with_value(Some(&key), Some(&merged.as_str().into()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_lists_merge() {
        assert_eq!(merge_feature_list("A,B", "B,C"), "A,B,C");
        assert_eq!(merge_feature_list("", "C"), "C");
        assert_eq!(merge_feature_list("A", ""), "A");
        assert!(is_feature_list("enable-features") && is_feature_list("disable-features"));
        assert!(!is_feature_list("disable-gpu"));
    }
}
