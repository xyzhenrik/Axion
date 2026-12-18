import SwiftUI
import WidgetKit

/// The widget extension of Axion: today only the download Live Activity.
@main
struct AxionWidgetsBundle: WidgetBundle {
    var body: some Widget {
        DownloadLiveActivityWidget()
    }
}
