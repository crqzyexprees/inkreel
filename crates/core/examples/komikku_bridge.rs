//! A stand-in for the Komikku side, to try the bridge without a phone:
//!   komikku_bridge new-phone <file> <manga> <chapters>     a phone Library, as Komikku's sync file
//!   komikku_bridge phone-read <phone-file> <manga#> <chapter#> <page>   the phone reads (version + 1)
//!   komikku_bridge phone-sync <phone-file> <downloaded> <upload>   Komikku's merge and restore, then upload
//!   komikku_bridge phone-webdav <phone-file> <url> <user> <pass>   Komikku's WebDAV sync, as
//!                                         WebDavSyncService does it (folder "komikku"; its ETag and
//!                                         whether it synced before are kept beside the phone file)
//!   komikku_bridge phone-add <phone-file> <source> <url> <title>   the phone adds a manga (3 chapters)
//!   komikku_bridge login <data-dir>        the phone's username and password for that Profile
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
    let synced = std::path::Path::new(&format!("{path}.synced")).exists();
    StandInPhone { db: Backup::read_file(path).unwrap(), synced, now_ms: now() }
}
fn save_phone(path: &str, p: &StandInPhone) {
    save(path, &p.db);
    if p.synced {
        std::fs::write(format!("{path}.synced"), "").unwrap();
    }
}

/// Komikku's WebDAV sync (WebDavSyncService.doSync): folder made, GET with its last ETag (304
/// or 404: it uploads its own copy unmerged), merge and restore, PUT with If-Match. ETags are
/// kept without their quotes and sent bare, as Komikku does.
fn phone_webdav(path: &str, url: &str, user: &str, pass: &str) {
    use reqwest::{Method, blocking::Client};
    let mut p = phone(path);
    let etag_path = format!("{path}.etag");
    let etag = std::fs::read_to_string(&etag_path).unwrap_or_default();
    let base = url.trim_end_matches('/');
    let client = Client::new();
    let auth = |r: reqwest::blocking::RequestBuilder| r.basic_auth(user, Some(pass));
    let mkcol = auth(client.request(Method::from_bytes(b"MKCOL").unwrap(), format!("{base}/komikku"))).send().unwrap().status();
    assert!(mkcol.is_success() || mkcol.as_u16() == 405 || mkcol.as_u16() == 409, "Failed to create folder: {mkcol}");
    let file = format!("{base}/komikku/backup.proto");
    let mut get = auth(client.get(&file));
    if !etag.is_empty() {
        get = get.header("If-None-Match", &etag);
    }
    let rsp = get.send().unwrap();
    let got = rsp.status().as_u16();
    let (remote, etag) = match got {
        304 => (None, etag),
        404 => (None, String::new()),
        s if (200..300).contains(&s) => {
            let e = rsp.headers().get("ETag").and_then(|v| v.to_str().ok()).unwrap_or("").trim_matches('"').to_owned();
            (Some(Backup::decode_bytes(&rsp.bytes().unwrap()).unwrap()), e)
        }
        s => panic!("Failed to download: {s}"),
    };
    let up = p.sync(remote.as_ref());
    save_phone(path, &p);
    let bytes = prost::Message::encode_to_vec(&up);
    if bytes.is_empty() {
        println!("phone-webdav: GET {got}, nothing to upload (\"empty backup\")");
        return;
    }
    let mut put = auth(client.put(&file)).header("Content-Type", "application/octet-stream").body(bytes);
    if !etag.is_empty() {
        put = put.header("If-Match", &etag);
    }
    let rsp = put.send().unwrap();
    let put_status = rsp.status().as_u16();
    if rsp.status().is_success() {
        let e = rsp.headers().get("ETag").and_then(|v| v.to_str().ok()).unwrap_or("").trim_matches('"').to_owned();
        if !e.is_empty() {
            std::fs::write(&etag_path, e).unwrap();
        }
    }
    println!("phone-webdav: GET {got}, PUT {put_status}");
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
            // Komikku has the chapter list from the Source by the time the person reads (the
            // file only carries chapters someone touched).
            if p.chapter(42, &m, &c).is_none()
                && let Some(manga) = p.db.manga.iter_mut().find(|x| x.url.as_deref() == Some(m.as_str()))
            {
                let i = n(3);
                manga.chapters.push(BackupChapter { url: Some(c.clone()), name: Some(format!("Chapter {i}")), chapter_number: i as f32, source_order: i as i64, ..Default::default() });
            }
            p.read(42, &m, &c, n(4) as i64, false);
            save_phone(&a[1], &p);
        }
        "phone-sync" => {
            let mut p = phone(&a[1]);
            let remote = Backup::read_file(&a[2]).ok();
            let up = p.sync(remote.as_ref());
            save_phone(&a[1], &p);
            save(&a[3], &up);
        }
        "phone-webdav" => phone_webdav(&a[1], &a[2], &a[3], &a[4]),
        "phone-add" => {
            let mut p = phone(&a[1]);
            let url = a[3].clone();
            p.add(BackupManga {
                source: Some(a[2].parse().unwrap()),
                url: Some(url.clone()),
                title: a[4].clone(),
                version: 1,
                chapters: (0..3)
                    .map(|c| BackupChapter { url: Some(format!("{url}/chapter/{c}")), name: Some(format!("Chapter {c}")), chapter_number: c as f32, source_order: c as i64, version: 1, ..Default::default() })
                    .collect(),
                ..Default::default()
            });
            save_phone(&a[1], &p);
        }
        "login" => {
            // Only a Profile that's there: none made here.
            let p = Profiles::open(DataDir::new(&a[1])).unwrap();
            let first = p.list().unwrap().first().map(|x| x.id).expect("no Profile yet");
            let (user, pass) = p.open_store(first).unwrap().phone_login().unwrap();
            println!("{user} {pass}");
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
                let ch = s.find_manga(42, &m).unwrap().and_then(|id| s.chapters(id).unwrap().into_iter().find(|x| x.url == c));
                match ch {
                    Some(ch) => println!("Inkreel: page {} read {} bookmark {}", ch.last_page_read, ch.read, ch.bookmark),
                    None => println!("Inkreel: no chapter {c}"),
                }
            } else {
                let b = Backup::read_file(&a[1]).unwrap();
                match b.manga.iter().find(|x| x.url.as_deref() == Some(m.as_str())).and_then(|x| x.chapters.iter().find(|x| x.url.as_deref() == Some(c.as_str()))) {
                    Some(ch) => println!("phone: page {} read {} bookmark {} version {}", ch.last_page_read, ch.read, ch.bookmark, ch.version),
                    None => println!("phone: no chapter {c}"),
                }
            }
        }
    }
}
