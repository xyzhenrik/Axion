import Foundation

/// How far back "Clear History" goes (Safari's choices).
public enum HistoryRange: String, CaseIterable, Identifiable, Sendable {
    case lastHour
    case today
    case todayAndYesterday
    case allTime

    public var id: String { rawValue }

    /// The start of the range: what was visited at or after it is cleared. nil for all time.
    public func start(now: Date = Date(), calendar: Calendar = .current) -> Date? {
        switch self {
        case .lastHour:
            return now.addingTimeInterval(-3600)
        case .today:
            return calendar.startOfDay(for: now)
        case .todayAndYesterday:
            let today = calendar.startOfDay(for: now)
            return calendar.date(byAdding: .day, value: -1, to: today) ?? today.addingTimeInterval(-86_400)
        case .allTime:
            return nil
        }
    }
}

/// A history entry on a day: one per page and day (a page visited on several days is under each).
public struct HistoryDayEntry: Identifiable, Hashable, Sendable {
    public let item: HistoryItem
    /// The start of the day (in the calendar's time zone) of `item.lastVisit`.
    public let day: Date

    public var id: String { "\(Int64(day.timeIntervalSince1970))|\(item.url)" }
}

/// The entries of one day.
public struct HistoryDaySection: Identifiable, Hashable, Sendable {
    /// The start of the day.
    public let day: Date
    /// Newest first.
    public let entries: [HistoryDayEntry]

    public var id: Date { day }
}

/// What to call a day in the list.
public enum HistoryDayLabel: Equatable, Sendable {
    case today
    case yesterday
    case date(Date)
}

public enum HistoryGrouping {
    /// The entries grouped by day, the newest day first and the newest entry first within it.
    public static func sections(_ items: [HistoryItem], calendar: Calendar = .current) -> [HistoryDaySection] {
        var byDay: [Date: [HistoryDayEntry]] = [:]
        for item in items {
            let day = calendar.startOfDay(for: item.lastVisit)
            byDay[day, default: []].append(HistoryDayEntry(item: item, day: day))
        }
        return byDay.keys.sorted(by: >).map { day in
            let entries = (byDay[day] ?? []).sorted { $0.item.lastVisit > $1.item.lastVisit }
            return HistoryDaySection(day: day, entries: entries)
        }
    }

    /// "Today", "Yesterday" or the date.
    public static func label(for day: Date, now: Date = Date(), calendar: Calendar = .current) -> HistoryDayLabel {
        if calendar.isDate(day, inSameDayAs: now) { return .today }
        if let yesterday = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(day, inSameDayAs: yesterday) {
            return .yesterday
        }
        return .date(day)
    }
}

extension HistoryItem {
    /// The site's host without `www.`, with its port if the address has one (the core's site key,
    /// what "Delete All from this Site" matches); nil for an address that is not a web page.
    public var siteHost: String? {
        guard let url = URL(string: url), let scheme = url.scheme?.lowercased(),
            scheme == "http" || scheme == "https", var host = url.host?.lowercased(), !host.isEmpty
        else { return nil }
        if host.hasPrefix("www.") { host.removeFirst(4) }
        // The core's site key keeps a port ("localhost:8080").
        if let port = url.port { host += ":\(port)" }
        return host
    }
}
