# HeartDeck

Open-source heart rate overlay for gamers and streamers. Windows and macOS. Everything stays on your computer: no account, no cloud. Early development, there is no release yet.

- Heart rate from any Bluetooth sensor with the standard Heart Rate Service, with automatic reconnection
- Transparent overlay above the game that lets clicks through. `Ctrl + Alt + H` lets you move and resize it
- Page for OBS and a [local API](docs/local-api.md) for other programs
- Simulator, so you can try everything without a sensor

The game has to run in borderless or windowed mode: Windows does not draw other windows above exclusive full screen.

Test builds are attached to every [workflow run](https://github.com/soulsb/HeartDeck/actions/workflows/build.yml). They are not signed yet, so Windows and macOS will warn you.

HeartDeck is not a medical device.

## Development

You need [Rust](https://rustup.rs), Node.js and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```sh
npm ci
npm run tauri dev      # run
cargo test --workspace # tests
npm run tauri build    # installer
```

| Folder | Contents |
| --- | --- |
| `crates/heartdeck-core` | Sensors, simulator, state, settings, local server. No windows, fully testable |
| `src-tauri` | The app itself: windows, hotkey, commands |
| `ui` | Main window, and `ui/overlay` shared by the overlay and OBS |
| `scripts/smoke` | Checks of the installed app on a real desktop, run by GitHub Actions |

Set `HEARTDECK_CONFIG_DIR` to use a separate settings folder.
