// Temporary: many pages at once, each doing one thing ten times a second. Which one keeps memory?
import AppKit
import WebKit
setvbuf(stdout, nil, _IOLBF, 0)
let seconds = Double(CommandLine.arguments[1])!
let page = """
<!doctype html><style>
body{margin:0;font:14px -apple-system;background:#f5f5f7}
#n{font-size:80px;font-weight:700;font-variant-numeric:tabular-nums}
@keyframes k{20%{transform:scale(1.1)}} @keyframes o{20%{opacity:.5}}
.a{width:40px;height:40px;background:red;animation:k var(--beat,1s) ease-out infinite}
</style><div id=box><div id=a></div><strong id=n>80</strong><span id=h hidden></span></div>
<script>let i=0;const n=document.getElementById('n'),box=document.getElementById('box'),a=document.getElementById('a'),h=document.getElementById('h');const v=()=>60+(i++%40);
"""
let every = "setInterval(()=>{%},100)</script>"
func ticking(_ body: String) -> String { page + every.replacingOccurrences(of: "%", with: body) }
let modes: [(String, String, String?)] = [
  ("nothing", ticking("v()"), nil),
  ("text", ticking("n.textContent=v()"), nil),
  ("text-data", ticking("n.firstChild.data=v()"), nil),
  ("text-plain-font", ticking("n.textContent=v()").replacingOccurrences(of: ";font-variant-numeric:tabular-nums", with: ""), nil),
  ("text-hidden", ticking("h.textContent=v()"), nil),
  ("var", ticking("box.style.setProperty('--beat',60/v()+'s')"), nil),
  ("var-animated", ticking("a.className='a';box.style.setProperty('--beat',60/v()+'s')"), nil),
  ("color", ticking("n.style.color=`rgb(${v()},0,0)`"), nil),
  ("transform", ticking("n.style.transform=`translate(${v()}px)`"), nil),
  ("own-layer", ticking("n.textContent=v()").replacingOccurrences(of: "#n{", with: "#n{display:inline-block;will-change:transform;"), nil),
  ("canvas", ticking("window.c??=(()=>{const c=document.createElement('canvas');c.width=200;c.height=90;box.append(c);return c.getContext('2d')})();c.font='700 80px -apple-system';c.clearRect(0,0,200,90);c.fillText(v(),0,80)"), nil),
  ("eval", page + "</script>", "v()"),
  ("eval-text", page + "</script>", "n.textContent=v()"),
]
let app = NSApplication.shared
app.setActivationPolicy(.regular)
var views: [WKWebView] = [], windows: [NSWindow] = []
let screen = NSScreen.main!.frame
print("screen", screen)
for (i, mode) in modes.enumerated() {
  let config = WKWebViewConfiguration()
  config.processPool = WKProcessPool()
  config.websiteDataStore = .nonPersistent()
  config.preferences.inactiveSchedulingPolicy = .none
  let size = NSSize(width: screen.width / 5, height: screen.height / 4)
  let window = NSWindow(contentRect: NSRect(x: Double(i % 5) * size.width, y: Double(i / 5) * size.height, width: size.width, height: size.height - 30), styleMask: [.titled], backing: .buffered, defer: false)
  let view = WKWebView(frame: .zero, configuration: config)
  window.contentView = view
  window.makeKeyAndOrderFront(nil)
  view.loadHTMLString(mode.1, baseURL: nil)
  views.append(view); windows.append(window)
  if let script = mode.2 {
    var k = 0
    Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { _ in k += 1; view.evaluateJavaScript("\(script);/*\(k)*/0") }
  }
}
app.activate(ignoringOtherApps: true)
func pid(_ v: WKWebView) -> Int { (v.value(forKey: "_webProcessIdentifier") as? Int) ?? 0 }
func footprint(_ pid: Int) -> Double {
  let task = Process(), pipe = Pipe()
  task.executableURL = URL(fileURLWithPath: "/usr/bin/sudo"); task.arguments = ["footprint", "-f", "bytes", "\(pid)"]
  task.standardOutput = pipe; task.standardError = FileHandle.nullDevice
  try? task.run()
  let text = String(data: pipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
  guard let r = text.range(of: "Footprint: *[0-9]+", options: .regularExpression) else { return -1 }
  return Double(text[r].split(separator: " ").last!)! / 1048576
}
let begun = Date()
func report() {
  let elapsed = Int(Date().timeIntervalSince(begun))
  let ids = views.map(pid), names = modes.map(\.0)
  DispatchQueue.global().async {
    let row = zip(names, ids).map { "\($0) \(String(format: "%.1f", footprint($1)))" }.joined(separator: ", ")
    print("t=\(elapsed) \(row)")
    if Double(elapsed) >= seconds { exit(0) }
  }
  for (i, v) in views.enumerated() { v.evaluateJavaScript("i+' '+document.visibilityState") { r, e in if elapsed > Int(seconds) - 70 { print("ticks", modes[i].0, r ?? "\(String(describing: e))") } } }
}
Timer.scheduledTimer(withTimeInterval: 60, repeats: true) { _ in report() }
Timer.scheduledTimer(withTimeInterval: 5, repeats: false) { _ in report() }
app.run()
