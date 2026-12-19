import AxionFFI
import Foundation

/// The network under the core's media downloader: one GET per `open`, no redirects followed (the
/// core follows them itself so every hop carries the cookies of its own host), no cookies of its
/// own (the core sets the `Cookie` header), the body handed out in chunks by `read`.
///
/// The core calls this from its download threads, several requests at once; every method blocks
/// its caller until the data is there. A response whose reader is slow is suspended once
/// `highWater` bytes wait, so a fast network cannot fill the memory.
public final class URLSessionMediaFetcher: NSObject, MediaFetcher, URLSessionDataDelegate, @unchecked Sendable {
    /// One open response.
    private final class Stream {
        let task: URLSessionDataTask
        let condition = NSCondition()
        var response: HTTPURLResponse?
        var buffer = Data()
        var finished = false
        var error: String?
        var suspended = false

        init(task: URLSessionDataTask) {
            self.task = task
        }
    }

    /// Bytes that may wait unread per response before it is suspended.
    public static let highWater = 4 * 1024 * 1024

    private let lock = NSLock()
    private var streams: [Int: Stream] = [:]
    private var session: URLSession!

    public override init() {
        super.init()
        let configuration = URLSessionConfiguration.ephemeral
        configuration.httpShouldSetCookies = false
        configuration.httpCookieAcceptPolicy = .never
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        configuration.timeoutIntervalForRequest = 30
        configuration.timeoutIntervalForResource = 60 * 60 * 12
        let queue = OperationQueue()
        queue.name = "AxionMediaFetcher"
        queue.maxConcurrentOperationCount = 1
        session = URLSession(configuration: configuration, delegate: self, delegateQueue: queue)
    }

    deinit {
        session.invalidateAndCancel()
    }

    // MARK: MediaFetcher

    public func openRequest(url: String, headers: [HeaderPair]) throws -> FetchHead {
        guard let address = URL(string: url) else { throw FetchError.Failed(message: "bad address") }
        var request = URLRequest(url: address)
        request.httpShouldHandleCookies = false
        for header in headers { request.setValue(header.value, forHTTPHeaderField: header.name) }
        let task = session.dataTask(with: request)
        let stream = Stream(task: task)
        lock.lock()
        streams[task.taskIdentifier] = stream
        lock.unlock()
        task.resume()

        stream.condition.lock()
        while stream.response == nil && !stream.finished { stream.condition.wait() }
        let response = stream.response
        let failure = stream.error
        stream.condition.unlock()

        guard let response else {
            forget(task.taskIdentifier)
            throw FetchError.Failed(message: failure ?? "no response")
        }
        var pairs: [HeaderPair] = []
        for (name, value) in response.allHeaderFields {
            pairs.append(HeaderPair(name: String(describing: name), value: String(describing: value)))
        }
        return FetchHead(status: UInt16(clamping: response.statusCode), headers: pairs, handle: UInt64(task.taskIdentifier))
    }

    public func read(handle: UInt64, maxBytes: UInt32) throws -> Data {
        guard let stream = stream(for: Int(handle)) else { throw FetchError.Failed(message: "closed") }
        stream.condition.lock()
        defer { stream.condition.unlock() }
        while stream.buffer.isEmpty && !stream.finished { stream.condition.wait() }
        if !stream.buffer.isEmpty {
            let count = min(Int(maxBytes), stream.buffer.count)
            let chunk = Data(stream.buffer.prefix(count))
            stream.buffer.removeFirst(count)
            if stream.suspended && stream.buffer.count < Self.highWater / 2 {
                stream.suspended = false
                stream.task.resume()
            }
            return chunk
        }
        // Nothing left and the transfer is over: the end, or why it broke off.
        if let error = stream.error { throw FetchError.Failed(message: error) }
        return Data()
    }

    public func close(handle: UInt64) {
        guard let stream = stream(for: Int(handle)) else { return }
        forget(Int(handle))
        stream.task.cancel()
    }

    /// Cancels every request (a download was stopped): readers wake with an error.
    public func cancelAll() {
        lock.lock()
        let open = Array(streams.values)
        lock.unlock()
        for stream in open { stream.task.cancel() }
    }

    private func stream(for id: Int) -> Stream? {
        lock.lock()
        defer { lock.unlock() }
        return streams[id]
    }

    private func forget(_ id: Int) {
        lock.lock()
        streams[id] = nil
        lock.unlock()
    }

    // MARK: URLSessionDataDelegate (on the session's own queue)

    public func urlSession(
        _ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void
    ) {
        // Not followed: the 3xx answer is the result (the core reads its `Location`).
        completionHandler(nil)
    }

    public func urlSession(
        _ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
        completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
    ) {
        if let stream = stream(for: dataTask.taskIdentifier) {
            stream.condition.lock()
            stream.response = response as? HTTPURLResponse
            if stream.response == nil {
                stream.finished = true
                stream.error = "not an HTTP response"
            }
            stream.condition.broadcast()
            stream.condition.unlock()
        }
        completionHandler(.allow)
    }

    public func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        guard let stream = stream(for: dataTask.taskIdentifier) else { return }
        stream.condition.lock()
        stream.buffer.append(data)
        if stream.buffer.count >= Self.highWater && !stream.suspended {
            stream.suspended = true
            dataTask.suspend()
        }
        stream.condition.broadcast()
        stream.condition.unlock()
    }

    public func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let stream = stream(for: task.taskIdentifier) else { return }
        stream.condition.lock()
        stream.finished = true
        if let error { stream.error = error.localizedDescription }
        stream.condition.broadcast()
        stream.condition.unlock()
    }
}
