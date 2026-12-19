import AxionKit
import SwiftUI
import Translation

extension View {
    /// Gives the window the session of the Translation framework that
    /// `PageTranslationController` asks for (the system shows its own sheet to download language
    /// data from this view). Attach it once per window, to a view that is always there.
    public func pageTranslationSession(_ controller: PageTranslationController) -> some View {
        translationTask(controller.configuration) { session in
            await controller.run(session)
        }
    }
}

/// The bar over the shown page: the offer for a page in another language, the progress, the
/// result with Show Original, and a failure with Try Again. A glass capsule like the AutoFill
/// bar; nothing shows while the page is in the person's language.
public struct PageTranslationBar: View {
    let controller: PageTranslationController
    @Environment(\.localizer) private var t

    public init(controller: PageTranslationController) {
        self.controller = controller
    }

    public var body: some View {
        let state = controller.selectedState
        VStack {
            if state.showsBar {
                content(state)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .glassEffect(.regular, in: .rect(cornerRadius: 16))
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .frame(maxWidth: 560)
                    .transition(.opacity)
            }
        }
        .animation(.easeOut(duration: 0.35), value: state)
    }

    @ViewBuilder
    private func content(_ state: TranslationTabState) -> some View {
        switch state.phase {
        case .idle:
            EmptyView()
        case .offered(let source):
            offer(source: source)
        case .working:
            working
        case .translated:
            translated
        case .failed(let reason):
            failed(reason)
        }
    }

    private func offer(source: String) -> some View {
        HStack(spacing: 10) {
            Image(systemName: "translate")
            VStack(alignment: .leading, spacing: 1) {
                Text(t("Translate this page?")).lineLimit(2)
                Text(
                    t("This page is in {language}.")
                        .replacingOccurrences(of: "{language}", with: controller.languageName(source))
                )
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)
            }
            Spacer(minLength: 8)
            Button(t("Not Now")) { controller.closeBar() }
                .buttonStyle(.plain)
            Button(t("Translate")) { controller.translate() }
                .buttonStyle(.borderedProminent)
            Menu {
                PageTranslationSiteItems(controller: controller)
            } label: {
                Image(systemName: "ellipsis.circle")
            }
            .compactMenu()
            .accessibilityLabel(t("Translate"))
            closeButton
        }
    }

    private var working: some View {
        HStack(spacing: 10) {
            ProgressView().controlSize(.small).controlAccent()
            Text(t("Translating…"))
            Spacer(minLength: 8)
            Button(t("Show Original")) { controller.showOriginal() }
                .buttonStyle(.plain)
        }
    }

    private var translated: some View {
        HStack(spacing: 10) {
            Image(systemName: "checkmark.circle")
            Text(t("Page translated"))
            Spacer(minLength: 8)
            Button(t("Show Original")) { controller.showOriginal() }
                .buttonStyle(.plain)
            Menu {
                PageTranslationSiteItems(controller: controller)
            } label: {
                Image(systemName: "ellipsis.circle")
            }
            .compactMenu()
            .accessibilityLabel(t("Translate"))
            closeButton
        }
    }

    private func failed(_ reason: TranslationFailure) -> some View {
        HStack(spacing: 10) {
            Image(systemName: "exclamationmark.triangle")
            Text(reason == .unsupported ? t("This language isn’t available.") : t("Couldn’t translate"))
                .lineLimit(2)
            Spacer(minLength: 8)
            if reason != .unsupported {
                Button(t("Try Again")) { controller.translate() }
                    .buttonStyle(.plain)
            }
            closeButton
        }
    }

    private var closeButton: some View {
        Button {
            controller.closeBar()
        } label: {
            Image(systemName: "xmark")
        }
        .buttonStyle(.plain)
        .accessibilityLabel(t("Close"))
    }
}

/// "Always translate on this site" and "Never for this site" as menu items.
struct PageTranslationSiteItems: View {
    let controller: PageTranslationController
    @Environment(\.localizer) private var t

    var body: some View {
        Button {
            controller.toggleAlwaysForSite()
        } label: {
            if controller.isAlwaysForSite {
                Label(t("Always translate on this site"), systemImage: "checkmark")
            } else {
                Text(t("Always translate on this site"))
            }
        }
        Button(t("Never for this site")) { controller.neverForSite() }
        PageTranslationLanguageItems(controller: controller)
    }
}

/// "Always translate <Language>" and "Never translate <Language>" for the shown page's language.
struct PageTranslationLanguageItems: View {
    let controller: PageTranslationController
    @Environment(\.localizer) private var t

    var body: some View {
        if controller.canChooseLanguage, let name = controller.pageLanguageName {
            Button {
                controller.toggleAlwaysForLanguage()
            } label: {
                let title = t("Always translate {language}").replacingOccurrences(of: "{language}", with: name)
                if controller.isAlwaysForLanguage {
                    Label(title, systemImage: "checkmark")
                } else {
                    Text(title)
                }
            }
            Button {
                controller.toggleNeverForLanguage()
            } label: {
                let title = t("Never translate {language}").replacingOccurrences(of: "{language}", with: name)
                if controller.isNeverForLanguage {
                    Label(title, systemImage: "checkmark")
                } else {
                    Text(title)
                }
            }
        }
    }
}

/// The menu of the Mac toolbar item `translate`: Translate Page / Show Original, the language
/// and site choices and the target language.
public struct PageTranslationToolbarMenu: View {
    let controller: PageTranslationController
    @Environment(\.localizer) private var t

    public init(controller: PageTranslationController) {
        self.controller = controller
    }

    public var body: some View {
        PageTranslationMenuItems(controller: controller)
        Divider()
        PageTranslationLanguageItems(controller: controller)
        Button {
            controller.toggleAlwaysForSite()
        } label: {
            if controller.isAlwaysForSite {
                Label(t("Always translate on this site"), systemImage: "checkmark")
            } else {
                Text(t("Always translate on this site"))
            }
        }
        .disabled(!controller.canToggle)
        Button(t("Never for this site")) { controller.neverForSite() }
            .disabled(!controller.hasPage)
        if !controller.targetChoices.isEmpty {
            Divider()
            Menu(t("Translate Into")) {
                ForEach(controller.targetChoices, id: \.self) { code in
                    Button {
                        controller.setTarget(code)
                    } label: {
                        if code == controller.targetCode() {
                            Label(controller.languageName(code), systemImage: "checkmark")
                        } else {
                            Text(controller.languageName(code))
                        }
                    }
                }
            }
        }
    }
}

/// Translate (or Show Original) and the site choices as menu items (the page menu, the More
/// menus, the address field's menu).
public struct PageTranslationMenuItems: View {
    let controller: PageTranslationController
    @Environment(\.localizer) private var t

    public init(controller: PageTranslationController) {
        self.controller = controller
    }

    public var body: some View {
        Button {
            controller.toggle()
        } label: {
            Label(
                controller.isTranslated ? t("Show Original") : t("Translate Page"),
                systemImage: controller.isTranslated ? "arrow.uturn.backward" : "translate")
        }
        .disabled(!controller.canToggle)
    }
}

extension View {
    /// A menu that is only its glyph (a borderless pull-down on the Mac).
    fileprivate func compactMenu() -> some View {
        #if os(macOS)
            return self.menuStyle(.borderlessButton).fixedSize()
        #else
            return self.fixedSize()
        #endif
    }
}
