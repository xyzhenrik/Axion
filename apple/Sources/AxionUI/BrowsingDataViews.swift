import AxionKit
import SwiftUI

/// Settings › Privacy: the buttons for "Clear Browsing Data" and the website data list (like
/// Safari's "Clear History..." and "Manage Website Data..."). Shown when the app gave the
/// settings a cleaner (`SettingsModel.browsingData`).
struct BrowsingDataSection: View {
    let model: SettingsModel
    @State private var showsClear = false
    @State private var showsSites = false
    @Environment(\.localizer) private var t

    var body: some View {
        if model.browsingData != nil || model.websiteData != nil {
            Section {
                if model.browsingData != nil {
                    Button(t("Clear Browsing Data…")) { showsClear = true }
                }
                if model.websiteData != nil {
                    Button(t("Manage Website Data…")) { showsSites = true }
                }
            } header: {
                Text(t("Browsing Data"))
            }
            .sheet(isPresented: $showsClear) {
                ClearBrowsingDataSheet(model: model)
            }
            .sheet(isPresented: $showsSites) {
                WebsiteDataSheet(model: model)
            }
        }
    }
}

/// The dialog of "Clear Browsing Data": a time range and what to remove. The choices are kept in
/// `data.clear_*` (the desktop's keys), so the next time they are as they were left.
private struct ClearBrowsingDataSheet: View {
    let model: SettingsModel
    @State private var range: ClearRange
    @State private var history: Bool
    @State private var cookies: Bool
    @State private var cache: Bool
    @State private var downloads: Bool
    @State private var working = false
    @State private var failure: String?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.localizer) private var t

    init(model: SettingsModel) {
        self.model = model
        _range = State(initialValue: ClearRange(rawValue: model.value("data.clear_range")?.stringValue ?? "") ?? .allTime)
        _history = State(initialValue: model.value("data.clear_history")?.boolValue ?? true)
        _cookies = State(initialValue: model.value("data.clear_cookies")?.boolValue ?? true)
        _cache = State(initialValue: model.value("data.clear_cache")?.boolValue ?? true)
        _downloads = State(initialValue: model.value("data.clear_downloads")?.boolValue ?? true)
    }

    private var kinds: BrowsingDataKinds {
        var kinds: BrowsingDataKinds = []
        if history { kinds.insert(.history) }
        if cookies { kinds.insert(.cookiesAndSiteData) }
        if cache { kinds.insert(.cache) }
        if downloads { kinds.insert(.downloads) }
        return kinds
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Picker(t("Clear"), selection: $range) {
                        ForEach(ClearRange.allCases, id: \.self) { range in
                            Text(label(of: range)).tag(range)
                        }
                    }
                }
                Section {
                    Toggle(t("History"), isOn: $history)
                    Toggle(t("Cookies and Website Data"), isOn: $cookies)
                    Toggle(t("Cached Images and Files"), isOn: $cache)
                    Toggle(t("Download List"), isOn: $downloads)
                } footer: {
                    Text(t("Bookmarks, passwords and settings are kept."))
                }
                if let failure {
                    Section {
                        Label(failure, systemImage: "exclamationmark.circle").foregroundStyle(.red)
                    }
                }
            }
            .formStyle(.grouped)
            .navigationTitle(t("Clear Browsing Data"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Cancel")) { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("Clear"), role: .destructive) { clear() }
                        .disabled(kinds.isEmpty || working)
                }
            }
        }
        #if os(macOS)
            .frame(minWidth: 380, minHeight: 360)
        #endif
    }

    private func label(of range: ClearRange) -> String {
        switch range {
        case .lastHour: return t("The Last Hour")
        case .lastDay: return t("The Last 24 Hours")
        case .today: return t("Today")
        case .lastWeek: return t("The Last Week")
        case .allTime: return t("All Time")
        }
    }

    private func clear() {
        working = true
        model.set("data.clear_range", .string(range.rawValue))
        model.set("data.clear_history", .bool(history))
        model.set("data.clear_cookies", .bool(cookies))
        model.set("data.clear_cache", .bool(cache))
        model.set("data.clear_downloads", .bool(downloads))
        let chosen = kinds
        let chosenRange = range
        Task { @MainActor in
            let problem = await model.browsingData?.clear(kinds: chosen, range: chosenRange)
            working = false
            if let problem {
                failure = problem
            } else {
                dismiss()
            }
        }
    }
}

/// The sites that store data (cookies, local storage, caches), each removable, like Safari's
/// "Manage Website Data".
private struct WebsiteDataSheet: View {
    let model: SettingsModel
    @State private var sites: [WebsiteDataSite] = []
    @State private var loaded = false
    @State private var search = ""
    @Environment(\.dismiss) private var dismiss
    @Environment(\.localizer) private var t

    private var shown: [WebsiteDataSite] {
        WebsiteDataSite.filter(sites, search: search)
    }

    var body: some View {
        NavigationStack {
            List {
                ForEach(shown) { site in
                    HStack {
                        Text(site.name)
                        Spacer()
                        Button(t("Remove"), role: .destructive) { remove([site]) }
                            .buttonStyle(.borderless)
                            .foregroundStyle(.red)
                    }
                    #if os(iOS)
                        .swipeActions {
                            Button(t("Remove"), role: .destructive) { remove([site]) }
                        }
                    #endif
                }
            }
            .overlay {
                if loaded && shown.isEmpty {
                    if sites.isEmpty {
                        ContentUnavailableView(t("No Website Data"), systemImage: "externaldrive")
                    } else {
                        ContentUnavailableView.search(text: search)
                    }
                }
            }
            .listSearchable(text: $search, prompt: t("Search Website Data"))
            .navigationTitle(t("Website Data"))
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Done")) { dismiss() }
                }
                ToolbarItem(placement: .destructiveAction) {
                    Button(t("Remove All"), role: .destructive) { remove(shown) }
                        .disabled(shown.isEmpty)
                }
            }
        }
        .task { await reload() }
        #if os(macOS)
            .frame(minWidth: 420, minHeight: 420)
        #endif
    }

    private func reload() async {
        sites = await model.websiteData?.fetchSites() ?? []
        loaded = true
    }

    private func remove(_ removed: [WebsiteDataSite]) {
        Task { @MainActor in
            for site in removed { await model.websiteData?.remove(site: site) }
            await reload()
        }
    }
}
