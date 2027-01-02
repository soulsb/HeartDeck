#!/usr/bin/env bash
# The apps for iPhone and Apple Watch, on a Mac with Xcode and `brew install xcodegen`.
#   scripts/iphone.sh           makes mobile/ios/HeartDeck.xcodeproj, to open in Xcode
#   scripts/iphone.sh archive   builds for real devices into mobile/ios/build/HeartDeck.xcarchive
#   scripts/iphone.sh upload    sends that archive to TestFlight; needs APPLE_TEAM_ID, APPSTORE_KEY_ID,
#                               APPSTORE_ISSUER_ID and the key itself in the file APPSTORE_KEY_FILE
set -euo pipefail
cd "$(dirname "$0")/../mobile/ios"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' ../../Cargo.toml | head -1)
archive=build/HeartDeck.xcarchive
mkdir -p build

case ${1:-project} in
project)
  sed "s/MARKETING_VERSION: .*/MARKETING_VERSION: \"$version\"/; s/CURRENT_PROJECT_VERSION: .*/CURRENT_PROJECT_VERSION: \"${BUILD_NUMBER:-1}\"/" project.yml > project.made.yml
  xcodegen generate --quiet --spec project.made.yml
  ;;
archive)
  "../../scripts/$(basename "$0")" project
  xcodebuild archive -quiet -project HeartDeck.xcodeproj -scheme HeartDeck -destination generic/platform=iOS \
    -archivePath $archive CODE_SIGNING_ALLOWED=NO
  # A signature for nobody, only to carry what the watch app may do. The upload signs again.
  app=$archive/Products/Applications/HeartDeck.app
  codesign --force --sign - --entitlements build/Watch.entitlements "$app/Watch/HeartDeck Watch.app"
  codesign --force --sign - "$app/PlugIns/Widgets.appex"
  codesign --force --sign - "$app"
  codesign --verify --deep --strict "$app"
  ;;
upload)
  cat > build/upload.plist <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>method</key><string>app-store-connect</string>
  <key>destination</key><string>upload</string>
  <key>signingStyle</key><string>automatic</string>
  <key>teamID</key><string>$APPLE_TEAM_ID</string>
  <key>manageAppVersionAndBuildNumber</key><false/>
</dict></plist>
PLIST
  xcodebuild -exportArchive -archivePath $archive -exportOptionsPlist build/upload.plist -exportPath build/upload \
    -allowProvisioningUpdates -authenticationKeyPath "$APPSTORE_KEY_FILE" \
    -authenticationKeyID "$APPSTORE_KEY_ID" -authenticationKeyIssuerID "$APPSTORE_ISSUER_ID"
  ;;
esac
