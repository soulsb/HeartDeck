import Foundation
import WatchConnectivity

/// Takes the heart rate from HeartDeck on an Apple Watch. Its messages also start this app.
final class WatchLink: NSObject, WCSessionDelegate {
    @MainActor var onHeart: (Int?) -> Void = { _ in }
    @MainActor var onEnd: () -> Void = {}

    func start() {
        guard WCSession.isSupported() else { return }
        WCSession.default.delegate = self
        WCSession.default.activate()
    }

    /// Whether there is a watch to speak about.
    var paired: Bool {
        WCSession.isSupported() && WCSession.default.activationState == .activated && WCSession.default.isPaired
    }

    func stop() {
        if paired, WCSession.default.isReachable { WCSession.default.sendMessage(["stop": true], replyHandler: nil) }
    }

    func session(_ session: WCSession, didReceiveMessage message: [String: Any]) {
        let (bpm, over) = (message["bpm"] as? Int, message["end"] != nil)
        Task { @MainActor in
            if over { onEnd() } else { onHeart(bpm) }
        }
    }

    func session(_ session: WCSession, activationDidCompleteWith state: WCSessionActivationState, error: Error?) {}
    func sessionDidBecomeInactive(_ session: WCSession) {}
    func sessionDidDeactivate(_ session: WCSession) {
        // Another watch was chosen.
        session.activate()
    }
}
