//! A stand-in for the Komikku side, to try the bridge without a phone:
//!   komikku_bridge new-phone <file> <manga> <chapters>     a phone Library, as Komikku's sync file
//!   komikku_bridge phone-read <phone-file> <manga#> <chapter#> <page>   the phone reads (version + 1)
//!   komikku_bridge phone-sync <phone-file> <downloaded> <upload>   Komikku's merge rule, then upload
//!   komikku_bridge inkreel-new <data-dir> <file>           an Inkreel Profile restored from that file
//!   komikku_bridge inkreel-read <data-dir> <manga#> <chapter#> <page>
//!   komikku_bridge bridge <data-dir> <downloaded> <upload>  Inkreel's bridge on the downloaded file
//!   komikku_bridge show <file|data-dir> <manga#> <chapter#>
use inkreel_core::{DataDir, ProfileStore, Profiles, sync::komikku};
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
                    chapters: (0..n(3))
                        .map(|c| BackupChapter { url: Some(urls(m, c).1), name: Some(format!("Chapter {c}")), chapter_number: c as f32, source_order: c as i64, ..Default::default() })
                        .collect(),
                    ..Default::default()
                })
                .collect();
            save(&a[1], &Backup { manga, ..Default::default() });
        }
        "phone-read" => {
            let mut b = Backup::read_file(&a[1]).unwrap();
            let c = &mut b.manga[n(2)].chapters[n(3)];
            c.last_page_read = n(4) as i64;
            c.version += 1;
            c.last_modified_at = now() / 1000;
            save(&a[1], &b);
        }
        "phone-sync" => {
            // SyncService.mergeChapters: keep the phone's copy unless the file's version is higher.
            let mut local = Backup::read_file(&a[1]).unwrap();
            if let Ok(remote) = Backup::read_file(&a[2]) {
                for (lm, rm) in local.manga.iter_mut().zip(&remote.manga) {
                    for (lc, rc) in lm.chapters.iter_mut().zip(&rm.chapters) {
                        if lc.version < rc.version {
                            *lc = rc.clone();
                        }
                    }
                }
            }
            save(&a[1], &local);
            save(&a[3], &local);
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
            let mut b = Backup::read_file(&a[2]).unwrap();
            let r = komikku::bridge_backup(&s, &mut b, now() as u64).unwrap();
            println!("bridge: {r:?}");
            save(&a[3], &b);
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
                let ch = &b.manga[n(2)].chapters[n(3)];
                println!("{}: page {} version {}", a[1], ch.last_page_read, ch.version);
            }
        }
    }
}
