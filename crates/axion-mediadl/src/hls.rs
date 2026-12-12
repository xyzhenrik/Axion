//! HLS playlists (RFC 8216): the master playlist's variants and renditions, and the media
//! playlist's segments with their byte ranges, keys, initialisation segment and end.
//!
//! Only what downloading needs is read. Encryption: `AES-128` with a key address is handled;
//! everything else that encrypts (`SAMPLE-AES*`, a key format other than `identity`) is DRM
//! and marks the playlist [`MediaPlaylist::protected`] - such streams are never attempted.

use std::collections::HashMap;
use std::sync::Arc;

use crate::error::Failure;

/// One `#EXT-X-STREAM-INF` entry of a master playlist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variant {
    pub uri: String,
    pub bandwidth: u64,
    pub width: u32,
    pub height: u32,
    pub codecs: String,
    /// The `AUDIO` rendition group it plays with.
    pub audio: Option<String>,
}

/// One `#EXT-X-MEDIA` entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rendition {
    /// `AUDIO`, `VIDEO` or `SUBTITLES`.
    pub kind: String,
    pub group: String,
    /// Absent when the rendition is muxed into the variant itself.
    pub uri: Option<String>,
    pub default: bool,
    pub name: String,
    pub language: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Master {
    pub variants: Vec<Variant>,
    pub renditions: Vec<Rendition>,
    /// The master names DRM keys (`#EXT-X-SESSION-KEY`).
    pub protected: bool,
}

/// `AES-128` key and IV of segments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub uri: String,
    /// `None`: the segment's media sequence number, big-endian.
    pub iv: Option<[u8; 16]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub uri: String,
    /// `(first byte, last byte)` of the part of the resource this piece is.
    pub range: Option<(u64, u64)>,
    pub key: Option<Arc<Key>>,
    /// The media sequence number (the default IV).
    pub sequence: u64,
    pub duration: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MediaPlaylist {
    /// The initialisation segment (`#EXT-X-MAP`) of fragmented MP4.
    pub map: Option<Piece>,
    pub segments: Vec<Piece>,
    /// `#EXT-X-ENDLIST`: a recording, not a live stream.
    pub ended: bool,
    pub protected: bool,
}

impl MediaPlaylist {
    /// Fragmented MP4 (an init segment, or `.m4s`/`.mp4` pieces) rather than MPEG-TS.
    pub fn fragmented_mp4(&self) -> bool {
        self.map.is_some()
            || self.segments.first().is_some_and(|s| {
                let path = s.uri.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
                [".m4s", ".mp4", ".cmfv", ".cmfa", ".m4a", ".m4v"].iter().any(|e| path.ends_with(e))
            })
    }

    pub fn duration(&self) -> f64 {
        self.segments.iter().map(|s| s.duration).sum()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Playlist {
    Master(Master),
    Media(MediaPlaylist),
}

/// `reference` resolved against the address of the playlist that names it.
pub fn resolve(base: &str, reference: &str) -> String {
    let reference = reference.trim();
    match url::Url::parse(base).and_then(|b| b.join(reference)) {
        Ok(u) => u.to_string(),
        Err(_) => reference.to_owned(),
    }
}

/// `KEY=value,KEY2="quoted, value"` into pairs (keys upper-cased, quotes removed).
pub fn attributes(list: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut rest = list.trim();
    while !rest.is_empty() {
        let Some(eq) = rest.find('=') else { break };
        let key = rest[..eq].trim().to_ascii_uppercase();
        rest = &rest[eq + 1..];
        let value;
        if let Some(quoted) = rest.strip_prefix('"') {
            let end = quoted.find('"').unwrap_or(quoted.len());
            value = quoted[..end].to_owned();
            rest = quoted.get(end + 1..).unwrap_or_default();
        } else {
            let end = rest.find(',').unwrap_or(rest.len());
            value = rest[..end].trim().to_owned();
            rest = &rest[end..];
        }
        rest = rest.trim_start_matches([',', ' ']);
        out.insert(key, value);
    }
    out
}

fn parse_iv(text: &str) -> Option<[u8; 16]> {
    let hex = text.trim().strip_prefix("0x").or_else(|| text.trim().strip_prefix("0X"))?;
    if hex.is_empty() || hex.len() > 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let padded = format!("{hex:0>32}");
    let mut out = [0u8; 16];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&padded[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// `length[@offset]` into an inclusive range; `next` is where the previous piece of the same
/// resource ended.
fn parse_byterange(text: &str, next: u64) -> Option<(u64, u64)> {
    let (length, offset) = match text.trim().split_once('@') {
        Some((l, o)) => (l.trim().parse::<u64>().ok()?, o.trim().parse::<u64>().ok()?),
        None => (text.trim().parse::<u64>().ok()?, next),
    };
    (length > 0).then(|| (offset, offset + length - 1))
}

/// What an `#EXT-X-KEY` line means.
enum KeyLine {
    None,
    Aes(Key),
    Drm,
}

fn key_line(attrs: &HashMap<String, String>, base: &str) -> KeyLine {
    let method = attrs.get("METHOD").map_or("NONE", String::as_str).to_ascii_uppercase();
    if method == "NONE" {
        return KeyLine::None;
    }
    let format = attrs.get("KEYFORMAT").map_or("identity", String::as_str).to_ascii_lowercase();
    if method != "AES-128" || format != "identity" {
        return KeyLine::Drm;
    }
    match attrs.get("URI").filter(|u| !u.is_empty()) {
        Some(uri) => KeyLine::Aes(Key {
            uri: resolve(base, uri),
            iv: attrs.get("IV").and_then(|v| parse_iv(v)),
        }),
        None => KeyLine::Drm,
    }
}

/// Parses a playlist fetched from `base`.
pub fn parse(text: &str, base: &str) -> Result<Playlist, Failure> {
    let text = text.trim_start_matches('\u{feff}');
    if !text.trim_start().starts_with("#EXTM3U") {
        return Err(Failure::Invalid("not an HLS playlist".into()));
    }
    if text.lines().any(|l| l.trim_start().starts_with("#EXT-X-STREAM-INF")) {
        Ok(Playlist::Master(parse_master(text, base)))
    } else {
        Ok(Playlist::Media(parse_media(text, base)))
    }
}

fn parse_master(text: &str, base: &str) -> Master {
    let mut master = Master { variants: Vec::new(), renditions: Vec::new(), protected: false };
    let mut pending: Option<HashMap<String, String>> = None;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            pending = Some(attributes(rest));
        } else if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA:") {
            let a = attributes(rest);
            master.renditions.push(Rendition {
                kind: a.get("TYPE").cloned().unwrap_or_default().to_ascii_uppercase(),
                group: a.get("GROUP-ID").cloned().unwrap_or_default(),
                uri: a.get("URI").filter(|u| !u.is_empty()).map(|u| resolve(base, u)),
                default: a.get("DEFAULT").is_some_and(|v| v.eq_ignore_ascii_case("YES")),
                name: a.get("NAME").cloned().unwrap_or_default(),
                language: a.get("LANGUAGE").cloned().unwrap_or_default(),
            });
        } else if let Some(rest) = line.strip_prefix("#EXT-X-SESSION-KEY:") {
            if matches!(key_line(&attributes(rest), base), KeyLine::Drm) {
                master.protected = true;
            }
        } else if !line.starts_with('#')
            && let Some(a) = pending.take()
        {
            let (width, height) = a
                .get("RESOLUTION")
                .and_then(|r| r.split_once(['x', 'X']))
                .map(|(w, h)| (w.parse().unwrap_or(0), h.parse().unwrap_or(0)))
                .unwrap_or((0, 0));
            master.variants.push(Variant {
                uri: resolve(base, line),
                bandwidth: a
                    .get("BANDWIDTH")
                    .or_else(|| a.get("AVERAGE-BANDWIDTH"))
                    .and_then(|b| b.parse().ok())
                    .unwrap_or(0),
                width,
                height,
                codecs: a.get("CODECS").cloned().unwrap_or_default(),
                audio: a.get("AUDIO").cloned(),
            });
        }
    }
    master
}

fn parse_media(text: &str, base: &str) -> MediaPlaylist {
    let mut playlist = MediaPlaylist { map: None, segments: Vec::new(), ended: false, protected: false };
    let mut sequence = 0u64;
    let mut key: Option<Arc<Key>> = None;
    let mut duration = 0.0f64;
    let mut range: Option<(u64, u64)> = None;
    // Where the previous byte range of a resource ended (for `length` without `@offset`).
    let mut next_offset = 0u64;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            sequence = rest.trim().parse().unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("#EXTINF:") {
            duration = rest.split(',').next().and_then(|d| d.trim().parse().ok()).unwrap_or(0.0);
        } else if let Some(rest) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            range = parse_byterange(rest, next_offset);
        } else if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
            match key_line(&attributes(rest), base) {
                KeyLine::None => key = None,
                KeyLine::Aes(k) => key = Some(Arc::new(k)),
                KeyLine::Drm => playlist.protected = true,
            }
        } else if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            let a = attributes(rest);
            if let Some(uri) = a.get("URI") {
                playlist.map = Some(Piece {
                    uri: resolve(base, uri),
                    range: a.get("BYTERANGE").and_then(|r| parse_byterange(r, 0)),
                    key: key.clone(),
                    sequence: 0,
                    duration: 0.0,
                });
            }
        } else if line.starts_with("#EXT-X-ENDLIST") {
            playlist.ended = true;
        } else if !line.starts_with('#') {
            if let Some((_, end)) = range {
                next_offset = end + 1;
            }
            playlist.segments.push(Piece {
                uri: resolve(base, line),
                range: range.take(),
                key: key.clone(),
                sequence,
                duration,
            });
            sequence += 1;
            duration = 0.0;
        }
    }
    playlist
}

/// The variant to download: the best one whose height fits `max_height` (0: no limit), by
/// bandwidth; when none fits, the lowest one there is.
pub fn pick_variant(variants: &[Variant], max_height: u32) -> Option<&Variant> {
    let fits = |v: &&Variant| max_height == 0 || v.height == 0 || v.height <= max_height;
    variants
        .iter()
        .filter(fits)
        .max_by_key(|v| (v.height, v.bandwidth))
        .or_else(|| variants.iter().min_by_key(|v| (v.height, v.bandwidth)))
}

/// The separate audio of a variant: its group's default rendition (else the first) that has
/// an address of its own. `None` when the variant carries its audio itself.
pub fn pick_audio<'a>(master: &'a Master, variant: &Variant) -> Option<&'a Rendition> {
    let group = variant.audio.as_deref()?;
    let mut in_group = master
        .renditions
        .iter()
        .filter(|r| r.kind == "AUDIO" && r.group == group && r.uri.is_some())
        .peekable();
    let first = in_group.peek().copied();
    in_group.clone().find(|r| r.default).or(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASTER: &str = include_str!("../tests/fixtures/hls/master.m3u8");
    const MEDIA: &str = include_str!("../tests/fixtures/hls/media.m3u8");
    const ENCRYPTED: &str = include_str!("../tests/fixtures/hls/encrypted.m3u8");
    const FMP4: &str = include_str!("../tests/fixtures/hls/fmp4.m3u8");
    const DRM: &str = include_str!("../tests/fixtures/hls/sample-aes.m3u8");

    fn media(text: &str) -> MediaPlaylist {
        match parse(text, "https://cdn.example/v/index.m3u8").unwrap() {
            Playlist::Media(m) => m,
            Playlist::Master(_) => panic!("a media playlist"),
        }
    }

    #[test]
    fn attribute_lists_keep_quoted_commas() {
        let a = attributes(r#"BANDWIDTH=800000,CODECS="avc1.4d401f,mp4a.40.2",RESOLUTION=1280x720"#);
        assert_eq!(a["BANDWIDTH"], "800000");
        assert_eq!(a["CODECS"], "avc1.4d401f,mp4a.40.2");
        assert_eq!(a["RESOLUTION"], "1280x720");
    }

    #[test]
    fn urls_resolve_against_the_playlist() {
        assert_eq!(resolve("https://a/b/c.m3u8?x=1", "seg1.ts"), "https://a/b/seg1.ts");
        assert_eq!(resolve("https://a/b/c.m3u8", "/root/seg.ts"), "https://a/root/seg.ts");
        assert_eq!(resolve("https://a/b/c.m3u8", "https://other/s.ts"), "https://other/s.ts");
    }

    #[test]
    fn master_variants_and_renditions() {
        let Playlist::Master(m) = parse(MASTER, "https://cdn.example/m/master.m3u8").unwrap() else {
            panic!("a master playlist")
        };
        assert_eq!(m.variants.len(), 3);
        assert_eq!(m.variants[1].height, 720);
        assert_eq!(m.variants[1].uri, "https://cdn.example/m/720/index.m3u8");
        assert_eq!(m.variants[1].audio.as_deref(), Some("aud"));
        assert_eq!(m.renditions.len(), 3, "the subtitles are listed too");
        // Highest without a cap, the best under a cap, the lowest when nothing fits.
        assert_eq!(pick_variant(&m.variants, 0).unwrap().height, 1080);
        assert_eq!(pick_variant(&m.variants, 720).unwrap().height, 720);
        assert_eq!(pick_variant(&m.variants, 500).unwrap().height, 360);
        assert_eq!(pick_variant(&m.variants, 100).unwrap().height, 360);
        // The default audio rendition with an address of its own.
        let audio = pick_audio(&m, &m.variants[1]).unwrap();
        assert_eq!(audio.language, "en");
        assert_eq!(audio.uri.as_deref(), Some("https://cdn.example/m/audio/en/index.m3u8"));
    }

    #[test]
    fn media_playlist_segments() {
        let p = media(MEDIA);
        assert!(p.ended && !p.protected && !p.fragmented_mp4());
        assert_eq!(p.segments.len(), 3);
        assert_eq!(p.segments[0].uri, "https://cdn.example/v/seg0.ts");
        assert_eq!(p.segments[2].sequence, 102);
        assert!((p.duration() - 17.5).abs() < 1e-9);
        assert!(p.segments.iter().all(|s| s.key.is_none()));
    }

    #[test]
    fn keys_and_ivs() {
        let p = media(ENCRYPTED);
        let key = p.segments[0].key.as_ref().unwrap();
        assert_eq!(key.uri, "https://cdn.example/v/key.bin");
        assert_eq!(key.iv.unwrap()[15], 0x01);
        // The second key line has no IV (the sequence number is it); METHOD=NONE ends it.
        assert!(p.segments[1].key.as_ref().unwrap().iv.is_none());
        assert_eq!(p.segments[1].key.as_ref().unwrap().uri, "https://cdn.example/v/key2.bin");
        assert!(p.segments[2].key.is_none());
        assert!(!p.protected);
    }

    #[test]
    fn fragmented_mp4_with_byte_ranges() {
        let p = media(FMP4);
        assert!(p.fragmented_mp4());
        let map = p.map.as_ref().unwrap();
        assert_eq!(map.uri, "https://cdn.example/v/init.mp4");
        assert_eq!(map.range, Some((0, 719)));
        assert_eq!(p.segments[0].range, Some((720, 1219)));
        // `length` without an offset continues where the last range ended.
        assert_eq!(p.segments[1].range, Some((1220, 1519)));
        assert_eq!(p.segments[2].range, None);
    }

    #[test]
    fn sample_aes_is_drm() {
        assert!(media(DRM).protected);
        let widevine = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"skd://x\",KEYFORMAT=\"com.apple.streamingkeydelivery\"\n#EXTINF:4,\na.ts\n#EXT-X-ENDLIST\n";
        assert!(media(widevine).protected);
    }

    #[test]
    fn live_playlists_have_no_end() {
        let live = "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:5\n#EXTINF:4,\na.ts\n";
        assert!(!media(live).ended);
    }

    #[test]
    fn other_text_is_refused() {
        assert!(matches!(parse("<html>", "https://a/b"), Err(Failure::Invalid(_))));
    }
}
