#!/usr/bin/env bash
# Builds the browser engine and packs it as `OpenRustBot Browser Engine.app`, with CEF's framework and the five helper
# apps Chromium starts its processes from, signed ad hoc unless an identity is given.
#   apps/browser-engine/package.sh OUT_DIR [SIGN_IDENTITY]
# CEF_PATH names the folder CEF is downloaded to (default ~/.local/share/cef).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
out="${1:?output folder}"
sign="${2:--}"
export CEF_PATH="${CEF_PATH:-$HOME/.local/share/cef}"
mkdir -p "$CEF_PATH"
export CARGO_BUILD_BUILD_DIR="${CARGO_BUILD_BUILD_DIR:-$here/target}"
target="${CARGO_TARGET_DIR:-$here/target}"
cargo build -j 4 --release --locked --manifest-path "$here/Cargo.toml" --target-dir "$target" --bins
main_bin="$target/release/openrustbot-browser-engine"
helper_bin="$target/release/openrustbot-browser-engine-helper"
cef_dir="$("$main_bin" --print-cef-dir)"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$here/Cargo.toml" | head -1)"

app="$out/OpenRustBot Browser Engine.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Frameworks" "$app/Contents/Resources"
cp "$main_bin" "$app/Contents/MacOS/openrustbot-browser-engine"
plist() {
  cat > "$1" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>$2</string>
  <key>CFBundleDisplayName</key><string>$2</string>
  <key>CFBundleIdentifier</key><string>$3</string>
  <key>CFBundleExecutable</key><string>$4</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSUIElement</key><string>1</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSEnvironment</key><dict><key>MallocNanoZone</key><string>0</string></dict>
</dict></plist>
PLIST
  /usr/bin/plutil -convert xml1 "$1"
}
plist "$app/Contents/Info.plist" "OpenRustBot Browser Engine" "com.openrustbot.browser-engine" "openrustbot-browser-engine"
ditto "$cef_dir/Chromium Embedded Framework.framework" "$app/Contents/Frameworks/Chromium Embedded Framework.framework"
# The page renderer draws on the GPU: the software Vulkan fallback and other languages' strings are not needed.
rm -f "$app/Contents/Frameworks/Chromium Embedded Framework.framework/Libraries/libvk_swiftshader.dylib" \
  "$app/Contents/Frameworks/Chromium Embedded Framework.framework/Libraries/vk_swiftshader_icd.json"
find "$app/Contents/Frameworks/Chromium Embedded Framework.framework/Resources" -maxdepth 1 -name '*.lproj' ! -name 'en.lproj' -exec rm -rf {} +

entitlements="$here/entitlements.plist"
sign_one() {
  if [[ "$sign" == "-" ]]; then
    codesign --force --sign - "$1" >/dev/null
  else
    codesign --force --timestamp --options runtime --entitlements "$entitlements" --sign "$sign" "$1" >/dev/null
  fi
}
for suffix in "Helper" "Helper (GPU)" "Helper (Renderer)" "Helper (Plugin)" "Helper (Alerts)"; do
  name="openrustbot-browser-engine $suffix"
  helper="$app/Contents/Frameworks/$name.app"
  mkdir -p "$helper/Contents/MacOS"
  cp "$helper_bin" "$helper/Contents/MacOS/$name"
  id_suffix="$(echo "$suffix" | tr ' ()' '-' | tr '[:upper:]' '[:lower:]' | sed 's/--*/-/g; s/-$//')"
  plist "$helper/Contents/Info.plist" "$name" "com.openrustbot.browser-engine.$id_suffix" "$name"
  sign_one "$helper"
done
for lib in "$app/Contents/Frameworks/Chromium Embedded Framework.framework/Libraries/"*.dylib; do
  sign_one "$lib"
done
sign_one "$app/Contents/Frameworks/Chromium Embedded Framework.framework"
sign_one "$app"
echo "$app"
