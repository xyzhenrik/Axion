#if os(iOS)
    import ActivityKit
    import Foundation

    /// The download Live Activity (Lock Screen and Dynamic Island). One activity covers every
    /// running download, so nothing is static.
    public struct DownloadActivityAttributes: ActivityAttributes {
        public typealias ContentState = DownloadActivityContent

        public init() {}
    }
#endif
