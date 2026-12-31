# Contributing

Thank you! You can write in English or Russian.

**A sensor worked or did not work.** That is the most useful thing to report: open an issue with the "Sensor" form.

**A problem.** Use the "Problem" form and attach the log: *Settings → Save the error log*. It has no heart rate and no sensor name in it.

**A theme.** [docs/themes.md](docs/themes.md) explains the format. Try it above a dark and a light picture, at three digits, and with the simulator's lost connection. Then open an issue with the "Theme" form, or a pull request that adds a folder to `themes/`.

**Code.** For anything larger than a fix, open an issue first so that no work is lost.

- `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` must pass. The checks in GitHub Actions also start the installed app on real Windows and macOS desktops.
- Texts live in `ui/i18n.js`. Every text needs both languages.
- The heart rate stays on the user's computer. A change that sends anything to the internet will not be accepted.
- Never write the heart rate or the name of a sensor into the log.
- Do not copy code from projects with other licenses, such as the GPL or PolyForm ones.

Everything you contribute is published under the [MIT license](LICENSE).

## Making a release

1. Set the new version in `Cargo.toml` and update `Cargo.lock` with `cargo check`.
2. Merge that, then push a tag: `git tag v0.2.0 && git push origin v0.2.0`.
3. GitHub Actions tests and builds everything and makes a **draft** release with the installers. Nobody sees it yet.
4. Try the installers, edit the description and press **Publish**. After that installed copies tell their users about the new version.
