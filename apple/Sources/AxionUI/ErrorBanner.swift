import SwiftUI

/// A dismissible message at the bottom of the window (a core call failed), floating on Liquid
/// Glass over the content.
public struct ErrorBanner: View {
    let message: String
    let dismiss: () -> Void

    public init(message: String, dismiss: @escaping () -> Void) {
        self.message = message
        self.dismiss = dismiss
    }

    public var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.yellow)
            Text(message).lineLimit(3)
            Spacer(minLength: 8)
            Button(action: dismiss) {
                Image(systemName: "xmark")
            }
            .buttonStyle(.plain)
        }
        .padding(10)
        .frame(maxWidth: 560)
        .glassEffect(.regular, in: .rect(cornerRadius: 12))
    }
}
