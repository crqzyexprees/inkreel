# EPUB novels open in a separate helper program, `inkreel-novel`

ADR 0005 puts novels in the system web engine through `wry`. On Linux that engine is WebKitGTK, which needs GTK on its own main loop, while iced runs on winit; and Inkreel must start, and read everything else, when WebKitGTK isn't installed. Linking WebKitGTK into the app would make the dynamic loader refuse to start it on such systems. So novels are shown by a second executable, `inkreel-novel` (tao + wry + the pinned foliate-js, served from memory through an `inkreel://` scheme), started when a novel opens and spoken to over stdin/stdout, one JSON message per line (`inkreel_core::novel`). It ships next to `inkreel`.

## Considered Options

- **wry inside the iced process** — rejected: links WebKitGTK (no start without it), runs GTK beside winit in one process, and still can't embed on Wayland.
- **The same binary with a hidden `--novel-reader` argument** — rejected for the same linking reason; `dlopen`-ing WebKitGTK by hand isn't something wry supports.
- **GTK4 / webkitgtk-6.0** — wry uses WebKitGTK 4.1 (GTK3); both are LGPL system libraries, dynamically linked as ADR 0005 accepts.

## Consequences

- Pop-out (default): the helper's own native Wayland window; Inkreel stays usable while reading. Embedded (Settings, Linux): from the next start Inkreel drops `WAYLAND_DISPLAY` so its window is X11 (XWayland), and the helper puts a wry child view inside it by X11 window id (`--embed <xid>`, ids are valid across processes). Keys pressed while Inkreel's window has focus are forwarded.
- If the helper can't start, its stderr says why; a missing `libwebkit2gtk`/`libjavascriptcoregtk` is shown with install commands, and only novels are affected.
- A crash or hang in the web engine can't take Inkreel down; the helper exits when Inkreel's pipe closes.
- Book content is untrusted: a CSP (header and `<meta>`, inherited by foliate's `blob:` section frames) allows only our own scripts and only `inkreel:`/`blob:`/`data:` loads; HTTP goes to a dead proxy; navigation is limited to `inkreel://app/` and `blob:`; new windows are denied. The page can send six message types, which the helper checks (CFI shape and length, setting ranges, link schemes) before passing on; only `http(s)`/`mailto` links open, in the system browser.
- Positions are EPUB CFIs kept per content fingerprint (`local_novel`), so moved files keep their place; Reading Time and the Local/Home progress use the existing Local item columns (percent read).
- Windows: the helper builds with WebView2; embedding there (an HWND child) is still to do.
