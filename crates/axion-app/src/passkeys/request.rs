//! The passkey bridge's messages (`bridge.js`) and which requests Axion's authenticator takes.
//! Pure functions: no engine, no vault.
//!
//! What a page reports is not trusted: the browser checks the reported origin against the
//! tab's own address and the RP ID against that origin before any passkey is loaded, and
//! Chromium checks both again (with the real frame) when the page then calls WebAuthn.

use base64::Engine as _;
use serde_json::Value;

/// Console messages of the bridge start with this.
pub const PREFIX: &str = "\u{1}axion:passkey:";

/// The most credential descriptors read from one request (the bridge sends at most 64 too).
const MAX_DESCRIPTORS: usize = 64;

/// A credential the page named (`allowCredentials` / `excludeCredentials`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Descriptor {
    pub id: Vec<u8>,
    pub transports: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct User {
    pub id: Vec<u8>,
    pub name: String,
    pub display_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Create {
        rp_name: String,
        user: User,
        exclude: Vec<Descriptor>,
        /// `authenticatorSelection.authenticatorAttachment` (`""`: either).
        attachment: String,
    },
    Get {
        allow: Vec<Descriptor>,
        /// `mediation: "conditional"`: the passkey list waits for a sign-in field.
        conditional: bool,
    },
}

/// A WebAuthn request as the bridge reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// The bridge's id for it (answers name it).
    pub id: String,
    /// The origin of the frame that asks (as the page says; checked against the tab).
    pub origin: String,
    pub top_frame: bool,
    pub rp_id: String,
    /// `userVerification`: `required`, `preferred` or `discouraged`.
    pub uv: String,
    /// The site's `timeout` (milliseconds; 0: none given).
    pub timeout_ms: u64,
    pub op: Op,
}

impl Request {
    pub fn uv_required(&self) -> bool {
        self.uv == "required"
    }
}

/// What the bridge says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Request(Box<Request>),
    /// The page aborted a request it was still waiting on.
    Cancel {
        id: String,
    },
    /// A conditional request's sign-in field got the focus.
    Focus {
        id: String,
    },
    /// The page's call to the original API ended (`credential`: the new or used credential's
    /// id when it worked).
    Done {
        id: String,
        ok: bool,
        credential: Vec<u8>,
    },
}

/// Whether a console message is the bridge's.
pub fn is_message(console_message: &str) -> bool {
    console_message.starts_with(PREFIX)
}

pub fn b64url_decode(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(text.trim_end_matches('=')).ok()
}

/// Standard base64 (what the DevTools protocol uses for binary fields).
pub fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn b64_decode(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::STANDARD.decode(text).ok()
}

fn string(v: &Value, key: &str, max: usize) -> String {
    let s = v.get(key).and_then(Value::as_str).unwrap_or_default();
    s.chars().take(max).collect()
}

fn descriptors(v: Option<&Value>) -> Option<Vec<Descriptor>> {
    let Some(list) = v.and_then(Value::as_array) else { return Some(Vec::new()) };
    list.iter()
        .take(MAX_DESCRIPTORS)
        .map(|d| {
            let id = b64url_decode(d.get("id")?.as_str()?)?;
            let transports = d
                .get("transports")
                .and_then(Value::as_array)
                .map(|t| t.iter().filter_map(Value::as_str).take(8).map(str::to_owned).collect())
                .unwrap_or_default();
            Some(Descriptor { id, transports })
        })
        .collect()
}

/// Reads a bridge message (`None`: not one, or malformed).
pub fn parse(console_message: &str) -> Option<Message> {
    let v: Value = serde_json::from_str(console_message.strip_prefix(PREFIX)?).ok()?;
    let id = string(&v, "id", 64);
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match v.get("op")?.as_str()? {
        "cancel" => Some(Message::Cancel { id }),
        "focus" => Some(Message::Focus { id }),
        "done" => Some(Message::Done {
            id,
            ok: v.get("ok").and_then(Value::as_bool).unwrap_or(false),
            credential: b64url_decode(&string(&v, "credential", 2048)).unwrap_or_default(),
        }),
        op @ ("create" | "get") => {
            let op = if op == "create" {
                let user = v.get("user")?;
                Op::Create {
                    rp_name: string(&v, "rpName", 200),
                    user: User {
                        id: b64url_decode(user.get("id")?.as_str()?)?,
                        name: string(user, "name", 200),
                        display_name: string(user, "displayName", 200),
                    },
                    exclude: descriptors(v.get("exclude"))?,
                    attachment: string(&v, "attachment", 32),
                }
            } else {
                Op::Get {
                    allow: descriptors(v.get("allow"))?,
                    conditional: v.get("conditional").and_then(Value::as_bool).unwrap_or(false),
                }
            };
            Some(Message::Request(Box::new(Request {
                id,
                origin: string(&v, "origin", 300),
                top_frame: v.get("top").and_then(Value::as_bool).unwrap_or(false),
                rp_id: string(&v, "rpId", 253).to_ascii_lowercase(),
                uv: string(&v, "uv", 32),
                timeout_ms: v
                    .get("timeout")
                    .and_then(Value::as_f64)
                    .map_or(0, |t| t.clamp(0.0, 3.6e6) as u64),
                op,
            })))
        }
        _ => None,
    }
}

/// The scheme and host of an origin or URL (`None`: no host).
fn scheme_host(url: &str) -> Option<(String, String)> {
    let parsed = url::Url::parse(url).ok()?;
    Some((parsed.scheme().to_owned(), parsed.host_str()?.to_ascii_lowercase()))
}

/// The origin of a page address (`https://example.com:8443`).
pub fn origin_of(url: &str) -> String {
    url::Url::parse(url).map(|u| u.origin().ascii_serialization()).unwrap_or_default()
}

/// WebAuthn needs a secure context: HTTPS, or a local address over HTTP.
pub fn secure_origin(origin: &str) -> bool {
    let Some((scheme, host)) = scheme_host(origin) else { return false };
    match scheme.as_str() {
        "https" => true,
        "http" => {
            host == "localhost"
                || host.ends_with(".localhost")
                || host == "127.0.0.1"
                || host == "[::1]"
                || host == "::1"
        }
        _ => false,
    }
}

/// Whether `rp_id` may be used by a page at `origin`: the origin's host itself, or a parent
/// domain of it that is not a public suffix (`login.example.com` may use `example.com`, never
/// `com` or `co.uk`, and `example.com` may not use `login.example.com`).
pub fn rp_id_valid_for(rp_id: &str, origin: &str) -> bool {
    let Some((_, host)) = scheme_host(origin) else { return false };
    let rp = rp_id.trim().to_ascii_lowercase();
    if rp.is_empty() || rp.starts_with('.') || rp.ends_with('.') {
        return false;
    }
    if rp == host {
        return true;
    }
    if host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') {
        return false;
    }
    if !host.ends_with(&format!(".{rp}")) {
        return false;
    }
    // The parent must be the registrable domain or below it.
    let Some(registrable) = axion_vault::site::registrable(&host) else { return false };
    rp == registrable || rp.ends_with(&format!(".{registrable}"))
}

/// Why Axion leaves a request to Chromium.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// Passkeys are off in Settings.
    Disabled,
    /// A frame of another origin than the tab's (Chromium's permissions policy decides).
    OtherOrigin,
    /// Not HTTPS (Chromium refuses).
    Insecure,
    /// The RP ID does not belong to the origin (Chromium answers SecurityError).
    WrongRpId,
    /// The site wants a security key (`authenticatorAttachment: "cross-platform"`).
    CrossPlatform,
}

/// What Axion does with a request before looking into the vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handling {
    /// Axion's platform authenticator answers it (after asking the user).
    Ours,
    /// Chromium's own WebAuthn gets it unchanged.
    Pass(Pass),
}

/// Classifies `req` from a tab at `tab_url`.
pub fn classify(req: &Request, tab_url: &str, enabled: bool) -> Handling {
    if !enabled {
        return Handling::Pass(Pass::Disabled);
    }
    // Only the top frame and frames of its origin: the bridge says which it is, and it must
    // match the tab's address (a page cannot ask for another site's passkeys).
    let tab_origin = origin_of(tab_url);
    if tab_origin.is_empty() || req.origin != tab_origin {
        return Handling::Pass(Pass::OtherOrigin);
    }
    if !secure_origin(&req.origin) {
        return Handling::Pass(Pass::Insecure);
    }
    if !rp_id_valid_for(&req.rp_id, &req.origin) {
        return Handling::Pass(Pass::WrongRpId);
    }
    if let Op::Create { attachment, .. } = &req.op
        && attachment == "cross-platform"
    {
        return Handling::Pass(Pass::CrossPlatform);
    }
    Handling::Ours
}

/// Whether a `get` names only credentials that are not Axion's and live on security keys
/// (USB, NFC, Bluetooth): those go to Chromium. `ours` says whether Axion has a credential id.
pub fn wants_security_key(allow: &[Descriptor], ours: impl Fn(&[u8]) -> bool) -> bool {
    !allow.is_empty()
        && !allow.iter().any(|d| ours(&d.id))
        && allow.iter().all(|d| {
            !d.transports.is_empty()
                && d.transports.iter().all(|t| matches!(t.as_str(), "usb" | "nfc" | "ble" | "smart-card"))
        })
}

/// Prompts a page brought up, for the per-minute limit.
#[derive(Debug, Default)]
pub struct RateLimit {
    times: Vec<std::time::Instant>,
}

impl RateLimit {
    /// Records a prompt at `now` if fewer than `max` were shown in the last minute.
    pub fn allow(&mut self, now: std::time::Instant, max: u32) -> bool {
        self.times.retain(|t| now.duration_since(*t) < std::time::Duration::from_secs(60));
        if self.times.len() >= max as usize {
            return false;
        }
        self.times.push(now);
        true
    }
}

/// The script that hands the bridge its answer (`proceed`, `pass`, `deny`, `busy`, `wait`).
pub fn answer_script(key: &str, id: &str, verdict: &str) -> String {
    // Key, id and verdict are ours or hex (checked in `parse`): nothing to escape.
    format!("(function(){{var b=window['{key}'];if(b)b.answer('{id}','{verdict}');}})();")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(json: &str) -> Option<Message> {
        parse(&format!("{PREFIX}{json}"))
    }

    fn create(origin: &str, rp: &str, attachment: &str) -> Request {
        Request {
            id: "ab".into(),
            origin: origin.into(),
            top_frame: true,
            rp_id: rp.into(),
            uv: "preferred".into(),
            timeout_ms: 0,
            op: Op::Create {
                rp_name: String::new(),
                user: User::default(),
                exclude: vec![],
                attachment: attachment.into(),
            },
        }
    }

    #[test]
    fn parses_the_bridge_messages() {
        let m = msg(
            r#"{"op":"create","id":"0a1b","origin":"https://example.com","top":true,"rpId":"Example.com",
            "rpName":"Ex","user":{"id":"AQID","name":"ada","displayName":"Ada"},
            "exclude":[{"id":"BAU","transports":["internal"]}],"attachment":"platform","uv":"required"}"#,
        );
        let Some(Message::Request(r)) = m else { panic!("{m:?}") };
        assert_eq!(r.rp_id, "example.com");
        assert!(r.uv_required() && r.top_frame);
        let Op::Create { user, exclude, attachment, .. } = r.op else { panic!() };
        assert_eq!(user.id, vec![1, 2, 3]);
        assert_eq!(exclude, vec![Descriptor { id: vec![4, 5], transports: vec!["internal".into()] }]);
        assert_eq!(attachment, "platform");
        let m = msg(
            r#"{"op":"get","id":"ff","origin":"https://a.com","rpId":"a.com","allow":[],"conditional":true}"#,
        );
        assert!(matches!(m, Some(Message::Request(r)) if matches!(r.op, Op::Get { conditional: true, .. })));
        assert_eq!(msg(r#"{"op":"cancel","id":"ff"}"#), Some(Message::Cancel { id: "ff".into() }));
        assert_eq!(msg(r#"{"op":"focus","id":"ff"}"#), Some(Message::Focus { id: "ff".into() }));
        assert_eq!(
            msg(r#"{"op":"done","id":"ff","ok":true,"credential":"AQ"}"#),
            Some(Message::Done { id: "ff".into(), ok: true, credential: vec![1] })
        );
        // Ids must be hex (they go into a script); unknown ops and broken ids are dropped.
        assert_eq!(msg(r#"{"op":"cancel","id":"x');alert(1);//"}"#), None);
        assert_eq!(msg(r#"{"op":"steal","id":"ff"}"#), None);
        assert_eq!(msg(r#"{"op":"get","id":"ff","allow":[{"id":"%%%"}]}"#), None);
        assert_eq!(parse("\u{1}axion:vault:{}"), None);
        assert!(is_message(&format!("{PREFIX}{{}}")) && !is_message("hello"));
    }

    #[test]
    fn secure_contexts() {
        assert!(secure_origin("https://example.com"));
        assert!(secure_origin("http://localhost:8080"));
        assert!(secure_origin("http://app.localhost"));
        assert!(secure_origin("http://127.0.0.1:3000"));
        assert!(!secure_origin("http://example.com"));
        assert!(!secure_origin("file:///tmp/x.html"));
        assert!(!secure_origin(""));
    }

    #[test]
    fn rp_ids_must_belong_to_the_origin() {
        assert!(rp_id_valid_for("example.com", "https://example.com"));
        assert!(rp_id_valid_for("example.com", "https://login.example.com"));
        assert!(rp_id_valid_for("example.co.uk", "https://www.example.co.uk"));
        assert!(rp_id_valid_for("localhost", "http://localhost:8080"));
        assert!(!rp_id_valid_for("login.example.com", "https://example.com"), "no child domains");
        assert!(!rp_id_valid_for("com", "https://example.com"), "no public suffix");
        assert!(!rp_id_valid_for("co.uk", "https://example.co.uk"), "no public suffix");
        assert!(!rp_id_valid_for("ample.com", "https://example.com"), "no partial labels");
        assert!(!rp_id_valid_for("google.com", "https://evil.com"));
        assert!(!rp_id_valid_for("example.com", "https://127.0.0.1"));
        assert!(!rp_id_valid_for("", "https://example.com"));
    }

    #[test]
    fn classification() {
        let tab = "https://login.example.com/signin?x=1";
        let r = create("https://login.example.com", "example.com", "");
        assert_eq!(classify(&r, tab, true), Handling::Ours);
        assert_eq!(classify(&r, tab, false), Handling::Pass(Pass::Disabled));
        // A frame of another site (or one lying about its origin) is not ours.
        let other = create("https://ads.example.net", "example.net", "");
        assert_eq!(classify(&other, tab, true), Handling::Pass(Pass::OtherOrigin));
        let wrong = create("https://login.example.com", "google.com", "");
        assert_eq!(classify(&wrong, tab, true), Handling::Pass(Pass::WrongRpId));
        let key = create("https://login.example.com", "example.com", "cross-platform");
        assert_eq!(classify(&key, tab, true), Handling::Pass(Pass::CrossPlatform));
        let platform = create("https://login.example.com", "example.com", "platform");
        assert_eq!(classify(&platform, tab, true), Handling::Ours);
        let plain = create("http://example.com", "example.com", "");
        assert_eq!(classify(&plain, "http://example.com/", true), Handling::Pass(Pass::Insecure));
        let mut get = r.clone();
        get.op = Op::Get { allow: vec![], conditional: true };
        assert_eq!(classify(&get, tab, true), Handling::Ours);
    }

    #[test]
    fn security_key_requests() {
        let usb = |id: u8| Descriptor { id: vec![id], transports: vec!["usb".into(), "nfc".into()] };
        let internal = |id: u8| Descriptor { id: vec![id], transports: vec!["internal".into()] };
        let unknown = |id: u8| Descriptor { id: vec![id], transports: vec![] };
        let ours = |id: &[u8]| id == [9];
        assert!(wants_security_key(&[usb(1), usb(2)], ours));
        assert!(!wants_security_key(&[usb(1), usb(9)], ours), "one of ours is named");
        assert!(!wants_security_key(&[usb(1), internal(2)], ours));
        assert!(!wants_security_key(&[unknown(1)], ours), "no transports: could be anywhere");
        assert!(!wants_security_key(&[], ours), "discoverable: ours");
    }

    #[test]
    fn rate_limit() {
        let mut limit = RateLimit::default();
        let t = std::time::Instant::now();
        assert!(limit.allow(t, 2));
        assert!(limit.allow(t, 2));
        assert!(!limit.allow(t, 2));
        assert!(limit.allow(t + std::time::Duration::from_secs(61), 2));
    }

    #[test]
    fn answer_scripts() {
        assert_eq!(
            answer_script("__k", "ab12", "proceed"),
            "(function(){var b=window['__k'];if(b)b.answer('ab12','proceed');})();"
        );
    }
}
