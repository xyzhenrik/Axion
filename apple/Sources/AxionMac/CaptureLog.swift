import Foundation

/// Diagnostics of the capture mode (`--capture-dir`). Every line goes to stderr, unbuffered,
/// and to `PREFIX-capture.log` in the capture directory, so CI has a log even when the app's
/// stderr is lost. Thread-safe: the watchdog logs from a background queue.
final class CaptureLog: @unchecked Sendable {
    static let shared = CaptureLog()

    private let lock = NSLock()
    private var file: FileHandle?
    private let start = Date()

    /// Starts writing `directory/PREFIX-capture.log` (replacing an old one).
    func open(directory: URL, prefix: String) {
        lock.lock()
        defer { lock.unlock() }
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let url = directory.appendingPathComponent("\(prefix)-capture.log")
        FileManager.default.createFile(atPath: url.path, contents: nil)
        file = try? FileHandle(forWritingTo: url)
    }

    func write(_ message: String) {
        let elapsed = String(format: "%7.2f", Date().timeIntervalSince(start))
        let data = Data("[axion \(elapsed) s] \(message)\n".utf8)
        lock.lock()
        defer { lock.unlock() }
        FileHandle.standardError.write(data)
        file?.write(data)
    }
}

/// Logs one line of the capture mode (see `CaptureLog`).
func captureLog(_ message: String) {
    CaptureLog.shared.write(message)
}
