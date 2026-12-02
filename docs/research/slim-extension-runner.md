# Research: a slim extension runner to replace Suwayomi

Date: 2026-12-01. Status: research only, nothing built. This is the first post-v1 task (see `docs/PROGRESS.md`). Related: ADR 0001 (JVM extension host), ADR 0004 (Apache-2.0, no copyleft deps).

**Labels used below:** **[measured]** = run or counted on this machine for this note. **[source]** = read in the code or docs at the linked URL. **[estimate]** = my judgement, not measured.

## TL;DR

- **Recommendation.** Build a small Kotlin/JVM host of our own, "option b" below. It has:
  - no server, no DB, no web UI and no CEF;
  - a **framed JSON-RPC protocol over stdin/stdout** to Rust;
  - Suwayomi's AndroidCompat shims and extension loader, trimmed (MPL-2.0 files stay MPL, in their own module);
  - Mihon's Apache-2.0 network code, **quickjs4j** in place of GraalJS, and a **jlink runtime plus a JDK 25 AOT cache**.
- **WebView and Cloudflare.** WebView calls and Cloudflare challenges are sent to Rust, which opens a `wry` window (WebKitGTK now, WebView2 on Windows; the same stack ADR 0005 already adds for novels). The design follows M-Extension-Server's "remote WebView" idea.
- **Expected gains [estimate].**
  - Runner download: ~183 MB jar → **~20–30 MB**.
  - Idle RAM: 320–400 MB → **~100–170 MB**.
  - Time to ready: 1.5 s → **~0.4–0.8 s**.
  - Cloudflare-protected sources would *start working*. Today they fail: see the Cloudflare section.
- **Effort [estimate].** ~30–45 developer-days to reach parity, plus an ongoing compatibility sweep.
- **De-risk first (2–3 days).** Build a throwaway host that loads one dex2jar'd extension (MangaDex) with only the core libraries on the classpath. Measure RSS and time-to-first-result, then run the same calls against Suwayomi and compare the results.

---

## 1. What a minimal runner must provide

### How Suwayomi runs an extension today [source]

1. **Install.** The APK's manifest `meta-data` is read with `apk-parser`:
   - `tachiyomi.extension.class` / `.factory`, `tachiyomix.extensionLib` and the NSFW / content-warning flags;
   - lib versions 1.3–1.6 are accepted;
   - the signature hash is checked.

   `classes.dex` is then converted to a jar with **dex2jar** (`de.femtopedia.dex2jar` 2.4.x, Apache-2.0). Finally `BytecodeEditor` (ASM) rewrites references to `java.text.SimpleDateFormat`, `Calendar`, `TimeZone` and `NumberFormat` so they point to Android-behaving replacements in `xyz.nulldev.androidcompat.replace`. Code: [PackageTools.kt](https://github.com/Suwayomi/Suwayomi-Server/blob/v2.4.2373/server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/PackageTools.kt), [BytecodeEditor.kt](https://github.com/Suwayomi/Suwayomi-Server/blob/v2.4.2373/server/src/main/kotlin/suwayomi/tachidesk/manga/impl/util/BytecodeEditor.kt).
2. **Load.** Each extension jar gets its own `ChildFirstURLClassLoader`. Suwayomi then calls `Class.forName(className)` and `newInstance()` and gets back a `Source` or a `SourceFactory`.
3. **Android shims (`AndroidCompat`).** These are 311 Java/Kotlin files: [AndroidCompat](https://github.com/Suwayomi/Suwayomi-Server/tree/v2.4.2373/AndroidCompat).
   - An AOSP `android.jar` (API 30) supplies stubs, with the shimmed classes deleted (`getAndroid.sh`).
   - Real implementations cover:
     - `Context`/`Application`;
     - `SharedPreferences`, as a `JavaSharedPreferences` file store;
     - `androidx.preference.*`, used for source settings screens;
     - `android.graphics.Bitmap/BitmapFactory/Canvas/Paint`, on AWT;
     - `Uri`, `Base64`, `Log`, `Html`, `org.json`;
     - `android.webkit.*`, on KCEF/Chromium;
     - `app.cash.quickjs.QuickJs`, on **GraalJS**;
     - `PathClassLoader`.
4. **Dependency injection.** Extensions call `Injekt.get<NetworkHelper>()`, `Injekt.get<Json>()` and `Injekt.get<Application>()`. Suwayomi now provides these through Koin, using the MIT [injekt-koin](https://github.com/null2264/injekt-koin) bridge; see [AppModule.kt](https://github.com/Suwayomi/Suwayomi-Server/blob/v2.4.2373/server/src/main/kotlin/eu/kanade/tachiyomi/AppModule.kt).
5. **Network.** One OkHttp 5 client. Extensions are locked to OkHttp major version 5. It has:
   - a persistent cookie jar;
   - a user-agent interceptor;
   - an uncaught-exception interceptor;
   - a Cloudflare interceptor.

   See [NetworkHelper.kt](https://github.com/Suwayomi/Suwayomi-Server/blob/v2.4.2373/server/src/main/kotlin/eu/kanade/tachiyomi/network/NetworkHelper.kt).
6. **Cloudflare.** Suwayomi's [CloudflareInterceptor](https://github.com/Suwayomi/Suwayomi-Server/blob/v2.4.2373/server/src/main/kotlin/eu/kanade/tachiyomi/network/interceptor/CloudflareInterceptor.kt) only calls an external **FlareSolverr**. `flareSolverrEnabled` defaults to `false` ([ServerConfig.kt](https://github.com/Suwayomi/Suwayomi-Server/blob/v2.4.2373/server/server-config/src/main/kotlin/suwayomi/tachidesk/server/ServerConfig.kt)), and Inkreel also sets `kcefEnabled=false`. **So in Inkreel today, challenged sources fail with "Cloudflare bypass currently disabled", and extensions that open a WebView fail too.** Mihon itself solves the challenge in a WebView by waiting for the `cf_clearance` cookie: [Mihon CloudflareInterceptor](https://github.com/mihonapp/mihon/blob/main/core/common/src/main/kotlin/eu/kanade/tachiyomi/network/interceptor/CloudflareInterceptor.kt) (Apache-2.0).

### What the Suwayomi jar is made of [measured: 183 MB jar, 165 MB of compressed entries]

| Part | MB | A slim runner needs it? |
|---|---:|---|
| GraalJS/Truffle (only behind the `QuickJs` shim) | 34.9 | **No**: use quickjs4j (~0.8 MB, Apache-2.0, [repo](https://github.com/roastedroot/quickjs4j)) |
| Server: Javalin, Jetty, GraphQL, Exposed, H2, Postgres, Jackson, Batik, WebUI… | 34.1 | No |
| Android `res/` + `resources.arsc` (wallpapers etc.) | 15.8 | Almost none |
| Noto fonts (7.7 MB is colour emoji) | 15.6 | Optional: only for `Canvas.drawText`; system fonts can stand in |
| KCEF/JCEF + JNA + JOGL | 15.5 | No (WebView goes to Rust) |
| ICU4J | 14.1 | Probably not (`icu4j-charset` at most) |
| BouncyCastle | 6.5 | Probably yes, without `pqc` (~3.5 MB) |
| Kotlin stdlib + reflect, kotlinx | 7.8 | Yes |
| Android shims and stubs | 3.3 | Yes |
| dex2jar + ASM + apk-parser | 2.5 | Yes |
| OkHttp + Okio, RxJava 1, jsoup, Injekt/Koin | 3.2 | Yes |

The keep set comes to about **17–25 MB [measured from the jar's entries; the final size is an estimate]**.

### What extensions actually touch

I statically scanned `keiyoushi/extensions-source` HEAD (1,725 extensions; 763 of them build on a shared "multisrc" theme), following theme and lib dependencies **[measured]**:

| Feature | Extensions | Share |
|---|---:|---:|
| Preferences (`ConfigurableSource` / `SharedPreferences`) | 537 | 31% |
| `android.graphics` (image descrambling in interceptors) | 201 | 12% |
| JS engine (`QuickJs` / synchrony) | 31 | 1.8% |
| `android.webkit` (WebView, `CookieManager`, `WebResourceResponse`) | ~28 | 1.6% |
| `lib/cronet` (Play-services Cronet loaded through `DexClassLoader`) | 5 | 0.3%: can't work on desktop; Suwayomi has no `DexClassLoader` either |

Cloudflare challenges depend on the site at runtime, so a static scan can't count them.

Notes on the numbers:
- One extension (`mangago`) calls `QuickJs.execute(bytecode)`. QuickJS bytecode can't run on a GraalJS shim, but can on a real QuickJS (quickjs4j).
- The new [Keiyoushi Runtime](https://github.com/keiyoushi/runtime) (Apache-2.0, created 2026-11-16) is a shared extension APK that registers modules in-process through `System.getProperties()`. Its only module so far, `webviewpatch`, patches Android's WebView, so on desktop it would just report "unsupported". A runner should still load it like any other extension and load it first.

### What Inkreel uses [source: `crates/runner/src/api.rs`]

- **Sources and browsing:** the source list; Popular / Latest / Search (query only, **no filters yet**).
- **Manga and chapters:** manga details plus the chapter list, chapter page list, page image bytes and thumbnails.
- **Extensions:** add a repo, list/refresh, install/uninstall/update.

Notes:
- Inkreel already reads repo indexes in Rust (`repo.rs`).
- It doesn't use source preferences yet. Mihon Backups carry them, and `tachibk` keeps them as raw bytes.
- The `introduce()` hack, which restores a fake backup so Suwayomi learns a manga's id, exists only because Suwayomi keeps state. A **stateless** runner takes `(sourceId, SManga/SChapter fields)` directly, so the hack and Suwayomi's id-mapping go away.

**Minimum surface for the new runner:**
- **Load and install:** `installApk(path) → {pkg, libVersion, nsfw, sources[]}`, which runs dex2jar and caches the jar by SHA-256; `load(pkg)`; `unload(pkg)`.
- **Catalogue calls:** `sources`, `popular/latest/search(sourceId, page, query, filters)`, `details`, `chapters`, `pages`, `imageUrl`.
- **Bytes:** `fetchImage(sourceId, page)` and `fetchThumbnail(sourceId, url)`, both through the source's own client, headers and interceptors.
- **Settings:** `getFilters`, `getPrefs` / `setPrefs`.
- **Callbacks into Rust:** `solveChallenge` and the WebView bridge.

---

## 2. Prior art

| Project | What it is | Licence | Status (GitHub, 2026-12-01) | Use for us |
|---|---|---|---|---|
| [kodjodevf/M-Extension-Server](https://github.com/kodjodevf/M-Extension-Server) | **Headless Mihon + Aniyomi extension runner**: AndroidCompat-derived, small HTTP API (`/dalvik`, with methods such as `getPopularManga`, `getChapterList`, `getPageList`, `preferencesManga`), quickjs4j, and a **remote WebView**: every `android.webkit.WebView` an extension creates runs in the *client's* WebView over a WebSocket, cookies shared both ways, Cloudflare solved there. Mangayomi uses it on desktop as a separate Java process. | MPL-2.0, **but its release bundles include NewPipe Extractor (GPL-3.0)** | Active (v1.1.1, 2026-11-16); 6 stars; one maintainer | **The best reference design.** Desktop bundles are ~132–138 MB with JRE and JCEF; the iOS jar without Chromium is **48 MB** ([releases](https://github.com/kodjodevf/M-Extension-Server/releases)). Don't ship its binaries (GPL); copying or porting MPL files is fine. |
| [kodjodevf/mangayomi](https://github.com/kodjodevf/mangayomi) | Flutter reader with its own Dart/JS sources; runs Mihon APKs through [m_extension_server](https://github.com/kodjodevf/m_extension_server) (Dalvik in-process on Android, OpenJDK Zero on iOS, a Java process on desktop) | Apache-2.0 | Active (v0.9.97, 2026-11-20) | Shows the approach works across platforms |
| [keiyoushi/extensions-inspector](https://github.com/keiyoushi/extensions-inspector) | Headless Tachidesk fork that only *inspects* APKs (extracts source metadata) | MPL-2.0 | **Archived** 2026-05 | Historical: proves a stripped Tachidesk boots headless |
| Suwayomi "Inspector" | No longer under the Suwayomi org; the Keiyoushi fork above is what remains | n/a | n/a | n/a |
| [keiyoushi/extensions-source](https://github.com/keiyoushi/extensions-source), [extensions-lib](https://github.com/keiyoushi/extensions-lib), [mihonapp/tachiyomix](https://github.com/mihonapp/tachiyomix) | Extension sources and source-api stubs | Apache-2.0 | Active | The API contract and our compatibility test corpus |
| [AngeloSha/uchiyomi](https://github.com/AngeloSha/uchiyomi/blob/HEAD/docs/DESKTOP.md) | Desktop app with a separate ~200 MB "extension engine" that appears to be Suwayomi-based; quotes **~750 MB RAM with 22 extensions** | MPL-2.0 | Active | Shows the Suwayomi approach costs the same elsewhere |
| Kotatsu parsers ([KotatsuApp, archived](https://github.com/KotatsuApp/kotatsu-parsers); the YakaTeam fork now redirects to [Gekkoushi/plugin-source](https://github.com/Gekkoushi/plugin-source)) | A *different* ecosystem: a JVM parser library (~1.3k sources), not Mihon APKs | **GPL-3.0** | Archived 2025-11 | Incompatible with ADR 0004, and not Mihon source ids |
| [Aidoku](https://github.com/Aidoku/Aidoku) / [aidoku-rs](https://github.com/Aidoku/aidoku-rs) / [Aidoku-Community/sources](https://github.com/Aidoku-Community/sources) | iOS reader whose sources are **Rust compiled to WASM** | App GPL-3.0; bindings MIT; sources Apache-2.0 | Active | Interesting for a future *additional* ecosystem (wasmtime in Rust), not a replacement |
| Tachiyomi-JS ports / a "source runner CLI" | None found beyond toys ([tachidb-js](https://repos.ecosyste.ms/hosts/GitHub/repositories/ollycrossley%2Ftachidb-js) manages extensions; it doesn't run them) | n/a | n/a | n/a |
| [Aniyomi](https://github.com/aniyomiorg/aniyomi) / [Komikku](https://github.com/komikku-app/komikku) | Android forks of Mihon; Aniyomi adds anime sources | Apache-2.0 | Aniyomi **archived** 2026-09; Komikku active | Android only. Relevant only if Inkreel adds anime sources: M-Extension-Server already runs Aniyomi APKs |

Licences of the building blocks:

| Building block | Licence |
|---|---|
| dex2jar fork ([ThexXTURBOXx/dex2jar](https://github.com/ThexXTURBOXx/dex2jar)) | Apache-2.0 |
| apk-parser | BSD-2 (archived) |
| OkHttp, Kotlin, RxJava | Apache-2.0 |
| jsoup | MIT |
| BouncyCastle | MIT-style |
| injekt-koin | MIT |
| KCEF | Apache-2.0, **archived** |

AndroidCompat's licence is mixed **[measured, by file headers]**:
- 247 headers are Apache-2.0, taken from AOSP.
- 17 files carry Suwayomi's MPL-2.0 header: `JavaSharedPreferences`, `androidx.preference.*`, the `replace/` date and number classes, `Toast`, `EditText`, `SafePath`.
- About 45 files have no header. Treat them as MPL; some go back to TachiWeb's Apache-2.0 code.

---

## 3. Approaches

| | a) Slim JVM host, stdio RPC | b) a + jlink + AOT cache | c) GraalVM native-image | d) No JVM: reimplement sources | e1) Fork/bundle M-Extension-Server | e2) Keep Suwayomi, trim it |
|---|---|---|---|---|---|---|
| **Time to ready** | ~0.6–1.0 s [estimate] | **~0.4–0.8 s** [estimate]; the AOT cache covers the runner's own classes but not extension classes (JEP 483 doesn't cache user-defined loaders; [work in progress](https://mail.openjdk.org/pipermail/leyden-dev/2026-January/002900.html)) | <0.1 s for the image; extension code is *interpreted* | instant | ~1–2 s [estimate] | 1.5 s (today) |
| **Idle RAM** | ~100–170 MB [estimate] | same as (a), slightly less | ~50–100 MB [estimate] | ~0 extra | ~200–300 MB [estimate, with JCEF classes] | 320–400 MB [measured earlier] |
| **Download** | jar ~20–30 MB + JRE | jar ~20–30 MB + jlink JRE ~45–60 MB [estimate] | ~60–120 MB image [estimate] | ~0 | 48 MB jar minimum (iOS build) + JRE | ~183 MB jar + JRE |
| **Compatibility** | ≈ Suwayomi's for the code paths we keep; **better** for Cloudflare and WebView sources (via Rust) | same as (a) | Unknown: experimental, and every library API extensions might call must be preserved | **Very low**: ~1,700 sites, constant breakage | ≈ (a), plus Aniyomi | today's level; Cloudflare broken without FlareSolverr |
| **Effort** | ~25–35 d | +3–5 d | ~(a) + 10–20 d, high risk | person-years, never finished | ~10–15 d (strip NewPipe/KCEF, adapt the API) but carries someone else's design | ~3–5 d (smaller JRE, `kcefEnabled=false` done) |
| **Licence** | Apache app + a separate MPL module: OK | same | same | fine | MPL fork OK; **GPL NewPipe must be removed** | as today |
| **Cloudflare / WebView** | Port Mihon's interceptor (Apache); `solveChallenge` and WebView RPC go to Rust's `wry` | same | same idea, if it runs at all | must be rewritten per site | already built (remote WebView over WebSocket) | needs FlareSolverr or KCEF (~243 MB) |

Notes on each approach:

- **a) Slim JVM host.**
  - **Protocol.** Use LSP-style `Content-Length` frames on stdin/stdout, with JSON for calls and a binary frame type for image bytes. Base64 would add 33%; a localhost HTTP port is the fallback for images only.
  - **Process.** One runner per open Profile, as today: its data directory holds that Profile's extension jars, preference files and cookie store.
  - **Ownership.** Rust keeps doing repo indexes, APK download and signature/trust checks. The JVM does dex2jar and execution.
- **b) jlink + AOT cache.**
  - **Runtime modules:** `java.base`, `java.desktop` (AWT for `Bitmap`, headless), `java.logging`, `java.xml`, `java.naming`, `jdk.unsupported`, `jdk.zipfs`. I couldn't measure the jlink size here: Fedora's JDK refuses runtime-image jlink because `java.security` is modified, so measure on CI.
  - **AOT cache.** Use JDK 25's one-step `-XX:AOTCacheOutput` (JEP 514) together with method profiles (JEP 515). It must be regenerated per JDK and per jar ([inside.java](https://inside.java/2026/01/09/run-aot-cache/)); generate it on first launch, the way Inkreel does with AppCDS today.
  - **CRaC** would restore in ~40 ms in vendor benchmarks, but it is **Linux-only** and needs Azul or a similar CRaC build, so it's out for Windows ([Azul docs](https://docs.azul.com/core/crac/crac-introduction)).
- **c) GraalVM native-image.**
  - **What changed since ADR 0001.** ADR 0001 says dynamic loading is impossible. That's no longer strictly true: GraalVM now has **experimental** `-H:+RuntimeClassLoading` ("Crema") ([doc](https://github.com/oracle/graal/blob/master/docs/reference-manual/native-image/RuntimeClassLoading.md), [guide](https://github.com/oracle/graal/blob/master/substratevm/docs/runtime-class-loading.md)).
  - **Limits.** Runtime-loaded classes run in an interpreter unless the Ristretto JIT is built in. Parallel class loading isn't supported, and `URLClassLoader` needs extra setup. Every package extensions might link against (OkHttp, jsoup, Kotlin, kotlinx, Rx, AndroidCompat) must be kept whole with `-H:Preserve`.
  - **Espresso** (Java on Truffle) is the other workaround, but it is large and slow to warm up. I didn't measure it.
  - **Verdict:** worth re-checking in 2027, not now.
- **d) No JVM.** This breaks ADR 0001's reason to exist. A middle path, "reimplement only the top themes such as Madara", still means maintaining scrapers forever and can't follow Keiyoushi's daily fixes.
- **e1) Fork or bundle M-Extension-Server.** The fastest way to *something*, but:
  - its API sends a Base64 APK with each call and is shaped for Mangayomi;
  - it has a single maintainer;
  - its desktop build pulls in JCEF;
  - its releases contain GPL code.

  It's better as a design and code reference: the remote-WebView protocol, the invoker and the preferences handling.

---

## 4. Recommendation

**Do (b): our own slim JVM host**, built in this order:

- **Keep:**
  - dex2jar + `BytecodeEditor`;
  - `ChildFirstURLClassLoader`;
  - an AndroidCompat subset (Context, prefs, preference classes, graphics, `Uri`/`Base64`/`Log`/`Html`, `org.json`, PathClassLoader);
  - Mihon-style `NetworkHelper` with OkHttp 5 and a persistent cookie jar;
  - an Injekt→Koin (or plain Injekt) registry;
  - a quickjs4j-backed `app.cash.quickjs` shim.
- **Drop:** the server, DB, GraphQL, GraalJS, KCEF, ICU, Android `res/` and the emoji fonts.
- **Licences.** Put Suwayomi-derived MPL files in a separate Gradle module, keep their headers, and say so in a NOTICE file. This matches ADR 0004 because MPL is file-level and only applies to those files (MPL-2.0 §3.3, "Larger Work"). Never copy code from GPL projects (NewPipe, Kotatsu).

### Milestones (developer-days are estimates)

| # | Milestone | Days |
|---|---|---:|
| M0 | **Spike and measure** (below). Go/no-go. | 2–3 |
| M1 | JVM host skeleton: Gradle, AndroidCompat subset, DI, class loading, stdio framing, `sources` / `popular` / `latest` / `search` / `details` / `chapters` / `pages` | 5–7 |
| M2 | Install pipeline: APK meta, lib-version check, dex2jar cache keyed by SHA-256, Keiyoushi Runtime loaded first; Rust keeps downloads and trust | 2–3 |
| M3 | Image and thumbnail bytes through the source client (binary frames), `android.graphics` interceptors, filters | 3–4 |
| M4 | Rust side: a `SourceRunner` trait in `crates/runner`, a new implementation next to the Suwayomi one (env switch), drop `introduce()`; a **differential test harness** that runs the same calls against both runners and compares the JSON | 4–5 |
| M5 | Source preferences: file-backed per Profile, exported for Backups (raw `tachibk` bytes) | 2–4 |
| M6 | Cloudflare (port Mihon's interceptor, `solveChallenge` → `wry` window with the runner's user agent) plus the WebView bridge (modelled on M-Extension-Server's remote WebView) | 6–9 |
| M7 | Packaging: jlink runtime per OS, AOT-cache training on first run, Windows path | 3–4 |
| M8 | Compatibility sweep: every Source in the test Backup, plus the 100 most-installed Keiyoushi extensions; fix gaps; retire Suwayomi | 5–10 |
| | **Total** | **~32–49** |

### Main risks

1. **Unknown shim gaps.** Suwayomi has years of fixes in AndroidCompat. Mitigation: start from its files rather than rewriting them, and rely on the M4 differential harness.
2. **WebView/Cloudflare fidelity.** `cf_clearance` is tied to the user agent and, often, to the TLS fingerprint. OkHttp's fingerprint differs from WebKitGTK's, so some sites may loop. The same holds on Android, and today Inkreel solves none of them.
3. **`wry` on Wayland and Windows** is already a risk named in ADR 0005, so this work shares it.
4. **Extension churn.** Examples: Keiyoushi Runtime, and `lib/cronet` (0.3% of extensions, unsolvable on desktop). Mitigation: watch Keiyoushi's `lib/` and `core/` for Android-only additions.
5. **Effort creep from preferences UI.** Keep M5 to storage only; a settings UI can come later.

### Measure first (M0)

1. Build a host with only the keep set on the classpath. Load MangaDex and one Madara-theme extension from Suwayomi's cached jars. Record:
   - **RSS** at idle, after Popular, and after 20 page images;
   - **time-to-first-Popular** with and without `-XX:AOTCache`.

   Measured floor on this machine (JDK 25, SerialGC, `-Xmx128m`): a bare JVM sits at **35 MB RSS** and starts in ~0.05 s; after one HTTPS request it's **~80 MB [measured]**.
2. Download size: jar plus jlink runtime, built on CI with an Adoptium JDK.
3. Compatibility baseline: run the user's Backup's Sources through Suwayomi now and record which fail and why, so the new runner is compared against real data.
4. Optional: run the M-Extension-Server iOS jar headless with the same two extensions as a second data point (not run for this note: untrusted binary).

**Expected gain vs today [estimate]:**

| | Today | Slim runner |
|---|---|---|
| Runner payload | ~183 MB jar + JRE (most of the ~250 MB bundle) | ~70–90 MB including the JRE |
| Idle RAM | 320–400 MB | ~100–170 MB |
| Time to ready | 1.5 s | ~0.4–0.8 s |
| Cloudflare / WebView sources | fail | work in most cases |
| 243 MB CEF download | possible | gone for good |
