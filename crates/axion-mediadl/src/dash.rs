//! DASH manifests (`.mpd`): the representations of the main period with their segment
//! addresses, from `SegmentTemplate` (with `$Number$`, `$Time$` and a `SegmentTimeline` or a
//! fixed duration), `SegmentList`, or a plain `BaseURL` (one file).
//!
//! Only the longest period is read (ad periods are skipped). A manifest with a
//! `ContentProtection` (Widevine, PlayReady, common encryption) is [`Rep::protected`]: never
//! downloaded. `type="dynamic"` manifests are live streams.

use roxmltree::{Document, Node};

use crate::error::Failure;
use crate::hls::{Piece, resolve};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackKind {
    Video,
    Audio,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rep {
    pub kind: TrackKind,
    pub id: String,
    pub bandwidth: u64,
    pub width: u32,
    pub height: u32,
    pub codecs: String,
    pub language: String,
    pub protected: bool,
    pub init: Option<Piece>,
    pub segments: Vec<Piece>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub live: bool,
    /// Seconds (0: unknown).
    pub duration: f64,
    pub reps: Vec<Rep>,
}

/// `PT1H2M3.5S` into seconds.
pub fn parse_duration(text: &str) -> Option<f64> {
    let rest = text.trim().strip_prefix('P')?;
    let (date, time) = rest.split_once('T').unwrap_or((rest, ""));
    let mut total = 0.0;
    let mut number = String::new();
    for c in date.chars() {
        match c {
            '0'..='9' | '.' => number.push(c),
            'D' => {
                total += number.parse::<f64>().ok()? * 86_400.0;
                number.clear();
            }
            // Years and months have no fixed length here; media durations don't use them.
            'Y' | 'M' | 'W' => return None,
            _ => return None,
        }
    }
    for c in time.chars() {
        match c {
            '0'..='9' | '.' => number.push(c),
            'H' => {
                total += number.parse::<f64>().ok()? * 3600.0;
                number.clear();
            }
            'M' => {
                total += number.parse::<f64>().ok()? * 60.0;
                number.clear();
            }
            'S' => {
                total += number.parse::<f64>().ok()?;
                number.clear();
            }
            _ => return None,
        }
    }
    number.is_empty().then_some(total)
}

/// `$Number%05d$`-style template substitution.
pub fn expand(template: &str, id: &str, bandwidth: u64, number: u64, time: u64) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('$') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('$') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let token = &after[..end];
        rest = &after[end + 1..];
        let (name, format) = match token.split_once('%') {
            Some((n, f)) => (n, Some(f)),
            None => (token, None),
        };
        let number_text = |value: u64| match format.and_then(|f| f.strip_suffix('d')) {
            Some(width) => {
                let w: usize = width.trim_start_matches('0').parse().unwrap_or(0);
                format!("{value:0w$}")
            }
            None => value.to_string(),
        };
        match name {
            "" => out.push('$'),
            "RepresentationID" => out.push_str(id),
            "Bandwidth" => out.push_str(&number_text(bandwidth)),
            "Number" => out.push_str(&number_text(number)),
            "Time" => out.push_str(&number_text(time)),
            other => {
                out.push('$');
                out.push_str(other);
                out.push('$');
            }
        }
    }
    out.push_str(rest);
    out
}

fn child<'a, 'b>(node: Node<'a, 'b>, name: &str) -> Option<Node<'a, 'b>> {
    node.children().find(|n| n.is_element() && n.tag_name().name() == name)
}

/// An attribute of the node or, failing that, of the ancestors that may carry it.
fn inherited<'a>(chain: &[Node<'a, '_>], name: &str) -> Option<&'a str> {
    chain.iter().rev().find_map(|n| n.attribute(name))
}

/// The nearest `tag` element in the chain (representation first).
fn nearest<'a, 'b>(chain: &[Node<'a, 'b>], tag: &str) -> Option<Node<'a, 'b>> {
    chain.iter().rev().find_map(|n| child(*n, tag))
}

/// `first-last` of a DASH range attribute.
fn range_of(text: &str) -> Option<(u64, u64)> {
    let (a, b) = text.split_once('-')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
}

fn piece(uri: String, range: Option<(u64, u64)>, sequence: u64, duration: f64) -> Piece {
    Piece { uri, range, key: None, sequence, duration }
}

fn parse_rep(
    chain: &[Node<'_, '_>],
    rep: Node<'_, '_>,
    mpd_base: &str,
    period_seconds: f64,
) -> Result<Rep, Failure> {
    let id = rep.attribute("id").unwrap_or_default().to_owned();
    let bandwidth: u64 = rep.attribute("bandwidth").and_then(|b| b.parse().ok()).unwrap_or(0);
    let mime = inherited(chain, "mimeType").unwrap_or_default();
    let content = inherited(chain, "contentType").unwrap_or_default();
    let codecs = inherited(chain, "codecs").unwrap_or_default().to_owned();
    let kind = if content == "video" || mime.starts_with("video/") {
        TrackKind::Video
    } else if content == "audio" || mime.starts_with("audio/") {
        TrackKind::Audio
    } else if inherited(chain, "width").is_some() || inherited(chain, "height").is_some() {
        TrackKind::Video
    } else if codecs.starts_with("mp4a") || codecs.starts_with("opus") || codecs.starts_with("ec-3") {
        TrackKind::Audio
    } else {
        TrackKind::Other
    };
    let protected = chain.iter().any(|n| child(*n, "ContentProtection").is_some());

    // BaseURL chain: MPD, Period, AdaptationSet, Representation (each relative to the last).
    let mut base = mpd_base.to_owned();
    for node in chain {
        if let Some(b) = child(*node, "BaseURL").and_then(|b| b.text()) {
            base = resolve(&base, b.trim());
        }
    }

    let number_attr = |name: &str| -> Option<f64> { inherited(chain, name).and_then(|v| v.parse().ok()) };
    let mut init = None;
    let mut segments = Vec::new();
    let template = nearest(chain, "SegmentTemplate");
    let list = nearest(chain, "SegmentList");
    if let Some(t) = template {
        // The template's own attributes, falling back through the levels that carry one.
        let attr = |name: &str| -> Option<&str> {
            chain.iter().rev().filter_map(|n| child(*n, "SegmentTemplate")).find_map(|t| t.attribute(name))
        };
        let timescale: f64 = attr("timescale").and_then(|v| v.parse::<f64>().ok()).unwrap_or(1.0).max(1.0);
        let start_number: u64 = attr("startNumber").and_then(|v| v.parse().ok()).unwrap_or(1);
        let sub =
            |text: &str, number: u64, time: u64| resolve(&base, &expand(text, &id, bandwidth, number, time));
        if let Some(i) = attr("initialization") {
            init = Some(piece(sub(i, 0, 0), None, 0, 0.0));
        }
        let media = attr("media")
            .ok_or_else(|| Failure::Invalid("a SegmentTemplate without a media address".into()))?;
        if let Some(timeline) = child(t, "SegmentTimeline").or_else(|| {
            chain
                .iter()
                .rev()
                .filter_map(|n| child(*n, "SegmentTemplate"))
                .find_map(|t| child(t, "SegmentTimeline"))
        }) {
            let mut time = 0u64;
            let mut number = start_number;
            for s in timeline.children().filter(|n| n.is_element() && n.tag_name().name() == "S") {
                if let Some(t) = s.attribute("t").and_then(|t| t.parse().ok()) {
                    time = t;
                }
                let d: u64 = s.attribute("d").and_then(|d| d.parse().ok()).unwrap_or(0);
                let repeat: i64 = s.attribute("r").and_then(|r| r.parse().ok()).unwrap_or(0);
                // A negative repeat runs to the end of the period.
                let count = if repeat >= 0 {
                    repeat as u64 + 1
                } else if d > 0 && period_seconds > 0.0 {
                    let end = (period_seconds * timescale) as u64;
                    end.saturating_sub(time).div_ceil(d)
                } else {
                    1
                };
                for _ in 0..count {
                    segments.push(piece(sub(media, number, time), None, number, d as f64 / timescale));
                    time += d;
                    number += 1;
                }
            }
        } else {
            let duration = attr("duration").and_then(|d| d.parse::<f64>().ok()).unwrap_or(0.0);
            if duration <= 0.0 || period_seconds <= 0.0 {
                return Err(Failure::Invalid("a SegmentTemplate without a duration".into()));
            }
            let seconds = duration / timescale;
            let count = (period_seconds / seconds).ceil() as u64;
            let end_number: Option<u64> = attr("endNumber").and_then(|v| v.parse().ok());
            for i in 0..count {
                let number = start_number + i;
                if end_number.is_some_and(|e| number > e) {
                    break;
                }
                segments.push(piece(sub(media, number, i * duration as u64), None, number, seconds));
            }
        }
    } else if let Some(l) = list {
        let timescale = number_attr("timescale").unwrap_or(1.0).max(1.0);
        let seconds = l.attribute("duration").and_then(|d| d.parse::<f64>().ok()).unwrap_or(0.0) / timescale;
        if let Some(i) = child(l, "Initialization") {
            let uri = i.attribute("sourceURL").map_or_else(|| base.clone(), |u| resolve(&base, u));
            init = Some(piece(uri, i.attribute("range").and_then(range_of), 0, 0.0));
        }
        for (n, s) in
            l.children().filter(|n| n.is_element() && n.tag_name().name() == "SegmentURL").enumerate()
        {
            let uri = s.attribute("media").map_or_else(|| base.clone(), |u| resolve(&base, u));
            segments.push(piece(uri, s.attribute("mediaRange").and_then(range_of), n as u64, seconds));
        }
    } else {
        // A representation that is one file (`BaseURL`, possibly with a `SegmentBase` index
        // the player needs but a download doesn't).
        segments.push(piece(base, None, 0, period_seconds));
    }
    Ok(Rep {
        kind,
        id,
        bandwidth,
        width: inherited(chain, "width").and_then(|v| v.parse().ok()).unwrap_or(0),
        height: inherited(chain, "height").and_then(|v| v.parse().ok()).unwrap_or(0),
        codecs,
        language: inherited(chain, "lang").unwrap_or_default().to_owned(),
        protected,
        init,
        segments,
    })
}

/// Parses a manifest fetched from `base`.
pub fn parse(text: &str, base: &str) -> Result<Manifest, Failure> {
    let doc = Document::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|_| Failure::Invalid("not a DASH manifest".into()))?;
    let mpd = doc.root_element();
    if mpd.tag_name().name() != "MPD" {
        return Err(Failure::Invalid("not a DASH manifest".into()));
    }
    let live = mpd.attribute("type").is_some_and(|t| t == "dynamic");
    let total = mpd.attribute("mediaPresentationDuration").and_then(parse_duration).unwrap_or(0.0);
    let periods: Vec<Node<'_, '_>> =
        mpd.children().filter(|n| n.is_element() && n.tag_name().name() == "Period").collect();
    let period_seconds = |p: &Node<'_, '_>| {
        p.attribute("duration").and_then(parse_duration).unwrap_or(if periods.len() == 1 {
            total
        } else {
            0.0
        })
    };
    let Some(period) = periods.iter().max_by(|a, b| period_seconds(a).total_cmp(&period_seconds(b))).copied()
    else {
        return Err(Failure::Invalid("a DASH manifest without a period".into()));
    };
    let seconds = period_seconds(&period);
    let mut reps = Vec::new();
    for set in period.children().filter(|n| n.is_element() && n.tag_name().name() == "AdaptationSet") {
        for rep in set.children().filter(|n| n.is_element() && n.tag_name().name() == "Representation") {
            let chain = [mpd, period, set, rep];
            reps.push(parse_rep(&chain, rep, base, seconds)?);
        }
    }
    Ok(Manifest { live, duration: seconds, reps })
}

/// The video and the audio to download: the best video that fits `max_height` (0: no limit)
/// and the best audio. Either may be absent.
pub fn pick(manifest: &Manifest, max_height: u32) -> (Option<&Rep>, Option<&Rep>) {
    let videos: Vec<&Rep> = manifest.reps.iter().filter(|r| r.kind == TrackKind::Video).collect();
    let fits = |r: &&&Rep| max_height == 0 || r.height == 0 || r.height <= max_height;
    let video = videos
        .iter()
        .filter(fits)
        .max_by_key(|r| (r.height, r.bandwidth))
        .or_else(|| videos.iter().min_by_key(|r| (r.height, r.bandwidth)))
        .copied();
    let audio = manifest.reps.iter().filter(|r| r.kind == TrackKind::Audio).max_by_key(|r| r.bandwidth);
    (video, audio)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &str = include_str!("../tests/fixtures/dash/template.mpd");
    const TIMELINE: &str = include_str!("../tests/fixtures/dash/timeline.mpd");
    const LIST: &str = include_str!("../tests/fixtures/dash/list.mpd");
    const PROTECTED: &str = include_str!("../tests/fixtures/dash/protected.mpd");

    #[test]
    fn durations() {
        assert_eq!(parse_duration("PT1H2M3.5S"), Some(3723.5));
        assert_eq!(parse_duration("PT30S"), Some(30.0));
        assert_eq!(parse_duration("P1DT1S"), Some(86_401.0));
        assert_eq!(parse_duration("1S"), None);
        assert_eq!(parse_duration("PT5"), None);
    }

    #[test]
    fn templates_expand() {
        assert_eq!(expand("v/$RepresentationID$/s-$Number%05d$.m4s", "720p", 1, 7, 0), "v/720p/s-00007.m4s");
        assert_eq!(expand("t$Time$.m4s?b=$Bandwidth$", "x", 99, 1, 123), "t123.m4s?b=99");
        assert_eq!(expand("a$$b", "x", 0, 0, 0), "a$b");
        assert_eq!(expand("keep$Unknown$", "x", 0, 0, 0), "keep$Unknown$");
    }

    #[test]
    fn a_numbered_template_with_video_and_audio() {
        let m = parse(TEMPLATE, "https://cdn.example/d/manifest.mpd").unwrap();
        assert!(!m.live);
        assert_eq!(m.duration, 20.0);
        let (video, audio) = pick(&m, 0);
        let (video, audio) = (video.unwrap(), audio.unwrap());
        assert_eq!((video.id.as_str(), video.height), ("v1080", 1080));
        assert_eq!(audio.id, "a1");
        assert_eq!(video.init.as_ref().unwrap().uri, "https://cdn.example/d/video/v1080/init.mp4");
        // 20 s in 4 s segments, numbered from 1 (the BaseURL is relative to the manifest).
        assert_eq!(video.segments.len(), 5);
        assert_eq!(video.segments[0].uri, "https://cdn.example/d/video/v1080/seg-00001.m4s");
        assert_eq!(video.segments[4].uri, "https://cdn.example/d/video/v1080/seg-00005.m4s");
        assert_eq!(audio.segments.len(), 5);
        // The cap picks the lower picture.
        assert_eq!(pick(&m, 720).0.unwrap().id, "v720");
        assert!(!video.protected);
    }

    #[test]
    fn a_timeline_template_with_repeats() {
        let m = parse(TIMELINE, "https://cdn.example/t/m.mpd").unwrap();
        let (video, _) = pick(&m, 0);
        let video = video.unwrap();
        // <S t=0 d=4000 r=2/> then <S d=2000/>: 4 segments at times 0, 4000, 8000, 12000.
        let uris: Vec<&str> = video.segments.iter().map(|s| s.uri.as_str()).collect();
        assert_eq!(
            uris,
            [
                "https://cdn.example/t/v/0.m4s",
                "https://cdn.example/t/v/4000.m4s",
                "https://cdn.example/t/v/8000.m4s",
                "https://cdn.example/t/v/12000.m4s",
            ]
        );
        assert_eq!(video.init.as_ref().unwrap().uri, "https://cdn.example/t/v/init.mp4");
    }

    #[test]
    fn a_segment_list_with_ranges() {
        let m = parse(LIST, "https://cdn.example/l/m.mpd").unwrap();
        let (video, audio) = pick(&m, 0);
        let video = video.unwrap();
        assert_eq!(video.init.as_ref().unwrap().range, Some((0, 899)));
        assert_eq!(video.segments.len(), 2);
        assert_eq!(video.segments[1].uri, "https://cdn.example/l/video.mp4");
        assert_eq!(video.segments[1].range, Some((5000, 9999)));
        // A representation that is just a BaseURL is one file.
        let audio = audio.unwrap();
        assert_eq!(audio.segments.len(), 1);
        assert_eq!(audio.segments[0].uri, "https://cdn.example/l/audio.m4a");
    }

    #[test]
    fn content_protection_is_drm() {
        let m = parse(PROTECTED, "https://cdn.example/p/m.mpd").unwrap();
        assert!(m.reps.iter().all(|r| r.protected));
    }

    #[test]
    fn dynamic_manifests_are_live() {
        let live = r#"<MPD type="dynamic"><Period><AdaptationSet mimeType="video/mp4"><Representation id="a"><BaseURL>a.mp4</BaseURL></Representation></AdaptationSet></Period></MPD>"#;
        assert!(parse(live, "https://x/m.mpd").unwrap().live);
    }

    #[test]
    fn other_text_is_refused() {
        assert!(matches!(parse("<html/>", "https://x/m.mpd"), Err(Failure::Invalid(_))));
        assert!(matches!(parse("nonsense", "https://x/m.mpd"), Err(Failure::Invalid(_))));
    }
}
