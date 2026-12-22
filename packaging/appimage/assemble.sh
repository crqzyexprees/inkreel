#!/usr/bin/env bash
# Runs inside the build container (see build.sh): builds the libraries and binaries, lays out
# the AppDir and packs it with appimagetool. Expects the checkout at /src and the verified
# downloads at /downloads.
set -euo pipefail

src=/src
here="$src/packaging/appimage"
dl=/downloads
# shellcheck source=pins.sh
source "$here/pins.sh"

work="$src/target/appimage"
deps="$work/deps"
appdir="$work/AppDir"
mkdir -p "$work"

app_id="io.github.crqzyexprees.inkreel"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$src/Cargo.toml" | head -n1)"
IFS=. read -r major minor patch <<<"$version"
# 1.0.0 → v1.0, 1.2.3 → v1.2.3
if [[ "$patch" == 0 ]]; then label="v$major.$minor"; else label="v$version"; fi
out="$src/dist/Inkreel-$label-x86_64.AppImage"
jobs="$(nproc)"

verify() { echo "$2  $1" | sha256sum -c --status || { echo "checksum mismatch: $1" >&2; exit 1; }; }

# --- dav1d + libarchive (cached in target/appimage/deps) -----------------------------------
stamp="$deps/.built-dav1d-$DAV1D_VERSION-libarchive-$LIBARCHIVE_VERSION"
if [[ ! -f "$stamp" ]]; then
    echo "== building dav1d $DAV1D_VERSION and libarchive $LIBARCHIVE_VERSION"
    rm -rf "$deps" "$work/deps-src"
    mkdir -p "$work/deps-src" "$deps/share/licenses"
    verify "$dl/dav1d-$DAV1D_VERSION.tar.xz" "$DAV1D_SHA256"
    verify "$dl/libarchive-$LIBARCHIVE_VERSION.tar.xz" "$LIBARCHIVE_SHA256"
    tar --no-same-owner -xf "$dl/dav1d-$DAV1D_VERSION.tar.xz" -C "$work/deps-src"
    tar --no-same-owner -xf "$dl/libarchive-$LIBARCHIVE_VERSION.tar.xz" -C "$work/deps-src"

    d="$work/deps-src/dav1d-$DAV1D_VERSION"
    meson setup "$d/build" "$d" --prefix="$deps" --libdir=lib --buildtype=release \
        -Ddefault_library=shared -Denable_tools=false -Denable_tests=false -Denable_examples=false
    ninja -C "$d/build" install
    install -Dm644 "$d/COPYING" "$deps/share/licenses/dav1d/COPYING"

    # Only what comic archives need (zip/rar/7z/tar with deflate, bzip2, xz, zstd, lz4):
    # no XML (xar), crypto, ACLs or xattrs, so no libxml2/ICU/nettle/OpenSSL to carry.
    a="$work/deps-src/libarchive-$LIBARCHIVE_VERSION"
    (cd "$a" && ./configure --prefix="$deps" --enable-shared --disable-static \
        --disable-bsdtar --disable-bsdcat --disable-bsdcpio --disable-bsdunzip \
        --without-xml2 --without-expat --without-openssl --without-nettle --without-mbedtls \
        --without-libb2 --without-lzo2 --disable-acl --disable-xattr \
        && make -j"$jobs" && make install)
    install -Dm644 "$a/COPYING" "$deps/share/licenses/libarchive/COPYING"
    touch "$stamp"
fi

# --- Inkreel ----------------------------------------------------------------------------
echo "== building Inkreel $version"
export PKG_CONFIG_PATH="$deps/lib/pkgconfig"
export CARGO_TARGET_DIR="$work/cargo"
# The binaries look for libdav1d / libarchive in the AppImage's usr/lib first.
export RUSTFLAGS='-C link-arg=-Wl,-rpath,$ORIGIN/../lib'
cargo build --release --locked -p inkreel -p inkreel-novel
bin="$CARGO_TARGET_DIR/release"

# --- AppDir -----------------------------------------------------------------------------
echo "== laying out the AppDir"
rm -rf "$appdir"
lic="$appdir/usr/share/licenses/inkreel"
mkdir -p "$appdir/usr/bin" "$appdir/usr/lib/inkreel" "$lic"

install -m755 "$bin/inkreel" "$bin/inkreel-novel" "$appdir/usr/bin/"
ln -s usr/bin/inkreel "$appdir/AppRun"

# Shared libraries Inkreel links that a user's system may lack or have in another version.
# libbz2: Debian/Ubuntu call it libbz2.so.1.0, Fedora only libbz2.so.1.
cp -L "$deps/lib/libdav1d.so.7" "$deps/lib/libarchive.so.13" "$appdir/usr/lib/"
cp -L /usr/lib/x86_64-linux-gnu/libbz2.so.1.0 "$appdir/usr/lib/"
patchelf --set-rpath '$ORIGIN' "$appdir/usr/lib/libarchive.so.13"
strip --strip-unneeded "$appdir/usr/lib/"*.so*

# PDFium (looked up at <exe>/../lib by app/src/books/pdf.rs).
verify "$dl/$PDFIUM_FILE" "$PDFIUM_SHA256"
rm -rf "$work/pdfium" && mkdir -p "$work/pdfium"
tar --no-same-owner -xzf "$dl/$PDFIUM_FILE" -C "$work/pdfium" lib/libpdfium.so LICENSE licenses
install -m755 "$work/pdfium/lib/libpdfium.so" "$appdir/usr/lib/"

# Suwayomi-Server, unmodified (looked up at <exe>/../lib/inkreel by crates/runner).
verify "$dl/$SUWAYOMI_FILE" "$SUWAYOMI_SHA256"
install -m644 "$dl/$SUWAYOMI_FILE" "$appdir/usr/lib/inkreel/"

# Java runtime cut down with jlink, with its own CDS archive so the runner's AppCDS works.
verify "$dl/$JDK_FILE" "$JDK_SHA256"
jdk="$work/jdk-$JDK_VERSION"
if [[ ! -x "$jdk/bin/jlink" ]]; then
    rm -rf "$jdk" && mkdir -p "$jdk"
    tar --no-same-owner -xzf "$dl/$JDK_FILE" -C "$jdk" --strip-components=1
fi
"$jdk/bin/jlink" --add-modules "$JLINK_MODULES" --strip-debug --no-man-pages --no-header-files \
    --generate-cds-archive --output "$appdir/usr/lib/inkreel/runtime"
# Only used with heaps over 32 GB (no compressed oops); the runner's heap is 320 MB.
rm -f "$appdir/usr/lib/inkreel/runtime/lib/server/classes_nocoops.jsa"

# Desktop integration.
install -Dm644 "$here/$app_id.desktop" "$appdir/usr/share/applications/$app_id.desktop"
install -Dm644 "$here/$app_id.appdata.xml" "$appdir/usr/share/metainfo/$app_id.appdata.xml"
sed -i "s/@VERSION@/$version/" "$appdir/usr/share/metainfo/$app_id.appdata.xml"
for n in 16 24 32 48 64 128 256 512; do
    install -Dm644 "$src/assets/icons/inkreel-$n.png" "$appdir/usr/share/icons/hicolor/${n}x$n/apps/$app_id.png"
done
cp "$appdir/usr/share/applications/$app_id.desktop" "$appdir/"
cp "$src/assets/icons/inkreel-256.png" "$appdir/$app_id.png"
ln -s "$app_id.png" "$appdir/.DirIcon"

# Licences.
sed -e "s|@VERSION@|$version|g" -e "s|@JDK_VERSION@|$JDK_VERSION|g" -e "s|@JDK_SOURCE_URL@|$JDK_SOURCE_URL|g" \
    -e "s|@SUWAYOMI_VERSION@|$SUWAYOMI_VERSION|g" -e "s|@PDFIUM_RELEASE@|$PDFIUM_RELEASE|g" \
    -e "s|@DAV1D_VERSION@|$DAV1D_VERSION|g" -e "s|@LIBARCHIVE_VERSION@|$LIBARCHIVE_VERSION|g" \
    -e "s|@BZIP2_VERSION@|$(dpkg-query -W -f '${Version}' libbz2-1.0)|g" \
    "$here/THIRD-PARTY-NOTICES.md" >"$lic/THIRD-PARTY-NOTICES.md"
install -m644 "$src/LICENSE" "$lic/LICENSE"
install -Dm644 "$dl/Suwayomi-Server-$SUWAYOMI_VERSION-LICENSE" "$lic/suwayomi-server/LICENSE"
mkdir -p "$lic/openjdk"
for f in LICENSE ADDITIONAL_LICENSE_INFO ASSEMBLY_EXCEPTION; do
    cp -L "$appdir/usr/lib/inkreel/runtime/legal/java.base/$f" "$lic/openjdk/"
done
install -Dm644 "$work/pdfium/LICENSE" "$lic/pdfium/LICENSE"
cp -r "$work/pdfium/licenses" "$lic/pdfium/third_party"
install -Dm644 "$deps/share/licenses/libarchive/COPYING" "$lic/libarchive/COPYING"
install -Dm644 "$deps/share/licenses/dav1d/COPYING" "$lic/dav1d/COPYING"
install -Dm644 /usr/share/doc/libbz2-1.0/copyright "$lic/bzip2/copyright"
install -Dm644 "$src/crates/novel-reader/web/foliate-js/LICENSE" "$lic/foliate-js/LICENSE"
install -Dm644 "$src/crates/novel-reader/web/foliate-js/vendor/zip.js.LICENSE" "$lic/zip.js/LICENSE"
install -Dm644 "$src/assets/fonts/OFL.txt" "$lic/literata/OFL.txt"

# Rust crates compiled into inkreel / inkreel-novel: name, version, licence, and their files.
crates="$lic/rust-crates"
mkdir -p "$crates"
cargo tree --locked -p inkreel -p inkreel-novel -e normal --target x86_64-unknown-linux-gnu \
    --prefix none -f '{p}' | sed -e 's/ (.*//' -e 's/ v/ /' | sort -u >"$work/crates.txt"
cargo metadata --locked --format-version 1 --filter-platform x86_64-unknown-linux-gnu \
    | jq -r '.packages[] | select(.source != null) | [.name, .version, (.license // "see its files"), (.manifest_path | sub("/Cargo.toml$"; "")), (.repository // "")] | @tsv' \
    | sort >"$work/crate-meta.tsv"
{
    echo "Rust crates compiled into inkreel and inkreel-novel (name, version, licence, source)."
    echo "Each crate's own licence and notice files are in the folder of the same name."
    echo
} >"$crates/CRATES.txt"
while IFS=$'\t' read -r name ver license dir repository; do
    grep -qxF "$name $ver" "$work/crates.txt" || continue
    printf '%s %s\t%s\t%s\n' "$name" "$ver" "$license" "$repository" >>"$crates/CRATES.txt"
    mkdir -p "$crates/$name-$ver"
    find "$dir" -maxdepth 1 -type f \( -iname 'LICEN[CS]E*' -o -iname 'COPYING*' -o -iname 'NOTICE*' \
        -o -iname 'COPYRIGHT*' -o -iname 'UNLICENSE*' -o -iname 'AUTHORS*' \) -exec cp {} "$crates/$name-$ver/" \;
    if [[ -z "$(ls -A "$crates/$name-$ver")" ]]; then
        printf 'The published crate %s %s ships no licence file.\nIts licence: %s\nIts licence text is in its repository: %s\n' \
            "$name" "$ver" "$license" "${repository:-https://crates.io/crates/$name}" >"$crates/$name-$ver/LICENSE-NOTE.txt"
    fi
done <"$work/crate-meta.tsv"

# --- Pack -------------------------------------------------------------------------------
echo "== packing $out"
tool="$work/tools/appimagetool"
mkdir -p "$work/tools" "$src/dist"
verify "$dl/appimagetool-x86_64.AppImage" "$APPIMAGETOOL_SHA256"
verify "$dl/runtime-x86_64" "$APPIMAGE_RUNTIME_SHA256"
install -m755 "$dl/appimagetool-x86_64.AppImage" "$tool"
rm -f "$out"
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 "$tool" --no-appstream --runtime-file "$dl/runtime-x86_64" "$appdir" "$out"
# appimagetool's own check (validate-tree) would also want screenshots; this fails on errors only.
appstreamcli validate --no-net "$appdir/usr/share/metainfo/$app_id.appdata.xml"
desktop-file-validate "$appdir/usr/share/applications/$app_id.desktop"
(cd "$src/dist" && sha256sum "$(basename "$out")" >"$(basename "$out").sha256")

# The newest glibc symbol version any shipped ELF file needs.
floor="$(find "$appdir" -type f -exec sh -c 'head -c4 "$1" | grep -q ELF && objdump -T "$1"' _ {} \; 2>/dev/null \
    | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -n1)"
echo "== done: $out ($(du -h "$out" | cut -f1)), needs $floor"
