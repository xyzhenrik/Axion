//! Coloured file-type icons for downloaded files (artwork from the owner's Origin file
//! manager, see `assets/file-icons/README.md`): which icon a file gets by its name and MIME
//! type, and registering the pictures with the kit's compositor, lazily on first use.

use std::collections::HashSet;
use std::path::Path;

use crate::kit_host::KitHost;

/// The first kit image id of the file icons (`BASE + icon index`; clear of favicon ids, which
/// are hashes, and of the picture ids, which are small counters or tagged differently).
const BASE: u64 = 0xF11E_1C0A_0000_0000;

macro_rules! icons {
    ($($variant:ident => $file:literal),* $(,)?) => {
        /// A file type's icon.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum FileIcon {
            $($variant),*
        }

        impl FileIcon {
            /// Every icon.
            pub const ALL: &'static [FileIcon] = &[$(FileIcon::$variant),*];

            /// The embedded PNG.
            fn png(self) -> &'static [u8] {
                match self {
                    $(FileIcon::$variant => include_bytes!(concat!(
                        env!("CARGO_MANIFEST_DIR"), "/../../assets/file-icons/", $file, ".png"
                    ))),*
                }
            }

            /// The icon's file name stem in `assets/file-icons`.
            pub fn name(self) -> &'static str {
                match self {
                    $(FileIcon::$variant => $file),*
                }
            }
        }
    };
}

icons! {
    Android => "android",
    AppImage => "appimage",
    Archive => "archive",
    ArchiveZip => "archive_zip",
    Audio => "audio",
    Certificate => "certificate",
    Code => "code",
    Config => "config",
    Database => "database",
    Design => "design",
    DiskImage => "disk_image",
    Document => "document",
    Ebook => "ebook",
    Executable => "executable",
    Font => "font",
    Html => "html",
    Image => "image",
    Json => "json",
    Lockfile => "lockfile",
    Log => "log",
    Markdown => "markdown",
    Model3d => "model3d",
    Package => "package",
    Pdf => "pdf",
    Presentation => "presentation",
    Shell => "shell",
    Spreadsheet => "spreadsheet",
    Sql => "sql",
    Subtitle => "subtitle",
    Text => "text",
    Toml => "toml",
    Torrent => "torrent",
    Vector => "vector",
    Video => "video",
    Word => "word",
    Xml => "xml",
    Yaml => "yaml",
}

impl FileIcon {
    /// The icon of a file by its name's extension, else by its MIME type; a plain document
    /// for anything unknown.
    pub fn of(name: &str, mime: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        if lower.contains(".pkg.tar") {
            return Self::Package;
        }
        let ext = Path::new(&lower).extension().and_then(|e| e.to_str()).unwrap_or_default();
        Self::by_extension(ext).or_else(|| Self::by_mime(mime)).unwrap_or(Self::Document)
    }

    fn by_extension(ext: &str) -> Option<Self> {
        Some(match ext {
            "zip" | "7z" | "rar" | "jar" | "war" | "cab" => Self::ArchiveZip,
            "tar" | "gz" | "tgz" | "xz" | "txz" | "bz2" | "tbz2" | "zst" | "lz" | "lzma" | "z" => {
                Self::Archive
            }
            "mp3" | "flac" | "ogg" | "oga" | "opus" | "wav" | "m4a" | "aac" | "wma" | "aiff" | "mid" => {
                Self::Audio
            }
            "mp4" | "mkv" | "webm" | "mov" | "m4v" | "avi" | "wmv" | "flv" | "mpg" | "mpeg" | "ogv" => {
                Self::Video
            }
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "avif" | "bmp" | "heic" | "heif" | "tif" | "tiff"
            | "ico" | "jxl" | "raw" | "cr2" | "nef" | "dng" => Self::Image,
            "svg" | "ai" | "eps" => Self::Vector,
            "psd" | "xcf" | "kra" | "fig" | "sketch" | "afdesign" => Self::Design,
            "pdf" => Self::Pdf,
            "doc" | "docx" | "odt" | "rtf" | "dot" | "dotx" => Self::Word,
            "xls" | "xlsx" | "ods" | "csv" | "tsv" | "xlsm" => Self::Spreadsheet,
            "ppt" | "pptx" | "odp" | "key" | "pps" | "ppsx" => Self::Presentation,
            "iso" | "img" | "dmg" | "vhd" | "vmdk" | "qcow2" | "vdi" => Self::DiskImage,
            "exe" | "msi" | "run" | "bin" | "bat" | "com" => Self::Executable,
            "sh" | "bash" | "zsh" | "fish" | "ps1" => Self::Shell,
            "appimage" => Self::AppImage,
            "apk" | "aab" | "xapk" => Self::Android,
            "deb" | "rpm" | "pkg" | "snap" | "flatpak" | "crx" | "xpi" | "whl" | "gem" | "nupkg" => {
                Self::Package
            }
            "ttf" | "otf" | "woff" | "woff2" | "ttc" | "eot" => Self::Font,
            "epub" | "mobi" | "azw" | "azw3" | "fb2" | "djvu" => Self::Ebook,
            "torrent" | "magnet" => Self::Torrent,
            "json" | "jsonl" | "geojson" => Self::Json,
            "xml" | "xsl" | "xsd" | "rss" | "atom" => Self::Xml,
            "yaml" | "yml" => Self::Yaml,
            "toml" => Self::Toml,
            "html" | "htm" | "xhtml" => Self::Html,
            "md" | "markdown" => Self::Markdown,
            "txt" | "text" | "nfo" => Self::Text,
            "log" => Self::Log,
            "sql" => Self::Sql,
            "db" | "sqlite" | "sqlite3" | "mdb" => Self::Database,
            "srt" | "vtt" | "ass" | "ssa" | "sub" => Self::Subtitle,
            "lock" => Self::Lockfile,
            "pem" | "crt" | "cer" | "der" | "p12" | "pfx" | "gpg" | "asc" | "pub" => Self::Certificate,
            "conf" | "cfg" | "ini" | "desktop" | "service" | "properties" => Self::Config,
            "obj" | "stl" | "fbx" | "blend" | "gltf" | "glb" | "3ds" | "dae" => Self::Model3d,
            "c" | "h" | "cpp" | "hpp" | "cs" | "css" | "go" | "java" | "js" | "mjs" | "ts" | "tsx"
            | "jsx" | "kt" | "lua" | "php" | "py" | "rb" | "rs" | "swift" | "zig" | "scala" | "pl" => {
                Self::Code
            }
            _ => return None,
        })
    }

    fn by_mime(mime: &str) -> Option<Self> {
        let mime = mime.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
        Some(match mime.as_str() {
            "image/svg+xml" => Self::Vector,
            "application/pdf" => Self::Pdf,
            "application/zip" | "application/x-7z-compressed" | "application/vnd.rar" => Self::ArchiveZip,
            "application/gzip"
            | "application/x-gzip"
            | "application/x-tar"
            | "application/x-xz"
            | "application/x-bzip2"
            | "application/zstd" => Self::Archive,
            "application/x-bittorrent" => Self::Torrent,
            "application/epub+zip" => Self::Ebook,
            "application/json" => Self::Json,
            "application/xml" | "text/xml" => Self::Xml,
            "application/x-yaml" | "text/yaml" => Self::Yaml,
            "application/x-iso9660-image" => Self::DiskImage,
            "application/vnd.android.package-archive" => Self::Android,
            "application/vnd.debian.binary-package" | "application/x-rpm" => Self::Package,
            "application/x-msdownload" | "application/x-executable" | "application/x-dosexec" => {
                Self::Executable
            }
            "application/x-sh" | "application/x-shellscript" => Self::Shell,
            "application/msword"
            | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
            | "application/vnd.oasis.opendocument.text" => Self::Word,
            "application/vnd.ms-excel"
            | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            | "application/vnd.oasis.opendocument.spreadsheet"
            | "text/csv" => Self::Spreadsheet,
            "application/vnd.ms-powerpoint"
            | "application/vnd.openxmlformats-officedocument.presentationml.presentation"
            | "application/vnd.oasis.opendocument.presentation" => Self::Presentation,
            "application/vnd.sqlite3" | "application/x-sqlite3" => Self::Database,
            "text/html" | "application/xhtml+xml" => Self::Html,
            "text/markdown" => Self::Markdown,
            "text/vtt" | "application/x-subrip" => Self::Subtitle,
            "application/x-x509-ca-cert" | "application/pkix-cert" => Self::Certificate,
            "font/ttf" | "font/otf" | "font/woff" | "font/woff2" | "application/font-woff" => Self::Font,
            m if m.starts_with("image/") => Self::Image,
            m if m.starts_with("video/") => Self::Video,
            m if m.starts_with("audio/") => Self::Audio,
            m if m.starts_with("font/") => Self::Font,
            m if m.starts_with("model/") => Self::Model3d,
            m if m.starts_with("text/") => Self::Text,
            _ => return None,
        })
    }

    /// The kit image id this icon is registered under.
    pub fn image_id(self) -> u64 {
        BASE + Self::ALL.iter().position(|i| *i == self).unwrap_or(0) as u64
    }

    /// The icon's pixels (decoded on demand; the drag image paints them on the CPU).
    pub fn rgba(self) -> Option<image::RgbaImage> {
        match image::load_from_memory_with_format(self.png(), image::ImageFormat::Png) {
            Ok(img) => Some(img.to_rgba8()),
            Err(e) => {
                tracing::warn!(icon = self.name(), "decoding a file icon failed: {e}");
                None
            }
        }
    }
}

/// Which icons are registered with the kit's compositor.
#[derive(Default)]
pub struct FileIcons {
    registered: HashSet<FileIcon>,
}

impl FileIcons {
    /// Registers each of `wanted` that isn't yet (decoded and uploaded on first use).
    pub fn ensure<M>(
        &mut self,
        wanted: impl IntoIterator<Item = FileIcon>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        kit: &mut KitHost<M>,
    ) {
        for icon in wanted {
            // Tried once: a broken icon is not decoded again every frame.
            if !self.registered.insert(icon) {
                continue;
            }
            let Some(img) = icon.rgba() else { continue };
            let (w, h) = img.dimensions();
            let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(icon.name()),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                texture.as_image_copy(),
                img.as_raw(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * w),
                    rows_per_image: Some(h),
                },
                size,
            );
            kit.set_image(icon.image_id(), texture.create_view(&Default::default()), false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_get_icons_by_extension_then_mime() {
        assert_eq!(FileIcon::of("a.ZIP", ""), FileIcon::ArchiveZip);
        assert_eq!(FileIcon::of("src.tar.gz", ""), FileIcon::Archive);
        assert_eq!(FileIcon::of("linux.pkg.tar.zst", ""), FileIcon::Package);
        assert_eq!(FileIcon::of("Axion.AppImage", ""), FileIcon::AppImage);
        assert_eq!(FileIcon::of("a.pdf", ""), FileIcon::Pdf);
        assert_eq!(FileIcon::of("download", "image/png"), FileIcon::Image);
        assert_eq!(FileIcon::of("logo.svg", "image/svg+xml"), FileIcon::Vector);
        assert_eq!(FileIcon::of("data", "text/csv; charset=utf-8"), FileIcon::Spreadsheet);
        assert_eq!(FileIcon::of("setup.xyz", "application/octet-stream"), FileIcon::Document);
        assert_eq!(FileIcon::of("noext", ""), FileIcon::Document);
    }

    #[test]
    fn every_icon_decodes_and_has_its_own_id() {
        let mut ids = HashSet::new();
        for icon in FileIcon::ALL {
            let img = icon.rgba().unwrap_or_else(|| panic!("{} decodes", icon.name()));
            assert_eq!(img.dimensions(), (128, 128), "{}", icon.name());
            assert!(ids.insert(icon.image_id()));
        }
    }
}
