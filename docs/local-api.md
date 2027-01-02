# Local API

HeartDeck shares the current heart rate with other programs on the same computer. No account or key is needed, and none of this is available from the network.

The default address is `http://127.0.0.1:47800/`. If the port was taken on the first start, the next free one up to 47819 is used and kept; the exact link is shown in the app.

| Path | What it is |
| --- | --- |
| `/` | Transparent page for an OBS Browser source |
| `/ws` | WebSocket: the current state right after connecting, then every change |
| `/gsi` | Takes events from CS2 and Dota 2, with a key that only their files have |
| `/geometry-dash` | Takes events from the mod for Geometry Dash, with a key, see below |
| `/api/heart` | The current state as one JSON object |

## Message

Both `/ws` and `/api/heart` give the same object:

```json
{
  "type": "heart",
  "version": 1,
  "status": "connected",
  "source": "bluetooth",
  "device": "Polar H10 A1B2C3",
  "bpm": 72,
  "zone": 1,
  "percent": 39,
  "rr_ms": [833],
  "contact": true,
  "battery": 85,
  "updated_at": 1798654321000
}
```

| Field | Meaning |
| --- | --- |
| `type` | Always `heart`. Skip messages with other types: they may be added later |
| `version` | Grows only when a change breaks existing readers. New fields do not change it |
| `status` | See below |
| `source` | `bluetooth`, `ant` (a USB receiver), `phone` (the HeartDeck app on a phone), `simulator` or `null` |
| `device` | Sensor name or `null` |
| `bpm` | Heart rate, or `null` when there is no current value. An old number is never repeated |
| `zone` | Effort zone from 1 to 5 by the maximum heart rate in the settings, or `null` together with `bpm` |
| `percent` | Heart rate as a percentage of that maximum, or `null` together with `bpm` |
| `rr_ms` | Time between beats from the latest packet, in milliseconds. Empty if the sensor does not send it |
| `contact` | Whether the sensor feels skin, or `null` if it does not know |
| `battery` | Percent or `null` |
| `updated_at` | Unix time in milliseconds of the last change |

`status` is one of `idle`, `searching`, `connecting`, `connected`, `no_contact`, `reconnecting`, `not_found`, `bluetooth_off`, `no_adapter`, `no_permission`, `unsupported`, `no_receiver`, `receiver_blocked`. `bpm` is a number only while it is `connected`.

A program that reads slowly gets the latest state, not every state in between.

`/ws?look=1` also sends `look` messages with the theme and colors chosen for OBS, and `show` messages with alerts, the sound and the challenge. They are for the OBS page itself and can change at any time.

## Example

```python
# pip install websockets
import asyncio, json, websockets

async def main():
    async with websockets.connect("ws://127.0.0.1:47800/ws") as ws:
        async for message in ws:
            print(json.loads(message)["bpm"])

asyncio.run(main())
```

## Events from Geometry Dash

The [mod](../mods/geometry-dash) reads the port and the key from `geometry-dash.json` in the settings folder of HeartDeck and sends `POST /geometry-dash`:

```json
{ "geometry_dash": { "key": "…", "events": [
  { "event": "death", "id": 128, "name": "Example", "attempt": 12, "percent": 43.5 }
] } }
```

`event` is `start`, `move` (about once a second), `death` or `complete`. `attempt` is 0 in practice, `percent` is `null` in platformer levels. The answer is `200` also when the key is wrong, and the events are then ignored.

## The screen for a phone

*Big screen → On your phone* starts a second, separate server that the local network can reach, on the first free port from 47820 to 47839. It is off by default. It has one page and the feed for that page, both under a secret key: `http://192.168.1.20:47820/<key>/`. Everything else gets `404`, also `/api/heart` and `/ws` without the key. The feed has only the status, the heart rate, the zone, the percentage and the language, and may change at any time. The connection is not encrypted.

Under the same key phones can also send a heart rate: [docs/phone-protocol.md](phone-protocol.md).

## Who can read it

Any program running on this computer can. Web pages cannot: requests and WebSocket connections with a foreign `Origin`, `Host` or `Sec-Fetch-Site` get `403`. Because of that, a browser script on another site or on another local port has to go through its own local program.
