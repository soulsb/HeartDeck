import Foundation

/// One packet of a sensor: the Heart Rate Measurement of Bluetooth. The same rules as in hrs.rs.
struct Heart: Equatable {
    var bpm: Int
    /// `nil` when the sensor does not know.
    var contact: Bool?
    /// Times between beats in milliseconds.
    var rrMs: [Int] = []

    /// Some straps never say that they feel skin. Time between beats proves that they do.
    var worn: Bool { bpm > 0 && (contact != false || !rrMs.isEmpty) }
}

extension Heart {
    /// Nothing for a packet that is cut off.
    init?(packet: Data) {
        var bytes = packet.makeIterator()
        func word() -> Int? {
            guard let low = bytes.next(), let high = bytes.next() else { return nil }
            return Int(high) << 8 | Int(low)
        }
        guard let flags = bytes.next() else { return nil }
        guard let bpm = flags & 1 != 0 ? word() : bytes.next().map(Int.init) else { return nil }
        if flags & 8 != 0, word() == nil { return nil }
        self.bpm = bpm
        contact = flags & 4 != 0 ? flags & 2 != 0 : nil
        if flags & 16 != 0 {
            while let time = word() { rrMs.append((time * 1000 + 512) / 1024) }
        }
    }
}
