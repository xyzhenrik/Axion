import AxionKit
import SwiftUI

/// What the lock in the address field opens: a small popover (on the iPhone too, through
/// `presentationCompactAdaptation(.popover)`) with the site's name and connection, Shields on or
/// off for this site, what was blocked on this page, the blocking level and a link to the
/// settings. The desktop's Shields popover has the same content (`popovers/shields.rs`).
public struct ShieldsPanel: View {
    let model: BrowserModel
    /// Opens Axion's Settings (nil: no link).
    let openSettings: (() -> Void)?
    @Environment(\.localizer) private var t
    @Environment(\.accentTint) private var accent
    @Environment(\.dismiss) private var dismiss

    public init(model: BrowserModel, openSettings: (() -> Void)? = nil) {
        self.model = model
        self.openSettings = openSettings
    }

    private var shields: ShieldsController { model.shields }
    private var url: URL? { model.selectedTab?.page.url }

    public var body: some View {
        // Reading the generation makes the panel follow level changes.
        let _ = shields.generation
        let level = shields.level(for: url)
        let blocked = model.selectedTab?.page.shieldsBlocked ?? 0
        VStack(alignment: .leading, spacing: 10) {
            header
            if shields.isAvailable, ShieldsPanelLogic.canConfigure(url) {
                Toggle(t("Shields on This Website"), isOn: enabled(level))
                    .toggleStyle(.switch)
                    .tint(accent)
                    .font(.callout)
                if level != .off {
                    Text(ShieldsPanelLogic.countLine(blocked, t: t))
                        .font(.callout.weight(.medium))
                        .monospacedDigit()
                    blockedHosts(blocked: blocked)
                    Picker(t("Shields"), selection: levelBinding(level)) {
                        Text(t("Standard")).tag(ShieldLevel.standard)
                        Text(t("Aggressive")).tag(ShieldLevel.aggressive)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                }
            }
            if let openSettings {
                Button(t("Shields Settings…")) {
                    dismiss()
                    // Settings at Privacy & Shields (the window handles `requestedSettings`);
                    // `openSettings` only says that this screen has a way to Settings.
                    model.openSettings(pane: .privacy, key: "shields.default_level")
                }
                #if os(macOS)
                    .buttonStyle(.link)
                #else
                    .buttonStyle(.borderless)
                #endif
                // Link-style text: coloured by the accent.
                .tint(accent)
                .font(.callout)
            }
        }
        .padding(14)
        .frame(width: 270)
        .presentationCompactAdaptation(.popover)
    }

    private var header: some View {
        HStack(spacing: 8) {
            Image(systemName: secure ? "lock.fill" : "globe")
                .foregroundStyle(.secondary)
                .frame(width: 18)
            VStack(alignment: .leading, spacing: 1) {
                Text(url?.host(percentEncoded: false) ?? t("Shields"))
                    .font(.headline)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Text(secure ? t("Secure Connection") : t("Not Secure"))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .accessibilityElement(children: .combine)
    }

    private var secure: Bool { url?.scheme == "https" }

    /// The few hosts blocked most on this page (the desktop list scrolls; here three are enough).
    @ViewBuilder
    private func blockedHosts(blocked: Int) -> some View {
        let hosts = Array((model.selectedHost?.shieldsBlockedHosts ?? []).prefix(3))
        if blocked > 0, !hosts.isEmpty {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(Array(hosts.enumerated()), id: \.offset) { _, entry in
                    HStack {
                        Text(entry.host).lineLimit(1).truncationMode(.middle)
                        Spacer(minLength: 8)
                        Text(entry.count.formatted()).monospacedDigit()
                    }
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
            }
        }
    }

    private func enabled(_ level: ShieldLevel) -> Binding<Bool> {
        Binding(
            get: { level != .off },
            set: { on in change(ShieldsPanelLogic.level(turningOn: on, defaultLevel: shields.settings.defaultLevel)) })
    }

    private func levelBinding(_ level: ShieldLevel) -> Binding<ShieldLevel> {
        Binding(get: { level }, set: { change($0) })
    }

    /// Gives the site its level (the core keeps none when it equals the default) and loads the page
    /// again so the new lists apply.
    private func change(_ level: ShieldLevel) {
        guard let url else { return }
        shields.setLevel(level, for: url)
        model.selectedHost?.reloadForShields()
    }
}

/// The panel's decisions without the views.
public enum ShieldsPanelLogic {
    /// Shields apply to web pages only (not the start page or internal pages).
    public static func canConfigure(_ url: URL?) -> Bool {
        guard let scheme = url?.scheme else { return false }
        return scheme == "http" || scheme == "https"
    }

    /// The level a switch gives a site: back on means the default, or Standard when the default is
    /// Off (the switch would do nothing otherwise).
    public static func level(turningOn on: Bool, defaultLevel: ShieldLevel) -> ShieldLevel {
        guard on else { return .off }
        return defaultLevel == .off ? .standard : defaultLevel
    }

    /// "12 trackers and ads blocked on this page" (the desktop's wording).
    public static func countLine(_ count: Int, t: Localizer) -> String {
        switch count {
        case 0: t("Nothing blocked on this page yet.")
        case 1: t("1 tracker or ad blocked on this page")
        default: t("{count} trackers and ads blocked on this page")
                .replacingOccurrences(of: "{count}", with: count.formatted())
        }
    }
}
