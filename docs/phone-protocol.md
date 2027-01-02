# How a phone sends the heart rate

The apps in `mobile` use this, and any other app may use it too. The computer side is `bridge.rs` and `phone.rs`, a small computer for trying it out is `cargo run -p heartdeck-core --example computer -- 47820 abcdefghjkmn`.

The QR code under *Find a sensor → Through a phone or a watch* holds a link like `http://192.168.1.20:47820/abcdefghjkmn/`. Open a WebSocket at that address with `bridge` at the end. It answers only inside the local network, only with the right key, and a page from another site is refused.

Every message is one JSON object, at most 1024 bytes. The first one has to be:

```json
{ "type": "hello", "id": "3f1c9a54-5d2e-4a87-9a55-0f6f6f1f7a11", "name": "My phone" }
```

`id` is made once by the app: 8 to 64 letters, digits and dashes. HeartDeck remembers the phone by it. After that the phone sends:

| Message | When |
| --- | --- |
| `{"type":"heart","bpm":88,"contact":true,"rr_ms":[680],"battery":64}` | With every packet of the sensor, about once a second. `contact` and `battery` may be `null` |
| `{"type":"use"}` | Once, right after a person has scanned the code or pressed a button: HeartDeck switches to this phone |
| `{"type":"here"}` | When there is no heart rate to send, at least every 10 seconds |

The computer says `{"type":"state","used":true}` right away, at every change and every 3 seconds. `used` tells whether HeartDeck shows this phone or another sensor. If nothing comes for 10 seconds, connect again. The computer forgets a phone that is silent for 15 seconds, and talks to at most 8 at a time.

The connection is not encrypted.
