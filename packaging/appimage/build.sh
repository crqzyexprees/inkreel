#!/usr/bin/env bash
# Build dist/Inkreel-v<version>-x86_64.AppImage.
#
# Everything is compiled inside an Ubuntu 22.04 container (podman, or docker), so the AppImage
# needs only glibc 2.35 and runs on most current distributions. Needs: podman or docker, curl,
# sha256sum, and network access the first time (downloads are cached and checked against the
# SHA-256 sums in pins.sh).
#
#   packaging/appimage/build.sh            build the AppImage
#   packaging/appimage/build.sh --check    also check its libraries resolve in a clean Ubuntu 22.04
#
# Environment:
#   INKREEL_APPIMAGE_CACHE   download cache (default: target/appimage/downloads)
#   CONTAINER_ENGINE         podman or docker (default: whichever is installed, podman first)
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
# shellcheck source=pins.sh
source "$here/pins.sh"

check=0
for arg in "$@"; do
    case "$arg" in
        --check) check=1 ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done

engine="${CONTAINER_ENGINE:-}"
if [[ -z "$engine" ]]; then
    if command -v podman >/dev/null; then engine=podman
    elif command -v docker >/dev/null; then engine=docker
    else echo "needs podman or docker" >&2; exit 1
    fi
fi

cache="${INKREEL_APPIMAGE_CACHE:-$repo/target/appimage/downloads}"
mkdir -p "$cache"

# fetch <url> <sha256> <file name>: download into the cache unless a good copy is there.
fetch() {
    local url="$1" sum="$2" dest="$cache/$3"
    if [[ -f "$dest" ]] && echo "$sum  $dest" | sha256sum -c --status; then
        return
    fi
    echo "downloading $url"
    curl -fL --retry 3 -o "$dest.part" "$url"
    if ! echo "$sum  $dest.part" | sha256sum -c --status; then
        echo "checksum mismatch for $url" >&2
        rm -f "$dest.part"
        exit 1
    fi
    mv "$dest.part" "$dest"
}

fetch "$JDK_URL" "$JDK_SHA256" "$JDK_FILE"
fetch "$SUWAYOMI_URL" "$SUWAYOMI_SHA256" "$SUWAYOMI_FILE"
fetch "$SUWAYOMI_LICENSE_URL" "$SUWAYOMI_LICENSE_SHA256" "Suwayomi-Server-$SUWAYOMI_VERSION-LICENSE"
fetch "$PDFIUM_URL" "$PDFIUM_SHA256" "$PDFIUM_FILE"
fetch "$DAV1D_URL" "$DAV1D_SHA256" "dav1d-$DAV1D_VERSION.tar.xz"
fetch "$LIBARCHIVE_URL" "$LIBARCHIVE_SHA256" "libarchive-$LIBARCHIVE_VERSION.tar.xz"
fetch "$APPIMAGETOOL_URL" "$APPIMAGETOOL_SHA256" "appimagetool-x86_64.AppImage"
fetch "$APPIMAGE_RUNTIME_URL" "$APPIMAGE_RUNTIME_SHA256" "runtime-x86_64"

image="inkreel-appimage-build:ubuntu22.04"
"$engine" build -t "$image" -f "$here/Containerfile" "$here"

# label=disable: don't relabel the checkout for SELinux (Fedora); it's only read and target/ written.
run=("$engine" run --rm --security-opt label=disable
    -v "$repo:/src" -v "$cache:/downloads:ro"
    -v inkreel-appimage-cargo:/usr/local/cargo/registry
    -w /src)
"${run[@]}" "$image" /src/packaging/appimage/assemble.sh

if [[ "$check" == 1 ]]; then
    # A plain Ubuntu 22.04 without any -dev packages, i.e. roughly a user's system.
    "$engine" run --rm --security-opt label=disable -v "$repo:/src:ro" -w /src \
        docker.io/library/ubuntu:22.04 /src/packaging/appimage/check-libs.sh /src/target/appimage/AppDir
fi
