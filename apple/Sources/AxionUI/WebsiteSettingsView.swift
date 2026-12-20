import AxionKit
import SwiftUI

/// "Website Settings": the open page's site with its own choices (the profile's per-site table,
/// the same one the desktop's Settings › Websites edits): zoom, JavaScript, images, pop-ups,
/// cookies, the desktop or mobile version, and the camera, microphone and location. A choice
/// left on "Default" follows Settings › Websites. Shown as a sheet (the Mac's View menu, the
/// iPhone's More sheet, the iPad's toolbar).
public struct WebsiteSettingsView: View {
    let model: BrowserModel
    let dismiss: () -> Void
    @Environment(\.localizer) private var t

    public init(model: BrowserModel, dismiss: @escaping () -> Void) {
        self.model = model
        self.dismiss = dismiss
    }

    /// The zoom steps the picker offers (percent).
    static let zoomSteps: [Double] = [50, 75, 90, 100, 110, 125, 150, 175, 200, 300]

    public var body: some View {
        NavigationStack {
            Group {
                if let site = model.websiteSettingsSite {
                    form(site: site)
                } else {
                    siteList
                }
            }
            .navigationTitle(t("Website Settings"))
            #if os(iOS)
                .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("Done"), action: dismiss)
                }
            }
        }
        #if os(macOS)
            .frame(minWidth: 380, idealWidth: 420, minHeight: 460)
        #endif
    }

    @State private var query = ""

    /// Without an open page: the sites that have settings of their own, searchable; Reset
    /// Website forgets one.
    @ViewBuilder
    private var siteList: some View {
        let all = model.appleSettings.sites.configuredHosts()
        let shown = model.appleSettings.sites.configuredHosts(matching: query)
        Group {
            if all.isEmpty {
                ContentUnavailableView(
                    t("Open a website to change its settings."), systemImage: "slider.horizontal.3")
            } else if shown.isEmpty {
                ContentUnavailableView.search(text: query)
            } else {
                List(shown, id: \.self) { site in
                    Text(site)
                        .swipeActions {
                            Button(t("Reset Website"), role: .destructive) {
                                model.appleSettings.reset(site: site, origins: ["https://\(site)", "http://\(site)"])
                            }
                        }
                }
            }
        }
        .listSearchable(text: $query, prompt: t("Search Websites"))
    }

    private func overrides(_ site: String) -> SiteOverrides {
        model.appleSettings.sites.overrides(for: site) ?? SiteOverrides()
    }

    private func form(site: String) -> some View {
        let own = overrides(site)
        return Form {
            if let error = model.appleSettings.lastError {
                Section {
                    Label(error, systemImage: "exclamationmark.circle").foregroundStyle(.red)
                }
            }
            Section {
                Text(site).font(.headline)
                Picker(t("Zoom"), selection: zoomBinding(site)) {
                    Text(t("Default")).tag(Double?.none)
                    ForEach(Self.zoomSteps, id: \.self) { step in
                        Text("\(Int(step)) %").tag(Double?.some(step))
                    }
                }
                Picker(t("Website Version"), selection: modeBinding(site)) {
                    Text(t("Automatic")).tag(SiteContentMode?.none)
                    Text(t("Desktop")).tag(SiteContentMode?.some(.desktop))
                    Text(t("Mobile")).tag(SiteContentMode?.some(.mobile))
                }
            }
            Section(t("Website Content")) {
                choice(t("JavaScript"), SiteSettingKey.javascript, site, own.javascript)
                choice(t("Images"), SiteSettingKey.images, site, own.images)
                choice(t("Pop-ups and redirects"), SiteSettingKey.popups, site, own.popups)
                choice(t("Cookies"), SiteSettingKey.cookies, site, own.cookies)
            }
            Section(t("When a Website Asks")) {
                permission(t("Camera"), .camera, own)
                permission(t("Microphone"), .microphone, own)
                permission(t("Location"), .geolocation, own)
            }
            Section {
                Button(t("Website Defaults in Settings…")) {
                    dismiss()
                    model.openSettings(pane: .websites)
                }
                Button(t("Reset Website"), role: .destructive) {
                    model.appleSettings.reset(site: site, origins: origins(of: site))
                    model.websiteSettingNeedsReload()
                }
                .disabled(own.isEmpty)
            }
        }
        .formStyle(.grouped)
    }

    /// The origins a site's permission decisions can be stored under (the page's own, and the
    /// other scheme).
    private func origins(of site: String) -> [String] {
        var out = ["https://\(site)", "http://\(site)"]
        if let origin = model.websiteSettingsOrigin, !out.contains(origin) { out.append(origin) }
        return out
    }

    private func choice(_ title: String, _ key: String, _ site: String, _ current: SiteChoice?) -> some View {
        Picker(
            title,
            selection: Binding<SiteChoice?>(
                get: { current },
                set: { new in
                    if model.appleSettings.setChoice(key, new, site: site) { model.websiteSettingNeedsReload() }
                })
        ) {
            Text(t("Default")).tag(SiteChoice?.none)
            Text(t("Allow")).tag(SiteChoice?.some(.allow))
            Text(t("Block")).tag(SiteChoice?.some(.block))
        }
    }

    private func permission(_ title: String, _ kind: SitePermissionKind, _ own: SiteOverrides) -> some View {
        Picker(
            title,
            selection: Binding<Bool?>(
                get: { own.permissions[kind] },
                set: { new in
                    guard let origin = model.websiteSettingsOrigin, let site = model.websiteSettingsSite else {
                        return
                    }
                    // A decision made under the other scheme would still apply: forget it too.
                    for other in origins(of: site) where other != origin {
                        model.appleSettings.setPermission(kind, allowed: nil, origin: other)
                    }
                    model.appleSettings.setPermission(kind, allowed: new, origin: origin)
                    // The location is decided when a page loads.
                    if kind == .geolocation { model.websiteSettingNeedsReload() }
                })
        ) {
            Text(t("Default")).tag(Bool?.none)
            Text(t("Allow")).tag(Bool?.some(true))
            Text(t("Block")).tag(Bool?.some(false))
        }
    }

    private func zoomBinding(_ site: String) -> Binding<Double?> {
        Binding(
            get: {
                guard let percent = overrides(site).zoomPercent else { return nil }
                // The nearest step (a zoom the desktop stored may be between two).
                return Self.zoomSteps.min { abs($0 - percent) < abs($1 - percent) }
            },
            set: { model.appleSettings.setZoom(percent: $0, site: site) })
    }

    private func modeBinding(_ site: String) -> Binding<SiteContentMode?> {
        Binding(
            get: { overrides(site).contentMode },
            set: { new in
                model.appleSettings.setContentMode(new, site: site)
                model.websiteSettingNeedsReload()
            })
    }
}

/// The notice for a window a page asked for that was blocked: open it once, or always allow the
/// site's pop-ups (a modifier so the window views can attach it where they show messages).
public struct PopupNotice: View {
    let model: BrowserModel
    @Environment(\.localizer) private var t

    public init(model: BrowserModel) {
        self.model = model
    }

    public var body: some View {
        if let popup = model.blockedPopup {
            HStack(spacing: 10) {
                Image(systemName: "rectangle.on.rectangle.slash")
                    .foregroundStyle(.secondary)
                Text(t("Pop-up blocked on {site}").replacingOccurrences(of: "{site}", with: popup.site))
                    .lineLimit(2)
                Spacer(minLength: 8)
                Button(t("Open")) { model.openBlockedPopup() }
                    .buttonStyle(.borderless)
                Button(t("Always Allow")) { model.allowBlockedPopupsForSite() }
                    .buttonStyle(.borderless)
                Button {
                    model.dismissBlockedPopup()
                } label: {
                    Image(systemName: "xmark")
                        .frame(width: 28, height: 28)
                        .contentShape(.rect)
                }
                .buttonStyle(.borderless)
                .accessibilityLabel(t("Dismiss"))
            }
            .font(.callout)
            .padding(10)
            .frame(maxWidth: 560)
            .glassEffect(.regular, in: .rect(cornerRadius: 12))
            .padding(8)
            .transition(.opacity)
            // It does not stay over the page's top for good (`shields.popup_notice_seconds`).
            .task(id: popup.id) {
                let seconds = model.appleSettings.settings.popupNoticeSeconds
                guard seconds > 0 else { return }
                try? await Task.sleep(nanoseconds: UInt64(seconds * 1_000_000_000))
                if !Task.isCancelled && model.blockedPopup?.id == popup.id {
                    withAnimation(.easeOut(duration: 0.25)) { model.dismissBlockedPopup() }
                }
            }
        }
    }
}

extension View {
    /// Shows the blocked pop-up notice at the top of the view.
    public func popupNotice(_ model: BrowserModel) -> some View {
        overlay(alignment: .top) { PopupNotice(model: model) }
    }
}
