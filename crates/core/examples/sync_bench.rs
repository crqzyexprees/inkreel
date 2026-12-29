//! `cargo run --release -p inkreel-core --example sync_bench -- [manga] [chapters each] [read each]`
//! Two real Profile databases syncing through a folder: time and bytes. The Library is made up
//! (for size and time only): by default 10,000 manga, 30 chapters each, 10 of them read.

use std::time::Instant;

use inkreel_core::library::{MangaDetails, SourceChapter};
use inkreel_core::sync::SyncKey;
use inkreel_core::{DataDir, ProfileStore, Profiles};

fn device(root: &std::path::Path, name: &str) -> ProfileStore {
    let profiles = Profiles::open(DataDir::new(root.join(name))).unwrap();
    let p = profiles.create("Reader", None).unwrap();
    profiles.open_store(p.id).unwrap()
}

fn timed<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let out = f();
    println!("{what}: {:.2} s", t.elapsed().as_secs_f64());
    out
}

fn main() {
    let mut args = std::env::args().skip(1).map(|a| a.parse::<i64>().unwrap());
    let (n, per, read) = (args.next().unwrap_or(10_000), args.next().unwrap_or(30), args.next().unwrap_or(10));
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("shared");
    std::fs::create_dir_all(&folder).unwrap();
    let key = SyncKey::generate();
    let (a, b) = (device(root.path(), "a"), device(root.path(), "b"));

    timed("making the Library on device A", || {
        let cats: Vec<i64> = (0..8).map(|c| a.create_category(&format!("Category {c}")).unwrap()).collect();
        for m in 0..n {
            let url = format!("/title/{:08x}-4c1d-4b6e-9f0a-{:012x}", m * 2654435761, m);
            let id = a
                .upsert_manga(&MangaDetails {
                    source: 2499283573021220255,
                    url: url.clone(),
                    title: format!("A reasonably long manga title, volume {m}"),
                    author: Some("Author Name".into()),
                    artist: Some("Artist Name".into()),
                    description: Some("Two or three sentences of description, as a Source would give. ".repeat(3)),
                    genre: vec!["Action".into(), "Drama".into(), "Slice of Life".into()],
                    status: 1,
                    thumbnail_url: Some(format!("https://covers.example/{m}/cover.512.jpg")),
                })
                .unwrap();
            a.set_favorite(id, true).unwrap();
            a.set_manga_categories(id, &[cats[(m % 8) as usize]]).unwrap();
            let list: Vec<SourceChapter> = (0..per)
                .map(|c| SourceChapter {
                    url: format!("/chapter/{:08x}-77aa-4e0b-8d21-{:012x}", c * 40503 + m, m * 1000 + c),
                    name: format!("Vol.{} Ch.{c} - Chapter title", c / 10 + 1),
                    scanlator: Some("Some Group".into()),
                    date_upload: 1_760_000_000_000 + c * 86_400_000,
                    chapter_number: c as f64,
                    source_order: per - c,
                })
                .collect();
            a.sync_chapters(id, &list).unwrap();
            let ch = a.chapters(id).unwrap();
            let ids: Vec<i64> = ch.iter().take((read - 1).max(0) as usize).map(|c| c.id).collect();
            a.set_chapters_read(&ids, true).unwrap();
            if let Some(c) = ch.get((read - 1).max(0) as usize) {
                a.record_progress(c.id, 9, false, 240_000).unwrap();
            }
        }
    });

    let r = timed("device A, first sync (note every change, write its file)", || a.sync_with_folder(&folder, &key).unwrap());
    println!("  {r:?}");
    let r = timed("device B, first sync (empty Profile takes everything)", || b.sync_with_folder(&folder, &key).unwrap());
    println!("  {r:?}");
    assert_eq!(a.library().unwrap().len(), b.library().unwrap().len());

    // A normal sync: read one chapter on B, carry on from A.
    let lib = b.library().unwrap();
    let m = &lib[lib.len() / 2];
    let ch = b.chapters(m.id).unwrap();
    let next = ch.iter().find(|c| !c.read && c.last_page_read > 0).unwrap();
    b.record_progress(next.id, 14, false, 90_000).unwrap();
    let r = timed("device B, normal sync after reading to page 15 of one chapter", || b.sync_with_folder(&folder, &key).unwrap());
    println!("  {r:?}");
    let r = timed("device A, normal sync (takes that one change)", || a.sync_with_folder(&folder, &key).unwrap());
    println!("  {r:?}");
    let ma = a.find_manga(m.source, &m.url).unwrap().unwrap();
    let got = a.chapters(ma).unwrap().into_iter().find(|c| c.url == next.url).unwrap();
    assert_eq!(got.last_page_read, 14, "device A carries on at the same page");
    let r = timed("device A, sync with nothing new anywhere", || a.sync_with_folder(&folder, &key).unwrap());
    println!("  {r:?}");
    let r = timed("device B, sync with nothing new on B (A's file changed)", || b.sync_with_folder(&folder, &key).unwrap());
    println!("  {r:?}");
    assert_eq!(inkreel_core::sync::state_digest(&a.sync_state().unwrap()), inkreel_core::sync::state_digest(&b.sync_state().unwrap()));
    println!("both devices hold the same state: yes; device A carries on at page 15: yes");
    for e in std::fs::read_dir(&folder).unwrap() {
        let e = e.unwrap();
        println!("  in the folder: {} ({} bytes)", e.file_name().to_string_lossy(), e.metadata().unwrap().len());
    }
    for d in ["a", "b"] {
        let p = root.path().join(d).join("profiles/1/profile.db");
        println!("  profile.db on device {d}: {} bytes", std::fs::metadata(p).unwrap().len());
    }
}
