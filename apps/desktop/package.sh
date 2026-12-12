#!/usr/bin/env bash
# Builds the desktop app for Windows or Linux and packs it with the server beside it, so the app can start a server of
# its own on that computer (client::local::server_bin looks for it next to the app). The Mac app is built by bundle.sh,
# which needs the Mac's own tools; this runs on a Windows (Git Bash) or Linux machine, as the release workflow does.
#
#   apps/desktop/package.sh
#
# Makes, in apps/desktop/target/package:
#   Windows: OpenRustBot-<version>-<arch>-windows.zip
#   Linux:   OpenRustBot-<version>-<arch>-linux.tar.gz (a tarball keeps the programs' executable bit)
# and the description an installed app reads to learn a new version is out (src/updates.rs),
# openrustbot-desktop-<windows|linux>-<arch>.json. These copies are not signed, so the app does not install a new
# version itself; it says one is out and opens the release page.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)

version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/Cargo.toml" | head -n 1)
# Rust's names for the processor and system, as std::env::consts gives them to the running app.
host=$(cd "$here" && rustc -vV | sed -n 's/^host: //p')
arch=${host%%-*}
case "$host" in
  *-windows-*) os=windows exe=.exe ;;
  *-linux-*) os=linux exe="" ;;
  *) echo "package.sh packs the Windows and Linux app; on a Mac use bundle.sh" >&2; exit 2 ;;
esac
# A stripped proc-macro fails to load in a release build.
export CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_STRIP=false

echo "building the server and the desktop app $version for $os ($arch, release)"
(cd "$root" && cargo build --release --locked --bin openrustbot-server)
# Marks the build as a release, so the app looks for new releases (a copy built from source does not).
(cd "$here" && OPENRUSTBOT_PACKAGED=1 cargo build --release --locked)

out="$here/target/package"
name="OpenRustBot-$version-$arch-$os"
stage="$out/OpenRustBot"
rm -rf "$out"
mkdir -p "$stage"
cp "$here/target/release/openrustbot-desktop$exe" "$stage/"
cp "$root/target/release/openrustbot-server$exe" "$stage/"
cp "$root/LICENSE" "$root/NOTICE" "$root/THIRD_PARTY_NOTICES.md" "$stage/"
cp "$root/assets/icon/icon.png" "$stage/openrustbot.png"

# The server runs here at all: it starts, reads its options and says its version.
"$stage/openrustbot-server$exe" --version

if [ "$os" = windows ]; then
  archive="$name.zip"
  (cd "$out" && 7z a -tzip -bso0 "$archive" OpenRustBot)
else
  archive="$name.tar.gz"
  (cd "$out" && tar -czf "$archive" OpenRustBot)
fi
rm -rf "$stage"

sum=$(sha256sum "$out/$archive" | cut -d' ' -f1)
size=$(wc -c <"$out/$archive" | tr -d ' ')
printf '{"version":"%s","name":"%s","sha256":"%s","size":%s}\n' "$version" "$archive" "$sum" "$size" >"$out/openrustbot-desktop-$os-$arch.json"
echo "$out/$archive"
echo "$out/openrustbot-desktop-$os-$arch.json"
