import SwiftUI

struct MainButton: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.deck(17, .semibold))
            .foregroundStyle(Color.onBrand)
            .frame(maxWidth: .infinity, minHeight: 52)
            .background(Color.brand, in: .rect(cornerRadius: 14))
            .opacity(configuration.isPressed ? 0.7 : 1)
    }
}

struct QuietButton: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.deck(15))
            .padding(.horizontal, 14)
            .frame(minHeight: 38)
            .background(Color(.tertiarySystemFill), in: .rect(cornerRadius: 11))
            .opacity(configuration.isPressed ? 0.6 : 1)
            .contentShape(.rect)
    }
}

/// The only screen: the heart rate, where it comes from and where it goes.
struct MainView: View {
    let model: Model
    @State private var scanning = false
    @State private var forgetting = false
    @Environment(\.colorScheme) private var scheme
    @Environment(\.openURL) private var openURL

    var body: some View {
        ScrollView {
            VStack(spacing: 24) {
                reading
                group("Sensor") { sensor }
                group("Computer") { computer }
                if model.sensor != nil, !model.searching {
                    Button(model.running ? "Turn off" : "Start") { model.running ? model.stop() : model.start() }
                        .font(.deck(17))
                        .frame(minHeight: 44)
                }
            }
            .padding(18)
            .frame(maxWidth: 560)
            .frame(maxWidth: .infinity)
        }
        .background(Color(.systemGroupedBackground))
        .font(.deck(17))
        .tint(scheme == .dark ? .brand : Color(red: 0x3F / 255, green: 0x6B / 255, blue: 0))
        .fullScreenCover(isPresented: $scanning) { ScannerView(model: model) }
    }

    // The heart rate

    private var reading: some View {
        VStack(spacing: 2) {
            BeatingHeart(bpm: model.bpm).frame(width: 92, height: 84).padding(.top, 16)
            Text(model.bpm.map(String.init) ?? "––")
                .font(.deck(108, .heavy, relativeTo: .largeTitle))
                .monospacedDigit()
                .minimumScaleFactor(0.5)
                .lineLimit(1)
                .opacity(model.bpm == nil ? 0.25 : 1)
            Text(note).foregroundStyle(.secondary).multilineTextAlignment(.center)
        }
        .accessibilityElement(children: .combine)
    }

    private var note: LocalizedStringKey {
        if model.bpm != nil { return "bpm" }
        return model.sensor == nil ? "Put your sensor on and find it" : words(model.state)
    }

    private func words(_ state: SensorState) -> LocalizedStringKey {
        switch state {
        case .off: "Off"
        case .looking: model.sensor == .watch ? "Open HeartDeck on the watch and press Start" : "Connecting…"
        case .connected: "Connected"
        case .noContact: "No skin contact"
        case .lost: "Connection lost, reconnecting…"
        case .bluetoothOff: "Bluetooth is off"
        case .noPermission: "No access to Bluetooth"
        }
    }

    private func group(_ title: LocalizedStringKey, @ViewBuilder content: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.deck(14, .semibold)).foregroundStyle(.secondary).padding(.leading, 4).accessibilityAddTraits(.isHeader)
            VStack(alignment: .leading, spacing: 14, content: content)
                .padding(16)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Color(.secondarySystemGroupedBackground), in: .rect(cornerRadius: 18))
        }
    }

    // The sensor

    @ViewBuilder private var sensor: some View {
        if model.searching {
            search
        } else if let sensor = model.sensor {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    switch sensor {
                    case .demo: Text("Demo")
                    case .watch: Text(verbatim: "Apple Watch")
                    case let .strap(_, name): Text(name)
                    }
                    HStack(spacing: 6) {
                        Text(words(model.state))
                        if let battery = model.battery { Text(verbatim: "· \(battery)%") }
                    }
                    .font(.deck(14, .regular))
                    .foregroundStyle(.secondary)
                }
                Spacer()
                Button("Change") { model.find() }.buttonStyle(QuietButton())
            }
            if model.state == .noPermission { settings }
        } else {
            Button("Find a sensor") { model.find() }.buttonStyle(MainButton())
            Button("Try without a sensor") { model.choose(.demo) }.frame(maxWidth: .infinity, minHeight: 32)
        }
    }

    private var settings: some View {
        Button("Open Settings") { openURL(URL(string: UIApplication.openSettingsURLString)!) }.buttonStyle(MainButton())
    }

    @ViewBuilder private var search: some View {
        HStack {
            Text("Looking for sensors…")
            Spacer()
            ProgressView()
        }
        if model.state == .bluetoothOff || model.state == .noPermission {
            Text(words(model.state)).foregroundStyle(.secondary)
            if model.state == .noPermission { settings }
        } else if model.found.isEmpty {
            Text("Put the sensor on: many of them sleep without skin contact. If it is connected to another device, disconnect it there.")
                .font(.deck(14, .regular))
                .foregroundStyle(.secondary)
        }
        ForEach(model.found) { found in
            Divider()
            row(found.name) { model.choose(.strap(found.id, name: found.name)) }
        }
        if model.watchPaired {
            Divider()
            row("Apple Watch") { model.choose(.watch) }
        }
        Divider()
        Button("Cancel") { model.stopSearch() }.frame(maxWidth: .infinity, minHeight: 32)
    }

    private func row(_ name: String, action: @escaping () -> Void) -> some View {
        HStack {
            Text(verbatim: name)
            Spacer()
            Button("Connect", action: action).buttonStyle(QuietButton())
        }
    }

    // The computer

    @ViewBuilder private var computer: some View {
        if model.link == nil {
            Text("In HeartDeck on the computer press “Find my sensor” → “Through a phone or a watch”. A code appears.")
                .font(.deck(14, .regular))
                .foregroundStyle(.secondary)
            Button("Connect a computer") { scanning = true }.buttonStyle(MainButton())
        } else {
            HStack {
                Text(state)
                Spacer()
                Button("Disconnect") { forgetting = true }.buttonStyle(QuietButton())
                    .confirmationDialog("Disconnect from the computer?", isPresented: $forgetting, titleVisibility: .visible) {
                        Button("Disconnect", role: .destructive) { model.forget() }
                    }
            }
            if model.computer == .looking {
                Text("Is HeartDeck running on the computer, and are both in the same Wi-Fi? Check that HeartDeck may use the local network in the settings of the iPhone. If you took a new link, disconnect here and scan the new code.")
                    .font(.deck(14, .regular))
                    .foregroundStyle(.secondary)
            }
            if model.computer == .notChosen {
                Button("Show mine") { model.use() }.buttonStyle(MainButton())
            }
        }
    }

    private var state: LocalizedStringKey {
        switch model.computer {
        case .none: "Starts together with the sensor"
        case .looking: "Looking for the computer…"
        case .shown: "Shows your heart rate"
        case .notChosen: "Shows another sensor"
        }
    }
}

/// Beats in the rhythm of the real one.
struct BeatingHeart: View {
    let bpm: Int?
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var beat = false

    var body: some View {
        Logo(heart: scheme == .dark ? .brand : .onBrand, buttons: scheme == .dark ? .onBrand : .brand)
            .scaleEffect(beat ? 1.1 : 1)
            .task(id: bpm == nil || still) {
                while bpm != nil, !still, !Task.isCancelled {
                    let pause = 60 / Double(rate)
                    withAnimation(.easeOut(duration: pause * 0.2)) { beat = true }
                    try? await Task.sleep(for: .seconds(pause * 0.2))
                    withAnimation(.easeIn(duration: pause * 0.4)) { beat = false }
                    try? await Task.sleep(for: .seconds(pause * 0.8))
                }
                beat = false
            }
            .onChange(of: bpm, initial: true) { rate = max(bpm ?? rate, 30) }
    }

    /// The running loop keeps the value it has started with, and this is read anew.
    @State private var rate = 60
}
