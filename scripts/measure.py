"""Measures memory and processor use of the installed app the way it runs during a game:
the overlay is shown, the settings window is closed. The simulator stands in for the sensor.

    python measure.py <program> [minutes] [overlay|hidden|idle|open|neon]

"hidden" is the same without the overlay, "idle" has no source, "open" has the settings window
open, "neon" has the theme with the most work: if memory grows, the difference between them
tells where. Needs psutil. The web views are separate processes, so they are counted too.
On macOS they are not children of the app, but the system knows who is responsible.
"""

import ctypes, json, os, platform, re, subprocess, sys, tempfile, time

import psutil

program, minutes = sys.argv[1], float(sys.argv[2]) if len(sys.argv) > 2 else 60
variant = sys.argv[3] if len(sys.argv) > 3 else "overlay"


def webkit():
    if platform.system() != "Darwin":
        return []
    responsible = ctypes.CDLL(None).responsibility_get_pid_responsible_for_pid
    # Not always the app itself: a program started from a terminal answers with the terminal.
    ours = responsible(app.pid)
    found = [p for p in psutil.process_iter(["name"]) if "com.apple.WebKit" in (p.info["name"] or "")]
    return [p for p in found if responsible(p.pid) in (ours, app.pid)]


config = tempfile.mkdtemp()
with open(os.path.join(config, "settings.json"), "w") as file:
    source = None if variant == "idle" else {"kind": "simulator", "scenario": "rest"}
    looks = {"overlay": {"theme": "neon" if variant == "neon" else "heart"}}
    json.dump({"source": source, "onboarded": True, "overlay": {"visible": variant != "hidden"}, "looks": looks}, file)
# On macOS only the administrator sees the memory of others, but the app itself runs as usual.
owner = os.environ.get("SUDO_USER")
if owner:
    subprocess.run(["chown", "-R", owner, config], check=True)
app = subprocess.Popen([program, *([] if variant == "open" else ["--hidden"])], env={**os.environ, "HEARTDECK_CONFIG_DIR": config}, user=owner)
time.sleep(60)  # the start itself is not interesting


def processes():
    main = psutil.Process(app.pid)
    return [main, *main.children(recursive=True), *webkit()]


def processor():
    return sum(sum(p.cpu_times()[:2]) for p in processes())


def megabytes(process):
    if platform.system() != "Darwin":
        return process.memory_full_info().uss / 1024 / 1024
    # The number of Activity Monitor. psutil sees almost nothing of the WebKit processes.
    report = subprocess.run(["footprint", str(process.pid)], capture_output=True, text=True).stdout
    value, unit = re.search(r"Footprint:\s*([\d.]+)\s*([KMG])B", report).groups()
    return float(value) * {"K": 1 / 1024, "M": 1, "G": 1024}[unit]


def memory():
    return {f"{p.pid} {p.name()}": megabytes(p) for p in processes()}


print(f"{platform.platform()}, {psutil.cpu_count()} logical cores, {minutes:g} min, {variant}", flush=True)
if platform.system() == "Darwin":
    names = [p.name() for p in webkit()]
    print("web view processes:", names, flush=True)
    # The settings window and the overlay. Without them the result would be nonsense.
    if sum("WebContent" in name for name in names) != 2:
        everything = [(p.pid, p.name()) for p in psutil.process_iter() if "WebKit" in p.name()]
        app.terminate()
        sys.exit(f"expected two pages; the app is {app.pid}, all WebKit processes: {everything}")


def pages():
    """What the memory of the pages consists of. Two reports together show what has grown."""
    for p in webkit():
        if "WebContent" in p.name():
            report = subprocess.run(["footprint", str(p.pid)], capture_output=True, text=True).stdout
            print("\n".join(report.splitlines()[:25]), flush=True)


pages()
started, used, samples = time.time(), processor(), []
while time.time() - started < minutes * 60:
    parts = memory()
    samples.append(sum(parts.values()))
    if len(samples) % 10 == 1:
        listed = ", ".join(f"{name.replace('com.apple.WebKit.', '')} {size:.1f}" for name, size in parts.items())
        print(f"{(time.time() - started) / 60:5.1f} min  {samples[-1]:6.1f} MB  ({listed})", flush=True)
    time.sleep(30)
elapsed = time.time() - started
share = (processor() - used) / elapsed * 100
print(f"RESULT memory: average {sum(samples) / len(samples):.0f} MB, first {samples[0]:.0f}, last {samples[-1]:.0f}, highest {max(samples):.0f}")
print(f"RESULT processor: {share:.2f}% of one core, {share / psutil.cpu_count():.2f}% of the whole processor")
pages()
app.terminate()
