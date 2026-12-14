#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI
    import UIKit

    /// Axion's own Settings screen on iPhone and iPad. The browser settings live in the system
    /// Settings app (Settings > Apps > Axion, the generated `Settings.bundle`), so this screen opens
    /// it and holds only what a Settings bundle cannot express: the keyboard shortcuts, the
    /// per-site lists, and the settings with lists or tables (read-only until they get editors).
    struct MobileSettingsView: View {
        let session: MobileSession
        let dismiss: () -> Void
        @Environment(\.localizer) private var t
        @Environment(\.openURL) private var openURL

        var body: some View {
            NavigationStack {
                List {
                    Section {
                        Button {
                            if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) }
                        } label: {
                            Label {
                                Text(t("Open System Settings"))
                            } icon: {
                                SectionIcon(section: "general")
                            }
                        }
                    } footer: {
                        Text(
                            t("Axion's settings are in the Settings app, under Apps > Axion. Changes apply when you return to Axion."))
                    }
                    if !session.systemSettingsRefused.isEmpty {
                        Section(t("Not Applied")) {
                            ForEach(session.systemSettingsRefused.keys.sorted(), id: \.self) { key in
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(label(key))
                                    Text(session.systemSettingsRefused[key] ?? "")
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                    Section {
                        NavigationLink {
                            ShortcutsPage(model: session.settings)
                        } label: {
                            Label(t("Keyboard Shortcuts"), systemImage: "keyboard")
                        }
                        NavigationLink {
                            WebsitesPage()
                        } label: {
                            Label(t("Websites"), systemImage: "globe")
                        }
                        NavigationLink {
                            OtherSettingsPage(model: session.settings, systemKeys: session.systemSettingKeys)
                        } label: {
                            Label(t("Other Settings"), systemImage: "list.bullet")
                        }
                    }
                }
                .listStyle(.insetGrouped)
                .navigationTitle(t("Settings"))
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button(t("Done"), action: dismiss)
                    }
                }
            }
            .onAppear { session.settings.reloadFromDisk() }
        }

        private func label(_ key: String) -> String {
            guard let entry = session.settings.schema?.entry(key) else { return key }
            return t(entry.label)
        }
    }

    /// The keyboard shortcuts from the core's keymap (a hardware keyboard on iPad), read-only:
    /// they are changed in `config.toml`'s `[keymap]` for now.
    private struct ShortcutsPage: View {
        let model: SettingsModel
        @Environment(\.localizer) private var t

        var body: some View {
            List {
                ForEach(Array(model.shortcutGroups.enumerated()), id: \.offset) { _, group in
                    Section(t(group.title)) {
                        ForEach(group.shortcuts) { shortcut in
                            LabeledContent(shortcut.title(t)) {
                                Text(shortcut.chord?.symbols ?? "-")
                                    .monospaced()
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            }
            .listStyle(.insetGrouped)
            .navigationTitle(t("Keyboard Shortcuts"))
        }
    }

    /// The per-site settings (exceptions a website was given). Empty until the core hands them out.
    private struct WebsitesPage: View {
        @Environment(\.localizer) private var t

        var body: some View {
            ContentUnavailableView {
                Label(t("No Website Settings"), systemImage: "globe")
            } description: {
                Text(t("Settings you change for a single website appear here."))
            }
            .navigationTitle(t("Websites"))
        }
    }

    /// The settings the Settings app cannot show (lists, tables, keys without a default), by
    /// pane, read-only.
    private struct OtherSettingsPage: View {
        let model: SettingsModel
        let systemKeys: Set<String>
        @Environment(\.localizer) private var t

        var body: some View {
            List {
                ForEach(model.sections) { section in
                    let entries = section.groups.flatMap(\.entries).filter { !systemKeys.contains($0.key) }
                    if !entries.isEmpty {
                        Section(t(section.title)) {
                            ForEach(entries) { entry in
                                LabeledContent(t(entry.label)) {
                                    let summary = model.value(entry).summary
                                    Text(summary.isEmpty ? "-" : summary)
                                        .lineLimit(2)
                                        .foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                }
            }
            .listStyle(.insetGrouped)
            .navigationTitle(t("Other Settings"))
        }
    }
#endif
