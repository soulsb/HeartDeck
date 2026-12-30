"""Measures memory and processor use of the installed app the way it runs during a game:
the overlay is shown, the settings window is closed. The simulator stands in for the sensor.

    python measure.py <program> [minutes]

Needs psutil. The web views are separate processes, so they are counted too. On macOS they
do not belong to the app formally: every WebKit process that appears after the start is taken.
"""

import json, os, platform, re, subprocess, sys, tempfile, time

import psutil

program, minutes = sys.argv[1], float(sys.argv[2]) if len(sys.argv) > 2 else 60


def webkit():
    return {p.pid for p in psutil.process_iter(["name"]) if "com.apple.WebKit" in (p.info["name"] or "")}


config = tempfile.mkdtemp()
with open(os.path.join(config, "settings.json"), "w") as file:
    json.dump({"source": {"kind": "simulator", "scenario": "rest"}, "onboarded": True}, file)
# On macOS only the administrator sees the memory of others, but the app itself runs as usual.
owner = os.environ.get("SUDO_USER")
if owner:
    subprocess.run(["chown", "-R", owner, config], check=True)
before = webkit()
app = subprocess.Popen([program, "--hidden"], env={**os.environ, "HEARTDECK_CONFIG_DIR": config}, user=owner)
time.sleep(60)  # the start itself is not interesting


def processes():
    main = psutil.Process(app.pid)
    return [main, *main.children(recursive=True), *map(psutil.Process, webkit() - before)]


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
    return sum(map(megabytes, processes()))


for p in processes():
    print(f"{p.name():40} {megabytes(p):7.1f} MB")
print(f"{platform.platform()}, {psutil.cpu_count()} logical cores, {minutes:g} min", flush=True)
started, used, samples = time.time(), processor(), []
while time.time() - started < minutes * 60:
    samples.append(memory())
    if len(samples) % 10 == 1:
        print(f"{(time.time() - started) / 60:5.1f} min  {samples[-1]:6.1f} MB", flush=True)
    time.sleep(30)
elapsed = time.time() - started
share = (processor() - used) / elapsed * 100
print(f"RESULT memory: average {sum(samples) / len(samples):.0f} MB, first {samples[0]:.0f}, last {samples[-1]:.0f}, highest {max(samples):.0f}")
print(f"RESULT processor: {share:.2f}% of one core, {share / psutil.cpu_count():.2f}% of the whole processor")
app.terminate()
