#if os(iOS)
    import AxionKit
    import AxionUI
    import SwiftUI

    /// Settings on iPhone and iPad, like the Settings app: a searchable list of panes, each pane
    /// the same generated form as on the Mac (`SettingsPane`, rows from the core's schema, saved
    /// to the account's `config.toml` through the core).
    struct MobileSettingsView: View {
        @Bindable var model: SettingsModel
        let dismiss: () -> Void
        @State private var path: [String]
        @Environment(\.localizer) private var t

        /// `initialPane`: a pane id to open at once (`--settings-pane`).
        init(model: SettingsModel, initialPane: String?, dismiss: @escaping () -> Void) {
            self.model = model
            self.dismiss = dismiss
            _path = State(initialValue: initialPane.map { [$0] } ?? [])
        }

        var body: some View {
            NavigationStack(path: $path) {
                List {
                    if let error = model.loadError {
                        Section {
                            Label(error, systemImage: "exclamationmark.triangle")
                        }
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
                .searchable(text: $model.searchText, prompt: t("Search"))
                .navigationTitle(t("Settings"))
                .navigationDestination(for: String.self) { id in
                    if let section = model.sections.first(where: { $0.id == id }) {
                        SettingsPane(model: model, section: section)
                    } else {
                        ContentUnavailableView(t("Settings"), systemImage: "gearshape")
                    }
                }
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) {
                        Button(t("Done"), action: dismiss)
                    }
                }
            }
            .onAppear { model.reloadFromDisk() }
        }
    }
#endif
