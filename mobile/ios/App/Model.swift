import ActivityKit
import Foundation
import Observation
import UIKit

enum Sensor: Equatable {
    case demo
    case watch
    case strap(UUID, name: String)
}

/// Everything the screen shows and everything the buttons do.
@MainActor @Observable
final class Model {
    private(set) var sensor: Sensor?
    private(set) var running = false
    private(set) var state = SensorState.off
    private(set) var bpm: Int?
    private(set) var battery: Int?
    private(set) var computer = ComputerState.none
    private(set) var link: Link?
    private(set) var searching = false
    private(set) var found: [Found] = []
    private(set) var watchPaired = false

    @ObservationIgnored private let saved = UserDefaults.standard
    @ObservationIgnored private let strap = Strap()
    @ObservationIgnored private let watch = WatchLink()
    @ObservationIgnored private var bridge: Computer?
    @ObservationIgnored private var clock: Timer?
    @ObservationIgnored private var second = 0
    @ObservationIgnored private var watchHeard = Date.distantPast
    /// The last messages of a watch that was just told to stop do not turn it on again.
    @ObservationIgnored private var watchQuiet = Date.distantPast
    @ObservationIgnored private var activity: Activity<PulseActivity>?
    @ObservationIgnored private var drawn = Date.distantPast
    @ObservationIgnored private var background = UIBackgroundTaskIdentifier.invalid

    init() {
        link = saved.string(forKey: "link").flatMap(Link.init)
        switch saved.string(forKey: "sensor") {
        case "demo": sensor = .demo
        case "watch": sensor = .watch
        case let id?: sensor = UUID(uuidString: id).map { .strap($0, name: saved.string(forKey: "sensor_name") ?? "") }
        case nil: break
        }
        strap.onState = { [weak self] in self?.show($0) }
        strap.onHeart = { [weak self] in self?.hear($0) }
        strap.onBattery = { [weak self] in self?.battery = $0 }
        strap.onFound = { [weak self] in self?.found = $0 }
        watch.onHeart = { [weak self] in self?.hearWatch($0) }
        watch.onEnd = { [weak self] in self?.endWatch() }
        watch.start()
        takeTestOrders()
        // Also when iOS has started the app by itself, because the sensor is back.
        if sensor != nil, sensor != .watch { start() }
    }

    // The sensor

    func find() {
        stop()
        (sensor, searching, state) = (nil, true, .off)
        watchPaired = watch.paired
        strap.search(true)
    }

    func stopSearch() {
        searching = false
        strap.search(false)
    }

    func choose(_ next: Sensor) {
        if searching { stopSearch() }
        stop()
        sensor = next
        switch next {
        case .demo: saved.set("demo", forKey: "sensor")
        case .watch: saved.set("watch", forKey: "sensor")
        case let .strap(id, name):
            saved.set(id.uuidString, forKey: "sensor")
            saved.set(name, forKey: "sensor_name")
        }
        start()
    }

    func start() {
        guard let sensor, !running else { return }
        running = true
        show(.looking)
        switch sensor {
        case .demo, .watch: break
        case let .strap(id, _): strap.connect(id)
        }
        clock = .scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
        connect(ask: false)
        startActivity()
    }

    func stop() {
        guard running else { return }
        running = false
        if sensor == .watch {
            watch.stop()
            watchQuiet = .now + 5
        }
        clock?.invalidate()
        strap.disconnect()
        bridge?.stop()
        bridge = nil
        (state, bpm, battery) = (.off, nil, nil)
        let old = activity
        activity = nil
        Task { await old?.end(nil, dismissalPolicy: .immediate) }
        UIApplication.shared.endBackgroundTask(background)
        background = .invalid
    }

    private func tick() {
        switch sensor {
        case .demo:
            let wave = 92 + 24 * sin(Double(second) / 17) + 6 * sin(Double(second) / 3)
            hear(Heart(bpm: Int(wave), contact: true, rrMs: [Int(60_000 / wave)]))
            second += 1
        case .watch where Date.now.timeIntervalSince(watchHeard) > 15: show(watchHeard == .distantPast ? .looking : .lost)
        default: break
        }
    }

    private func show(_ next: SensorState) {
        if state != next { state = next }
        if bpm != nil { bpm = nil }
        draw()
    }

    private func hear(_ heart: Heart) {
        guard running else { return }
        if heart.worn {
            if state != .connected { state = .connected }
            if bpm != heart.bpm { bpm = heart.bpm }
        } else {
            show(.noContact)
        }
        bridge?.send(heart, battery: battery)
        draw()
    }

    /// Starting on the watch is a choice: the watch becomes the sensor.
    private func hearWatch(_ rate: Int?) {
        guard watchQuiet < .now else { return }
        if sensor != .watch { choose(.watch) } else if !running { start() }
        watchHeard = .now
        stayAwake()
        hear(Heart(bpm: rate ?? 0, contact: rate != nil))
    }

    private func endWatch() {
        if sensor == .watch { stop() }
    }

    /// A message of the watch wakes the app only for a moment. This lasts until the next one.
    private func stayAwake() {
        let old = background
        background = UIApplication.shared.beginBackgroundTask { [weak self] in
            MainActor.assumeIsolated {
                guard let self else { return }
                UIApplication.shared.endBackgroundTask(self.background)
                self.background = .invalid
            }
        }
        UIApplication.shared.endBackgroundTask(old)
    }

    // The computer

    /// Tells whether the code was a code of HeartDeck.
    func pair(_ code: String) -> Bool {
        guard let link = Link(code) else { return false }
        self.link = link
        saved.set(link.url, forKey: "link")
        connect(ask: true)
        return true
    }

    func forget() {
        link = nil
        saved.removeObject(forKey: "link")
        connect(ask: false)
    }

    func use() { bridge?.ask() }

    private func connect(ask: Bool) {
        bridge?.stop()
        bridge = nil
        if ask { saved.set(true, forKey: "ask") }
        guard running, let link else { return }
        var id = saved.string(forKey: "id") ?? UUID().uuidString
        saved.set(id, forKey: "id")
        // For the computer the watch is a sensor of its own, with its own name and history.
        if sensor == .watch { id += "-watch" }
        let name = sensor == .watch ? "Apple Watch" : UIDevice.current.name
        bridge = Computer(link: link, id: id, name: name, ask: ask) { [weak self] in
            self?.computer = $0
            self?.draw()
        }
    }

    // The lock screen

    private var content: ActivityContent<PulseActivity.ContentState> {
        .init(state: .init(bpm: bpm, shown: computer == .shown), staleDate: .now + 30)
    }

    /// iOS lets it begin only while the app is open.
    func opened() {
        if running, activity == nil { startActivity() }
    }

    private func startActivity() {
        // Left from a time when iOS has stopped the app.
        for old in Activity<PulseActivity>.activities { Task { await old.end(nil, dismissalPolicy: .immediate) } }
        guard ActivityAuthorizationInfo().areActivitiesEnabled, UIApplication.shared.applicationState != .background else { return }
        activity = try? Activity.request(attributes: PulseActivity(), content: content)
    }

    /// iOS does not like it more often.
    private func draw() {
        guard let activity, Date.now.timeIntervalSince(drawn) >= 2 else { return }
        drawn = .now
        let now = content
        Task { await activity.update(now) }
    }

    /// The automatic test has neither a camera nor a sensor. Not in the app that people get.
    private func takeTestOrders() {
        #if DEBUG
            if let code = saved.string(forKey: "test-link"), let link = Link(code) {
                self.link = link
                saved.set(true, forKey: "ask")
            }
            if saved.bool(forKey: "test-demo") { sensor = .demo }
        #endif
    }
}
