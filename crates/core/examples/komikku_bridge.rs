//! A stand-in for the Komikku side, to try the bridge without a phone:
//!   komikku_bridge new-phone <file> <manga> <chapters>     a phone Library, as Komikku's sync file
//!   komikku_bridge phone-read <phone-file> <manga#> <chapter#> <page>   the phone reads (version + 1)
//!   komikku_bridge phone-sync <phone-file> <downloaded> <upload>   Komikku's merge and restore, then upload
//!   komikku_bridge inkreel-new <data-dir> <file>           an Inkreel Profile restored from that file
//!   komikku_bridge inkreel-read <data-dir> <manga#> <chapter#> <page>
//!   komikku_bridge bridge <data-dir> <downloaded> <upload>  Inkreel's bridge on the downloaded file
//!                                         (the one before is kept as <data-dir>/bridge-base)
//!   komikku_bridge show <file|data-dir> <manga#> <chapter#>
use inkreel_core::sync::{komikku, komikku_phone::StandInPhone};
use inkreel_core::{DataDir, ProfileStore, Profiles};
use tachibk::{Backup, BackupChapter, BackupManga};

fn now() -> i64 {
    inkreel_core::now_millis()
}
fn store(dir: &str) -> ProfileStore {
    let p = Profiles::open(DataDir::new(dir)).unwrap();
    let id = match p.list().unwrap().first() {
        Some(x) => x.id,
        None => p.create("Reader", None).unwrap().id,
    };
    p.open_store(id).unwrap()
}
fn urls(m: usize, c: usize) -> (String, String) {
    (format!("/manga/{m}"), format!("/manga/{m}/chapter/{c}"))
}
fn save(path: &str, b: &Backup) {
    std::fs::write(path, b.encode_gzip().unwrap()).unwrap();
}
fn phone(path: &str) -> StandInPhone {
    StandInPhone { db: Backup::read_file(path).unwrap(), synced: true, now_ms: now() }
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let n = |i: usize| a[i].parse::<usize>().unwrap();
    match a[0].as_str() {
        "new-phone" => {
            let manga = (0..n(2))
                .map(|m| BackupManga {
                    source: Some(42),
                    url: Some(urls(m, 0).0),
                    title: format!("Manga {m}"),
                    favorite: Some(true),
                    favorite_modified_at: Some(now() / 1000),
                    date_added: now(),
                    version: 1,
                    chapters: (0..n(3))
                        .map(|c| BackupChapter { url: Some(urls(m, c).1), name: Some(format!("Chapter {c}")), chapter_number: c as f32, source_order: c as i64, version: 1, ..Default::default() })
                        .collect(),
                    ..Default::default()
                })
                .collect();
            save(&a[1], &Backup { manga, ..Default::default() });
        }
        "phone-read" => {
            let mut p = phone(&a[1]);
            let (m, c) = urls(n(2), n(3));
            p.read(42, &m, &c, n(4) as i64, false);
            save(&a[1], &p.db);
        }
        "phone-sync" => {
            let mut p = phone(&a[1]);
            let remote = Backup::read_file(&a[2]).ok();
            let up = p.sync(remote.as_ref());
            save(&a[1], &p.db);
            save(&a[3], &up);
        }
        "inkreel-new" => {
            let s = store(&a[1]);
            inkreel_core::backup::restore(&s, &Backup::read_file(&a[2]).unwrap()).unwrap();
        }
        "inkreel-read" => {
            let s = store(&a[1]);
            let (m, c) = urls(n(2), n(3));
            let id = s.find_manga(42, &m).unwrap().unwrap();
            let ch = s.chapters(id).unwrap().into_iter().find(|x| x.url == c).unwrap();
            s.record_progress(ch.id, n(4) as i64, false, 1000).unwrap();
        }
        "bridge" => {
            let s = store(&a[1]);
            let base_path = std::path::Path::new(&a[1]).join("bridge-base");
            let base = std::fs::read(&base_path).ok();
            let file = std::fs::read(&a[2]).unwrap();
            let (r, out) = komikku::bridge(&s, &file, base.as_deref(), now() as u64).unwrap();
            println!("bridge: {r:?}");
            std::fs::write(&base_path, &file).unwrap();
            std::fs::write(&a[3], out).unwrap();
        }
        _ => {
            let (m, c) = urls(n(2), n(3));
            if std::path::Path::new(&a[1]).is_dir() {
                let s = store(&a[1]);
                let id = s.find_manga(42, &m).unwrap().unwrap();
                let ch = s.chapters(id).unwrap().into_iter().find(|x| x.url == c).unwrap();
                println!("Inkreel: page {}", ch.last_page_read);
            } else {
                let b = Backup::read_file(&a[1]).unwrap();
                let ch = b.manga.iter().find(|x| x.url.as_deref() == Some(m.as_str())).and_then(|x| x.chapters.iter().find(|x| x.url.as_deref() == Some(c.as_str()))).unwrap();
                println!("{}: page {} version {}", a[1], ch.last_page_read, ch.version);
            }
        }
    }
}
