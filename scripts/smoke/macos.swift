// Checks the packaged app on a real macOS desktop: a green window stands in for the game,
// the overlay is started above it, and the screen itself is inspected.
// Usage: swift macos.swift /Applications/HeartDeck.app
import AppKit

let app = NSApplication.shared
var overlay = CGRect(x: 200, y: 200, width: 300, height: 120)
let appPath = CommandLine.arguments[1]
var failures = 0
var clicks = 0

func check(_ ok: Bool, _ text: String) {
    print("\(ok ? "PASS" : "FAIL") \(text)")
    if !ok { failures += 1 }
}

@discardableResult
func run(_ tool: String, _ args: [String]) -> Int32 {
    let process = Process()
    process.executableURL = URL(fileURLWithPath: tool)
    process.arguments = args
    try! process.run()
    process.waitUntilExit()
    return process.terminationStatus
}

func wait(_ seconds: Double) {
    // Unlike a bare run loop, this also delivers clicks to the game window.
    let end = Date(timeIntervalSinceNow: seconds)
    while let event = app.nextEvent(matching: .any, until: end, inMode: .default, dequeue: true) {
        app.sendEvent(event)
    }
}

final class Game: NSView {
    override func draw(_ rect: NSRect) {
        NSColor(srgbRed: 0, green: 0.7, blue: 0.2, alpha: 1).setFill()
        rect.fill()
    }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) { clicks += 1 }
}

func isGreen(_ c: NSColor) -> Bool {
    c.greenComponent > 0.5 && c.redComponent < 0.45 && c.blueComponent < 0.5
}

func inspect(_ name: String, editing: Bool = false) {
    let file = "/tmp/smoke-\(name).png"
    let r = overlay
    run("/usr/sbin/screencapture", ["-x", "-R\(Int(r.minX)),\(Int(r.minY)),\(Int(r.width)),\(Int(r.height))", file])
    guard let data = try? Data(contentsOf: URL(fileURLWithPath: file)), let image = NSBitmapImageRep(data: data) else {
        return check(false, "\(name): no screenshot")
    }
    var green = 0, white = 0, red = 0, total = 0
    for y in stride(from: 0, to: image.pixelsHigh, by: 2) {
        for x in stride(from: 0, to: image.pixelsWide, by: 2) {
            guard let c = image.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { continue }
            total += 1
            if isGreen(c) { green += 1 }
            if min(c.redComponent, c.greenComponent, c.blueComponent) > 0.9 { white += 1 }
            if c.redComponent > 0.8 && c.greenComponent < 0.5 { red += 1 }
        }
    }
    print("\(name): \(image.pixelsWide)x\(image.pixelsHigh), green \(green), white \(white), red \(red) of \(total)")
    print("\(name) PNG: \(data.base64EncodedString())")
    if editing { return check(green < total / 10, "\(name): the frame of the edit mode is shown") }
    check(Double(green) > 0.4 * Double(total), "\(name): the background is transparent")
    check(white > 50 && red > 50, "\(name): the number and the heart are drawn above the game")
}

app.setActivationPolicy(.regular)
let screen = NSScreen.main!
print("screen \(screen.frame), scale \(screen.backingScaleFactor), \(ProcessInfo.processInfo.operatingSystemVersionString)")
let window = NSWindow(contentRect: screen.frame, styleMask: [.titled, .resizable], backing: .buffered, defer: false)
window.contentView = Game()
window.collectionBehavior = [.fullScreenPrimary]
window.makeKeyAndOrderFront(nil)
app.finishLaunching()
app.activate(ignoringOtherApps: true)
wait(2)

let config = "/tmp/heartdeck-smoke"
try? FileManager.default.removeItem(atPath: config)
try! FileManager.default.createDirectory(atPath: config, withIntermediateDirectories: true)
let scale = Int(screen.backingScaleFactor)
try! """
{"onboarded":true,"appearance":"dark","source":{"kind":"simulator","scenario":"rest"},
 "overlay":{"visible":true,"position":[\(200 * scale),\(200 * scale)],"size":[300,120]},
 "effects":{"sound":{"overlay":true,"volume":0.1}}}
""".write(toFile: config + "/settings.json", atomically: true, encoding: .utf8)
run("/usr/bin/open", ["-n", appPath, "--env", "HEARTDECK_CONFIG_DIR=\(config)"])
wait(10)
check(!NSWorkspace.shared.runningApplications.filter { $0.bundleIdentifier == "io.github.soulsb.heartdeck" }.isEmpty, "the app is running")

// The settings window of HeartDeck may be on top now; bring the game back.
app.activate(ignoringOtherApps: true)
window.makeKeyAndOrderFront(nil)
wait(2)
inspect("window")

func mouse(_ type: CGEventType, _ x: Double, _ y: Double) {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: CGPoint(x: x, y: y), mouseButton: .left)?
        .post(tap: .cghidEventTap)
    wait(0.1)
}
func drag(_ x: Double, _ y: Double, by dx: Double, _ dy: Double) {
    mouse(.mouseMoved, x, y)
    mouse(.leftMouseDown, x, y)
    wait(0.4)
    for step in 1...10 {
        mouse(.leftMouseDragged, x + dx * Double(step) / 10, y + dy * Double(step) / 10)
    }
    mouse(.leftMouseUp, x + dx, y + dy)
    wait(0.7)
}
func hotkey() {
    for down in [true, false] {
        let event = CGEvent(keyboardEventSource: nil, virtualKey: 4, keyDown: down)
        event?.flags = [.maskControl, .maskAlternate]
        event?.post(tap: .cghidEventTap)
    }
    wait(1.5)
}

mouse(.leftMouseDown, overlay.midX, overlay.midY)
mouse(.leftMouseUp, overlay.midX, overlay.midY)
wait(1)
check(clicks > 0, "a click on the overlay reaches the game")

clicks = 0
hotkey()
inspect("editing", editing: true)
drag(260, 260, by: 40, 100)
print("clicks that reached the game: \(clicks)")
drag(535, 415, by: 60, 30)
print("clicks that reached the game: \(clicks)")
check(clicks == 0, "in the edit mode clicks stay in the overlay")
hotkey()
let saved = try! JSONSerialization.jsonObject(with: Data(contentsOf: URL(fileURLWithPath: config + "/settings.json"))) as! [String: Any]
let place = saved["overlay"] as! [String: Any]
let position = (place["position"] as! [Double]).map { $0 / Double(scale) }
let size = place["size"] as! [Double]
print("overlay after dragging: \(position) \(size)")
check(position == [240, 300], "the hotkey starts the edit mode, the overlay is dragged and remembered")
check(size == [360, 150], "the overlay is resized by its corner")
overlay = CGRect(x: position[0], y: position[1], width: size[0], height: size[1])

hotkey()
mouse(.leftMouseDown, overlay.maxX - 16, overlay.minY + 16)
mouse(.leftMouseUp, overlay.maxX - 16, overlay.minY + 16)
wait(1)
clicks = 0
mouse(.leftMouseDown, overlay.midX, overlay.midY)
mouse(.leftMouseUp, overlay.midX, overlay.midY)
wait(1)
check(clicks > 0, "the green button ends the edit mode")

check(run("/bin/sh", ["-c", "curl -sf http://127.0.0.1:47800/api/heart | tee /dev/stderr | grep -q '\"bpm\":[1-9]'"]) == 0, "the local link gives the heart rate")

func settingsWindowIsOpen() -> Bool {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
    return list.contains {
        $0[kCGWindowOwnerName as String] as? String == "HeartDeck"
            && ($0[kCGWindowBounds as String] as! [String: Double])["Height"]! > 400
    }
}
check(settingsWindowIsOpen(), "the settings window is open")
run("/usr/bin/open", [appPath])
wait(2)
for down in [true, false] {
    let event = CGEvent(keyboardEventSource: nil, virtualKey: 13, keyDown: down)
    event?.flags = .maskCommand
    event?.post(tap: .cghidEventTap)
}
wait(2)
check(!settingsWindowIsOpen(), "the settings window closes")
check(run("/bin/sh", ["-c", "curl -sf http://127.0.0.1:47800/api/heart"]) == 0, "without the settings window the app keeps running")
run("/usr/bin/open", [appPath])
wait(2)
check(settingsWindowIsOpen(), "the settings window opens again")
run("/usr/sbin/screencapture", ["-x", "-t", "jpg", "/tmp/smoke-settings.jpg"])
run("/usr/bin/sips", ["-Z", "1400", "/tmp/smoke-settings.jpg"])
if let data = try? Data(contentsOf: URL(fileURLWithPath: "/tmp/smoke-settings.jpg")) {
    print("settings JPG: \(data.base64EncodedString())")
}
app.activate(ignoringOtherApps: true)
window.makeKeyAndOrderFront(nil)
wait(1)

window.toggleFullScreen(nil)
wait(5)
check(window.styleMask.contains(.fullScreen), "the game is in its own full screen space")
inspect("fullscreen")

// The big screen, opened at the start, and the link for a phone by the address in the network.
run("/usr/bin/pkill", ["-x", "heartdeck"])
wait(2)
try! #"{"onboarded":true,"source":{"kind":"simulator","scenario":"rest"},"overlay":{"visible":true},"phone":{"on":true,"key":"smoketestkey"}}"#
    .write(toFile: config + "/settings.json", atomically: true, encoding: .utf8)
run("/usr/bin/open", ["-n", appPath, "--env", "HEARTDECK_CONFIG_DIR=\(config)", "--args", "--big"])
wait(12)
let page = "http://$(ipconfig getifaddr $(route -n get default | awk '/interface:/{print $2}')):47820"
check(run("/bin/sh", ["-c", "curl -sf \(page)/smoketestkey/ | grep -q big.js"]) == 0, "the page for a phone opens by the address in the network")
check(run("/bin/sh", ["-c", "test $(curl -s -o /dev/null -w '%{http_code}' \(page)/api/heart) = 404"]) == 0, "without the key there is nothing")
check(run("/usr/bin/pgrep", ["-x", "caffeinate"]) == 0, "the screen is kept on")
run("/usr/sbin/screencapture", ["-x", "-t", "png", "/tmp/smoke-big.png"])
if let data = try? Data(contentsOf: URL(fileURLWithPath: "/tmp/smoke-big.png")), let image = NSBitmapImageRep(data: data) {
    let (right, bottom) = (image.pixelsWide - 5, image.pixelsHigh - 5)
    // The colors of the display differ from those of the page, so only blue is asked for.
    // The Dock would be in the middle at the bottom.
    let dock = (right / 2, bottom - image.pixelsHigh / 20)
    let blue = [(5, 5), (right, 5), (5, bottom), (right, bottom), dock].allSatisfy { x, y in
        guard let c = image.colorAt(x: x, y: y)?.usingColorSpace(.sRGB) else { return false }
        return c.blueComponent > 0.85 && c.redComponent < 0.5
    }
    check(blue, "the color of the zone fills the whole screen")
}
run("/usr/bin/sips", ["-s", "format", "jpeg", "-Z", "1400", "/tmp/smoke-big.png", "--out", "/tmp/smoke-big.jpg"])
if let data = try? Data(contentsOf: URL(fileURLWithPath: "/tmp/smoke-big.jpg")) {
    print("big JPG: \(data.base64EncodedString())")
}
print("in front: \(NSWorkspace.shared.frontmostApplication?.localizedName ?? "nothing")")
for info in CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]] {
    print("window: \(info[kCGWindowOwnerName as String] ?? "?") \(info[kCGWindowLayer as String] ?? "?") \(info[kCGWindowBounds as String] ?? "?")")
}
func bigIsOpen() -> Bool {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
    return list.contains {
        $0[kCGWindowOwnerName as String] as? String == "HeartDeck"
            && ($0[kCGWindowBounds as String] as! [String: Double])["Width"]! >= screen.frame.width
    }
}
func escape() {
    for down in [true, false] {
        let event = CGEvent(keyboardEventSource: nil, virtualKey: 53, keyDown: down)
        print("flags before: \(event?.flags.rawValue ?? 0)")
        // Without this the event keeps the Command key of the shortcut pressed above.
        event?.flags = []
        event?.post(tap: .cghidEventTap)
    }
    wait(3)
}
check(bigIsOpen(), "the big screen is open")
escape()
check(!bigIsOpen(), "Esc closes the big screen")
if bigIsOpen() {
    mouse(.leftMouseDown, 300, 300)
    mouse(.leftMouseUp, 300, 300)
    escape()
    print("after a click Esc \(bigIsOpen() ? "does not help either" : "works")")
}
check(run("/usr/bin/pgrep", ["-x", "caffeinate"]) != 0, "after that the display may sleep")
check(run("/usr/bin/pgrep", ["-x", "heartdeck"]) == 0, "the app goes on without the big screen")

// There is no Bluetooth here, but this is where macOS stops programs that did not declare its use.
run("/usr/bin/pkill", ["-x", "heartdeck"])
wait(2)
try! #"{"source":{"kind":"bluetooth","id":"none","name":"Smoke test"}}"#
    .write(toFile: config + "/settings.json", atomically: true, encoding: .utf8)
run("/usr/bin/open", ["-n", appPath, "--env", "HEARTDECK_CONFIG_DIR=\(config)"])
wait(10)
check(run("/bin/sh", ["-c", "curl -sf http://127.0.0.1:47800/api/heart"]) == 0, "the app keeps running when it uses Bluetooth")

let log = (try? String(contentsOfFile: config + "/heartdeck.log", encoding: .utf8)) ?? ""
print(log)
check(!log.isEmpty && !log.contains("sound is blocked") && !log.contains("ERROR"), "the heartbeat sound is allowed and the pages have no errors")
run("/usr/bin/pkill", ["-x", "heartdeck"])
exit(failures == 0 ? 0 : 1)
