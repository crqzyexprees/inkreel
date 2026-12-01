# iced for the app; EPUB novels render in each platform's own web engine

Novels must render as published, including vertical Japanese text and ruby, and no pure-Rust engine can do that yet (Blitz/Servo lack vertical text shaping and ruby as of 2026-11). So the app UI is iced on every platform, and EPUB novels are shown by foliate-js (MIT) running in the system web engine: WebView2 on Windows, WKWebView on macOS, WebKitGTK on Linux. GTK4 for the whole app was rejected because Windows support is coming soon and WebKitGTK doesn't exist on Windows, so it would still need a second engine there.

## Consequences

- The web engine can sit inside the iced window on Windows, macOS and Linux X11, but not on Wayland (wry child webviews are X11-only). On Linux the user picks between **native Wayland** (novels open in a separate pop-out window) and **XWayland** (novels inside the main window; text can be slightly blurry with fractional scaling).
- Native Wayland (pop-out) is the Linux default; XWayland is a setting.
- Linux ships as an AppImage, which uses the system's WebKitGTK rather than bundling it; if it's missing, the novel reader says how to install it and everything else keeps working. Windows uses the WebView2 runtime already present on Windows 10/11.
- The web engine is loaded only while a novel is open (~150–200 MB on Linux).
- foliate-js's API is marked unstable, so it is pinned to a specific commit.
- When Blitz supports vertical text and ruby, novels can move to Blitz inside the window on every platform and the webviews go away.
