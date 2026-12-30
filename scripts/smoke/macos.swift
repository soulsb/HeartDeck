// Checks the packaged app on a real macOS desktop: a green window stands in for the game,
// the overlay is started above it, and the screen itself is inspected.
// Usage: swift macos.swift /Applications/HeartDeck.app
import AppKit

let overlay = CGRect(x: 200, y: 200, width: 300, height: 120)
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
    RunLoop.main.run(until: Date(timeIntervalSinceNow: seconds))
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

func inspect(_ name: String) {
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
    check(Double(green) > 0.4 * Double(total), "\(name): the background is transparent")
    check(white > 50 && red > 50, "\(name): the number and the heart are drawn above the game")
}

let app = NSApplication.shared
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
{"source":{"kind":"simulator","scenario":"rest"},
 "overlay":{"visible":true,"position":[\(200 * scale),\(200 * scale)],"size":[300,120]}}
""".write(toFile: config + "/settings.json", atomically: true, encoding: .utf8)
run("/usr/bin/open", ["-n", appPath, "--env", "HEARTDECK_CONFIG_DIR=\(config)"])
wait(10)
check(!NSWorkspace.shared.runningApplications.filter { $0.bundleIdentifier == "io.github.soulsb.heartdeck" }.isEmpty, "the app is running")

// The settings window of HeartDeck may be on top now; bring the game back.
app.activate(ignoringOtherApps: true)
window.makeKeyAndOrderFront(nil)
wait(2)
inspect("window")

let center = CGPoint(x: overlay.midX, y: overlay.midY)
for type in [CGEventType.leftMouseDown, .leftMouseUp] {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: center, mouseButton: .left)?.post(tap: .cghidEventTap)
    wait(0.3)
}
wait(1)
check(clicks > 0, "a click on the overlay reaches the game")

check(run("/bin/sh", ["-c", "curl -sf http://127.0.0.1:47800/api/heart | tee /dev/stderr | grep -q '\"bpm\":[1-9]'"]) == 0, "the local link gives the heart rate")

window.toggleFullScreen(nil)
wait(5)
check(window.styleMask.contains(.fullScreen), "the game is in its own full screen space")
inspect("fullscreen")

run("/usr/bin/pkill", ["-x", "heartdeck"])
exit(failures == 0 ? 0 : 1)
