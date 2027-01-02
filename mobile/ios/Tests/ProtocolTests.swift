import XCTest

@testable import HeartDeck

final class ProtocolTests: XCTestCase {
    func testPacketsOfSensors() {
        XCTAssertEqual(Heart(packet: Data([0, 72])), Heart(bpm: 72))
        XCTAssertEqual(Heart(packet: Data([1, 0x2C, 1])), Heart(bpm: 300))
        // Everything at once: a wide number, contact, energy and two beats.
        let whole = Heart(packet: Data([0x1F, 0x2C, 1, 0x34, 0x12, 0, 4, 0, 2]))
        XCTAssertEqual(whole, Heart(bpm: 300, contact: true, rrMs: [1000, 500]))
        XCTAssertEqual(Heart(packet: Data([0x10, 60, 0, 4, 7]))?.rrMs, [1000])
        for cut in [[], [0], [1, 72], [8, 72, 1]] as [[UInt8]] { XCTAssertNil(Heart(packet: Data(cut))) }
    }

    func testSkin() {
        XCTAssertFalse(Heart(bpm: 72, contact: false).worn)
        XCTAssertTrue(Heart(bpm: 72, contact: false, rrMs: [830]).worn)
        XCTAssertTrue(Heart(bpm: 72).worn)
        XCTAssertFalse(Heart(bpm: 0).worn)
    }

    func testOnlyCodesOfHeartDeckInTheHomeNetwork() {
        let link = Link("http://192.168.1.20:47820/abcdefghjkmn/")
        XCTAssertEqual(link?.bridge.absoluteString, "ws://192.168.1.20:47820/abcdefghjkmn/bridge")
        XCTAssertEqual(Link(link!.url), link)
        XCTAssertEqual(Link(" http://192.168.1.20:47820/abcdefghjkmn "), link)
        for other in [
            "https://example.com/", "http://8.8.8.8:47820/abcdefghjkmn/", "http://172.32.0.1:47820/abcdefghjkmn/",
            "http://192.168.1.999:47820/abcdefghjkmn/", "http://192.168.1.20:99999/abcdefghjkmn/",
            "http://192.168.1.20:47820/short/", "http://192.168.1.20:47820/abcdefghjkmn/more",
        ] { XCTAssertNil(Link(other), other) }
    }

    func testMessagesForTheComputer() throws {
        let message = Computer.message(Heart(bpm: 88, rrMs: [680]), battery: 64)
        let json = try JSONSerialization.data(withJSONObject: message, options: .sortedKeys)
        XCTAssertEqual(
            String(decoding: json, as: UTF8.self), #"{"battery":64,"bpm":88,"contact":null,"rr_ms":[680],"type":"heart"}"#)
    }
}
