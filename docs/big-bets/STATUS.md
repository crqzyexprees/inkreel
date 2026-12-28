# Job 03: small extension engine — STATUS (after round 2, 2026-12-23)
Branch `big-bets/job-03` in worktree /home/user/repo/.claude/worktrees/agent-a5bb3b3a145e25299 (base library-search). Not pushed.

## Done
- `engine/` : Engine.java (stdin/stdout JSON lines), Replay.java (test-only canned answers), NetworkHelper.java (ours), trim.py, build.sh -> engine/dist/inkreel-engine.jar (24,341,154 bytes; not committed, dist/ is ignored).
- `crates/runner/src/engine.rs`: trait `SourceEngine` (sources, browse, filters, filtered search, resolve, details+chapters, web url, page list, image bytes, cover, settings get/set), implemented for `Client` (Suwayomi, default), `SlimClient`, and `AnyEngine`; `EngineKind::from_env()` reads INKREEL_ENGINE=slim.
- `crates/runner/src/slim.rs`: `SlimRunner`/`SlimClient` (spawns java, id tables in memory, loads `<root>/extensions/*.jar`).
- `crates/runner/examples/parity.rs`: same script through either engine, output comparable with diff.
- The app (`app/`) is NOT switched: it still uses `Client` directly.

## Measured (all "measured", this machine, 4 shared cores, JDK 21.0.13; load average noted)
Build: `engine/build.sh $W/suwa/suwa.jar` (W = big-bets/work/engine); `CARGO_TARGET_DIR=$B/target cargo build --release -j2 -p inkreel-runner --example parity` (B = big-bets/jobs/03).
- Size: engine jar 24.3 MB vs Suwayomi jar 183.0 MB (182,957,524 bytes). Runs on the 41 MB jlink runtime (work/engine/jre-min, no desktop module): jar + runtime = 65 MB.
- Stock start + idle memory, no extension, load avg 1.7-2.6 (`meas/stock-idle.txt`, work/engine/stock.sh): ready 6992 / 5034 / 4204 ms; RSS after 8 s 355 / 358 / 354 MB. Under load avg ~11: ready 11529, 12851 ms.
- Slim start, load avg ~11 (`meas/slim-start.txt`): ready line seen after 1253 / 1219 / 1144 / 1084 / 1094 ms; via Rust SlimRunner 957 ms. Idle RSS with MangaDex (62 sources) loaded, after GC: 82.3 MB (5 runs 82.3-82.5).
- 22 random extensions (seed 3, `meas/pick22.txt`) loaded, 24 sources, after GC: RSS 120.6 MB (goal < 130). `meas/slim-22.out`.
- After the full live script (incl. a 2.5 MB page image): slim RSS 134 MB (142-148 MB on the jlink runtimes), stock 418 MB.
- Live both-engines comparison, MangaDex EN 1.6.7, query "black jack ni yoroshiku" (`parity stock` vs `parity slim`, files meas/stock-live.txt, meas/slim-live.txt): 135 lines each (14 filters, 10 settings, a setting changed and restored, popular 20, search 4, filtered search 4, details, 70 chapters, web url, cover sha256, 37 pages, page 0 sha256). After removing the cover-URL column (stock returns its own /api/v1/manga/N/thumbnail path): 0 lines differ. Cover and page bytes identical (sha256 b7721f9e..., 373ad46b...). Same on jre-min and jre.
- Settings file written by slim == file written by stock (diff of settings/source_2499283573021220255.xml, comment line aside).
- FINDING: stock Suwayomi with MangaDex 1.6.7 installed from the APK (its dex2jar conversion, `installExternalExtension`) fails `source.filters` with `InstantiationError: Filter$Text` (meas/stock-live-converted-apk.err; converted jar saved as meas/mangadex-dex2jar.jar). For the comparison I replaced that jar with the index's published JVM jar; then stock works. Adding the Keiyoushi repo by URL from stock gave HTTP 404 here (sandbox network), so install-from-repo in stock was not tested.
- `cargo test --release -p inkreel-runner`: 26 passed, 0 failed, 1 ignored (meas/cargo-test.txt). The rest of the workspace (app) was not built or tested this round.

## Round 2 (same day)
### Done
- Wide comparison harness: `engine/test/Fit.java` + `engine/test/Agent.java` (Java agent: Jsoup reports every CSS selector an extension asks for; Fit builds a page that satisfies them, repeats until no new selectors, saves the page; then popular, search, details, chapters, page list are run and written out). Stock side = the full unmodified Suwayomi jar's classes in the same test host (fit); small side = inkreel-engine.jar fed the saved pages (replay). NOTE: the stock side here is Suwayomi's classes, not its GraphQL/database layer; that layer was compared live on MangaDex in round 1.
- App wired: `app/src/runner_handle.rs`, `reader.rs`, `pages.rs` now hold `AnyEngine`/`AnyRunner`; `INKREEL_ENGINE=slim` starts the small engine (jar from `INKREEL_ENGINE_JAR`, else `inkreel-engine.jar` beside the Suwayomi jar). Default unchanged (Suwayomi).
- Images and covers now cross as files in the engine's temp folder (no base64).
- Install/update/uninstall from the Repo index for the small engine (`slim.rs`: add_repo -> repos.txt, refresh reads index.pb incl. the jar URL (field 501), version, icon, lang, 18+ flag; jar saved as extensions/<pkg>.jar + <pkg>.version). `repo.rs` RepoExtension gained version/lang/icon_url/jar_url/nsfw.

### Measured (load average 20-31 throughout: five jobs building)
- Wide comparison, random order (seed 7) over the 1,733 jars, 780 s budget x 3 shards: 664 extensions fitted on the stock side (meas/wide2.txt; raw: fit/stock-*.tsv, fit/slim-*.tsv, pages in fit/pages/).
  - 633 ran to the end on both sides (30 hit the 8 s timeout or failed to load on one side: 17 stock, 21 small; 1 missing).
  - Results (popular, search, details, chapters, page list) identical: 624 of 633 (98.6%).
  - Parsed real items (popular or search): 194 of 633 = 31% (trial: 21 of 300 = 7%); 192 of those identical.
  - Parsed chapters: 160 (159 identical). Parsed page lists: 219 (219 identical). Parsed anything real: 348 (344 identical). Full chain items+chapters+pages: 22 (21 identical).
  - The 39 that differed or timed out were ALL rerun alone (meas/wide-rerun.txt; my round-2 note said 18, which was a miscount): 31 ran on both sides, 28 identical. The 3 others: en.eggporncomics differs only by a "now" timestamp the extension puts in the upload date; pt.mangadash is identical when run alone, 4 runs (the difference was cross-talk in the loaded run); es.ichijou gives different errors from run to run on the SAME engine (stock run 1 != stock run 2; small run 2 == stock run 1), so it is the extension that is not repeatable. 8 timed out on at least one side (5 on both, 2 stock only, 1 small only), under load. So: no difference between the engines is left unexplained among those that ran on both.
  - Request lists are NOT a valid comparison in this run: a timed-out extension's leftover thread keeps writing into the shared request log (only 278 of 633 request lists matched). Fix: per-extension log keyed by thread.
  - Why 69% parse no items: 243 of 646 use JSON APIs (generic JSON answer; only 15 parsed), and many HTML ones throw NullPointerException in their own parsing (selectors learned, but pages built from them still miss something: sibling/position selectors, script contents, attributes read without a selector).
  - The numbers above were produced with Fit.java as of commit f2d78f5 plus the random shuffle (5 fitting rounds). The committed Fit.java now has 12 rounds and side-by-side elements for "a + b"; that version was only tried on 3 extensions (no gain).
- After the change to file-based pictures: live MangaDex script through the small engine again, 0 lines differ from the stock output of round 1 (popular list left out, it changes with time); temp folder empty afterwards; RSS after the script 129 MB (was 134). meas/slim-live2.txt.
- Install from the index (parity install ..., meas/install.txt): index.pb read through the new code: 1,743 extensions, MangaDex 1.6.7, lang=all, 18+ flag set. The jar download then FAILED HERE with InvalidCertificate(UnknownIssuer): this sandbox's proxy re-signs github.com and the app's HTTP client trusts only public roots. Same client settings as the existing repo code; expected to work on a normal machine; NOT verified. Uninstall therefore also not exercised.
- cargo build --release -p inkreel-runner and the parity example: ok (3m50s under load).
- ROUND 3: app build finished (28m32s under load). Autopilot run on the small engine, headless: `INKREEL_ENGINE=slim INKREEL_ENGINE_JAR=<repo>/engine/dist/inkreel-engine.jar INKREEL_DATA_DIR=auto/data INKREEL_AUTOPILOT=auto/p2.txt ICED_BACKEND=tiny-skia xvfb-run -a -s "-screen 0 1280x800x24" target/release/inkreel` (p1.txt first creates the Profile; then MangaDex's jar copied to auto/data/profiles/1/runner/extensions/eu.kanade.tachiyomi.extension.all.mangadex.jar). Both runs exit 0. Log auto/p2.log, screenshots auto/shots/01..08. Seen: engine ready in 1819 ms; Browse lists MangaDex (EN); popular grid with covers; search "black jack ni yoroshiku" = 4 results; "Give My Regards to Black Jack" opens with details and 127 chapters; reader shows page 1 of 60 and the next page; Source settings open, Data saver switched on then off; after quit `pgrep -f inkreel-engine.jar` = 0. Not looked into: a few covers on the popular screen still blank 8 s in. Not tried on the small engine: Extensions screen (install needs github.com, blocked here), downloads, Library Update, backup restore.

### Next round
1. Autopilot on the small engine for the rest of the app: Extensions screen/install on a normal network, downloads, Library Update, backup restore; look at the blank covers.
2. Fit data-feed (JSON) extensions: build the answer from the fields the decoder reports missing; fix the HTML generator's NullPointer cases; per-thread request logs so requests can be compared; run all 1,733; rerun every mismatch alone.
3. Run the stock side through Suwayomi's real server (start it with engine/out first on the class path so the canned pages reach it) for the extensions that parse.
4. Cookies, Cloudflare via the system web view, packaging with the 41 MB runtime, idle-machine numbers against v1.3.0.

## Not done / weak (round 1 list, see also Next)
- Broad both-engines comparison with pages that fit each extension: NOT done. Only 1 extension compared (live). Trial's 21-of-300 weakness stands.
- App not wired to the trait; autopilot not run. Extension install/update/uninstall for slim (download jar from index, verify) not written. Icons, NSFW flag (comes from the index).
- NetworkHelper is a minimal one: no Cloudflare solving, no cookies kept between starts, no web view. Image unscrambling / QuickJS untested.
- Images cross as base64 JSON (memory spike: 134 MB after a 2.5 MB page). Use a binary frame or a temp file.
- Old-profile jars made by dex2jar: entry class found by scanning (code written, untested).
- Not measured on an idle machine or against the v1.3.0 AppImage.

## Next round
1. Replay on both sides: run stock Suwayomi with `engine/out` first on the classpath (our NetworkHelper + Replay tap) so both engines get the same canned pages; generate pages per extension by recording the CSS selectors/JSON keys each asks for (instrumented Jsoup) and building a page that satisfies them; compare over all 1,733.
2. Wire app/ to `AnyEngine` behind INKREEL_ENGINE=slim; run autopilot.
3. Install/update from the index in Rust; binary image frames; cookies; Cloudflare through the system web view.
4. Package: jlink runtime + engine jar in the AppImage; measure against v1.3.0 on an idle machine.

## Needs the owner
- Does MangaDex's filter list work in your v1.3.0 with the current MangaDex 1.6.7? Here stock failed on the converted APK (above).
- OK to bundle a jlink runtime (41 MB, GPLv2+Classpath exception, as today's Java) instead of relying on system Java?
- An idle laptop run of the numbers (commands on the result page).
Last commit: 2dd7ade on big-bets/job-03 (round 3 changed no code)
