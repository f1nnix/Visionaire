#!/bin/sh
# Builds target/Visionaire.app.
#   macos/bundle.sh            for work: quick to build, slower to run
#   macos/bundle.sh --release  for use
# MACOS_IDENTITY is a certificate to sign with, BUILD_NUMBER the build's number:
# package.sh says more.
set -eu
cd "$(dirname "$0")"
profile=debug
case "${1:-}" in
  --release) profile=release ;;
  "") ;;
  *) echo "unknown option: $1" >&2; exit 2 ;;
esac
if [ $profile = release ]; then ./build-core.sh --release; else ./build-core.sh; fi
swift build -c $profile
bin=$(swift build -c $profile --show-bin-path)/Visionaire

id=dev.visionaire.Visionaire
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' ../core/Cargo.toml | head -1)
app=../target/Visionaire.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$app/Contents/SharedSupport"
cp "$bin" "$app/Contents/MacOS/Visionaire"
[ $profile = debug ] || strip -x "$app/Contents/MacOS/Visionaire"
cp Bundle/visionaire "$app/Contents/SharedSupport/"
cp Bundle/Visionaire.sdef "$app/Contents/Resources/"
cp ../core/languages/NOTICE ../core/languages/LICENSE-APACHE "$app/Contents/Resources/"
mkdir "$app/Contents/Resources/en.lproj" "$app/Contents/Resources/ru.lproj"
echo '"Open in Visionaire" = "Открыть в Visionaire";' > "$app/Contents/Resources/ru.lproj/ServicesMenu.strings"
echo '"Open in Visionaire" = "Open in Visionaire";' > "$app/Contents/Resources/en.lproj/ServicesMenu.strings"
# Whole paths: a service of Xcode does this, and it may have been started in another folder.
said=$(xcrun actool "$PWD/Icon/AppIcon.icon" --compile "$(cd "$app" && pwd)/Contents/Resources" --platform macosx --minimum-deployment-target 26.0 --app-icon AppIcon --output-partial-info-plist /dev/null) || { echo "$said" >&2; exit 1; }
[ -f "$app/Contents/Resources/Assets.car" ] || { echo "error: no icon: $said" >&2; exit 1; }

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>$id</string>
  <key>CFBundleName</key><string>Visionaire</string>
  <key>CFBundleDisplayName</key><string>Visionaire</string>
  <key>CFBundleExecutable</key><string>Visionaire</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleIconName</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>${BUILD_NUMBER:-1}</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleLocalizations</key><array><string>en</string><string>ru</string></array>
  <key>LSMinimumSystemVersion</key><string>26.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSAppleScriptEnabled</key><true/>
  <key>OSAScriptingDefinition</key><string>Visionaire.sdef</string>
  <key>NSAppleEventsUsageDescription</key><string>Your scripts in the menu Scripts can control other programs.</string>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Text</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.text</string>
        <string>public.plain-text</string>
        <string>public.source-code</string>
        <string>public.script</string>
        <string>public.json</string>
        <string>public.xml</string>
        <string>public.yaml</string>
        <string>public.log</string>
        <string>public.comma-separated-values-text</string>
        <string>net.daringfireball.markdown</string>
        <string>com.apple.property-list</string>
        <string>public.data</string>
      </array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key><string>Folder</string>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>None</string>
      <key>LSItemContentTypes</key><array><string>public.folder</string></array>
    </dict>
  </array>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>$id</string>
      <key>CFBundleURLSchemes</key><array><string>visionaire</string></array>
    </dict>
  </array>
  <key>NSServices</key>
  <array>
    <dict>
      <key>NSMessage</key><string>openSelection</string>
      <key>NSPortName</key><string>Visionaire</string>
      <key>NSMenuItem</key><dict><key>default</key><string>Open in Visionaire</string></dict>
      <key>NSSendTypes</key><array><string>public.utf8-plain-text</string></array>
    </dict>
  </array>
</dict>
</plist>
PLIST

# A release is hardened, or the notary service refuses it; signed for this Mac
# only it is too, so that tests try what others get. The entitlement lets
# scripts from the menu control other programs.
set --
[ $profile = debug ] || set -- --options runtime --entitlements Bundle/Visionaire.entitlements
[ -z "${MACOS_IDENTITY:-}" ] || set -- "$@" --timestamp
said=$(codesign --force "$@" --sign "${MACOS_IDENTITY:--}" --identifier "$id" "$app" 2>&1) || { echo "$said" >&2; exit 1; }
codesign --verify --strict "$app"
echo "$(cd "$app" && pwd)"
