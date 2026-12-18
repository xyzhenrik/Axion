#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// Axion's Settings on iPhone and iPad, inside the app: the same panes as the Mac's Settings
    /// window and the desktop browser (General, Appearance, Tabs, ..., Advanced), each pane a
    /// grouped form generated from the core's settings schema (`SettingsPane`), pushed from a
    /// list of panes like System Settings. Changes are saved to the account's `config.toml` at
    /// once.
    struct MobileSettingsView: View {
        let session: MobileSession
        let dismiss: () -> Void
        @Environment(\.localizer) private var t
        /// The pushed pane (also what the launch option `--settings-pane` selects).
        @State private var path: [String] = []

        var body: some View {
            NavigationStack(path: $path) {
                SettingsPaneList(model: session.settings)
                    .navigationTitle(t("Settings"))
                    .navigationDestination(for: String.self) { id in
                        if let section = session.settings.sections.first(where: { $0.id == id }) {
                            SettingsPane(model: session.settings, section: section)
                        }
                    }
                    .toolbar {
                        ToolbarItem(placement: .confirmationAction) {
                            Button(t("Done"), action: dismiss)
                        }
                    }
            }
            // A link asked for a pane while the sheet is open (or just opened it).
            .onChange(of: session.settings.requestedPaneID) { pushRequestedPane() }
            .onAppear {
                session.settings.reloadFromDisk()
                pushRequestedPane()
                if path.isEmpty, let id = session.options.settingsPane,
                    session.settings.sections.contains(where: { $0.id == id })
                {
                    path = [id]
                }
            }
        }
    }

    extension MobileSettingsView {
        fileprivate func pushRequestedPane() {
            guard let id = session.settings.requestedPaneID else { return }
            session.settings.requestedPaneID = nil
            path = [id]
        }
    }

    /// The list of panes, with a search field over the panes' names and their rows' labels.
    private struct SettingsPaneList: View {
        @Bindable var model: SettingsModel
        @Environment(\.localizer) private var t

        var body: some View {
            List {
                if let error = model.loadError {
                    Text(error)
                        .foregroundStyle(.secondary)
                }
                ForEach(model.visibleSections(t)) { section in
                    NavigationLink(value: section.id) {
                        Label {
                            Text(t(section.title))
                        } icon: {
                            SectionIcon(section: section.id)
                        }
                    }
                }
            }
            .listStyle(.insetGrouped)
            .listSearchable(text: $model.searchText, prompt: t("Search"))
        }
    }
#endif
