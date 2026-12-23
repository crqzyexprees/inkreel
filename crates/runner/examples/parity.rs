//! Run the same calls through either engine and print what came back, one line per fact, with the
//! engines' own ids left out, so the two outputs can be compared with `diff`.
//!
//!   parity slim  <java> <inkreel-engine.jar> <runner-dir> <source-id> <query> [extension.jar ...]
//!   parity stock <http://127.0.0.1:port>                  <source-id> <query>
//!
//! With INKREEL_PARITY_INSTALL=1 the stock engine first installs MangaDex from the Keiyoushi repo.

use inkreel_runner::{Client, Filter, Listing, PrefChange, PrefKind, SlimConfig, SlimRunner, SourceEngine};
use sha2::{Digest, Sha256};

type R = Result<(), Box<dyn std::error::Error>>;

async fn script<E: SourceEngine>(e: &E, source: i64, query: &str) -> R {
    let t = std::time::Instant::now();
    let src = e.sources().await?.into_iter().find(|s| s.id == source).ok_or("source not loaded")?;
    println!("source name={} lang={} latest={} configurable={}", src.name, src.lang, src.supports_latest, src.is_configurable);
    let mut filters = e.source_filters(source).await?;
    for f in &filters.filters {
        println!("filter {f:?}");
    }
    let prefs = e.source_preferences(source).await?;
    for p in &prefs {
        println!("pref {p:?}");
    }
    // Change one setting and put it back (a switch if there is one).
    if let Some(p) = prefs.iter().find(|p| matches!(p.kind, PrefKind::Switch(_))) {
        let PrefKind::Switch(was) = p.kind else { unreachable!() };
        let after = e.set_source_preference(source, p.position, &PrefChange::Switch(!was)).await?;
        println!("pref-changed {:?}", after.iter().find(|x| x.position == p.position).map(|x| &x.kind));
        let back = e.set_source_preference(source, p.position, &PrefChange::Switch(was)).await?;
        println!("pref-restored {:?}", back.iter().find(|x| x.position == p.position).map(|x| &x.kind));
    }
    let show = |tag: &str, p: &inkreel_runner::MangaPage| {
        println!("{tag} next={} n={}", p.has_next_page, p.mangas.len());
        for m in &p.mangas {
            println!("{tag} {} | {} | {:?}", m.url, m.title, m.thumbnail_url);
        }
    };
    show("popular", &e.browse(source, Listing::Popular, 1, None).await?);
    let found = e.browse(source, Listing::Search, 1, Some(query)).await?;
    show("search", &found);
    // The first checkbox inside a group, switched on.
    let pos = filters.filters.iter().enumerate().find_map(|(i, f)| match f {
        Filter::Group { filters, .. } => filters.iter().position(|c| matches!(c, Filter::CheckBox { .. })).map(|j| (i, Some(j))),
        _ => None,
    });
    if let Some(pos) = pos {
        if let Some(Filter::CheckBox { state, name }) = filters.get_mut(pos) {
            *state = true;
            println!("filtering by {name}");
        }
        show("filtered", &e.search_filtered(source, 1, query, &filters).await?);
    }
    let Some(first) = found.mangas.first() else { return Ok(()) };
    let known = e.resolve_manga(source, &first.url, &first.title).await?;
    let (m, chapters) = e.fetch_manga(known.id, true, true).await?;
    println!(
        "details url={} title={} author={:?} artist={:?} status={} genre={:?} thumb={:?} web={:?}\ndescription {:?}",
        m.url, m.title, m.author, m.artist, m.status, m.genre, m.thumbnail_url, m.real_url, m.description
    );
    println!("chapters n={}", chapters.len());
    for c in &chapters {
        println!("chapter {} | {} | {:?} | {} | {} | {}", c.url, c.name, c.scanlator, c.upload_date, c.chapter_number, c.source_order);
    }
    println!("web {:?}", e.manga_web_url(known.id).await?);
    let cover = e.thumbnail(known.id).await?;
    println!("cover bytes={} sha256={}", cover.len(), hex::encode(Sha256::digest(&cover)));
    // The oldest chapters are the likeliest to be hosted by the Source itself.
    for c in chapters.iter().rev().take(4) {
        match e.chapter_pages(c.id).await {
            Ok(pages) if !pages.is_empty() => {
                println!("pages chapter={} n={}", c.url, pages.len());
                let img = e.get_bytes(&pages[0]).await?;
                // Image hosts differ per request, so compare the picture, not where it came from.
                println!("page0 bytes={} sha256={}", img.len(), hex::encode(Sha256::digest(&img)));
                break;
            }
            Ok(_) => println!("pages chapter={} n=0", c.url),
            Err(err) => println!("pages chapter={} error={err}", c.url),
        }
    }
    eprintln!("script took {} ms", t.elapsed().as_millis());
    Ok(())
}

#[tokio::main]
async fn main() -> R {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("slim") => {
            let mut cfg = SlimConfig::new(a[2].clone().into(), a[3].clone().into(), a[4].clone().into());
            if let Ok(x) = std::env::var("INKREEL_ENGINE_JVM_ARGS") {
                cfg.jvm_args = x.split_whitespace().map(str::to_owned).collect();
            }
            let runner = SlimRunner::start(&cfg).await?;
            eprintln!("slim engine ready in {} ms", runner.ready_ms);
            let t = std::time::Instant::now();
            for jar in &a[7..] {
                let n = runner.client().load_jar(std::path::Path::new(jar)).await?.len();
                eprintln!("loaded {jar}: {n} sources in {} ms", t.elapsed().as_millis());
            }
            let r = script(runner.client(), a[5].parse()?, &a[6]).await;
            if let Some(pid) = runner.pid() {
                let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
                for l in status.lines().filter(|l| l.starts_with("VmRSS") || l.starts_with("VmHWM")) {
                    eprintln!("slim engine {l}");
                }
            }
            r
        }
        Some("stock") => {
            let c = Client::new(a[2].clone())?;
            if std::env::var("INKREEL_PARITY_INSTALL").is_ok() {
                c.add_repo("https://raw.githubusercontent.com/keiyoushi/extensions/repo/index.min.json").await?;
                let exts = c.refresh_extensions().await?;
                let md = exts.iter().find(|x| x.name == "MangaDex").ok_or("MangaDex not in repo")?;
                eprintln!("MangaDex {} installed={}", md.version_name, md.is_installed);
                if !md.is_installed {
                    c.install_extension(&md.pkg_name).await?;
                }
            }
            script(&c, a[3].parse()?, &a[4]).await
        }
        // parity install <java> <inkreel-engine.jar> <runner-dir> <index.pb url> <extension name>
        Some("install") => {
            let runner = SlimRunner::start(&SlimConfig::new(a[2].clone().into(), a[3].clone().into(), a[4].clone().into())).await?;
            let c = runner.client();
            c.add_repo(&a[5]).await?;
            let exts = c.refresh_extensions().await?;
            let e = exts.iter().find(|e| e.name == a[6]).ok_or("not in the Repo")?;
            println!("{} extensions in the Repo; {} {} lang={} nsfw={} installed={}", exts.len(), e.name, e.version_name, e.lang, e.is_nsfw, e.is_installed);
            c.install_extension(&e.pkg_name).await?;
            let after = c.extensions().await?;
            let e = after.iter().find(|e| e.name == a[6]).ok_or("gone")?;
            println!("after install: installed={} update={} sources={}", e.is_installed, e.has_update, c.sources().await?.len());
            c.uninstall_extension(&e.pkg_name).await?;
            println!("after uninstall: sources={}", c.sources().await?.len());
            Ok(())
        }
        _ => Err("usage: parity slim|stock|install ...".into()),
    }
}
