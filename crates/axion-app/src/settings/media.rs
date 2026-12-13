//! Settings › Media: how videos play (skip interval, speed, resuming, the next video, the
//! volume), the Playlist's downloads, Picture in Picture and captions, and the system side
//! (hardware decoding, playing on in background tabs, the Now Playing card).

use axion_i18n::tr_mark;
use axion_kit::Icon;
use axion_kit::controls::picker::Hue;

use axion_kit::Ui;

use super::schema::{Ctx, Pane, PaneId, bind, button, custom, popup, section, switch, text, value_label};
use super::{Msg, Outcome};

pub fn pane() -> Pane {
    Pane::new(
        PaneId::Media,
        tr_mark("Media"),
        Icon::Media,
        Hue::Pink,
        vec![
            section(
                "playback",
                "",
                vec![
                    popup(
                        tr_mark("Skip interval"),
                        bind!(media.skip_seconds),
                        vec![
                            (10.0, tr_mark("10 Seconds")),
                            (15.0, tr_mark("15 Seconds")),
                            (30.0, tr_mark("30 Seconds")),
                        ],
                    )
                    .words("skip seek jump springen spulen"),
                    popup(
                        tr_mark("Default speed"),
                        bind!(media.default_playback_speed),
                        vec![
                            (0.75, tr_mark("0.75×")),
                            (1.0, tr_mark("Normal")),
                            (1.25, tr_mark("1.25×")),
                            (1.5, tr_mark("1.5×")),
                            (2.0, tr_mark("2×")),
                        ],
                    )
                    .words("playback speed rate geschwindigkeit tempo"),
                    switch(tr_mark("Resume where you left off"), bind!(playlist.resume_playback))
                        .words("resume continue position fortsetzen"),
                    switch(tr_mark("Play next video automatically"), bind!(playlist.autoadvance))
                        .words("autoplay next weiter automatisch"),
                    switch(tr_mark("Remember volume"), bind!(playlist.remember_volume))
                        .words("volume mute lautstärke"),
                ],
            ),
            section(
                "playlist",
                tr_mark("Playlist"),
                vec![
                    switch(tr_mark("Download playlist items"), bind!(playlist.auto_download))
                        .words("offline download auto herunterladen"),
                    popup(
                        tr_mark("Remove downloads"),
                        bind!(playlist.keep_downloads_days),
                        vec![
                            (0, tr_mark("Never")),
                            (7, tr_mark("After One Week")),
                            (30, tr_mark("After One Month")),
                        ],
                    )
                    .words("delete keep storage löschen speicher"),
                    switch(tr_mark("Remove watched downloads"), bind!(playlist.remove_watched_downloads))
                        .words("watched delete gesehen löschen"),
                    popup(
                        tr_mark("Download quality"),
                        bind!(media.download_max_height),
                        vec![
                            (0, tr_mark("Best Available")),
                            (1080, tr_mark("Up to 1080p")),
                            (720, tr_mark("Up to 720p")),
                            (480, tr_mark("Up to 480p")),
                        ],
                    )
                    .words("quality resolution hls dash stream qualität auflösung"),
                    switch(
                        tr_mark("Notify when a download fails"),
                        bind!(media.download_failure_notification),
                    )
                    .words("notification notify failed error download benachrichtigung fehlgeschlagen fehler"),
                ],
            )
            .note(tr_mark(
                "Streams (HLS, DASH) are joined with ffmpeg when it is installed. Protected videos (DRM) can't be downloaded.",
            )),
            section(
                "picture",
                "",
                vec![
                    switch(tr_mark("Picture in Picture on tab switch"), bind!(media.auto_pip_on_tab_switch))
                        .words("pip picture in picture bild im bild tab"),
                    text(tr_mark("Caption language"), bind!(media.caption_language))
                        .placeholder(tr_mark("Off"))
                        .words("captions subtitles language untertitel sprache"),
                ],
            )
            .note(tr_mark("Captions turn on when a track's name matches, like “Deutsch” or “en”.")),
            section(
                "drm",
                tr_mark("Protected Video and Codecs"),
                vec![
                    custom("drm.widevine", tr_mark("Protected video (Widevine)"), widevine_state)
                        .words("drm widevine netflix disney spotify prime cdm geschützt"),
                    custom("drm.codecs", tr_mark("H.264 and AAC"), codec_state)
                        .words("codec h264 avc aac mp4 proprietary codecs"),
                    switch(tr_mark("Use Widevine from other browsers"), bind!(media.widevine_auto_register))
                        .words("widevine chrome brave chromium search module suchen"),
                    text(tr_mark("Widevine folder"), bind!(media.widevine_path))
                        .placeholder(tr_mark("Automatic"))
                        .words("widevine path folder libwidevinecdm manifest pfad ordner"),
                    button("drm.open", tr_mark("Install Widevine"), tr_mark("Show Steps and Diagnostics"), || {
                        Outcome::OpenDrmPage
                    })
                    .words("widevine install drm diagnostics probe installieren"),
                ],
            )
            .note(tr_mark(
                "Axion never downloads Widevine itself. It uses the copy that Chrome, Chromium or Brave keep on this computer, or the folder above; changes apply after a restart.",
            )),
            section(
                "system",
                "",
                vec![
                    switch(tr_mark("Hardware video decoding"), bind!(media.hardware_decoding))
                        .words("gpu vaapi hardware decoding"),
                    switch(tr_mark("Keep playing in background tabs"), bind!(tabs.keep_media_awake))
                        .words("background audio freeze hintergrund"),
                    switch(tr_mark("Show Now Playing in the sidebar"), bind!(media.now_playing_card))
                        .words("now playing card sidebar seitenleiste"),
                    switch(tr_mark("Show videos in Now Playing"), bind!(media.now_playing_video))
                        .words("now playing card video music musik jetzt läuft"),
                ],
            ),
        ],
    )
}

fn widevine_state(ui: &mut Ui<Msg>, _ctx: &mut Ctx<'_>) {
    let (text, _) = crate::internal::about::widevine_state(
        &axion_engine::drm::registration(),
        &axion_engine::components::Widevine::Missing,
    );
    value_label(ui, &text);
}

fn codec_state(ui: &mut Ui<Msg>, _ctx: &mut Ctx<'_>) {
    let (text, _) = crate::internal::about::codec_state(axion_engine::drm::codec_build_if_ready());
    value_label(ui, text);
}
