import Foundation
import HealthKit
import Observation
import WatchConnectivity

/// Measures as during a workout, because only then the watch measures all the time and goes on with
/// the screen off. The workout itself is thrown away at the end.
@MainActor @Observable
final class Pulse: NSObject {
    private(set) var bpm: Int?
    private(set) var running = false
    private(set) var failed = false
    private(set) var reachable = false

    @ObservationIgnored private let store = HKHealthStore()
    @ObservationIgnored private var session: HKWorkoutSession?
    @ObservationIgnored private var builder: HKLiveWorkoutBuilder?
    @ObservationIgnored private var clock: Timer?
    @ObservationIgnored private var measured = Date.distantPast

    private static let rate = HKQuantityType(.heartRate)

    override init() {
        super.init()
        WCSession.default.delegate = self
        WCSession.default.activate()
    }

    func start() {
        guard !running else { return }
        (running, failed) = (true, false)
        Task {
            do {
                try await store.requestAuthorization(toShare: [HKWorkoutType.workoutType()], read: [Self.rate])
                try await measure()
            } catch {
                stop()
                failed = true
            }
        }
    }

    private func measure() async throws {
        let plan = HKWorkoutConfiguration()
        plan.activityType = .other
        plan.locationType = .indoor
        let session = try HKWorkoutSession(healthStore: store, configuration: plan)
        let builder = session.associatedWorkoutBuilder()
        builder.dataSource = HKLiveWorkoutDataSource(healthStore: store, workoutConfiguration: plan)
        builder.delegate = self
        session.delegate = self
        (self.session, self.builder) = (session, builder)
        session.startActivity(with: .now)
        try await builder.beginCollection(at: .now)
        clock = .scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.send() }
        }
    }

    func stop() {
        clock?.invalidate()
        session?.end()
        builder?.discardWorkout()
        (session, builder, bpm, running) = (nil, nil, nil, false)
        if WCSession.default.isReachable { WCSession.default.sendMessage(["end": true], replyHandler: nil) }
    }

    /// Every second, though the watch measures less often: the iPhone stays awake by it.
    private func send() {
        if Date.now.timeIntervalSince(measured) > 20, bpm != nil { bpm = nil }
        let now = WCSession.default.isReachable
        if reachable != now { reachable = now }
        guard now else { return }
        WCSession.default.sendMessage(bpm.map { ["bpm": $0] } ?? ["alive": true], replyHandler: nil)
    }
}

extension Pulse: HKLiveWorkoutBuilderDelegate, HKWorkoutSessionDelegate, WCSessionDelegate {
    nonisolated func workoutBuilder(_ builder: HKLiveWorkoutBuilder, didCollectDataOf types: Set<HKSampleType>) {
        guard types.contains(HKQuantityType(.heartRate)),
            let last = builder.statistics(for: HKQuantityType(.heartRate))?.mostRecentQuantity()
        else { return }
        let rate = Int(last.doubleValue(for: .count().unitDivided(by: .minute())).rounded())
        Task { @MainActor in
            guard running else { return }
            (bpm, measured) = (rate, .now)
        }
    }

    nonisolated func workoutBuilderDidCollectEvent(_ builder: HKLiveWorkoutBuilder) {}

    nonisolated func workoutSession(
        _ session: HKWorkoutSession, didChangeTo state: HKWorkoutSessionState, from: HKWorkoutSessionState, date: Date
    ) {
        // For example another workout was started on the watch.
        guard state == .ended else { return }
        Task { @MainActor in
            if running, session === self.session { stop() }
        }
    }

    nonisolated func workoutSession(_ session: HKWorkoutSession, didFailWithError error: Error) {
        Task { @MainActor in
            if running { stop() }
        }
    }

    nonisolated func session(_ session: WCSession, didReceiveMessage message: [String: Any]) {
        guard message["stop"] != nil else { return }
        Task { @MainActor in
            if running { stop() }
        }
    }

    nonisolated func session(_ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?) {}
}
