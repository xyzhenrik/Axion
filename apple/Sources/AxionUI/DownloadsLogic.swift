import AxionKit
import Foundation

// The pure parts of downloads (no WebKit, no files except through closures): file names, the
// decision to turn a response into a download, state transitions, speed and time left, the
// `downloads.*` settings, and the status lines. `DownloadsController` is the part that touches
// WKDownload and the disk.

// MARK: File names

/// Names for downloaded files.
public enum DownloadNames {
    /// The longest file name (UTF-8 bytes) the app creates; file systems allow 255.
    public static let maxBytes = 200

    /// The name WebKit suggested, made safe to create in a folder: no path separators, colons or
    /// control characters, no leading dots (no hidden files, no `..`), not empty, not too long (the
    /// extension is kept).
    public static func sanitized(_ suggested: String, fallback: String = "download") -> String {
        var name = String(
            suggested.unicodeScalars.map { scalar -> Character in
                switch scalar {
                case "/", ":", "\\", "\u{0}": return "_"
                default: return scalar.value < 0x20 || scalar.value == 0x7f ? "_" : Character(scalar)
                }
            })
        name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        while name.hasPrefix(".") { name.removeFirst() }
        name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        if name.isEmpty { return fallback }
        if name.utf8.count > maxBytes {
            let (base, ext) = split(name)
            var shortened = base
            while !shortened.isEmpty, (shortened + ext).utf8.count > maxBytes {
                shortened.removeLast()
            }
            name = shortened.isEmpty ? String(name.prefix(32)) : shortened + ext
        }
        return name
    }

    /// `name` unless `exists` knows it, else `base 2.ext`, `base 3.ext`... (the Finder's way).
    public static func unique(_ name: String, exists: (String) -> Bool) -> String {
        guard exists(name) else { return name }
        let (base, ext) = split(name)
        var number = 2
        while true {
            let candidate = "\(base) \(number)\(ext)"
            if !exists(candidate) { return candidate }
            number += 1
            // A folder this full is broken; do not spin forever.
            if number > 10_000 { return "\(base) \(UUID().uuidString)\(ext)" }
        }
    }

    /// The name and the extension with its dot (`.tar.gz` counts as one); an empty extension
    /// for none and for dot files.
    static func split(_ name: String) -> (base: String, ext: String) {
        let lower = name.lowercased()
        for compound in [".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst"] where lower.hasSuffix(compound) {
            let cut = name.index(name.endIndex, offsetBy: -compound.count)
            let base = String(name[..<cut])
            if !base.isEmpty { return (base, String(name[cut...])) }
        }
        guard let dot = name.lastIndex(of: "."), dot != name.startIndex,
            name.distance(from: dot, to: name.endIndex) <= 16
        else { return (name, "") }
        return (String(name[..<dot]), String(name[dot...]))
    }
}

// MARK: Which responses are downloads

/// Whether a navigation response is a file to save instead of a page to show.
public enum DownloadDecision {
    /// `Content-Disposition: attachment` (case-insensitive, with or without parameters).
    public static func isAttachment(_ header: String?) -> Bool {
        guard let header else { return false }
        let kind = header.split(separator: ";", maxSplits: 1).first.map {
            $0.trimmingCharacters(in: .whitespaces).lowercased()
        }
        return kind == "attachment"
    }

    /// An attachment is always saved; so is what WebKit cannot show (the main frame only: a frame
    /// that cannot show something stays empty); a PDF is too while `pdf.viewer` says Download.
    public static func shouldDownload(
        mimeType: String?, contentDisposition: String?, canShowMIMEType: Bool, isMainFrame: Bool,
        pdfAsDownload: Bool = false
    ) -> Bool {
        if isAttachment(contentDisposition) { return true }
        if isMainFrame, pdfAsDownload, mimeType?.lowercased() == "application/pdf" { return true }
        return isMainFrame && !canShowMIMEType
    }

    /// A `blob:` or `data:` address: the page made the file itself, so it cannot be fetched again
    /// (a retry is not possible once the page is gone).
    public static func isPageMade(_ url: URL?) -> Bool {
        guard let scheme = url?.scheme?.lowercased() else { return false }
        return scheme == "blob" || scheme == "data"
    }
}

// MARK: States

/// What happens to a download.
public enum DownloadEvent: Sendable {
    case pause, resume, cancel, finish, fail, retry
}

extension DownloadState {
    /// The state after `event`, nil when the event does not apply here (the UI offers only the
    /// actions that do).
    public func applying(_ event: DownloadEvent) -> DownloadState? {
        switch (self, event) {
        case (.running, .pause): .paused
        case (.running, .cancel), (.paused, .cancel): .cancelled
        case (.running, .finish): .complete
        case (.running, .fail), (.paused, .fail): .failed
        case (.paused, .resume): .running
        case (.failed, .retry), (.cancelled, .retry): .running
        // A paused download whose resume data is gone starts again.
        case (.paused, .retry): .running
        default: nil
        }
    }
}

// MARK: Speed and time left

/// The speed of a running download, smoothed over the samples it is given (about once a second).
public struct DownloadSpeedMeter: Equatable, Sendable {
    /// Bytes per second (0 until two samples).
    public private(set) var bytesPerSecond: Double = 0
    private var lastBytes: Int64 = 0
    private var lastTime: Date?
    /// The weight of the newest sample (0...1).
    private let smoothing: Double

    public init(smoothing: Double = 0.3) {
        self.smoothing = min(max(smoothing, 0.01), 1)
    }

    /// Takes the bytes received so far at `time`.
    public mutating func sample(received: Int64, at time: Date) {
        guard let last = lastTime else {
            lastBytes = received
            lastTime = time
            return
        }
        let seconds = time.timeIntervalSince(last)
        // A sample that comes too soon says little: wait for the next one.
        guard seconds > 0.05 else { return }
        if received < lastBytes {
            // The counter went back (a resumed file): start the meter over.
            bytesPerSecond = 0
        } else {
            let instant = Double(received - lastBytes) / seconds
            bytesPerSecond =
                bytesPerSecond == 0 ? instant : smoothing * instant + (1 - smoothing) * bytesPerSecond
        }
        lastBytes = received
        lastTime = time
    }

    /// Forgets the speed (paused, resumed).
    public mutating func reset() {
        self = DownloadSpeedMeter(smoothing: smoothing)
    }

    /// Seconds until the rest has arrived; nil when the total or the speed is not known.
    public func secondsLeft(received: Int64, total: Int64) -> TimeInterval? {
        guard total > 0, total > received, bytesPerSecond > 1 else { return nil }
        return Double(total - received) / bytesPerSecond
    }
}

extension DownloadItem {
    /// A copy with the given fields changed.
    public func replacing(
        state: DownloadState? = nil, path: String? = nil, fileName: String? = nil, mimeType: String? = nil,
        size: Int64? = nil, received: Int64? = nil, note: String? = nil, resumePath: String? = nil,
        finished: Date? = nil
    ) -> DownloadItem {
        DownloadItem(
            id: id, url: url, path: path ?? self.path, fileName: fileName ?? self.fileName,
            mimeType: mimeType ?? self.mimeType, size: size ?? self.size, state: state ?? self.state,
            finished: finished ?? self.finished, note: note ?? self.note,
            received: received ?? self.received, started: started, resumePath: resumePath ?? self.resumePath)
    }
}

/// Numbers over all downloads, for the toolbar's progress ring and the More sheet's count.
public enum DownloadAggregate {
    /// How far the running downloads are in all (0...1): the bytes received over the bytes
    /// expected, counting only those whose size is known; nil when none is.
    public static func fraction(of items: [DownloadItem]) -> Double? {
        var received: Int64 = 0
        var total: Int64 = 0
        for item in items where item.state == .running && item.size > 0 {
            received += min(max(item.received, 0), item.size)
            total += item.size
        }
        guard total > 0 else { return nil }
        return Double(received) / Double(total)
    }
}

// MARK: Settings

/// The `downloads.*` keys (and `pdf.viewer`) the Apple apps act on.
public struct DownloadSettings: Equatable, Sendable {
    /// Folder for new downloads; empty means the system's Downloads folder (the Mac) or the
    /// app's Downloads folder in its Documents (iOS and iPadOS, which ignore a custom folder).
    public var directory = ""
    /// The Mac asks where to save each file (a save panel); iOS and iPadOS never ask.
    public var askWhereToSave = true
    /// The Mac opens images, PDFs, text, audio and video once they are downloaded.
    public var openSafeFiles = false
    /// A notification when a download finishes or fails.
    public var notifyWhenFinished = true
    /// iOS: download progress as a Live Activity (Lock Screen, Dynamic Island).
    public var liveActivity = true
    /// How many ended downloads the list keeps.
    public var listLimit = 500
    /// `manually`, `after_one_day` or `on_quit`.
    public var removeListItems = "manually"
    /// `pdf.viewer = download`: PDFs are saved instead of shown.
    public var pdfAsDownload = false

    public init() {}

    /// From `AxionSettings.values()`; keys that are missing or of another kind keep the defaults.
    public init(values: [String: SchemaValue]) {
        if case .string(let text)? = values["downloads.directory"] { directory = text }
        if case .bool(let flag)? = values["downloads.ask_where_to_save"] { askWhereToSave = flag }
        if case .bool(let flag)? = values["downloads.open_safe_files"] { openSafeFiles = flag }
        if case .bool(let flag)? = values["downloads.notify_when_finished"] { notifyWhenFinished = flag }
        if case .bool(let flag)? = values["downloads.live_activity"] { liveActivity = flag }
        if case .int(let count)? = values["downloads.list_limit"] { listLimit = max(Int(clamping: count), 1) }
        if case .string(let text)? = values["downloads.remove_list_items"] { removeListItems = text }
        if case .string(let text)? = values["pdf.viewer"] { pdfAsDownload = text == "download" }
    }
}

/// Which files `downloads.open_safe_files` opens by themselves: media, images, PDFs and text,
/// never anything that can run.
public enum SafeFiles {
    private static let safeExtensions: Set<String> = [
        "png", "jpg", "jpeg", "gif", "webp", "heic", "avif", "bmp", "tif", "tiff",
        "pdf", "txt", "md", "rtf", "csv", "json",
        "mp3", "m4a", "aac", "wav", "flac", "ogg", "opus",
        "mp4", "m4v", "mov", "webm", "mkv",
    ]

    public static func isSafe(fileName: String) -> Bool {
        let ext = (fileName as NSString).pathExtension.lowercased()
        return safeExtensions.contains(ext)
    }
}

// MARK: Which entries to keep

/// What the list drops when it is read at launch.
public enum DownloadListPolicy {
    /// The ended entries to remove: those over `limit` (newest kept), and by
    /// `downloads.remove_list_items` those older than a day (`after_one_day`) or all of them
    /// (`on_quit`, applied at the next start). `items` is newest first.
    public static func expired(
        _ items: [DownloadItem], settings: DownloadSettings, now: Date
    ) -> [DownloadItem] {
        var out: [DownloadItem] = []
        var keptEnded = 0
        for item in items where item.state.isEnded {
            switch settings.removeListItems {
            case "on_quit":
                out.append(item)
                continue
            case "after_one_day" where now.timeIntervalSince(item.finished) > 86_400:
                out.append(item)
                continue
            default: break
            }
            keptEnded += 1
            if keptEnded > settings.listLimit { out.append(item) }
        }
        return out
    }
}

// MARK: Status lines

/// The sentences of a download's row.
public enum DownloadText {
    public static func bytes(_ count: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: max(count, 0), countStyle: .file)
    }

    /// "3 sec left", "4 min left", "1 hr 5 min left".
    public static func timeLeft(_ seconds: TimeInterval, _ t: Localizer) -> String {
        let total = Int(seconds.rounded(.up))
        if total < 60 {
            return t("{n} sec left").replacingOccurrences(of: "{n}", with: String(max(total, 1)))
        }
        let minutes = (total + 59) / 60
        if minutes < 60 {
            return t("{n} min left").replacingOccurrences(of: "{n}", with: String(minutes))
        }
        return t("{h} hr {m} min left")
            .replacingOccurrences(of: "{h}", with: String(minutes / 60))
            .replacingOccurrences(of: "{m}", with: String(minutes % 60))
    }

    /// The line under the name: the progress while it runs ("12 MB of 45 MB - 2 MB/s - 15 sec
    /// left"), "Paused - 12 MB of 45 MB", "Done, 45 MB", "Cancelled" or "Failed", with the note
    /// after a dash.
    public static func status(
        _ item: DownloadItem, speed: Double = 0, secondsLeft: TimeInterval? = nil, _ t: Localizer
    ) -> String {
        let status: String
        switch item.state {
        case .running:
            var parts: [String] = []
            if item.size > 0 {
                parts.append(
                    t("{received} of {total}")
                        .replacingOccurrences(of: "{received}", with: bytes(item.received))
                        .replacingOccurrences(of: "{total}", with: bytes(item.size)))
            } else {
                parts.append(bytes(item.received))
            }
            if speed > 1 { parts.append(bytes(Int64(speed)) + "/s") }
            if let secondsLeft { parts.append(timeLeft(secondsLeft, t)) }
            status = parts.joined(separator: " - ")
        case .paused:
            let progress =
                item.size > 0
                ? t("{received} of {total}")
                    .replacingOccurrences(of: "{received}", with: bytes(item.received))
                    .replacingOccurrences(of: "{total}", with: bytes(item.size))
                : bytes(item.received)
            status = t("Paused") + " - " + progress
        case .complete:
            status = t("Done, {size}").replacingOccurrences(of: "{size}", with: bytes(item.size))
        case .cancelled: status = t("Cancelled")
        case .failed: status = t("Failed")
        }
        return item.note.isEmpty ? status : "\(status) - \(item.note)"
    }
}
