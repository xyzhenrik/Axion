import AxionKit
import SwiftUI

/// Quick Access › History: the pages grouped by day (Today, Yesterday, then dates), search,
/// open (also in a new tab), copy the address, delete one page or every page of its site, and
/// "Clear History…" by range (the last hour, today, today and yesterday, all time) as in Safari.
/// Private tabs never record history, so they are not in this list.
struct HistoryView: View {
    let model: BrowserModel
    let dismiss: () -> Void
    @Environment(\.localizer) private var t

    @State private var query = ""
    @State private var clearing = false
    /// Only today is open; older days open on a tap (all matching days open while searching).
    @State private var expansion = HistoryDayExpansion()

    private var searching: Bool { ListFilter.isSearching(query) }

    var body: some View {
        let sections = HistoryGrouping.sections(model.historyEntries)
        Group {
            if sections.isEmpty {
                if query.trimmingCharacters(in: .whitespaces).isEmpty {
                    ContentUnavailableView {
                        Label(t("No History"), systemImage: "clock")
                    } description: {
                        Text(t("Pages you visit appear here."))
                    }
                } else {
                    ContentUnavailableView.search(text: query)
                }
            } else {
                List {
                    ForEach(sections) { section in
                        DisclosureGroup(isExpanded: expandedBinding(section.day)) {
                            ForEach(section.entries) { entry in
                                row(entry.item)
                            }
                        } label: {
                            HStack {
                                Text(title(of: section.day)).font(.headline)
                                Spacer(minLength: 8)
                                Text(String(section.entries.count))
                                    .foregroundStyle(.secondary)
                                    .monospacedDigit()
                            }
                            .accessibilityElement(children: .combine)
                        }
                    }
                }
            }
        }
        .listSearchable(text: $query, prompt: t("Search History"))
        .onChange(of: query) {
            model.loadHistory(query: query.trimmingCharacters(in: .whitespaces))
        }
        .onAppear {
            // The panel starts unfiltered.
            if model.historyQuery != "" { model.loadHistory(query: "") }
        }
        .toolbar {
            ToolbarItem(placement: .cancellationAction) {
                Button(t("Clear History…")) { clearing = true }
                    .disabled(model.historyEntries.isEmpty && query.isEmpty)
            }
        }
        .confirmationDialog(t("Clear History"), isPresented: $clearing, titleVisibility: .visible) {
            ForEach(HistoryRange.allCases) { range in
                Button(label(of: range), role: .destructive) { model.clearHistory(range) }
            }
            Button(t("Cancel"), role: .cancel) {}
        } message: {
            Text(t("Choose how far back the history is cleared."))
        }
    }

    private func expandedBinding(_ day: Date) -> Binding<Bool> {
        Binding(
            get: { expansion.isExpanded(day, searching: searching) },
            set: { expansion.set($0, day: day, searching: searching) })
    }

    private func title(of day: Date) -> String {
        switch HistoryGrouping.label(for: day) {
        case .today: t("Today")
        case .yesterday: t("Yesterday")
        case .date(let date): date.formatted(.dateTime.weekday(.wide).day().month(.wide).year())
        }
    }

    private func label(of range: HistoryRange) -> String {
        switch range {
        case .lastHour: t("The Last Hour")
        case .today: t("Today")
        case .todayAndYesterday: t("Today and Yesterday")
        case .allTime: t("All History")
        }
    }

    /// A visited page: the site's icon, title, address and time. A tap opens it in the selected
    /// tab and closes the panel.
    private func row(_ item: HistoryItem) -> some View {
        Button {
            open(item) { model.open($0) }
        } label: {
            HStack(spacing: 8) {
                FaviconView(address: item.url, size: 18)
                VStack(alignment: .leading, spacing: 1) {
                    Text(item.displayTitle).lineLimit(1)
                    Text(item.url)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer(minLength: 0)
                Text(item.lastVisit.formatted(date: .omitted, time: .shortened))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .help(item.url)
        .contextMenu {
            Button(t("Open")) { open(item) { model.open($0) } }
            Button(t("Open in New Tab")) { open(item) { model.newTab(url: $0) } }
            LinkMenuExtras(model: model, address: item.url) { dismiss() }
            Button(t("Copy Link")) { copyTextToPasteboard(item.url) }
            Divider()
            Button(t("Delete"), role: .destructive) { model.deleteHistory(item) }
            if let host = item.siteHost {
                Button(t("Delete All from {site}").replacingOccurrences(of: "{site}", with: host), role: .destructive) {
                    model.deleteHistory(site: host)
                }
            }
        }
        .swipeActions {
            Button(t("Delete"), role: .destructive) { model.deleteHistory(item) }
        }
    }

    private func open(_ item: HistoryItem, _ action: (URL) -> Void) {
        if let url = URL(string: item.url) { action(url) }
        dismiss()
    }
}
