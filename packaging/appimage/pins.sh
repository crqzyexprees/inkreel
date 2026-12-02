# Pinned inputs of the AppImage build, each checked against its SHA-256.
# Sourced by build.sh (host) and assemble.sh (container). Bump a version and its sum together.

# Eclipse Temurin JDK, from which jlink cuts the bundled runtime.
# Temurin is built on an old glibc and bundles its own zlib/freetype etc., so it runs anywhere.
JDK_VERSION="25.0.5.1+2"
JDK_FILE="OpenJDK25U-jdk_x64_linux_hotspot_25.0.5.1_2.tar.gz"
JDK_URL="https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2/$JDK_FILE"
JDK_SHA256="760f91b22c3efc9bd1b64ff950598231be82928cc807e30691a0e7a2995a62c0"
JDK_SOURCE_URL="https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2/OpenJDK25U-jdk-sources_25.0.5.1_2.tar.gz"

# Modules the runner needs. From `jdeps --print-module-deps --ignore-missing-deps` on the
# Suwayomi jar, minus jdk.javadoc (only ICU's doc tool), jdk.jdi + jdk.attach (only
# javassist's HotSwapper), plus what jdeps can't see because it's looked up at run time:
# locale data and extra charsets (Sources parse dates and pages in many languages), the zip
# filesystem and DNS naming providers.
JLINK_MODULES="java.base,java.desktop,java.instrument,java.naming,java.net.http,java.prefs,java.rmi,java.scripting,java.security.jgss,java.sql,jdk.internal.vm.ci,jdk.jfr,jdk.management,jdk.net,jdk.unsupported,jdk.localedata,jdk.charsets,jdk.zipfs,jdk.naming.dns"

# Suwayomi-Server: must match SUWAYOMI_VERSION in crates/runner/src/runtime.rs.
# The sum is the release's own Checksums.sha256 entry.
SUWAYOMI_VERSION="v2.4.2373"
SUWAYOMI_FILE="Suwayomi-Server-$SUWAYOMI_VERSION.jar"
SUWAYOMI_URL="https://github.com/Suwayomi/Suwayomi-Server/releases/download/$SUWAYOMI_VERSION/$SUWAYOMI_FILE"
SUWAYOMI_SHA256="dd05d523cc785b7acf90c9feac0bc84c53d5fb3af5ab2a33653646e2076e5217"
SUWAYOMI_LICENSE_URL="https://raw.githubusercontent.com/Suwayomi/Suwayomi-Server/$SUWAYOMI_VERSION/LICENSE"
SUWAYOMI_LICENSE_SHA256="3f3d9e0024b1921b067d6f7f88deb4a60cbe7a78e76c64e3f1d7fc3b779b9d04"

# PDFium: must match RELEASE / ASSET in app/src/books/pdf.rs.
PDFIUM_RELEASE="chromium/8125"
PDFIUM_FILE="pdfium-linux-x64.tgz"
PDFIUM_URL="https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F8125/$PDFIUM_FILE"
PDFIUM_SHA256="e1c3ce6e270cb5e0c20816b379ad9f2c1309972697c505f508de92bf5e7d6659"

# Built from source in the container: Ubuntu 22.04's dav1d is too old for dav1d-sys (needs
# >= 1.3), and its libarchive drags in libxml2 + ICU + nettle, which we don't need.
DAV1D_VERSION="1.5.5"
DAV1D_URL="https://downloads.videolan.org/pub/videolan/dav1d/$DAV1D_VERSION/dav1d-$DAV1D_VERSION.tar.xz"
DAV1D_SHA256="ca96b1d0ba3f01f55de7231d775892b64994ba061aaeeaaa4f662a390b3abf9e"
LIBARCHIVE_VERSION="3.8.11"
LIBARCHIVE_URL="https://github.com/libarchive/libarchive/releases/download/v$LIBARCHIVE_VERSION/libarchive-$LIBARCHIVE_VERSION.tar.xz"
LIBARCHIVE_SHA256="a3dc0872b1b39da34dc18ef1b944f0f11ffd37425d70ae04be679279f1cf43d2"

# appimagetool and the static type-2 runtime (needs no libfuse2 on the user's system).
APPIMAGETOOL_URL="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage"
APPIMAGETOOL_SHA256="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"
APPIMAGE_RUNTIME_URL="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64"
APPIMAGE_RUNTIME_SHA256="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"
