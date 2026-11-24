//! Questions Chromium puts to the user and the browser answers: JavaScript dialogs, "leave this
//! page?", HTTP logins, certificate errors, client certificates and file choosers. The engine
//! reports each as an [`crate::EngineEvent::Dialog`] and keeps the callback until
//! [`crate::Engine::answer_dialog`]; a page that navigates away withdraws its dialogs
//! ([`crate::EngineEvent::DialogCancelled`]). Also what the page info popover shows about a
//! connection ([`SecurityInfo`]).

use std::path::PathBuf;

/// Identifies one waiting question (unique for the lifetime of the engine).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DialogId(pub u64);

/// The kind of a JavaScript dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsDialogKind {
    Alert,
    Confirm,
    Prompt,
    /// "Leave site?": `reload` when the page is reloaded rather than left.
    BeforeUnload {
        reload: bool,
    },
}

/// How serious a certificate error is, in the words of the interstitial.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CertErrorKind {
    /// Signed by an authority this computer does not trust (self-signed, unknown root).
    UntrustedIssuer,
    /// The certificate is for another host name.
    WrongHost,
    /// Expired.
    Expired,
    /// Not valid yet (the computer's clock is probably wrong).
    NotYetValid,
    /// The issuer revoked it.
    Revoked,
    /// Weak signature or key.
    Weak,
    /// Anything else Chromium reports (invalid contents, name constraints, transparency ...).
    Other,
}

impl CertErrorKind {
    /// Maps Chromium's net error code (`net::ERR_CERT_*`, negative) to a kind. `date_expired`
    /// tells an expired certificate from one that is not valid yet (the code is the same).
    pub fn from_net_error(code: i32, date_expired: bool) -> Self {
        match code {
            -200 => Self::WrongHost,
            -201 if date_expired => Self::Expired,
            -201 => Self::NotYetValid,
            -202 => Self::UntrustedIssuer,
            -206 => Self::Revoked,
            -208 | -211 => Self::Weak,
            _ => Self::Other,
        }
    }

    /// Errors a user can never click through (the site cannot be trusted at all).
    pub fn is_fatal(self) -> bool {
        matches!(self, Self::Revoked)
    }
}

/// What a certificate says about itself (for the interstitial's details and the certificate
/// viewer).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CertSummary {
    /// "CN=example.com, O=Example" as Chromium prints it (display name).
    pub subject: String,
    pub issuer: String,
    /// Seconds since the Unix epoch (0: unknown).
    pub valid_from: i64,
    pub valid_to: i64,
    /// Serial number, hex with colons.
    pub serial: String,
    /// SHA-256 of the DER certificate, hex with colons (empty if not known).
    pub sha256: String,
    /// Issuer chain length behind the certificate.
    pub chain_len: usize,
}

/// A file chooser's mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileChooserMode {
    Open,
    OpenMultiple,
    OpenFolder,
    Save,
}

/// A page's `<input type=file>` (or a save dialog).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChooserRequest {
    pub mode: FileChooserMode,
    pub title: String,
    /// The suggested file or folder.
    pub default_path: String,
    /// Accepted types: extensions (".png"), MIME types ("image/*") as the page wrote them.
    pub accept: Vec<String>,
}

/// One question to the user.
#[derive(Clone, Debug, PartialEq)]
pub enum DialogRequest {
    Js {
        origin: String,
        kind: JsDialogKind,
        message: String,
        /// The prompt's initial text.
        default_text: String,
    },
    /// The site (or a proxy) wants a user name and password.
    Auth {
        host: String,
        port: u16,
        realm: String,
        scheme: String,
        origin: String,
        proxy: bool,
    },
    /// The connection to `url` has a certificate error.
    CertificateError {
        url: String,
        host: String,
        kind: CertErrorKind,
        code: i32,
        cert: CertSummary,
    },
    /// The site asks for a client certificate: pick one of `certs` (or none).
    ClientCertificate {
        host: String,
        port: u16,
        certs: Vec<CertSummary>,
    },
    FileChooser(FileChooserRequest),
}

/// The answer to a [`DialogRequest`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogAnswer {
    /// OK / Leave / Stay (`ok` false) of a JavaScript dialog; `text` is the prompt's input.
    Js { ok: bool, text: String },
    /// A login (`None`: cancelled).
    Auth(Option<(String, String)>),
    /// Continue past the certificate error (`false`: back to safety).
    Proceed(bool),
    /// The index of the certificate in the request's list (`None`: no certificate).
    ClientCertificate(Option<usize>),
    /// The chosen files (`None`: cancelled).
    Files(Option<Vec<PathBuf>>),
}

/// How much of a page was loaded insecurely (mixed content).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MixedContent {
    #[default]
    None,
    /// Images, video: shown but not run.
    Displayed,
    /// Scripts, styles ... ran over an insecure connection.
    Ran,
}

/// What the connection of the page shown by a view looks like.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecurityInfo {
    pub url: String,
    /// Loaded over TLS with a certificate Chromium accepted.
    pub secure: bool,
    /// The page was loaded after the user clicked through a certificate error.
    pub cert_error: bool,
    pub mixed: MixedContent,
    /// "TLS 1.3" and so on (empty if unknown).
    pub protocol: String,
    pub cert: Option<CertSummary>,
}

/// Formats bytes as "aa:bb:cc".
pub fn hex_colons(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            out.push(':');
        }
        out.push_str(&format!("{b:02X}"));
    }
    out
}

/// What the accept list of an `<input type=file accept=...>` means, for the chooser's title
/// line: "Images", "PNG, JPG" and so on.
pub fn describe_accept(accept: &[String]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for entry in accept {
        let entry = entry.trim();
        let label = match entry {
            "" => continue,
            "image/*" => "Images".to_owned(),
            "video/*" => "Videos".to_owned(),
            "audio/*" => "Audio".to_owned(),
            "text/*" => "Text".to_owned(),
            "application/pdf" => "PDF".to_owned(),
            e if e.starts_with('.') => e[1..].to_ascii_uppercase(),
            e => e.rsplit('/').next().unwrap_or(e).to_ascii_uppercase(),
        };
        if !parts.contains(&label) {
            parts.push(label);
        }
    }
    parts.join(", ")
}

/// Whether `name` (a file name) matches one of the accept entries (extensions and MIME
/// wildcards by extension); an empty list accepts everything.
pub fn accepts(accept: &[String], name: &str) -> bool {
    if accept.iter().all(|a| a.trim().is_empty()) {
        return true;
    }
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    accept.iter().any(|entry| {
        let entry = entry.trim().to_ascii_lowercase();
        if let Some(e) = entry.strip_prefix('.') {
            return e == ext;
        }
        let guess = match ext {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "bmp" | "svg" => "image/",
            "mp4" | "webm" | "mkv" | "mov" | "avi" => "video/",
            "mp3" | "ogg" | "wav" | "flac" | "m4a" | "opus" => "audio/",
            "txt" | "csv" | "md" | "html" | "css" => "text/",
            "pdf" => "application/pdf",
            _ => "",
        };
        match entry.strip_suffix("/*") {
            Some(prefix) => !guess.is_empty() && guess.starts_with(&format!("{prefix}/")),
            None => entry == guess || (entry == "application/pdf" && ext == "pdf"),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn net_errors_become_kinds() {
        assert_eq!(CertErrorKind::from_net_error(-202, false), CertErrorKind::UntrustedIssuer);
        assert_eq!(CertErrorKind::from_net_error(-200, false), CertErrorKind::WrongHost);
        assert_eq!(CertErrorKind::from_net_error(-201, true), CertErrorKind::Expired);
        assert_eq!(CertErrorKind::from_net_error(-201, false), CertErrorKind::NotYetValid);
        assert_eq!(CertErrorKind::from_net_error(-206, false), CertErrorKind::Revoked);
        assert_eq!(CertErrorKind::from_net_error(-211, false), CertErrorKind::Weak);
        assert_eq!(CertErrorKind::from_net_error(-999, false), CertErrorKind::Other);
        assert!(CertErrorKind::Revoked.is_fatal());
        assert!(!CertErrorKind::Expired.is_fatal());
    }

    #[test]
    fn hex_is_colon_separated() {
        assert_eq!(hex_colons(&[0, 171, 255]), "00:AB:FF");
        assert_eq!(hex_colons(&[]), "");
    }

    #[test]
    fn accept_lists_read_like_a_person() {
        let a = |s: &[&str]| s.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        assert_eq!(describe_accept(&a(&["image/*"])), "Images");
        assert_eq!(describe_accept(&a(&[".png", ".jpg", ".png"])), "PNG, JPG");
        assert_eq!(describe_accept(&a(&["", "application/pdf"])), "PDF");
        assert_eq!(describe_accept(&[]), "");
    }

    #[test]
    fn accept_matching() {
        let a = |s: &[&str]| s.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        assert!(accepts(&[], "x.bin"));
        assert!(accepts(&a(&[".png"]), "Photo.PNG"));
        assert!(!accepts(&a(&[".png"]), "photo.jpg"));
        assert!(accepts(&a(&["image/*"]), "a.webp"));
        assert!(!accepts(&a(&["image/*"]), "a.pdf"));
        assert!(accepts(&a(&["application/pdf"]), "a.pdf"));
        assert!(accepts(&a(&["video/*", ".txt"]), "a.txt"));
    }
}
