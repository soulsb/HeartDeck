import Foundation
import Network

enum ComputerState: String {
    case none, looking, shown, notChosen
}

/// Sends the heart rate to HeartDeck on a computer, see docs/phone-protocol.md. Never gives up.
@MainActor
final class Computer {
    private let link: Link
    private let id: String
    private let name: String
    private let onState: (ComputerState) -> Void
    private var connection: NWConnection?
    private var ready = false
    private var failures = 0
    private var heard = Date.now
    private var clock: Timer?
    private var retryAt: Date?
    /// The code was just scanned, so the computer should take this phone.
    private(set) var asking: Bool {
        didSet { UserDefaults.standard.set(asking, forKey: "ask") }
    }

    init(link: Link, id: String, name: String, ask: Bool, onState: @escaping (ComputerState) -> Void) {
        (self.link, self.id, self.name, self.onState) = (link, id, name, onState)
        asking = ask || UserDefaults.standard.bool(forKey: "ask")
        connect()
        clock = .scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
    }

    func stop() {
        clock?.invalidate()
        connection?.cancel()
        connection = nil
        onState(.none)
    }

    /// Asks the computer to show this phone and not another sensor.
    func ask() {
        asking = true
        guard ready else { return }
        send(["type": "use"])
        asking = false
    }

    func send(_ heart: Heart, battery: Int?) {
        tick()
        guard ready else { return }
        send(Self.message(heart, battery: battery))
    }

    /// Also called with every heart rate: in the background timers stand still.
    private func tick() {
        if let retryAt, retryAt <= .now { return connect() }
        // The computer says something every three seconds.
        if retryAt == nil, Date.now.timeIntervalSince(heard) > 10 { lost() }
    }

    private func connect() {
        connection?.cancel()
        (ready, retryAt, heard) = (false, nil, .now)
        onState(.looking)
        let parameters = NWParameters.tcp
        let socket = NWProtocolWebSocket.Options()
        socket.autoReplyPing = true
        parameters.defaultProtocolStack.applicationProtocols.insert(socket, at: 0)
        // The computer is at home, also when that Wi-Fi has no internet.
        parameters.prohibitedInterfaceTypes = [.cellular]
        let next = NWConnection(to: .url(link.bridge), using: parameters)
        connection = next
        next.stateUpdateHandler = { [weak self, weak next] state in
            MainActor.assumeIsolated {
                guard let self, let next, next === self.connection else { return }
                switch state {
                case .ready: self.greet()
                case .failed, .cancelled: self.lost()
                // Waits for a network, or the computer refused. A new try finds out sooner.
                case .waiting: self.lost()
                default: break
                }
            }
        }
        listen(next)
        next.start(queue: .main)
    }

    private func greet() {
        (ready, failures) = (true, 0)
        send(["type": "hello", "id": id, "name": name])
        if asking { ask() }
    }

    private func lost() {
        connection?.cancel()
        connection = nil
        ready = false
        failures += 1
        retryAt = .now + Double(min(failures, 5))
        onState(.looking)
    }

    private func listen(_ from: NWConnection) {
        from.receiveMessage { [weak self, weak from] data, _, _, error in
            MainActor.assumeIsolated {
                guard let self, let from, from === self.connection else { return }
                guard error == nil, let data, !data.isEmpty else { return self.lost() }
                self.heard = .now
                if let said = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let used = said["used"] as? Bool {
                    self.onState(used ? .shown : .notChosen)
                }
                self.listen(from)
            }
        }
    }

    private func send(_ message: [String: Any]) {
        guard let data = try? JSONSerialization.data(withJSONObject: message) else { return }
        let text = NWProtocolWebSocket.Metadata(opcode: .text)
        let context = NWConnection.ContentContext(identifier: "message", metadata: [text])
        connection?.send(content: data, contentContext: context, completion: .idempotent)
    }

    nonisolated static func message(_ heart: Heart, battery: Int?) -> [String: Any] {
        [
            "type": "heart",
            "bpm": heart.bpm,
            "contact": heart.contact as Any? ?? NSNull(),
            "rr_ms": Array(heart.rrMs.prefix(9)),
            "battery": battery as Any? ?? NSNull(),
        ]
    }
}
