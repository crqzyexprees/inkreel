# Pinned inputs of the macOS build, each checked against its SHA-256.
# The Suwayomi jar and the jlink module list come from ../appimage/pins.sh (one place to bump).
# $arch is arm64 (Apple chips) or x86_64 (Intel).

case "$arch" in
    arm64)
        MAC_JDK_FILE="OpenJDK25U-jdk_aarch64_mac_hotspot_25.0.5.1_2.tar.gz"
        MAC_JDK_SHA256="248353ea41be39d5d2c1c67c7ce0ae4d1668966aacd0c5308464bc1be42f677b"
        MAC_PDFIUM_FILE="pdfium-mac-arm64.tgz"
        MAC_PDFIUM_SHA256="4939bd935ac83ddc09a3a4f038bc43a19cea1660316a3667f26cb07a070e139d"
        ;;
    x86_64)
        MAC_JDK_FILE="OpenJDK25U-jdk_x64_mac_hotspot_25.0.5.1_2.tar.gz"
        MAC_JDK_SHA256="b4b96fb7b9babd1b4faab1238e1835d0d7dd77b0690d220643c749a9ac00db36"
        MAC_PDFIUM_FILE="pdfium-mac-x64.tgz"
        MAC_PDFIUM_SHA256="8a5193535b80c7215d8932f6647ae5097465b6dba2811602c21e120c2af112b0"
        ;;
    *) echo "unsupported Mac CPU: $arch" >&2; exit 1 ;;
esac
MAC_JDK_URL="https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2/$MAC_JDK_FILE"
# PDFium: must match RELEASE / asset_for in app/src/books/pdf.rs.
MAC_PDFIUM_URL="https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F8125/$MAC_PDFIUM_FILE"
