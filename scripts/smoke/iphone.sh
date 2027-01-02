#!/usr/bin/env bash
# Starts the iPhone app in a simulator and checks that its heart rate reaches the computer.
set -euo pipefail
cd "$(dirname "$0")/../.."
app=io.github.soulsb.heartdeck
link=http://127.0.0.1:47820/abcdefghjkmn/
products=mobile/ios/build/derived/Build/Products

scripts/iphone.sh
# The newest simulator whose name begins like this.
simulator() {
  xcrun simctl list devices available --json |
    jq -r --arg name "$1" '[.devices | to_entries | sort_by(.key)[] | .value[] | select(.name | startswith($name))] | last.udid'
}
phone=$(simulator "iPhone 17 Pro")
watch=$(simulator "Apple Watch Series")
step() { echo "$(date +%T) $1"; }
xcrun simctl boot "$phone" &
step "Building"
xcodebuild build-for-testing -quiet -project mobile/ios/HeartDeck.xcodeproj -scheme HeartDeck \
  -destination "id=$phone" -derivedDataPath mobile/ios/build/derived
step "Waiting for the simulator"
xcrun simctl bootstatus "$phone" > /dev/null
step "Tests"
xcodebuild test-without-building -quiet -project mobile/ios/HeartDeck.xcodeproj -scheme HeartDeck \
  -destination "id=$phone" -derivedDataPath mobile/ios/build/derived
step "The app"

target/debug/examples/computer 47820 abcdefghjkmn > computer.log 2>&1 &
computer=$!
picture() {
  xcrun simctl io "${2:-$phone}" screenshot "$1.png" > /dev/null 2>&1
  sips -s format jpeg --resampleWidth "${3:-420}" "$1.png" --out "$1.jpg" > /dev/null
  echo "PICTURE $1 $(base64 -i "$1.jpg" | tr -d '\n')"
}
fail() {
  echo "FAILED: $1"
  cat computer.log
  xcrun simctl spawn "$phone" log show --last 3m --style compact --predicate 'process == "HeartDeck"' | tail -60
  picture failed
  exit 1
}
# Waits until the computer has printed something like this.
expect() {
  for _ in $(seq 120); do
    tail -n "+$((${2:-0} + 1))" computer.log | grep -q "$1" && return
    sleep 1
  done
  fail "$1"
}
open_app() {
  xcrun simctl launch --terminate-running-process "$phone" $app -AppleLanguages "(ru)" -AppleLocale ru_RU "$@"
}

xcrun simctl install "$phone" $products/Debug-iphonesimulator/HeartDeck.app
open_app
sleep 25
picture first

open_app -test-demo YES -test-link $link
expect "^phone "
expect "Connected bpm=Some"
sleep 4
picture paired

echo "Another app is in front: the heart rate stays at the top"
xcrun simctl launch "$phone" com.apple.Preferences
sleep 15
picture island
xcrun simctl launch "$phone" $app

echo "The computer is started again"
kill $computer
sleep 4
picture looking
lines=$(wc -l < computer.log)
target/debug/examples/computer 47820 abcdefghjkmn >> computer.log 2>&1 &
computer=$!
sleep 12
# It takes only phones that ask, so the app offers to ask.
picture other
tail -n "+$((lines + 1))" computer.log | grep -q "^phone " && fail "the phone asks only once"
kill $computer
# Into a file first: grep stops reading early, and that counts as an error of the whole line.
xcrun simctl spawn "$phone" launchctl list > running.log
grep -q $app running.log || fail "no crashes"
xcrun simctl shutdown "$phone"

echo "The watch"
xcrun simctl boot "$watch"
xcrun simctl bootstatus "$watch" > /dev/null
xcrun simctl install "$watch" "$products/Debug-watchsimulator/HeartDeck Watch.app"
xcrun simctl launch "$watch" $app.watchkitapp -AppleLanguages "(ru)"
sleep 15
picture watch "$watch" 300
xcrun simctl shutdown "$watch"
echo "The apps for iPhone and Apple Watch work"
