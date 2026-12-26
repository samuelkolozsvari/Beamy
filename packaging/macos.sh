#!/bin/sh
# Builds dist/Beamy-<version>-macOS.dmg for Apple silicon and Intel Macs.
set -e
cd "$(dirname "$0")/.."
export MACOSX_DEPLOYMENT_TARGET=11.0
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --release --locked --target aarch64-apple-darwin --target x86_64-apple-darwin

stage=target/dmg
rm -rf "$stage"
app="$stage/Beamy.app/Contents"
mkdir -p "$app/MacOS" "$app/Resources" dist
lipo -create -output "$app/MacOS/beamy" \
  target/aarch64-apple-darwin/release/beamy target/x86_64-apple-darwin/release/beamy

icons=target/icon.iconset
rm -rf "$icons"
mkdir -p "$icons"
for size in 16 32 128 256; do
  sips -z $size $size packaging/icon.png --out "$icons/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z $double $double packaging/icon.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Resources/icon.icns"

cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Beamy</string>
  <key>CFBundleExecutable</key><string>beamy</string>
  <key>CFBundleIdentifier</key><string>io.github.samuelkolozsvari.beamy</string>
  <key>CFBundleIconFile</key><string>icon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
# Signed for this machine's rules only. Without an Apple certificate, macOS asks on first launch.
codesign --force --sign - "$stage/Beamy.app"
ln -s /Applications "$stage/Applications"
hdiutil create -volname Beamy -srcfolder "$stage" -format UDZO -ov "dist/Beamy-$version-macOS.dmg"
