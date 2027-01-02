# Contributing

Thank you! You can write in English or Russian.

**A sensor worked or did not work.** That is the most useful thing to report: open an issue with the "Sensor" form.

**A problem.** Use the "Problem" form and attach the log: *Settings → Save the error log*. It has no heart rate and no sensor name in it.

**A theme.** [docs/themes.md](docs/themes.md) explains the format. Try it above a dark and a light picture, at three digits, and with the demo's lost connection. Then open an issue with the "Theme" form, or a pull request that adds a folder to `themes/`.

**Code.** For anything larger than a fix, open an issue first so that no work is lost.

- `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` must pass. The checks in GitHub Actions also start the installed app on real Windows and macOS desktops.
- Texts live in `ui/i18n.js`. Every text needs both languages.
- The heart rate stays on the user's computer. The only exceptions are other services the user switches on one by one (VRChat, Discord, Twitch); they are off by default. For Roblox, also off by default, the number of an experience is sent to ask for its name. The screen for a phone, also off by default, shows it inside the local network to those who have the link, with the run, the workout timer and the names the user gave to the sensors of friends. Nothing else may be sent to the internet.
- Never write the heart rate or the name of a sensor into the log.
- Do not copy code from projects with other licenses, such as the GPL or PolyForm ones.

Everything you contribute is published under the [MIT license](LICENSE).

## Building it yourself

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
| `mods/geometry-dash` | The mod for Geometry Dash, in C++ |
| `themes` | Built-in themes and the template for new ones |
| `scripts/smoke` | Checks of the installed app on a real desktop, run by GitHub Actions |

Set `HEARTDECK_CONFIG_DIR` to use a separate settings folder. Start with `--big` to open the big screen at once, also when HeartDeck is already running.

Discord and Twitch need the number of a registered application. It goes into `APPLICATION` in `discord.rs` and `twitch.rs`; until then their switches are hidden. To try your own, set `HEARTDECK_DISCORD_ID` or `HEARTDECK_TWITCH_ID`.

A recorded session is a text file in the `sessions` folder of the settings. Its format is described in `session.rs`.

## How much it takes

One hour with the overlay shown and the settings window closed, all web view processes included, measured by [scripts/measure.py](scripts/measure.py) on GitHub's virtual machines (4 cores, no graphics card):

| | Memory, average | Highest | Processor, average |
| --- | --- | --- | --- |
| Windows Server 2025 | 80 MB | 141 MB | 0.1% (0.3% of one core) |
| macOS 26, Intel | 75 MB | 99 MB | 1.4% (5.4% of one core) |

An ordinary computer with a graphics card will show other numbers.

## Making a release

A pull request with new features also sets a new version in `Cargo.toml`, so that its builds can be told apart from the published one.

1. Check that the version in `Cargo.toml` is a new one (after a change, `cargo check` updates `Cargo.lock`), describe what is new in `docs/release-notes.md`, and merge that.
2. In GitHub open **Actions → release** and press **Run workflow**. It tests and builds everything and makes a **draft** release with the installers. Nobody sees it yet.
3. Try the installers and press **Publish**. That also creates the tag, and installed copies tell their users about the new version.
