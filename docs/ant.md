# ANT+ sensors

**English** · [Русский](ant.ru.md)

If your sensor or watch sends the heart rate only over ANT+, the computer needs an ANT+ USB receiver: Garmin, Suunto, CooSpo or any other that works with Zwift. If the sensor has Bluetooth too, you need no receiver.

1. Plug the receiver into USB, better close to you.
2. Close Zwift, Garmin Express and similar programs: only one program can use the receiver at a time.
3. Put on the sensor and press **Find a sensor** in HeartDeck. ANT+ sensors appear in the same list under their number, like "ANT+ 14491".

On a Mac nothing else is needed.

## The driver on Windows

If HeartDeck says that the receiver does not open, it needs the WinUSB driver. Windows already has it, you only have to choose it:

1. Download [Zadig](https://zadig.akeo.ie) and open it.
2. In the **Options** menu turn on **List All Devices**.
3. Choose the receiver in the list. Its name is like **ANT USB-m Stick** or **ANT USB2 Stick**. Check this twice: changing the driver of another device makes that device stop working.
4. To the right of the arrow choose **WinUSB** and press **Replace Driver**.
5. Pull the receiver out, plug it in again and press Find a sensor once more.

After this the receiver may disappear in programs that need its old driver. To bring it back, open Device Manager, uninstall the receiver together with its driver and plug it in again.
