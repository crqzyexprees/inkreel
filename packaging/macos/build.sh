#!/usr/bin/env bash
# Builds Inkreel.app and a disk image for the Mac this runs on (Apple chip or Intel):
#   dist/Inkreel-<version>-macos-<arm64|x86_64>.dmg  (+ .sha256)
#
# Needs: Rust, Xcode's command line tools, and from Homebrew: dav1d libarchive pkgconf dylibbundler.
# Options: --no-dmg (stop after Inkreel.app).
#
# Signing. Without the variables below the app is signed "ad hoc": it runs, but macOS says it
# can't check it for malware until the reader allows it in System Settings > Privacy & Security.
#   MACOS_SIGN_IDENTITY   "Developer ID Application: Name (TEAMID)", in the keychain
#   APPLE_ID, APPLE_TEAM_ID, APPLE_APP_PASSWORD   to have Apple notarise the disk image
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
src="$(cd "$here/../.." && pwd)"
arch="$(uname -m)"
source "$here/../appimage/pins.sh"
source "$here/pins.sh"

dmg=1
for a in "$@"; do
    case "$a" in
        --no-dmg) dmg=0 ;;
        *) echo "unknown option: $a" >&2; exit 2 ;;
    esac
done

export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-11.0}"
work="$src/target/macos"
dl="$work/downloads"
app="$work/Inkreel.app"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$src/Cargo.toml" | head -n1)"
out="$src/dist/Inkreel-$version-macos-$arch.dmg"
mkdir -p "$dl" "$src/dist"

fetch() { # url file sha256
    if ! echo "$3  $dl/$2" | shasum -a 256 -c --status 2>/dev/null; then
        echo "== downloading $2"
        curl -fL --retry 3 -o "$dl/$2.part" "$1"
        mv "$dl/$2.part" "$dl/$2"
    fi
    echo "$3  $dl/$2" | shasum -a 256 -c --status || { echo "checksum mismatch: $2" >&2; exit 1; }
}

echo "== building Inkreel $version for macOS ($arch)"
export PKG_CONFIG_PATH="$(brew --prefix dav1d)/lib/pkgconfig:$(brew --prefix libarchive)/lib/pkgconfig:${PKG_CONFIG_PATH:-}"
(cd "$src" && cargo build --release --locked -p inkreel -p inkreel-novel)
bin="${CARGO_TARGET_DIR:-$src/target}/release"

echo "== laying out Inkreel.app"
# Contents/MacOS       inkreel, inkreel-novel
# Contents/Frameworks  the dylibs they link (dav1d, libarchive and theirs)
# Contents/lib         libpdfium.dylib         (found as <exe dir>/../lib, like the AppImage)
# Contents/lib/inkreel the Java runtime + jar  (found as <exe dir>/../lib/inkreel)
rm -rf "$app"
c="$app/Contents"
mkdir -p "$c/MacOS" "$c/Frameworks" "$c/Resources/licenses" "$c/lib/inkreel"
cp "$bin/inkreel" "$bin/inkreel-novel" "$c/MacOS/"
sed -e "s/@VERSION@/$version/g" -e "s/@MIN_MACOS@/$MACOSX_DEPLOYMENT_TARGET/" "$here/Info.plist" > "$c/Info.plist"

iconset="$work/Inkreel.iconset"
rm -rf "$iconset" && mkdir -p "$iconset"
for n in 16 32 128 256; do
    cp "$src/assets/icons/inkreel-$n.png" "$iconset/icon_${n}x${n}.png"
    cp "$src/assets/icons/inkreel-$((n * 2)).png" "$iconset/icon_${n}x${n}@2x.png"
done
cp "$src/assets/icons/inkreel-512.png" "$iconset/icon_512x512.png"
iconutil -c icns -o "$c/Resources/Inkreel.icns" "$iconset"

# Copy the Homebrew libraries in and point the programs at the copies.
dylibbundler -of -b -x "$c/MacOS/inkreel" -x "$c/MacOS/inkreel-novel" -d "$c/Frameworks" -p @executable_path/../Frameworks/
for lib in dav1d libarchive; do
    p="$(brew --prefix "$lib")"
    mkdir -p "$c/Resources/licenses/$lib" && cp "$p"/COPYING* "$p"/LICENSE* "$c/Resources/licenses/$lib/" 2>/dev/null || true
done
cp "$src/LICENSE" "$c/Resources/licenses/Inkreel-LICENSE.txt"
cp "$src/packaging/appimage/THIRD-PARTY-NOTICES.md" "$c/Resources/licenses/"

fetch "$MAC_PDFIUM_URL" "$MAC_PDFIUM_FILE" "$MAC_PDFIUM_SHA256"
rm -rf "$work/pdfium" && mkdir -p "$work/pdfium"
tar -xzf "$dl/$MAC_PDFIUM_FILE" -C "$work/pdfium"
cp "$work/pdfium/lib/libpdfium.dylib" "$c/lib/"
mkdir -p "$c/Resources/licenses/pdfium" && cp -R "$work/pdfium/LICENSE" "$work/pdfium/licenses" "$c/Resources/licenses/pdfium/" 2>/dev/null || true

fetch "$SUWAYOMI_URL" "$SUWAYOMI_FILE" "$SUWAYOMI_SHA256"
cp "$dl/$SUWAYOMI_FILE" "$c/lib/inkreel/"

fetch "$MAC_JDK_URL" "$MAC_JDK_FILE" "$MAC_JDK_SHA256"
jdk="$work/jdk-$JDK_VERSION-$arch"
if [[ ! -x "$jdk/Contents/Home/bin/jlink" ]]; then
    rm -rf "$jdk" && mkdir -p "$jdk"
    tar -xzf "$dl/$MAC_JDK_FILE" -C "$jdk" --strip-components=1
fi
"$jdk/Contents/Home/bin/jlink" --add-modules "$JLINK_MODULES" --strip-debug --no-man-pages --no-header-files \
    --generate-cds-archive --output "$c/lib/inkreel/runtime"
rm -f "$c/lib/inkreel/runtime/lib/server/classes_nocoops.jsa"

echo "== signing"
identity="${MACOS_SIGN_IDENTITY:--}"
sign=(codesign --force --timestamp=none -s "$identity")
if [[ "$identity" != "-" ]]; then
    sign=(codesign --force --timestamp --options runtime --entitlements "$here/entitlements.plist" -s "$identity")
fi
# Inside out: every library and program first, then the app around them.
find "$c/lib" "$c/Frameworks" -type f \( -name '*.dylib' -o -name '*.jnilib' -o -perm +111 \) -print0 | xargs -0 "${sign[@]}"
"${sign[@]}" "$c/MacOS/inkreel-novel"
"${sign[@]}" "$app"
codesign --verify --deep --strict "$app"

echo "== $app ($(du -sm "$app" | cut -f1) MB)"
[[ $dmg == 1 ]] || exit 0

echo "== building the disk image"
img="$work/dmg"
rm -rf "$img" && mkdir -p "$img"
cp -R "$app" "$img/"
ln -s /Applications "$img/Applications"
rm -f "$out"
hdiutil create -volname "Inkreel $version" -srcfolder "$img" -ov -format UDZO "$out"
if [[ "$identity" != "-" ]]; then
    codesign --force --timestamp -s "$identity" "$out"
    if [[ -n "${APPLE_ID:-}" && -n "${APPLE_TEAM_ID:-}" && -n "${APPLE_APP_PASSWORD:-}" ]]; then
        xcrun notarytool submit "$out" --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" --password "$APPLE_APP_PASSWORD" --wait
        xcrun stapler staple "$out"
    fi
fi
(cd "$src/dist" && shasum -a 256 "$(basename "$out")" > "$(basename "$out").sha256")
echo "== $out ($(du -m "$out" | cut -f1) MB)"
