#!/usr/bin/env bash
# Check that every ELF file in an AppDir finds its shared libraries on this system.
# build.sh --check runs it in a plain ubuntu:22.04 container, twice:
#   1. bare: Inkreel, its bundled libraries and the Java runtime's core must resolve; only
#      desktop libraries (WebKitGTK/GTK for the novel reader, X11/ALSA for Java's unused
#      AWT/sound parts) may be missing;
#   2. after installing those desktop libraries: everything must resolve.
# Usage: check-libs.sh <AppDir>
set -euo pipefail
appdir="$1"

# Libraries a desktop system provides and the AppImage deliberately doesn't ship.
desktop='^lib(webkit2gtk|javascriptcoregtk|soup|gtk|gdk|glib|gobject|dbus|gio|gmodule|cairo|pango|harfbuzz|atk|X|xcb|asound|freetype|fontconfig|png)'
# The JVM loads its own libraries after libjvm.so, from these folders (they have no RUNPATH).
jre="$appdir/usr/lib/inkreel/runtime/lib"

scan() {
    local bad=0
    while IFS= read -r -d '' f; do
        head -c4 "$f" | grep -q ELF || continue
        if [[ "$f" == "$jre"/* ]]; then
            missing="$(LD_LIBRARY_PATH="$jre/server:$jre" ldd "$f" 2>&1 | awk '/not found/ {print $1}' | sort -u)"
        else
            missing="$(ldd "$f" 2>&1 | awk '/not found/ {print $1}' | sort -u)"
        fi
        [[ -z "$missing" ]] && continue
        unexpected="$(grep -Ev "$desktop" <<<"$missing" || true)"
        if [[ -n "$unexpected" || "$1" == strict ]]; then
            echo "MISSING  ${f#"$appdir"/}: $(tr '\n' ' ' <<<"$missing")"
            bad=1
        else
            echo "desktop  ${f#"$appdir"/}: $(tr '\n' ' ' <<<"$missing")"
        fi
    done < <(find "$appdir" -type f -print0)
    return $bad
}

echo "== glibc $(ldd --version | head -n1 | awk '{print $NF}'), bare system"
scan lenient
echo "== core binaries run"
"$appdir/usr/lib/inkreel/runtime/bin/java" -version

echo "== with the desktop libraries installed"
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends libwebkit2gtk-4.1-0 libx11-6 libxext6 libxi6 \
    libxrender1 libxtst6 libasound2 libfreetype6 libfontconfig1 >/dev/null
scan strict
echo "== all libraries resolve"
