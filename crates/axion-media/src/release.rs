//! Readable titles from release-style file names.
//!
//! Saved videos often carry the name of the file they came from:
//! `Magic.Repo.Man.S01E11.German.Subbed.1080p.AAC.WebRip.x264-GSD.mp4`. [`clean`] turns that
//! into the series name ("Magic Repo Man"), its season and episode (1, 11) and, when the name
//! has one, the episode's own title. Technical tags (resolution, codecs, sources, languages,
//! the release group) and the file extension are dropped; dots and underscores become spaces.
//! A title that is no file name ("Never Gonna Give You Up") comes back as it was.
//!
//! [`Cleaned::secondary`] is the second line the lists show: "Season 1, Episode 11"
//! (translated), or the year of a film.

use axion_i18n::tr_fmt;

/// A title split into what a list shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cleaned {
    /// The series or film name (never empty for a non-empty input).
    pub title: String,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    /// The episode's own name ("The Dundies"), when the file name carries one.
    pub episode_title: Option<String>,
    /// A film's year (from a file name).
    pub year: Option<u32>,
}

impl Cleaned {
    /// The second line: "Season 1, Episode 11", "Season 2", "Episode 4" (each with the
    /// episode's name after " - " when known), or the year; empty when there is nothing.
    pub fn secondary(&self) -> String {
        let mut line = match (self.season, self.episode) {
            (Some(season), Some(episode)) => {
                tr_fmt!("Season {season}, Episode {episode}", season = season, episode = episode)
            }
            (Some(season), None) => tr_fmt!("Season {season}", season = season),
            (None, Some(episode)) => tr_fmt!("Episode {episode}", episode = episode),
            (None, None) => String::new(),
        };
        if let Some(name) = &self.episode_title {
            if line.is_empty() {
                line = name.clone();
            } else {
                line.push_str(" - ");
                line.push_str(name);
            }
        }
        if line.is_empty()
            && let Some(year) = self.year
        {
            line = year.to_string();
        }
        line
    }

    /// Whether anything beyond the title was found.
    pub fn has_secondary(&self) -> bool {
        self.season.is_some() || self.episode.is_some() || self.episode_title.is_some() || self.year.is_some()
    }
}

/// The file extensions of media files.
const EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "avi", "mov", "wmv", "flv", "mpg", "mpeg", "ts", "m2ts", "3gp", "ogv",
    "mp3", "m4a", "flac", "ogg", "oga", "opus", "wav",
];

/// Technical tags (lower case, without dashes) that end the title in a file name.
const TAGS: &[&str] = &[
    // Resolutions.
    "480p", "540p", "576p", "720p", "1080p", "1080i", "1440p", "2160p", "4320p", "4k", "uhd", "fhd", "hd",
    "sd", "8k", // Video codecs and formats.
    "x264", "x265", "h264", "h265", "hevc", "avc", "xvid", "divx", "av1", "vp9", "10bit", "8bit", "hdr",
    "hdr10", "dv", "sdr", "hi10p", // Audio.
    "aac", "aac2", "ac3", "eac3", "dd", "dd2", "dd5", "ddp", "ddp5", "dts", "dtshd", "truehd", "atmos",
    "flac", "mp3", "opus", "dolby", // Sources.
    "webrip", "webdl", "web", "bluray", "bdrip", "brrip", "bd", "hdtv", "pdtv", "dvdrip", "dvd", "hdrip",
    "remux", "amzn", "nf", "dsnp", "hmax", "atvp", "cr", "proper", "repack", "internal", "uncut", "extended",
    "complete", "rerip", // Languages and subtitles.
    "german", "deutsch", "ger", "english", "eng", "multi", "dual", "dl", "subbed", "dubbed", "gersub",
    "engsub", "sub", "subs", "dub", "vostfr", "ita", "jap", "japanese", "french", "spanish",
];

/// Separators left at the ends of a title.
const TRIM: &[char] = &[' ', '-', '_', '.', ':', ',', '|', '~', '–', '—'];

/// Splits `raw` into a title, season, episode and so on (see the module docs).
pub fn clean(raw: &str) -> Cleaned {
    let raw = raw.trim();
    if raw.is_empty() {
        return Cleaned::default();
    }
    let (stem, had_extension) = strip_extension(raw);
    let file_like = had_extension || (!stem.contains(char::is_whitespace) && stem.contains(['.', '_']));
    let mut text = stem.to_owned();
    if file_like {
        text = text.replace(['.', '_'], " ");
    }
    let text = strip_brackets(&text);
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let fallback = || {
        if !file_like {
            return raw.to_owned();
        }
        let t = tokens.join(" ");
        let t = t.trim_matches(TRIM);
        if t.is_empty() { stem.replace(['.', '_'], " ").trim().to_owned() } else { t.to_owned() }
    };
    if tokens.is_empty() {
        return Cleaned { title: fallback(), ..Cleaned::default() };
    }

    // The first marker: an episode marker anywhere; in a file name also a tag or a year.
    let mut found: Option<(usize, Marker)> = None;
    for i in 0..tokens.len() {
        if let Some(m) = episode_marker(&tokens, i, file_like) {
            found = Some((i, m));
            break;
        }
        if file_like && i > 0 {
            if is_tag(tokens[i]) {
                found = Some((i, Marker::Stop));
                break;
            }
            if let Some(year) = year_of(tokens[i]) {
                found = Some((i, Marker::Year(year)));
                break;
            }
        }
    }
    let Some((at, marker)) = found else {
        let title = fallback();
        return Cleaned { title, ..Cleaned::default() };
    };
    let mut out =
        Cleaned { title: tokens[..at].join(" ").trim_matches(TRIM).to_owned(), ..Cleaned::default() };
    match marker {
        Marker::Stop => {}
        Marker::Year(year) => {
            out.year = Some(year);
        }
        Marker::Episode { season, episode, len } => {
            out.season = season;
            out.episode = episode;
            // A second marker right after ("Staffel 1 Folge 11", "S01 E11").
            let mut next = at + len;
            if let Some(Marker::Episode { season: s2, episode: e2, len: l2 }) =
                episode_marker(&tokens, next, file_like)
                && (out.season.is_none() || s2.is_none())
                && (out.episode.is_none() || e2.is_none())
            {
                out.season = out.season.or(s2);
                out.episode = out.episode.or(e2);
                next += l2;
            }
            // The episode's own name: up to the next tag (file names) or the end.
            let mut end = next;
            while end < tokens.len()
                && !(file_like && (is_tag(tokens[end]) || year_of(tokens[end]).is_some()))
                && episode_marker(&tokens, end, file_like).is_none()
            {
                end += 1;
            }
            let name = tokens[next..end].join(" ");
            let name = name.trim_matches(TRIM);
            if !name.is_empty() && !is_group_only(name) {
                out.episode_title = Some(name.to_owned());
            }
        }
    }
    if out.title.is_empty() {
        // Nothing before the marker ("S01E01.mkv"): the episode's name, else the whole text.
        out.title = match out.episode_title.take() {
            Some(name) => name,
            None => fallback(),
        };
    }
    out
}

/// What the token at an index starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Marker {
    /// Season and/or episode, spanning `len` tokens.
    Episode {
        season: Option<u32>,
        episode: Option<u32>,
        len: usize,
    },
    /// A tag: the title ends here.
    Stop,
    Year(u32),
}

/// The file name without a media extension, and whether it had one.
fn strip_extension(raw: &str) -> (&str, bool) {
    if let Some((stem, ext)) = raw.rsplit_once('.')
        && !stem.is_empty()
        && EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext))
    {
        return (stem, true);
    }
    (raw, false)
}

/// Drops bracketed parts that hold no title: a leading `[Group]`, `(1080p)`, `[ABCD1234]`,
/// `(2019)`; keeps others ("(Official Video)").
fn strip_brackets(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut first = true;
    while let Some(open) = rest.find(['[', '(', '{']) {
        let close_char = match rest.as_bytes()[open] {
            b'[' => ']',
            b'(' => ')',
            _ => '}',
        };
        let Some(len) = rest[open + 1..].find(close_char) else { break };
        let inner = &rest[open + 1..open + 1 + len];
        let before = &rest[..open];
        let leading = first && before.trim().is_empty();
        let technical = inner.split([' ', ',', '.', '_', '-']).filter(|t| !t.is_empty()).all(|t| {
            is_tag(t) || is_hex_id(t) || t.chars().all(|c| c.is_ascii_digit()) || year_of(t).is_some()
        });
        out.push_str(before);
        if !(leading && close_char == ']') && !technical {
            out.push_str(&rest[open..open + len + 2]);
        } else {
            out.push(' ');
        }
        rest = &rest[open + len + 2..];
        first = false;
    }
    out.push_str(rest);
    out
}

/// A tag, also with a release group after a dash ("x264-GSD") or dashes inside ("WEB-DL").
fn is_tag(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    let plain: String = lower.chars().filter(|c| *c != '-').collect();
    if TAGS.contains(&plain.as_str()) {
        return true;
    }
    if let Some((left, _group)) = lower.rsplit_once('-') {
        let left: String = left.chars().filter(|c| *c != '-').collect();
        return !left.is_empty() && TAGS.contains(&left.as_str());
    }
    false
}

/// A checksum like `ABCD1234`.
fn is_hex_id(token: &str) -> bool {
    token.len() == 8
        && token.chars().all(|c| c.is_ascii_hexdigit())
        && token.chars().any(|c| c.is_ascii_digit())
}

/// A film year (1900–2099) as a whole token.
fn year_of(token: &str) -> Option<u32> {
    if token.len() != 4 || !token.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let year: u32 = token.parse().ok()?;
    (1900..2100).contains(&year).then_some(year)
}

/// A name left after an episode marker that is only a release group ("-GSD").
fn is_group_only(name: &str) -> bool {
    !name.contains(' ') && name.starts_with('-')
}

/// Season and episode words in English and German.
const SEASON_WORDS: &[&str] = &["season", "staffel", "series", "saison", "temporada"];
const EPISODE_WORDS: &[&str] = &["episode", "folge", "ep", "episodio", "épisode", "eps"];

/// The episode marker starting at token `i`, if any. Outside file names only the unmistakable
/// ones count (`S01E11`, `1x11`, the words): "Galaxy S3" names no season.
fn episode_marker(tokens: &[&str], i: usize, file_like: bool) -> Option<Marker> {
    let token = *tokens.get(i)?;
    // A release group stuck to the marker ("S01E01-GRP").
    let core = token.split('-').next().unwrap_or(token).trim_matches([',', ':', '.']);
    let lower = core.to_lowercase();
    if let Some((season, episode)) = sxxeyy(&lower)
        && (file_like || (season.is_some() && episode.is_some()))
    {
        return Some(Marker::Episode { season, episode, len: 1 });
    }
    if let Some((season, episode)) = nxnn(&lower)
        && (file_like || episode >= 10)
    {
        return Some(Marker::Episode { season: Some(season), episode: Some(episode), len: 1 });
    }
    // "Season 1", "Staffel 1", "Episode 11", "Folge 11", "Ep 11", "Ep11", "Ep.11".
    let number_after = |word: &[&str]| -> Option<(u32, usize)> {
        for w in word {
            if lower == *w {
                let next = tokens.get(i + 1)?.trim_matches([',', ':', '.', '#']);
                return Some((next.parse().ok()?, 2));
            }
            if let Some(n) = lower.strip_prefix(w).map(|r| r.trim_start_matches(['.', '#']))
                && !n.is_empty()
                && n.len() <= 4
                && let Ok(n) = n.parse()
            {
                return Some((n, 1));
            }
        }
        None
    };
    if let Some((n, len)) = number_after(SEASON_WORDS) {
        return Some(Marker::Episode { season: Some(n), episode: None, len });
    }
    if let Some((n, len)) = number_after(EPISODE_WORDS) {
        return Some(Marker::Episode { season: None, episode: Some(n), len });
    }
    // "Name - 11" (anime): a dash, then a number of up to four digits that is no year, at the
    // end or before a version ("v2") or a tag.
    if token == "-"
        && let Some(next) = tokens.get(i + 1)
        && let Some(n) = episode_number(next)
        && tokens.get(i + 2).is_none_or(|t| is_tag(t) || is_version(t) || *t == "-")
        && i > 0
    {
        return Some(Marker::Episode { season: None, episode: Some(n), len: 2 });
    }
    None
}

/// `s01e11`, `s1e1`, `s01e11e12` (the first episode), `s01` alone, `e11` alone.
fn sxxeyy(lower: &str) -> Option<(Option<u32>, Option<u32>)> {
    let digits = |s: &str| -> Option<(u32, usize)> {
        let n = s.chars().take_while(char::is_ascii_digit).count();
        if n == 0 || n > 4 {
            return None;
        }
        Some((s[..n].parse().ok()?, n))
    };
    if let Some(rest) = lower.strip_prefix('s') {
        let (season, n) = digits(rest)?;
        let rest = &rest[n..];
        if rest.is_empty() {
            return Some((Some(season), None));
        }
        let rest = rest
            .strip_prefix('e')
            .or_else(|| rest.strip_prefix(['.', ' ']).and_then(|r| r.strip_prefix('e')))?;
        let (episode, n) = digits(rest)?;
        let tail = &rest[n..];
        // Nothing, or more episodes ("e12", "-e12").
        if tail.is_empty() || tail.starts_with('e') {
            return Some((Some(season), Some(episode)));
        }
        return None;
    }
    if let Some(rest) = lower.strip_prefix('e') {
        let (episode, n) = digits(rest)?;
        if rest[n..].is_empty() || rest[n..].starts_with('e') {
            return Some((None, Some(episode)));
        }
    }
    None
}

/// `1x11`, `01x02`.
fn nxnn(lower: &str) -> Option<(u32, u32)> {
    let (a, b) = lower.split_once('x')?;
    if a.is_empty() || a.len() > 2 || b.is_empty() || b.len() > 3 {
        return None;
    }
    if !a.chars().all(|c| c.is_ascii_digit()) || !b.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((a.parse().ok()?, b.parse().ok()?))
}

/// An episode number after " - ": up to four digits, no year, an optional version ("11v2").
fn episode_number(token: &str) -> Option<u32> {
    let core = token.split(['v', 'V']).next().unwrap_or(token);
    if core.is_empty()
        || core.len() > 4
        || !core.chars().all(|c| c.is_ascii_digit())
        || year_of(core).is_some()
    {
        return None;
    }
    core.parse().ok()
}

fn is_version(token: &str) -> bool {
    let t = token.to_ascii_lowercase();
    t.len() >= 2 && t.starts_with('v') && t[1..].chars().all(|c| c.is_ascii_digit())
}

/// The title and the second line to show for `raw`, ready for a list: `(title, secondary)`.
/// The second line is empty when the name gave nothing beyond the title.
pub fn display(raw: &str) -> (String, String) {
    let c = clean(raw);
    let secondary = c.secondary();
    (c.title, secondary)
}

/// A dash between two lines when both are shown in one ("Magic Repo Man - Season 1, Episode 11").
pub fn one_line(raw: &str) -> String {
    let (title, secondary) = display(raw);
    if secondary.is_empty() { title } else { format!("{title} - {secondary}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(raw: &str) -> Cleaned {
        clean(raw)
    }

    fn se(raw: &str) -> (String, Option<u32>, Option<u32>) {
        let c = clean(raw);
        (c.title, c.season, c.episode)
    }

    fn t(title: &str, s: Option<u32>, e: Option<u32>) -> (String, Option<u32>, Option<u32>) {
        (title.to_owned(), s, e)
    }

    #[test]
    fn the_users_file_name() {
        let got = c("Magic.Repo.Man.S01E11.German.Subbed.1080p.AAC.WebRip.x264-GSD.mp4");
        assert_eq!(got.title, "Magic Repo Man");
        assert_eq!((got.season, got.episode), (Some(1), Some(11)));
        assert_eq!(got.episode_title, None);
        assert_eq!(got.secondary(), "Season 1, Episode 11");
    }

    #[test]
    fn scene_names() {
        assert_eq!(
            se("Breaking.Bad.S05E14.720p.HDTV.x264-IMMERSE.mkv"),
            t("Breaking Bad", Some(5), Some(14))
        );
        assert_eq!(se("the.office.us.s02e01.1080p.web-dl.mkv"), t("the office us", Some(2), Some(1)));
        assert_eq!(se("Dark_S01E01_German_DL_1080p_WEB_x265.mkv"), t("Dark", Some(1), Some(1)));
        assert_eq!(se("Show.Name.S1E1.mp4"), t("Show Name", Some(1), Some(1)));
        assert_eq!(se("Show.Name.S01E01E02.HEVC.mkv"), t("Show Name", Some(1), Some(1)));
        assert_eq!(se("Show.Name.S01E05-GRP.mkv"), t("Show Name", Some(1), Some(5)));
        assert_eq!(se("Show.Name.S03.COMPLETE.1080p.BluRay.x264"), t("Show Name", Some(3), None));
        assert_eq!(se("Show.Name.S2021E05.WEB.h264"), t("Show Name", Some(2021), Some(5)));
    }

    #[test]
    fn episode_names_are_kept_apart() {
        let got = c("The.Office.S02E01.The.Dundies.720p.WEB-DL.DD5.1.H.264.mkv");
        assert_eq!(got.title, "The Office");
        assert_eq!(got.episode_title.as_deref(), Some("The Dundies"));
        assert_eq!(got.secondary(), "Season 2, Episode 1 - The Dundies");
        let got = c("Show - S01E02 - Pilot");
        assert_eq!((got.title.as_str(), got.episode_title.as_deref()), ("Show", Some("Pilot")));
    }

    #[test]
    fn other_episode_patterns() {
        assert_eq!(se("Doctor.Who.1x11.HDTV.XviD.avi"), t("Doctor Who", Some(1), Some(11)));
        assert_eq!(se("Magic Repo Man Season 1 Episode 11"), t("Magic Repo Man", Some(1), Some(11)));
        assert_eq!(se("Magic Repo Man - Season 1, Episode 11"), t("Magic Repo Man", Some(1), Some(11)));
        assert_eq!(se("Magic Repo Man Staffel 1 Folge 11"), t("Magic Repo Man", Some(1), Some(11)));
        assert_eq!(se("Tatort Folge 1234"), t("Tatort", None, Some(1234)));
        assert_eq!(se("Die Sendung mit der Maus - Staffel 2"), t("Die Sendung mit der Maus", Some(2), None));
        assert_eq!(se("Podcast.E11.mp3"), t("Podcast", None, Some(11)));
        assert_eq!(se("Podcast Ep. 42: Guests"), t("Podcast", None, Some(42)));
        assert_eq!(se("Podcast Ep42"), t("Podcast", None, Some(42)));
        assert_eq!(se("Serie Episode 7"), t("Serie", None, Some(7)));
    }

    #[test]
    fn anime_style_names() {
        assert_eq!(
            se("[SubsPlease] Sousou no Frieren - 11 (1080p) [ABCD1234].mkv"),
            t("Sousou no Frieren", None, Some(11))
        );
        assert_eq!(se("[Erai-raws] One Piece - 1100v2 [720p][Multiple Subtitle].mkv").1, None);
        assert_eq!(se("[Group] Show - 03 [1080p].mkv"), t("Show", None, Some(3)));
    }

    #[test]
    fn films_keep_their_name_and_year() {
        let got = c("Spider-Man.Far.From.Home.2019.1080p.BluRay.x264-SPARKS.mkv");
        assert_eq!(got.title, "Spider-Man Far From Home");
        assert_eq!(got.year, Some(2019));
        assert_eq!(got.secondary(), "2019");
        let got = c("Blade.Runner.2049.2017.2160p.UHD.mkv");
        // The first year-like number ends the title: a known limit.
        assert_eq!(got.title, "Blade Runner");
        assert_eq!(c("Inception.1080p.BluRay.mp4").title, "Inception");
        assert_eq!(c("Inception (2010) [1080p].mp4").title, "Inception");
    }

    #[test]
    fn plain_titles_stay_as_they_are() {
        for title in [
            "Never Gonna Give You Up",
            "Mr. Robot explained in 10 minutes",
            "Magic Repo Man: Dumpe...",
            "Rick Astley - Never Gonna Give You Up (Official Music Video)",
            "German cooking with Oma",
            "Top 10 HD wallpapers 2024",
            "Samsung Galaxy S3 review",
            "E3 2024 trailer",
            "4x4 offroad",
        ] {
            let got = c(title);
            assert_eq!(got.title, title, "{title}");
            assert!(!got.has_secondary(), "{title}: {got:?}");
        }
    }

    #[test]
    fn unparsed_file_names_still_lose_dots_and_extension() {
        assert_eq!(c("my_holiday_video.mp4").title, "my holiday video");
        assert_eq!(c("Some.Clip.webm").title, "Some Clip");
        assert_eq!(c("song.mp3").title, "song");
        assert_eq!(c("archive.v1.2").title, "archive v1 2");
        assert_eq!(c("S01E01.mkv").title, "S01E01");
        assert_eq!(c("S01E01.Pilot.mkv").title, "Pilot");
        assert_eq!(c("1080p.mkv").title, "1080p");
        assert_eq!(c("").title, "");
        assert_eq!(c("   ").title, "");
    }

    #[test]
    fn secondary_lines() {
        let only_season = Cleaned { title: "X".into(), season: Some(2), ..Cleaned::default() };
        assert_eq!(only_season.secondary(), "Season 2");
        let only_episode = Cleaned { title: "X".into(), episode: Some(4), ..Cleaned::default() };
        assert_eq!(only_episode.secondary(), "Episode 4");
        assert_eq!(Cleaned::default().secondary(), "");
        assert_eq!(one_line("Magic.Repo.Man.S01E11.mp4"), "Magic Repo Man - Season 1, Episode 11");
        assert_eq!(one_line("Plain"), "Plain");
    }
}
