#!/usr/bin/env bash
# Starts the phone app in an emulator and checks that its heart rate reaches the computer.
set -euo pipefail
apks=$1
tools=$ANDROID_HOME/cmdline-tools/latest/bin
adb=$ANDROID_HOME/platform-tools/adb
image="system-images;android-35;google_apis;x86_64"
app=io.github.soulsb.heartdeck

# Both tools have to look for the phone in the same folder.
export ANDROID_AVD_HOME=$HOME/.android/avd
mkdir -p "$ANDROID_AVD_HOME"
(yes || true) 2> /dev/null | "$tools/sdkmanager" --install "$image" emulator | grep -v "%" || true
echo no | "$tools/avdmanager" create avd -n phone -k "$image" -d pixel_7 > /dev/null
"$ANDROID_HOME/emulator/emulator" -avd phone -no-window -no-audio -no-boot-anim -no-snapshot \
  -gpu swiftshader_indirect > emulator.log 2>&1 &
emulator=$!
# When it does not start, there is no reason to wait.
(while kill -0 $emulator 2> /dev/null; do sleep 2; done; echo "The emulator has stopped"; tail -40 emulator.log; kill $$) &
timeout 400 "$adb" wait-for-device shell 'while [ "$(getprop sys.boot_completed)" != 1 ]; do sleep 1; done' ||
  { tail -40 emulator.log; exit 1; }
"$adb" shell settings put global window_animation_scale 0
"$adb" shell cmd locale set-app-locales $app --locales ru-RU || true

target/debug/examples/computer 47820 abcdefghjkmn > computer.log 2>&1 &
picture() {
  "$adb" exec-out screencap -p > "$1.png"
  convert "$1.png" -resize 420x "$1.jpg"
  echo "PICTURE $1 $(base64 -w0 "$1.jpg")"
}
fail() {
  echo "FAILED: $1"
  cat computer.log
  "$adb" logcat -d -b crash | tail -40
  "$adb" logcat -d | grep -i heartdeck | tail -40 || true
  picture failed
  exit 1
}
# Waits until the computer has printed something like this.
expect() {
  for _ in $(seq 40); do
    tail -n "+$((${2:-0} + 1))" computer.log | grep -q "$1" && return
    sleep 1
  done
  fail "$1"
}

"$adb" install -r -g "$apks"/app/build/outputs/apk/debug/app-debug.apk
"$adb" shell cmd locale set-app-locales $app --locales ru-RU
"$adb" shell am start -W -n $app/.MainActivity
sleep 4
picture first
"$adb" shell pidof $app > /dev/null || fail "it stays open"

"$adb" shell appops set $app SYSTEM_ALERT_WINDOW allow
"$adb" shell am force-stop $app
# 10.0.2.2 is the computer for the emulator.
"$adb" shell am start -W -n $app/.MainActivity --ez demo true --ez window true \
  --es link http://10.0.2.2:47820/abcdefghjkmn/
expect "Connected bpm=Some"
grep -q "^phone " computer.log || fail "the phone has asked to be used"
sleep 3
picture paired
"$adb" shell dumpsys activity services $app | grep -q "isForeground=true" || fail "a foreground service"

echo "The screen is off and the phone sleeps"
"$adb" shell input keyevent KEYCODE_HOME
sleep 2
picture window
"$adb" shell input keyevent KEYCODE_SLEEP
"$adb" shell dumpsys battery unplug
"$adb" shell dumpsys deviceidle force-idle
sleep 20
lines=$(wc -l < computer.log)
expect "Connected bpm=Some" "$lines"
"$adb" shell dumpsys deviceidle unforce
"$adb" shell input keyevent KEYCODE_WAKEUP

echo "The computer is started again"
pkill -f examples/computer
sleep 3
target/debug/examples/computer 47820 abcdefghjkmn >> computer.log 2>&1 &
sleep 12
"$adb" shell input keyevent KEYCODE_MENU
"$adb" shell wm dismiss-keyguard
"$adb" shell am start -W -n $app/.MainActivity
sleep 2
picture other

"$adb" logcat -d | grep -A12 "FATAL EXCEPTION" && fail "no crashes"
echo "The app for phones works"
trap "" TERM
"$adb" emu kill || true
