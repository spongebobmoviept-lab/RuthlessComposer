#!/usr/bin/env bash
# macOS: Composer.app in a .dmg, the .tar.gz an update downloads, and the checksums.
#   package.sh [output folder]
# Needs the Xcode command line tools and Rust. Nothing is uploaded or installed.
# Without a certificate (SIGN="Developer ID Application: ...") it is signed for this Mac only; on
# another Mac the first start is refused: System Settings > Privacy & Security > Open Anyway, twice, and the Mac's password
# (seen on macOS 27; right click > Open no longer helps).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); package=$(dirname "$here"); native=$(cd "$package/../.." && pwd)
dist=${1:-${CARGO_TARGET_DIR:-$native/target-field}/dist}; mkdir -p "$dist"; dist=$(cd "$dist" && pwd)
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-12.0}
version=$("$package/build.sh" "$work/stage")
name=composer-$version; mv "$work/stage" "$work/$name"
case $(uname -m) in arm64) arch=aarch64;; *) arch=x86_64;; esac
for b in "$work/$name/composer" "$work/$name/app/composer-app"; do
  [ -f "$b" ] || continue
  if otool -L "$b" | tail -n +2 | grep -v -E '/usr/lib/|/System/'; then echo "$b needs a library that is not part of macOS" >&2; exit 1; fi
  codesign --force --options runtime --sign "${SIGN:--}" "$b"
done
tar -C "$work" -czf "$dist/$name-macos-$arch.tar.gz" "$name"
a="$work/dmg/Composer.app/Contents"; mkdir -p "$a/MacOS" "$a/Resources"
cp -R "$work/$name/." "$a/MacOS/"
cp "$here/composer.icns" "$a/Resources/composer.icns"
cat > "$a/Info.plist" <<T
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Composer</string><key>CFBundleIdentifier</key><string>net.c4composer.composer</string>
<key>CFBundleIconFile</key><string>composer</string><key>CFBundleExecutable</key><string>composer</string><key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string><key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string><key>NSHighResolutionCapable</key><true/>
<key>NSLocalNetworkUsageDescription</key><string>Composer talks to the controllers on your network.</string>
</dict></plist>
T
codesign --force --deep --options runtime --sign "${SIGN:--}" "$work/dmg/Composer.app"
ln -s /Applications "$work/dmg/Applications"
hdiutil create -quiet -volname Composer -srcfolder "$work/dmg" -ov -format UDZO "$dist/$name-macos-$arch.dmg"
(cd "$dist" && shasum -a 256 "$name-macos-$arch.tar.gz" "$name-macos-$arch.dmg" > SHA256SUMS)
ls -l "$dist"
