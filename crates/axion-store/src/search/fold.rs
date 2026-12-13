//! Case and accent folding for matching: "Café" and "cafe", "STRASSE" and "straße" are the
//! same text. Only Latin letters are folded (the scripts a URL or a German UI uses); other
//! scripts are just lower-cased.

/// The letter an accented or special Latin letter stands for.
fn base(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => "a",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' => "d",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' => "s",
        'ţ' | 'ť' | 'ŧ' => "t",
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        'ß' => "ss",
        'æ' => "ae",
        'œ' => "oe",
        _ => return None,
    })
}

/// Appends the folded form of `c` to `out` (nothing for a combining mark).
fn push_folded(c: char, out: &mut String) {
    if ('\u{300}'..='\u{36f}').contains(&c) {
        return;
    }
    for l in c.to_lowercase() {
        match base(l) {
            Some(b) => out.push_str(b),
            None => out.push(l),
        }
    }
}

/// `text` lower-cased with accents removed.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        push_folded(c, &mut out);
    }
    out
}

/// `text` folded, and for every byte of the result the byte of `text` its character starts at
/// (one more entry for the end), to carry matches in the folded text back to the original.
pub fn fold_mapped(text: &str) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(text.len());
    let mut map = Vec::with_capacity(text.len() + 1);
    for (at, c) in text.char_indices() {
        let before = out.len();
        push_folded(c, &mut out);
        map.resize(map.len() + (out.len() - before), at);
    }
    map.push(text.len());
    (out, map)
}

/// The words of folded text: runs of letters and digits.
pub fn words(folded: &str) -> impl Iterator<Item = &str> {
    folded.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// Whether `a` and `b` differ by one insertion, deletion, substitution or swap of two
/// neighbours (and are not equal).
pub fn one_edit_apart(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len().abs_diff(b.len()) > 1 || a == b {
        return false;
    }
    let common = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (ra, rb) = (&a[common..], &b[common..]);
    match a.len().cmp(&b.len()) {
        std::cmp::Ordering::Equal => {
            ra[1..] == rb[1..] || (ra.len() >= 2 && ra[0] == rb[1] && ra[1] == rb[0] && ra[2..] == rb[2..])
        }
        std::cmp::Ordering::Less => ra == &rb[1..],
        std::cmp::Ordering::Greater => ra[1..] == *rb,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_case_and_accents() {
        assert_eq!(fold("Café Müller"), "cafe muller");
        assert_eq!(fold("STRASSE"), fold("Straße"));
        assert_eq!(fold("Łódź"), "lodz");
        assert_eq!(fold("e\u{301}"), "e");
    }

    #[test]
    fn mapping_points_back_into_the_text() {
        let (folded, map) = fold_mapped("Straße x");
        assert_eq!(folded, "strasse x");
        assert_eq!(map.len(), folded.len() + 1);
        // Both "s" of "ss" come from the ß.
        assert_eq!(map[4], map[5]);
        assert_eq!(*map.last().unwrap(), "Straße x".len());
    }

    #[test]
    fn splits_words() {
        assert_eq!(
            words("rust-lang.org/docs?x=1").collect::<Vec<_>>(),
            ["rust", "lang", "org", "docs", "x", "1"]
        );
    }

    #[test]
    fn one_edit() {
        assert!(one_edit_apart("github", "githb"));
        assert!(one_edit_apart("github", "gihtub"));
        assert!(one_edit_apart("github", "gitkub"));
        assert!(one_edit_apart("github", "githubs"));
        assert!(!one_edit_apart("github", "github"));
        assert!(!one_edit_apart("github", "gitlab"));
        assert!(!one_edit_apart("rust", "rusty!!"));
    }
}
