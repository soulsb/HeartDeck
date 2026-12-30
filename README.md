# HeartDeck

**English** · [Русский](README.ru.md)

Heart rate above your game and on your stream. Free, open source, for Windows and macOS. No account and no cloud: your heart rate stays on your computer.

![The four built-in themes: beating heart, minimal, cardiogram and neon bar](docs/images/themes.png)

- **Any standard Bluetooth sensor**: chest straps, armbands and watches with the Heart Rate Service. If the signal is lost, HeartDeck reconnects by itself and never shows an old number as current.
- **Overlay above the game** that lets clicks through. One hotkey to move it, another to hide it.
- **OBS**: one link for a Browser source, with its own theme.
- **Themes**: four built-in ones, colors, fonts and size, or [make your own](docs/themes.md) with HTML and CSS.
- **Statistics**: minimum, average, maximum, chart and time in five zones for every session, export to CSV.
- **[Local API](docs/local-api.md)** for your own bots and scripts.
- **Simulator**, so you can set everything up without a sensor.

| Overlay settings | Statistics |
| --- | --- |
| ![Overlay tab with a preview of the theme](docs/images/overlay-en.png) | ![Statistics tab with a heart rate chart](docs/images/stats-en.png) |

*The pictures show example data.*

## Install

Download the installer from the [releases page](https://github.com/soulsb/HeartDeck/releases). If there is no release yet, test builds are attached to every [workflow run](https://github.com/soulsb/HeartDeck/actions/workflows/build.yml) (you have to be signed in to GitHub).

The installers are not signed, because a signature costs money every year. That is why the system warns you once:

**Windows 10 and 11.** Open the `.exe`. In the blue "Windows protected your PC" window press **More info**, then **Run anyway**.

**macOS 13.3 or later.** Open the `.dmg` and drag HeartDeck to Applications. Open it; macOS says that it cannot check the app. Go to **System Settings → Privacy & Security**, scroll down, press **Open Anyway** next to HeartDeck and confirm. Then allow Bluetooth when macOS asks.

To be sure that a file was not changed on the way, compare its checksum with `SHA256SUMS.txt` from the release.

## First steps

The program leads you through three steps: the sensor, the overlay and OBS.

1. Put the sensor on, because many wake up only on the body, and disconnect it from your phone or watch: most sensors talk to one device at a time.
2. Press `Ctrl + Alt + H` (`⌃ ⌥ H` on macOS), drag the overlay, press it again. `Ctrl + Alt + J` hides and shows it.
3. For a stream, copy the link into an OBS **Browser** source, 400 × 160.

**The overlay is not visible in the game?** Choose *borderless* or *windowed* mode in the graphics settings of the game. In exclusive full screen the game owns the whole picture and nothing can be drawn above it. OBS works in any mode.

## Tested sensors

Any sensor with the standard Bluetooth Heart Rate Service should work. None has been confirmed on this list yet. [Tell us about yours](https://github.com/soulsb/HeartDeck/issues/new/choose), whether it works or not.

Sensors that only have ANT+ do not work yet. Some watches send their heart rate only after "heart rate broadcast" is turned on in the settings of the watch.

## Privacy

HeartDeck has no server. The sensor, settings and history stay on your computer, and the page for OBS opens only on it. The only request to the internet asks GitHub once a day whether there is a new version. You can turn it off in the settings.

## How much it takes

One hour with the overlay shown and the settings window closed, all web view processes included, measured by [scripts/measure.py](scripts/measure.py) on GitHub's virtual machines (4 cores, no graphics card):

| | Memory, average | Highest | Processor, average |
| --- | --- | --- | --- |
| Windows Server 2025 | 80 MB | 141 MB | 0.1% (0.3% of one core) |
| macOS 26, Intel | 75 MB | 99 MB | 1.4% (5.4% of one core) |

An ordinary computer with a graphics card will show other numbers.

## HeartDeck is not a medical device

Do not use it to make decisions about your health.

## Help the project

[CONTRIBUTING.md](CONTRIBUTING.md) tells how to report a problem, share a theme or send code.

<details>
<summary>Development</summary>

You need [Rust](https://rustup.rs), Node.js and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```sh
npm ci
npm run tauri dev      # run
cargo test --workspace # tests
npm run tauri build    # installer
```

| Folder | Contents |
| --- | --- |
| `crates/heartdeck-core` | Sensors, simulator, state, sessions, settings, themes, local server. No windows, fully testable |
| `src-tauri` | The app itself: windows, tray, hotkeys, commands |
| `ui` | Main window, and `ui/overlay` shared by the overlay, OBS and the preview |
| `themes` | Built-in themes and the template for new ones |
| `scripts/smoke` | Checks of the installed app on a real desktop, run by GitHub Actions |

Set `HEARTDECK_CONFIG_DIR` to use a separate settings folder.

</details>

[MIT license](LICENSE)
