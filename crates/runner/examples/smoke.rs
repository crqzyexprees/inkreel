//! End-to-end check of the runner: start it, add a repo, install an extension, browse,
//! resolve a manga by (source, url), list chapters, and download the first page.
//!
//! cargo run -p inkreel-runner --example smoke -- <runner-dir> [source-id url title]

use inkreel_runner::{Listing, Runner, RunnerConfig, Runtime};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let root = std::path::PathBuf::from(args.get(1).expect("runner dir"));
    let runtime = Runtime::locate(&root)?;
    if !runtime.jar_present() {
        println!("downloading runner {} ...", inkreel_runner::SUWAYOMI_VERSION);
        runtime.download_jar(|_, _| {}).await?;
    }
    let t = std::time::Instant::now();
    let runner = Runner::start(&RunnerConfig::new(runtime, root.join("profile"))).await?;
    println!("runner ready in {:.1}s", t.elapsed().as_secs_f32());
    let c = runner.client();

    c.add_repo("https://raw.githubusercontent.com/keiyoushi/extensions/repo/index.min.json").await?;
    let exts = c.refresh_extensions().await?;
    println!("{} extensions available", exts.len());
    let mangadex = exts.iter().find(|e| e.name == "MangaDex").expect("MangaDex in repo");
    if !mangadex.is_installed {
        c.install_extension(&mangadex.pkg_name).await?;
    }
    let sources = c.sources().await?;
    let en = sources.iter().find(|s| s.name == "MangaDex" && s.lang == "en").expect("MangaDex (en)");
    println!("source {} = {}", en.display_name, en.id);

    let page = c.browse(en.id, Listing::Popular, 1, None).await?;
    println!("popular: {} manga, first = {:?}", page.mangas.len(), page.mangas.first().map(|m| &m.title));

    let (source, url, title) = match args.get(2..5) {
        Some([s, u, t]) => (s.parse()?, u.clone(), t.clone()),
        _ => {
            let m = &page.mangas[0];
            (m.source_id, m.url.clone(), m.title.clone())
        }
    };
    let t = std::time::Instant::now();
    let manga = c.resolve_manga(source, &url, &title).await?;
    let (manga, chapters) = c.fetch_manga(manga.id, true, true).await?;
    println!(
        "{}: {} chapters, status {}, fetched in {:.1}s",
        manga.title,
        chapters.len(),
        manga.status,
        t.elapsed().as_secs_f32()
    );
    let first = chapters.iter().max_by_key(|c| c.source_order).expect("a chapter");
    let pages = c.chapter_pages(first.id).await?;
    let img = c.get_bytes(&pages[0]).await?;
    println!("chapter {:?}: {} pages, first page {} KB", first.name, pages.len(), img.len() / 1024);
    runner.stop().await;
    Ok(())
}
