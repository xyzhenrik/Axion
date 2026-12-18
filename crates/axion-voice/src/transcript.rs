//! Whisper's raw segments to the text for a search field.

/// Joins Whisper's segments into one line: drops the non-speech markers Whisper writes for
/// noise (`[BLANK_AUDIO]`, `(music)`, `*cough*`, `♪`), collapses runs of whitespace and skips a
/// segment that repeats the one before it.
pub fn assemble<'a>(segments: impl IntoIterator<Item = &'a str>) -> String {
    let mut parts: Vec<String> = Vec::new();
    for segment in segments {
        let cleaned = clean_segment(segment);
        if cleaned.is_empty() || parts.last().is_some_and(|last| last.eq_ignore_ascii_case(&cleaned)) {
            continue;
        }
        parts.push(cleaned);
    }
    parts.join(" ")
}

/// The text a field shows when listening ends: like the Apple recogniser's output, without the
/// full stop or comma Whisper puts at the end.
pub fn for_field(text: &str) -> String {
    let text = text.trim();
    text.trim_end_matches(['.', ',', ';', '。']).trim_end().to_owned()
}

fn clean_segment(segment: &str) -> String {
    // Remove bracketed non-speech: [..], (..), *..*, ♪..♪, and Whisper's special tokens <|..|>.
    let mut out = String::with_capacity(segment.len());
    let mut chars = segment.chars().peekable();
    while let Some(c) = chars.next() {
        let close = match c {
            '[' => Some(']'),
            '(' => Some(')'),
            '*' => Some('*'),
            '♪' => Some('♪'),
            '<' if chars.peek() == Some(&'|') => Some('>'),
            _ => None,
        };
        let Some(close) = close else {
            out.push(c);
            continue;
        };
        // Only drop it when the closing mark exists; a lone "(" stays.
        let rest: String = chars.clone().collect();
        if let Some(at) = rest.find(close) {
            let skip = rest[..at].chars().count() + 1;
            for _ in 0..skip {
                chars.next();
            }
        } else if c != '(' && c != '[' {
            // An unclosed note or asterisk: drop just the mark.
        } else {
            out.push(c);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_segments_with_single_spaces() {
        assert_eq!(assemble([" Hello  there.", "  How are you? "]), "Hello there. How are you?");
    }

    #[test]
    fn drops_non_speech_markers() {
        assert_eq!(assemble(["[BLANK_AUDIO]"]), "");
        assert_eq!(assemble(["(music)", " wetter in Berlin", "[Music]"]), "wetter in Berlin");
        assert_eq!(assemble(["*coughs* hello"]), "hello");
        assert_eq!(assemble(["♪ la la ♪ hello"]), "hello");
        assert_eq!(assemble(["<|nospeech|>"]), "");
    }

    #[test]
    fn keeps_an_unclosed_parenthesis() {
        assert_eq!(assemble(["smiley :( sad"]), "smiley :( sad");
    }

    #[test]
    fn skips_an_immediate_repeat() {
        assert_eq!(assemble(["Thanks.", "thanks.", "Bye."]), "Thanks. Bye.");
    }

    #[test]
    fn empty_input_is_empty() {
        assert_eq!(assemble([]), "");
        assert_eq!(assemble(["  ", ""]), "");
    }

    #[test]
    fn field_text_has_no_trailing_stop() {
        assert_eq!(for_field(" Wetter in Berlin. "), "Wetter in Berlin");
        assert_eq!(for_field("Wie spät ist es?"), "Wie spät ist es?");
        assert_eq!(for_field("..."), "");
    }
}
