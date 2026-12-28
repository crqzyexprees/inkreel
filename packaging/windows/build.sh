#!/usr/bin/env bash
# Builds the Windows version of Inkreel and its installer:
#   dist/Inkreel-<version>-windows-x64-setup.exe  (+ .sha256)
#
# Runs in two places with the same steps:
# - on Windows, in an MSYS2 "MINGW64" shell (this is what CI does), with these packages:
#     mingw-w64-x86_64-{gcc,dav1d,libarchive,pkgconf,nsis} unzip, and Rust's x86_64-pc-windows-gnu;
# - on Linux, cross-compiling (needs: mingw-w64 gcc, nsis, zstd, a JDK is downloaded). The
#   dav1d/libarchive libraries are then MSYS2's own packages, downloaded and checked.
#
# Options: --no-installer (stop after the app folder), --debug (unoptimised build, for a quick try).
# INKREEL_WIN_BIN=<folder> packages the inkreel.exe and inkreel-novel.exe found there instead of
# building them.
# Unsigned: Windows SmartScreen warns on first run until the installer is signed.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
src="$(cd "$here/../.." && pwd)"
source "$here/../appimage/pins.sh"
source "$here/pins.sh"

installer=1 profile=release
for a in "$@"; do
    case "$a" in
        --no-installer) installer=0 ;;
        --debug) profile=debug ;;
        *) echo "unknown option: $a" >&2; exit 2 ;;
    esac
done

target=x86_64-pc-windows-gnu
work="${INKREEL_WIN_WORK:-$src/target/windows}"
dl="$work/downloads"
stage="$work/Inkreel"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$src/Cargo.toml" | head -n1)"
out="$src/dist/Inkreel-$version-windows-x64-setup.exe"
mkdir -p "$dl" "$src/dist"

fetch() { # url file sha256
    if ! echo "$3  $dl/$2" | sha256sum -c --status 2>/dev/null; then
        echo "== downloading $2"
        curl -fL --retry 3 -o "$dl/$2.part" "$1"
        mv "$dl/$2.part" "$dl/$2"
    fi
    echo "$3  $dl/$2" | sha256sum -c --status || { echo "checksum mismatch: $2" >&2; exit 1; }
}

case "$(uname -s)" in
    MINGW*|MSYS*) on_windows=1; mingw="${MINGW_PREFIX:-/mingw64}" ;;
    *) on_windows=0; mingw="$work/mingw64" ;;
esac

if [[ $on_windows == 0 ]]; then
    # MSYS2's packages, unpacked into $work/mingw64.
    stamp="$work/.mingw-$(sha256sum < "$here/mingw-libs.txt" | cut -c1-16)"
    if [[ ! -f "$stamp" ]]; then
        rm -rf "$mingw"
        while read -r file sum; do
            [[ "$file" == \#* || -z "$file" ]] && continue
            fetch "https://repo.msys2.org/mingw/mingw64/$file" "$file" "$sum"
            tar --zstd --no-same-owner -xf "$dl/$file" -C "$work" --exclude=".[A-Z]*"
        done < "$here/mingw-libs.txt"
        touch "$stamp"
    fi
    export PKG_CONFIG_ALLOW_CROSS=1
    export PKG_CONFIG_PATH_x86_64_pc_windows_gnu="$mingw/lib/pkgconfig"
    export PKG_CONFIG_SYSROOT_DIR_x86_64_pc_windows_gnu="$work"
    export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="${CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER:-x86_64-w64-mingw32-gcc}"
    objdump="${OBJDUMP:-x86_64-w64-mingw32-objdump}"
else
    objdump=objdump
fi

if [[ -n "${INKREEL_WIN_BIN:-}" ]]; then
    bin="$INKREEL_WIN_BIN"
else
    echo "== building Inkreel $version for Windows ($profile)"
    flags=(--locked --target "$target" -p inkreel -p inkreel-novel)
    [[ $profile == release ]] && flags+=(--release)
    (cd "$src" && cargo build "${flags[@]}")
    bin="${CARGO_TARGET_DIR:-$src/target}/$target/$profile"
fi

echo "== laying out the app folder"
rm -rf "$stage"
mkdir -p "$stage/licenses"
cp "$bin/inkreel.exe" "$bin/inkreel-novel.exe" "$stage/"
cp "$src/assets/icons/inkreel.ico" "$stage/"
# A release build is already stripped; anything else carries debug tables many times its size.
"${objdump%objdump}strip" "$stage/inkreel.exe" "$stage/inkreel-novel.exe"

# The DLLs the programs need that Windows doesn't have: follow the import tables through
# MSYS2's bin folder until nothing new turns up.
todo=("$stage/inkreel.exe" "$stage/inkreel-novel.exe")
while ((${#todo[@]})); do
    f="${todo[0]}"; todo=("${todo[@]:1}")
    while read -r dll; do
        if [[ -f "$mingw/bin/$dll" && ! -f "$stage/$dll" ]]; then
            cp "$mingw/bin/$dll" "$stage/"
            todo+=("$stage/$dll")
        fi
    done < <("$objdump" -p "$f" | sed -n 's/^\s*DLL Name: //p' | tr -d '\r')
done
# The novel reader loads Microsoft's WebView2Loader.dll at start (only MSVC builds can link it
# in). The webview2-com-sys crate carries it and copies it into its build folder.
imports="$("$objdump" -p "$stage/inkreel-novel.exe")"
if grep -qi 'DLL Name: WebView2Loader.dll' <<<"$imports"; then
    # (cargo has laid this folder out as build/<crate>-<hash>/out and as build/<crate>/<hash>/out)
    loader="$(find "$bin/build" -path '*webview2-com-sys*' -path '*x64*' -name WebView2Loader.dll 2>/dev/null | head -n1 || true)"
    [[ -n "$loader" ]] || loader="${WEBVIEW2_LOADER:-}"
    if [[ ! -f "$loader" ]]; then
        echo "inkreel-novel.exe needs WebView2Loader.dll and it isn't under $bin/build: set WEBVIEW2_LOADER to it" >&2
        exit 1
    fi
    cp "$loader" "$stage/"
    mkdir -p "$stage/licenses/WebView2Loader"
    echo "WebView2Loader.dll is Microsoft's loader from the Microsoft.Web.WebView2 SDK (BSD-style licence, (c) Microsoft Corporation), as shipped in the webview2-com-sys crate." > "$stage/licenses/WebView2Loader/NOTICE.txt"
fi
for n in dav1d libarchive bzip2 expat libb2 libiconv lz4 xz zstd zlib gettext-runtime gcc-libs libgcc libstdc++ libwinpthread winpthreads; do
    [[ -d "$mingw/share/licenses/$n" ]] && mkdir -p "$stage/licenses/$n" && cp -r "$mingw/share/licenses/$n/." "$stage/licenses/$n/"
done
cp "$src/LICENSE" "$stage/licenses/Inkreel-LICENSE.txt"
cp "$src/packaging/appimage/THIRD-PARTY-NOTICES.md" "$stage/licenses/"

fetch "$WIN_PDFIUM_URL" "$WIN_PDFIUM_FILE" "$WIN_PDFIUM_SHA256"
rm -rf "$work/pdfium" && mkdir -p "$work/pdfium"
tar --no-same-owner -xzf "$dl/$WIN_PDFIUM_FILE" -C "$work/pdfium"
cp "$work/pdfium/bin/pdfium.dll" "$stage/"
mkdir -p "$stage/licenses/pdfium" && cp -r "$work/pdfium/LICENSE" "$work/pdfium/licenses" "$stage/licenses/pdfium/" 2>/dev/null || true

fetch "$SUWAYOMI_URL" "$SUWAYOMI_FILE" "$SUWAYOMI_SHA256"
cp "$dl/$SUWAYOMI_FILE" "$stage/"

# The Java runtime, cut down to the modules the runner uses.
jlink_args=(--add-modules "$JLINK_MODULES" --strip-debug --no-man-pages --no-header-files --output "$stage/runtime")
if [[ $on_windows == 1 ]]; then
    fetch "$WIN_JDK_URL" "$WIN_JDK_FILE" "$WIN_JDK_SHA256"
    winjdk="$work/jdk-win-$JDK_VERSION"
    if [[ ! -x "$winjdk/bin/jlink.exe" ]]; then
        rm -rf "$winjdk" "$work/jdk-win-tmp" && mkdir -p "$work/jdk-win-tmp"
        unzip -q "$dl/$WIN_JDK_FILE" -d "$work/jdk-win-tmp"
        mv "$work/jdk-win-tmp"/* "$winjdk" && rmdir "$work/jdk-win-tmp"
    fi
    "$winjdk/bin/jlink.exe" "${jlink_args[@]}" --generate-cds-archive
    rm -f "$stage/runtime/bin/server/classes_nocoops.jsa"
else
    # On Linux: this JDK version's jlink for Linux links the Windows modules into a Windows runtime.
    fetch "$WIN_JMODS_URL" "$WIN_JMODS_FILE" "$WIN_JMODS_SHA256"
    fetch "$JDK_URL" "$JDK_FILE" "$JDK_SHA256"
    hostjdk="$work/jdk-host-$JDK_VERSION"
    if [[ ! -x "$hostjdk/bin/jlink" ]]; then
        rm -rf "$hostjdk" && mkdir -p "$hostjdk"
        tar --no-same-owner -xzf "$dl/$JDK_FILE" -C "$hostjdk" --strip-components=1
    fi
    rm -rf "$work/jmods-win" && mkdir -p "$work/jmods-win"
    unzip -q "$dl/$WIN_JMODS_FILE" -d "$work/jmods-win"
    # No class-data archive here: making it means running the Windows java.exe. The runner
    # starts a little slower the first time; CI builds on Windows and includes it.
    "$hostjdk/bin/jlink" --module-path "$(echo "$work"/jmods-win/*)" "${jlink_args[@]}"
fi

echo "== app folder: $stage ($(du -sm "$stage" | cut -f1) MB)"
[[ $installer == 1 ]] || exit 0

echo "== building the installer"
size_kb="$(du -sk "$stage" | cut -f1)"
if [[ $on_windows == 1 ]]; then
    # makensis is a Windows program: give it Windows paths.
    w() { cygpath -w "$1"; }
else
    w() { echo "$1"; }
fi
makensis=makensis
if ! command -v makensis >/dev/null 2>&1; then
    # MSYS2's MINGW64 no longer packages NSIS; use the ordinary Windows install of it.
    for d in "/c/Program Files (x86)/NSIS" "/c/Program Files/NSIS"; do
        [[ -x "$d/makensis.exe" ]] && makensis="$d/makensis.exe"
    done
fi
(cd "$here" && MSYS2_ARG_CONV_EXCL='*' "$makensis" -V2 -DVERSION="$version" -DSTAGE="$(w "$stage")" -DOUT="$(w "$out")" \
    -DICON="$(w "$src/assets/icons/inkreel.ico")" -DSIZE_KB="$size_kb" inkreel.nsi)
(cd "$src/dist" && sha256sum "$(basename "$out")" > "$(basename "$out").sha256")
echo "== $out ($(du -m "$out" | cut -f1) MB)"
