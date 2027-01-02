import SwiftUI

@main
struct WatchApp: App {
    @State private var pulse = Pulse()

    var body: some Scene {
        WindowGroup { PulseView(pulse: pulse) }
    }
}

/// One number and one button.
struct PulseView: View {
    let pulse: Pulse

    var body: some View {
        // Scrolls on a small watch, so that no text is cut off.
        ScrollView {
            VStack(spacing: 4) {
                HStack(spacing: 8) {
                    Logo().frame(width: 30, height: 27)
                    Text(pulse.bpm.map(String.init) ?? "––").font(.deck(54, .heavy, relativeTo: .largeTitle)).monospacedDigit()
                }
                .opacity(pulse.running ? 1 : 0.5)
                .accessibilityElement(children: .combine)
                Text(note).font(.deck(14, .regular)).foregroundStyle(.secondary).multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true).padding(.bottom, 6)
                Button(pulse.running ? "Turn off" : "Start") { pulse.running ? pulse.stop() : pulse.start() }
                    .font(.deck(17, .semibold))
                    .tint(pulse.running ? .gray : .brand)
                    .foregroundStyle(pulse.running ? Color.white : .onBrand)
                    .buttonStyle(.borderedProminent)
            }
            .padding(.horizontal, 6)
        }
    }

    private var note: LocalizedStringKey {
        switch (pulse.running, pulse.failed, pulse.reachable) {
        case (_, true, _): "Allow the heart rate for HeartDeck in Settings → Health on the watch"
        case (false, _, _): "Sends your heart rate to HeartDeck on the iPhone"
        case (_, _, true): "The iPhone gets your heart rate"
        default: "Looking for the iPhone…"
        }
    }
}
