# Your heart rate through a phone or a watch

**English** · [Русский](phone.ru.md)

The sensor does not have to reach the computer. The HeartDeck app on your phone reads the sensor and sends your heart rate to the computer through your home Wi-Fi. This helps when the computer is in another room, has no Bluetooth, or when you wear an Apple Watch.

Your heart rate goes from the phone to the computer and nowhere else. No account and no internet needed.

## Install the app

| | |
| --- | --- |
| **Android** 10 or later | Open the [download page](https://github.com/soulsb/HeartDeck/releases/latest) on your phone and get `HeartDeck-Android.apk`. Android asks whether the browser may install apps: allow it |
| **iPhone** with iOS 17 or later | The app is ready but not in the App Store or TestFlight yet. The link will appear here |
| **Apple Watch** | Comes together with the app for iPhone |

## Connect

1. Connect the phone and the computer to the same Wi-Fi.
2. Open HeartDeck on the phone and press **Find a sensor**.
3. In HeartDeck on the computer press **Find a sensor → Through a phone or a watch**. A code appears.
4. On the phone press **Connect a computer** and point the camera at the code.

That's all. You can turn off the screen of the phone. Next time they find each other by themselves. The code opens your heart rate, so do not show it on a stream.

## What else the phone can do

- **Android:** your heart rate above games on the phone itself, and a widget for the home screen. Turn them on in the app.
- **iPhone:** your heart rate on the lock screen and in the Dynamic Island. An iPhone does not let apps show anything above other apps.

No computer is needed for this.

## Apple Watch

First connect the iPhone to the computer as described above. Then open HeartDeck on the watch, press **Start** and allow access to the heart rate. Keep the iPhone near you. While it measures, the watch believes that you work out: nothing is saved to Health, but the battery goes down faster than usual.

## Other watches

These need no phone. The computer sees them as an ordinary sensor.

- **Garmin.** Turn on heart rate broadcasting on the watch: settings → sensors → wrist heart rate → broadcast. Then press Find a sensor on the computer. The names differ between models. Older models only broadcast over ANT+ and need a [USB receiver](ant.md).
- **Samsung Galaxy Watch 4 or later, Pixel Watch.** Install `HeartDeck-WearOS.apk` from the [download page](https://github.com/soulsb/HeartDeck/releases/latest) on the watch. This is not easy yet: it takes the developer mode of the watch and the `adb` program on a computer. Once installed, open the app, press **Start**, and press **Find a sensor** on the computer. Pixel Watch 2 and later can also broadcast by themselves.

## If it does not work

**"Looking for the computer…"** Check that HeartDeck is running on the computer and that both use the same network. Guest Wi-Fi often keeps devices from seeing each other. If Windows or macOS asks about network access, allow it. On an iPhone look at Settings → Apps → HeartDeck → Local Network.

**The heart rate disappears when the screen is off.** Some Android phones save the battery this way. Open the battery settings of HeartDeck and choose "No restrictions". On Xiaomi, Redmi and POCO also allow "Autostart".

**The sensor is not found.** Put it on and disconnect it from other apps and from the computer: most sensors talk to one device at a time.
