//! Why a download failed, specifically enough to tell people what to do.

use axion_i18n::{tr, tr_fmt};

/// A download that did not complete.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// Stopped on request.
    #[error("cancelled")]
    Cancelled,
    /// The host refused (401/403): usually a Referer or cookie check.
    #[error("refused with HTTP {0}")]
    Forbidden(u16),
    /// The address is gone (404/410): signed addresses expire.
    #[error("gone with HTTP {0}")]
    Gone(u16),
    /// Not available in this region (HTTP 451).
    #[error("not available in this region")]
    Geo,
    /// DRM (Widevine, FairPlay, PlayReady, common encryption): never attempted.
    #[error("protected content")]
    Protected,
    /// A live stream has no end to download up to.
    #[error("live stream")]
    Live,
    /// The connection or the host failed (after the retries).
    #[error("network: {0}")]
    Network(String),
    /// Writing the file failed.
    #[error("disk: {0}")]
    Disk(String),
    /// What came back is not (or not a usable) media file or playlist.
    #[error("not usable media: {0}")]
    Invalid(String),
}

impl Failure {
    /// Whether trying again later may help.
    pub fn retryable(&self) -> bool {
        matches!(self, Self::Network(_) | Self::Disk(_) | Self::Cancelled)
    }

    /// The reason for people, in the UI language.
    pub fn text(&self) -> String {
        match self {
            Self::Cancelled => tr("The download was cancelled.").to_owned(),
            Self::Forbidden(401) => tr(
                "The site wants you to sign in first (HTTP 401). Sign in on the video's page, then add the video again.",
            )
            .to_owned(),
            Self::Forbidden(code) => tr_fmt!(
                "The site refused the download (HTTP {code}) even with the page's own headers. It probably only serves the video on its own page.",
                code = code
            ),
            Self::Gone(code) => tr_fmt!(
                "The video's address has expired (HTTP {code}). Open its page again and add the video anew.",
                code = code
            ),
            Self::Geo => tr("This video is not available in your region.").to_owned(),
            Self::Protected => tr("Protected content (DRM), it cannot be downloaded.").to_owned(),
            Self::Live => tr("A live stream can't be downloaded.").to_owned(),
            Self::Network(why) => tr_fmt!("The connection failed: {why}", why = why),
            Self::Disk(why) => tr_fmt!("Saving the file failed: {why}", why = why),
            Self::Invalid(why) => tr_fmt!("This is not a video the downloader understands: {why}", why = why),
        }
    }

    /// The failure an HTTP status means (`None` for success).
    pub fn from_status(status: u16) -> Option<Self> {
        match status {
            200..=299 => None,
            401 | 403 => Some(Self::Forbidden(status)),
            404 | 410 => Some(Self::Gone(status)),
            451 => Some(Self::Geo),
            _ => Some(Self::Network(format!("HTTP {status}"))),
        }
    }
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        Self::Disk(e.to_string())
    }
}
