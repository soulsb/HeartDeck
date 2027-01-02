import Foundation

/// The link in the QR code of HeartDeck on a computer, like `http://192.168.1.20:47820/abcdefghjkmn/`.
struct Link: Equatable {
    let address: String
    let port: Int
    let key: String

    var url: String { "http://\(address):\(port)/\(key)/" }
    var bridge: URL { URL(string: "ws://\(address):\(port)/\(key)/bridge")! }

    /// Nothing for every other code, and for computers outside of the home network.
    init?(_ text: String) {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        let shape = #/http://(\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}):(\d{1,5})/([a-z0-9]{12})/?/#
        guard let found = text.wholeMatch(of: shape), let port = Int(found.2), (1...65535).contains(port) else { return nil }
        let parts = found.1.split(separator: ".").compactMap { Int($0) }
        var home = parts.allSatisfy { $0 < 256 }
            && (parts[0] == 10 || parts[0] == 192 && parts[1] == 168 || parts[0] == 172 && (16...31).contains(parts[1]))
        #if DEBUG
            // For the simulator the computer is the same machine.
            home = home || found.1 == "127.0.0.1"
        #endif
        guard home else { return nil }
        (address, self.port, key) = (String(found.1), port, String(found.3))
    }
}
