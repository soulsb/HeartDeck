<p align="center"><a href="https://github.com/soulsb/HeartDeck/releases/latest"><img src="docs/images/banner-en.webp" alt="HeartDeck: your heart rate in the game and on the stream" width="100%"></a></p>

<p align="center">
  <a href="https://github.com/soulsb/HeartDeck/releases/latest"><img src="docs/images/download-windows-en.png" alt="Download for Windows" height="52"></a>
  &nbsp;
  <a href="https://github.com/soulsb/HeartDeck/releases/latest"><img src="docs/images/download-mac-en.png" alt="Download for Mac" height="52"></a>
</p>

<p align="center"><b>English</b> · <a href="README.ru.md">Русский</a></p>

Your hands are shaking in a 1v3, and nobody can see it. HeartDeck shows your heart rate right above the game, and your viewers see it on the stream.

**Free. No account. No cloud.** Put on a sensor, press one button, play.

![Four styles: beating heart, minimal, cardiogram and neon bar](docs/images/themes.png)

## What it does

| | |
| --- | --- |
| ❤️ **Above any game** | Pick a corner and a size. Clicks go through to the game |
| 🎥 **On your stream** | One link for OBS and your viewers see your pulse |
| 🎨 **In your style** | Four styles, any colors, or [make your own](docs/themes.md) |
| 🔥 **When it gets hot** | A flash at a high heart rate and a heartbeat sound in your rhythm |
| 🏆 **Challenge** | "Keep it below 110": a timer, a score and a penalty your viewers can see |
| 🕹️ **Right now** | _In the next version._ The game you are playing on one page: heart rate, chart, level and attempts |
| 📈 **After the match** | A chart of every session: where you were calm and where you were on fire. Separate for each game, with a picture ready to post |
| 🎯 **Kills and deaths** | Marked on the chart in CS2, Dota 2 and League of Legends |
| 🟦 **Geometry Dash** | _In the next version._ At which percent of a level your heart beats the fastest, with [our mod for Geode](mods/geometry-dash/README.md) |
| 🧱 **Roblox** | _In the next version._ Every experience has a heart rate of its own |
| ⌚ **With your sensor** | Chest straps, armbands and watches with Bluetooth |
| 🛜 **Through your phone** | _In the next version._ The phone catches the sensor and sends your heart rate to the computer, also with the screen off. [Android, iPhone, Apple Watch](docs/phone.md) |
| 📱 **On your phone** | _In the next version._ A second screen next to your monitor: point the camera at a code, nothing to install |
| 🏃 **At a workout** | _In the next version._ Your heart rate and the color of its zone on the whole screen. An interval timer signals when you leave the zone and measures how fast you recover |
| 👥 **With friends** | _In the next version._ Up to six sensors at once, each with a name, a color and a history of its own |
| 👟 **On a treadmill** | _In the next version._ Your phone becomes a running track: pace, kilometers and heart rate. A treadmill with Bluetooth is read by itself, for any other you add the distance after the run |
| 🚴 **For Strava and Garmin** | _In the next version._ Save a workout as a file and upload it yourself |
| 🔒 **Only yours** | Your heart rate stays on your computer unless you turn on the phone screen or the VRChat avatar |

<table>
  <tr>
    <td><img src="docs/images/game-en.png" alt="Choosing a style, a color and a size"></td>
    <td><img src="docs/images/history-en.png" alt="A heart rate chart of one session"></td>
  </tr>
  <tr>
    <td align="center">Pick a look in seconds</td>
    <td align="center">See how the match really went</td>
  </tr>
</table>

<sub>The pictures show example data.</sub>

## Start in a minute

1. **[Download HeartDeck](https://github.com/soulsb/HeartDeck/releases/latest)** and install it.
2. **Put on your sensor** and press **Find a sensor**. No sensor at hand? Press **Try without a sensor**.
3. **Pick a corner** of the screen and start your game.

Streaming? Open **Stream**, copy the link and add it to OBS as a **Browser** source.

<details>
<summary><b>The system shows a warning when I install it</b></summary>

HeartDeck is free and has no paid signature, so the system asks once if you trust it.

- **Windows 10 and 11.** In the blue window press **More info**, then **Run anyway**.
- **macOS 13.3 or later.** Drag HeartDeck to Applications and open it. Then go to **System Settings → Privacy & Security**, scroll down, press **Open Anyway** and confirm. Allow Bluetooth when macOS asks.

To be sure that a file was not changed on the way, compare its checksum with `SHA256SUMS.txt` from the release.
</details>

<details>
<summary><b>The download page is empty</b></summary>

The first release is still being prepared. Until then test builds are attached to every [workflow run](https://github.com/soulsb/HeartDeck/actions/workflows/build.yml), but you have to be signed in to GitHub to download them.
</details>

<details>
<summary><b>I can't see my heart rate in the game</b></summary>

Choose *borderless* or *windowed* mode in the graphics settings of the game. In regular full screen nothing can be shown above it. OBS works in any mode.
</details>

<details>
<summary><b>How do I see my heart rate on my phone?</b></summary>

Connect the phone to the same Wi-Fi as the computer. In HeartDeck open **Big screen**, turn on **On your phone** and point the camera at the code. If the system asks about network access, allow it.

The link opens only your heart rate, the run, the workout timer and the names you gave to your friends’ sensors, and only in your local network. It has a secret key in it, so do not show the code on a stream. **New link** disconnects everybody who has the old one. The connection is not encrypted, so better leave this off in a Wi-Fi network that is not yours.

On an iPhone you can get rid of the browser bars: **Share → Add to Home Screen**.
</details>

<details>
<summary><b>How do I show a friend’s heart rate next to mine?</b></summary>

Connect your own sensor, then press **Add a sensor or a treadmill** and **Add a friend** next to theirs. The name, the color and the age for the zones are on the page of that sensor (the **i** button). Everybody is on the "Now" page and on the big screen; the game and OBS show only your heart rate.
</details>

<details>
<summary><b>How do I connect a treadmill?</b></summary>

Switch the treadmill on and close Zwift and similar apps: most treadmills talk to one device at a time. In HeartDeck press **Add a sensor or a treadmill** and **Connect** next to it. The run begins by itself when the belt moves. HeartDeck only reads the speed, the distance and the incline, it never controls the treadmill.

The treadmill has to support the standard Bluetooth fitness service (FTMS). Those that work with Zwift or Kinomap usually do, those with Bluetooth only for music do not. For them open the run in **History** and press **Add a distance**. To look at it without a treadmill, turn on the demo and choose "Run".
</details>

<details>
<summary><b>My sensor is not found</b></summary>

Put it on, because many sensors wake up only on the body. Disconnect it from your phone or watch: most sensors talk to one device at a time. On a watch, turn on heart rate broadcasting first. In the next version a [phone can catch the sensor](docs/phone.md) when the computer is too far away, and sensors that only have ANT+ work with a [USB receiver](docs/ant.md).
</details>

<details>
<summary><b>Which sensors work?</b></summary>

Any with the standard Bluetooth Heart Rate Service should. For Apple Watch, Garmin, Samsung and Pixel see [Watches](docs/phone.md#other-watches). None has been confirmed on this list yet, so [tell us about yours](https://github.com/soulsb/HeartDeck/issues/new/choose), whether it works or not.
</details>

<details>
<summary><b>What goes to the internet?</b></summary>

Only one question a day to GitHub: is there a new version? You can turn it off in the settings. HeartDeck has no server, and the page for OBS opens only on your computer. The big screen for a phone is off by default. While it is on, your heart rate can be opened by a link with a key inside your local network, and does not go to the internet.

If you turn on "VRChat avatar", HeartDeck passes your heart rate to VRChat on the same computer, and VRChat shows it to other players. It is off by default.

If you turn on "Roblox: every experience on its own", HeartDeck asks Roblox what an experience is called, once for each. Only its number is sent, never your heart rate. It is off by default.
</details>

<details>
<summary><b>How does HeartDeck know about kills? Is it a cheat?</b></summary>

It does not read the memory of games or change them. CS2 and Dota 2 send their events themselves through an official feature of Valve, League of Legends gives them on an official page of Riot on your computer. CS2 and Dota 2 need a small file in the folder of the game: HeartDeck adds it only if you turn this on in the settings, and deletes it when you turn it off. Dota 2 also needs the launch option `-gamestateintegration` in Steam.

In Geometry Dash a [separate mod for Geode](mods/geometry-dash/README.md) does it, and you install it yourself. In Roblox there are no mods and no marks: HeartDeck only reads the log that Roblox keeps on your computer, to know which experience you are in.
</details>

## Hotkeys

`Ctrl + Alt + H` moves your heart rate around, `Ctrl + Alt + J` hides and shows it. On a Mac these are `⌃ ⌥ H` and `⌃ ⌥ J`. They can be changed in the settings, where you can also add keys for the challenge and for marking a tilt.

## Join in

[Report a problem or share a theme](https://github.com/soulsb/HeartDeck/issues/new/choose), build a bot on the [local API](docs/local-api.md), or [help with the code](CONTRIBUTING.md). If you like HeartDeck, give it a ⭐ so that other players find it.

<sub>HeartDeck is not a medical device. Do not use it to make decisions about your health. [MIT license](LICENSE), the font is [Exo 2](ui/overlay/font-license.txt).</sub>
