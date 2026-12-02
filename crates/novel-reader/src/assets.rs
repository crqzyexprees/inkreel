//! Files served to the web view from the binary itself: our reader page and the pinned foliate-js.
//! Only these paths (and the open book) exist under `inkreel://app/`; nothing comes from the network.

macro_rules! assets {
    ($($path:literal => $mime:literal),* $(,)?) => {
        /// (path, content type, bytes)
        pub const ASSETS: &[(&str, &str, &[u8])] = &[
            $(($path, $mime, include_bytes!(concat!("../web/", $path)))),*
        ];
    };
}

assets! {
    "reader.html" => "text/html; charset=utf-8",
    "reader.css" => "text/css; charset=utf-8",
    "reader.js" => "text/javascript; charset=utf-8",
    "foliate-js/view.js" => "text/javascript; charset=utf-8",
    "foliate-js/epub.js" => "text/javascript; charset=utf-8",
    "foliate-js/epubcfi.js" => "text/javascript; charset=utf-8",
    "foliate-js/paginator.js" => "text/javascript; charset=utf-8",
    "foliate-js/fixed-layout.js" => "text/javascript; charset=utf-8",
    "foliate-js/progress.js" => "text/javascript; charset=utf-8",
    "foliate-js/overlayer.js" => "text/javascript; charset=utf-8",
    "foliate-js/text-walker.js" => "text/javascript; charset=utf-8",
    "foliate-js/search.js" => "text/javascript; charset=utf-8",
    "foliate-js/vendor/zip.js" => "text/javascript; charset=utf-8",
}

pub fn get(path: &str) -> Option<(&'static str, &'static [u8])> {
    ASSETS.iter().find(|(p, _, _)| *p == path).map(|(_, m, b)| (*m, *b))
}

/// Book scripts must never run (foliate-js renders sections from same-origin `blob:` URLs, so a
/// sandbox can't stop them; see its README). Only our own files may run, and nothing may load
/// from outside `inkreel:` / `blob:` / `data:`. `blob:` documents inherit this policy.
pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline' blob: data:; \
    img-src 'self' blob: data:; font-src 'self' blob: data:; media-src 'self' blob: data:; \
    connect-src 'self' blob: data:; frame-src 'self' blob: about:; child-src 'self' blob:; worker-src 'none'; \
    object-src 'none'; form-action 'none'; base-uri 'none'";
