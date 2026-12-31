# Making a theme

A theme is a folder with three files. There is no build step and no JavaScript.

```
my-theme/
  theme.json   name, author and proportions
  theme.html   what is shown
  theme.css    how it looks
```

1. In HeartDeck open **In-game overlay** or **OBS** and press **Create your own theme**. A working template appears in the themes folder and opens.
2. Edit the files in any text editor.
3. Press **Refresh themes**. The preview, the overlay and OBS show the new version at once.

To install somebody's theme, put its folder into the themes folder (the **Themes folder** button) and press **Refresh themes**. If a theme cannot be read, the list marks it with ⚠ and says why, and the default theme is shown instead.

The built-in themes in [`themes/`](../themes) use the same format, so they are good examples.

## theme.json

```json
{
  "api": 1,
  "name": { "en": "My theme", "ru": "Моя тема" },
  "description": "One line for the settings",
  "author": "You",
  "box": [4, 1.6]
}
```

- `api` is the version of this format, now `1`.
- `name` and `description` are a string, or an object with a string per language.
- `box` is the width and height the theme needs, in `em`. HeartDeck picks the font size so that this box fills the window. Use `em` for all sizes and the theme will look the same at any size. Leave room for a three-digit heart rate.

## theme.html

Put `data-bind` on an element to fill it:

| Value | Shows |
| --- | --- |
| `bpm` | Heart rate, or `––` when there is none |
| `zone` | Effort zone, 1 to 5 |
| `battery` | Sensor battery, percent |
| `device` | Sensor name |
| `ecg` | On a `<canvas>`: a running cardiogram drawn in the canvas `color`. It is a drawing in time with the pulse, not a medical signal |

`data-beat` on an element restarts its CSS animations on every heartbeat.

Allowed elements: common text and block elements, lists, `img`, `canvas` and basic SVG shapes, gradients and filters. Others are dropped together with their content. `style` and `on…` attributes are dropped too; use classes and `theme.css`. Pictures must be inside the theme as `data:image/…` addresses or as SVG.

## theme.css

The root of a theme is `:host`. HeartDeck sets on it:

| | |
| --- | --- |
| `data-live` | Present while there is a heart rate |
| `data-zone` | `1` to `5`, or empty |
| `data-status` | `connected`, `no_contact`, `reconnecting` and [others](local-api.md#message) |
| `--color`, `--text` | Main color and number color from the settings |
| `--font` | Font from the settings. Applied for you |
| `--outline` | Ready `text-shadow` that keeps text readable above any picture |
| `--bpm` | Heart rate, `0` when there is none |
| `--percent` | Share of the maximum heart rate, `0` to `1` and a little more |
| `--beat` | Time of one beat, for example `0.8s` |

```css
.bpm { color: var(--text); text-shadow: var(--outline); }
:host([data-zone="5"]) .bpm { color: #ff2850; }
:host(:not([data-live])) .bpm { opacity: 0.5; }
```

Size and opacity from the settings are applied to the whole theme for you.

## What a theme cannot do

A theme cannot run code, open the network or read files, so it is safe to try one from a stranger. `@import`, `@font-face` with a file and addresses in `url(…)` other than `data:image` do not work. A theme can use any font that is installed on the computer.

Check a theme above both a dark and a light picture: the buttons under the preview do that. The simulator on the **Sensor** tab shows all zones and a lost connection without a sensor.
