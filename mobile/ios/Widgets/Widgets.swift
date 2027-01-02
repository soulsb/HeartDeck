import ActivityKit
import SwiftUI
import WidgetKit

@main
struct Widgets: WidgetBundle {
    var body: some Widget { PulseOnLockScreen() }
}

private struct Number: View {
    let context: ActivityViewContext<PulseActivity>
    let size: CGFloat

    var body: some View {
        Text(context.isStale ? "––" : context.state.bpm.map(String.init) ?? "––")
            .font(.deck(size, .heavy))
            .monospacedDigit()
            .contentTransition(.numericText())
    }
}

/// On the lock screen and in the Dynamic Island.
struct PulseOnLockScreen: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: PulseActivity.self) { context in
            HStack(spacing: 14) {
                Logo().frame(width: 44, height: 40)
                Number(context: context, size: 46)
                Text("bpm").font(.deck(16)).foregroundStyle(.white.opacity(0.6))
                Spacer()
                if context.state.shown { Image(systemName: "desktopcomputer").font(.title2).foregroundStyle(Color.brand) }
            }
            .foregroundStyle(.white)
            .padding(18)
            .activityBackgroundTint(.onBrand)
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) { Logo().frame(width: 44, height: 40).padding(8) }
                DynamicIslandExpandedRegion(.center) { Number(context: context, size: 46) }
                DynamicIslandExpandedRegion(.trailing) {
                    if context.state.shown { Image(systemName: "desktopcomputer").font(.title2).foregroundStyle(Color.brand).padding(12) }
                }
            } compactLeading: {
                Logo().frame(width: 22, height: 20)
            } compactTrailing: {
                Number(context: context, size: 16)
            } minimal: {
                Number(context: context, size: 14)
            }
        }
    }
}
