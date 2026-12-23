# Pinned inputs of the Windows build, each checked against its SHA-256.
# The Suwayomi jar and the jlink module list come from ../appimage/pins.sh (one place to bump).

# Eclipse Temurin JDK for Windows: the same version as the AppImage's, so its modules can be
# linked into a runtime by that version's jlink on any system.
WIN_JDK_FILE="OpenJDK25U-jdk_x64_windows_hotspot_25.0.5.1_2.zip"
WIN_JDK_URL="https://github.com/adoptium/temurin25-binaries/releases/download/jdk-25.0.5.1%2B2/$WIN_JDK_FILE"
WIN_JDK_SHA256="849d380ab0a64d9098e7d3a2de28beb73841c3b255c8284f019ccd8748c5eb5b"

# PDFium: must match RELEASE / asset_for in app/src/books/pdf.rs.
WIN_PDFIUM_FILE="pdfium-win-x64.tgz"
WIN_PDFIUM_URL="https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F8125/$WIN_PDFIUM_FILE"
WIN_PDFIUM_SHA256="9a964261760cff52570aabf038ab346d3a5034dd8b30d0d5fe8861235d356b8b"
