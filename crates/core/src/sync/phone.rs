//! Komikku's sync file for one Profile: the phone's last upload, kept in the Profile's folder;
//! the file to hand the phone; the phone's login.

use std::path::PathBuf;

use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};

use super::komikku::{BridgePreview, BridgeReport, bridge, preview, serve};
use crate::{ProfileStore, Result};

/// The file to hand the phone, and its ETag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneFile {
    pub bytes: Vec<u8>,
    pub etag: String,
}

/// Hex of the first 16 bytes of the file's SHA-256.
pub fn phone_etag(bytes: &[u8]) -> String {
    Sha256::digest(bytes)[..16].iter().map(|b| format!("{b:02x}")).collect()
}

/// `n` random characters from `alphabet`, every one equally likely.
fn random_text(n: usize, alphabet: &[u8]) -> String {
    let limit = 256 - 256 % alphabet.len();
    let mut out = String::with_capacity(n);
    while out.len() < n {
        let mut b = [0u8; 32];
        OsRng.fill_bytes(&mut b);
        for &x in b.iter().filter(|&&x| (x as usize) < limit) {
            if out.len() < n {
                out.push(alphabet[x as usize % alphabet.len()] as char);
            }
        }
    }
    out
}

// Typed by hand on a phone: no 0/O/o, 1/l/I.
const LOWER_DIGITS: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
const LETTERS_DIGITS: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";

impl ProfileStore {
    fn phone_path(&self) -> PathBuf {
        self.dir.join("komikku").join("backup.proto")
    }

    /// The phone's last file, as kept.
    pub fn phone_kept(&self) -> Result<Option<Vec<u8>>> {
        match std::fs::read(self.phone_path()) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Starts afresh with the phone: its last file, the server's tag for it and the merged manga
    /// issues sent into it are dropped, so the next exchange is a first one (another server or
    /// folder holds another file).
    pub fn phone_forget(&self) -> Result<()> {
        match std::fs::remove_file(self.phone_path()) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        self.set_setting("phone_merge_issued", "")?;
        self.set_setting("phone_dav_etag", "")
    }

    /// Keeps the phone's upload as its last file (written whole and to the disk, then put in
    /// place, so a crash leaves the old one or the new one).
    pub fn phone_keep(&self, bytes: &[u8]) -> Result<()> {
        use std::io::Write;
        let path = self.phone_path();
        let dir = path.parent().expect("a folder");
        std::fs::create_dir_all(dir)?;
        // A name of its own: two syncs of this Profile at once (leaving it while Sync now runs,
        // say) don't write into one file.
        let part = dir.join(format!("backup.proto.{}.part", random_text(8, LOWER_DIGITS)));
        let written = std::fs::File::create(&part).and_then(|mut f| {
            f.write_all(bytes)?;
            f.sync_all()
        });
        if let Err(e) = written.and_then(|()| std::fs::rename(&part, &path)) {
            let _ = std::fs::remove_file(&part);
            return Err(e.into());
        }
        Ok(())
    }

    /// Dry-run of [`Self::phone_take`] for `incoming`: checks what would change without writing
    /// any phone changes to this Profile.
    pub fn phone_preview(&self, incoming: &[u8], wall_ms: u64) -> Result<BridgePreview> {
        let base = self.phone_kept()?;
        preview(self, incoming, base.as_deref(), wall_ms)
    }

    /// The phone uploaded `incoming` (`Some`): what it changed is taken here and the upload is
    /// kept as its last file. Or it asks for the file (`None`): this Profile's changes go into
    /// its last file. Either way, the file to hand it.
    pub fn phone_take(&self, incoming: Option<&[u8]>, wall_ms: u64) -> Result<(BridgeReport, PhoneFile)> {
        // One phone exchange at a time in this app: the kept file follows the uploads in order.
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let base = self.phone_kept()?;
        let (report, bytes) = match incoming {
            Some(up) => {
                let out = bridge(self, up, base.as_deref(), wall_ms)?;
                self.phone_keep(up)?;
                out
            }
            None => serve(self, base.as_deref(), wall_ms)?,
        };
        Ok((report, PhoneFile { etag: phone_etag(&bytes), bytes }))
    }

    /// The server's file, downloaded by "My own server" ([`Self::phone_take`]). Taken as the
    /// phone's upload unless it may be this Profile's own last one: the file kept here, and
    /// the server couldn't say it changed since (`changed`: it answered a download asked with
    /// its tag). Read as the phone's, this Profile's own file would be taken for what the
    /// phone kept of a merged manga issued in it, before the phone has had it.
    pub fn phone_take_download(&self, bytes: &[u8], changed: bool, wall_ms: u64) -> Result<(BridgeReport, PhoneFile)> {
        if !changed && self.phone_kept()?.as_deref() == Some(bytes) {
            return self.phone_take(None, wall_ms);
        }
        self.phone_take(Some(bytes), wall_ms)
    }

    /// The phone's user name and password for this Profile, made on first use.
    pub fn phone_login(&self) -> Result<(String, String)> {
        let user = match self.setting("phone_user")?.filter(|u| !u.is_empty()) {
            Some(u) => u,
            None => {
                let u = random_text(8, LOWER_DIGITS);
                self.set_setting("phone_user", &u)?;
                u
            }
        };
        let pass = match self.setting("phone_pass")?.filter(|p| !p.is_empty()) {
            Some(p) => p,
            None => self.phone_new_password()?,
        };
        Ok((user, pass))
    }

    /// A new password for the phone (the old one stops working).
    pub fn phone_new_password(&self) -> Result<String> {
        let p = random_text(20, LETTERS_DIGITS);
        self.set_setting("phone_pass", &p)?;
        Ok(p)
    }

    /// The outcome of a phone's sync, for Settings: `phone_last` is `ok|time|taken|told` or
    /// `err|time|why`.
    pub fn phone_record(&self, outcome: &std::result::Result<(usize, usize), String>) -> Result<()> {
        let now = crate::now_millis();
        let last = match outcome {
            Ok((taken, told)) => format!("ok|{now}|{taken}|{told}"),
            Err(why) => format!("err|{now}|{why}"),
        };
        self.set_setting("phone_last", &last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{MangaDetails, SourceChapter};
    use crate::sync::SyncKey;
    use crate::{DataDir, ProfileStore, Profiles};
    use prost::Message;
    use tachibk::{Backup, BackupChapter, BackupManga};

    fn wall() -> u64 {
        crate::now_millis() as u64
    }

    fn profile() -> (tempfile::TempDir, Profiles, i64) {
        let dir = tempfile::tempdir().unwrap();
        let profiles = Profiles::open(DataDir::new(dir.path())).unwrap();
        let id = profiles.create("Reader", None).unwrap().id;
        (dir, profiles, id)
    }

    /// The phone's upload: manga 1 in the Library, its chapter 0 at `page` (changed `n` times).
    fn upload(page: i64, n: i64) -> Vec<u8> {
        let now = wall() as i64;
        Backup {
            manga: vec![BackupManga {
                source: Some(42),
                url: Some("/manga/1".into()),
                title: "Manga 1".into(),
                favorite: Some(true),
                favorite_modified_at: Some(now / 1000 - 100),
                version: n + 1,
                chapters: (0..2)
                    .map(|c| BackupChapter {
                        url: Some(format!("/manga/1/ch/{c}")),
                        name: Some(format!("Chapter {c}")),
                        last_page_read: if c == 0 { page } else { 0 },
                        version: if c == 0 { n + 1 } else { 1 },
                        last_modified_at: now / 1000,
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            }],
            ..Default::default()
        }
        .encode_to_vec()
    }

    fn page_here(store: &ProfileStore, c: i64) -> i64 {
        let m = store.find_manga(42, "/manga/1").unwrap().unwrap();
        store.chapters(m).unwrap().into_iter().find(|ch| ch.url == format!("/manga/1/ch/{c}")).unwrap().last_page_read
    }

    #[test]
    fn take_upload_keeps_it_as_the_base() {
        let (_d, profiles, id) = profile();
        let store = profiles.open_store(id).unwrap();
        let up = upload(4, 1);
        let (r, _) = store.phone_take(Some(&up), wall()).unwrap();
        assert!(r.taken > 0, "{r:?}");
        assert_eq!(page_here(&store, 0), 4);
        assert_eq!(std::fs::read(store.dir.join("komikku").join("backup.proto")).unwrap(), up);
        // The same upload again: nothing new from the phone.
        let (r, _) = store.phone_take(Some(&up), wall()).unwrap();
        assert_eq!(r.taken, 0, "{r:?}");
    }

    #[test]
    fn download_with_nothing_new_is_the_same_etag_twice() {
        let (_d, profiles, id) = profile();
        let store = profiles.open_store(id).unwrap();
        store.phone_take(Some(&upload(4, 1)), wall()).unwrap();
        let (_, a) = store.phone_take(None, wall()).unwrap();
        let (_, b) = store.phone_take(None, wall()).unwrap();
        assert_eq!((a.etag.len(), &a.etag, &a.bytes), (32, &b.etag, &b.bytes));
        assert_eq!(a.etag, phone_etag(&a.bytes));
    }

    #[test]
    fn a_change_here_changes_the_etag() {
        let (_d, profiles, id) = profile();
        let store = profiles.open_store(id).unwrap();
        store.phone_take(Some(&upload(4, 1)), wall()).unwrap();
        let (_, a) = store.phone_take(None, wall()).unwrap();
        let m = store.find_manga(42, "/manga/1").unwrap().unwrap();
        let ch = store.chapters(m).unwrap().into_iter().find(|c| c.url == "/manga/1/ch/1").unwrap();
        store.record_progress(ch.id, 9, false, 1_000).unwrap();
        let (r, b) = store.phone_take(None, wall()).unwrap();
        assert_ne!(a.etag, b.etag);
        assert!(r.told > 0, "{r:?}");
    }

    #[test]
    fn nothing_kept_and_nothing_here_is_an_empty_file() {
        let (_d, profiles, id) = profile();
        let store = profiles.open_store(id).unwrap();
        let (_, f) = store.phone_take(None, wall()).unwrap();
        assert!(f.bytes.is_empty());
    }

    #[test]
    fn login_is_made_once() {
        let (_d, profiles, id) = profile();
        let store = profiles.open_store(id).unwrap();
        let (user, pass) = store.phone_login().unwrap();
        assert_eq!((user.len(), pass.len()), (8, 20));
        assert!(user.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "{user}");
        assert!(pass.chars().all(|c| c.is_ascii_alphanumeric()), "{pass}");
        assert_eq!(store.phone_login().unwrap(), (user.clone(), pass.clone()));
        let again = profiles.open_store(id).unwrap();
        assert_eq!(again.phone_login().unwrap(), (user.clone(), pass.clone()));
        let new = store.phone_new_password().unwrap();
        assert_ne!(new, pass);
        assert_eq!(store.phone_login().unwrap(), (user, new));
    }

    /// Another server or folder: its file is another, so the next exchange is a first one.
    #[test]
    fn forget_starts_the_phone_afresh() {
        let (_d, profiles, id) = profile();
        let store = profiles.open_store(id).unwrap();
        store.phone_take(Some(&upload(3, 1)), wall()).unwrap();
        store.set_setting("phone_dav_etag", "\"v1\"").unwrap();
        store.set_setting("phone_merge_issued", "{}").unwrap();
        store.phone_forget().unwrap();
        assert_eq!(store.phone_kept().unwrap(), None);
        assert_eq!(store.setting("phone_merge_issued").unwrap().unwrap_or_default(), "", "another file knows nothing of what was sent");
        assert_eq!(store.setting("phone_dav_etag").unwrap().unwrap_or_default(), "");
        store.phone_forget().unwrap();
    }

    /// Typed by hand on a phone: nothing that looks like something else.
    #[test]
    fn logins_have_no_look_alike_characters() {
        let (_d, profiles, id) = profile();
        let store = profiles.open_store(id).unwrap();
        let (user, _) = store.phone_login().unwrap();
        let mut seen = user;
        for _ in 0..50 {
            seen.push_str(&store.phone_new_password().unwrap());
        }
        assert!(!seen.contains(['0', 'O', 'o', '1', 'l', 'I']), "{seen}");
    }

    #[test]
    fn the_outcome_is_recorded() {
        let (_d, profiles, id) = profile();
        let store = profiles.open_store(id).unwrap();
        store.phone_record(&Ok((3, 2))).unwrap();
        let last = store.setting("phone_last").unwrap().unwrap();
        let parts: Vec<&str> = last.split('|').collect();
        assert_eq!((parts[0], parts[2], parts[3]), ("ok", "3", "2"));
        store.phone_record(&Err("The file couldn't be read".into())).unwrap();
        assert!(store.setting("phone_last").unwrap().unwrap().ends_with("|The file couldn't be read"));
    }

    /// Review focus 3: the phone uploads while the same Profile syncs through the folder and
    /// the reader saves pages, each on its own connection. Both finish; nothing is lost.
    #[test]
    fn phone_upload_and_folder_sync_at_once() {
        let (_d, profiles, id) = profile();
        let folder = tempfile::tempdir().unwrap();
        let reader = profiles.open_store(id).unwrap();
        let m = reader.upsert_manga(&MangaDetails { source: 42, url: "/manga/1".into(), title: "Manga 1".into(), ..Default::default() }).unwrap();
        let list: Vec<SourceChapter> = (0..2).map(|c| SourceChapter { url: format!("/manga/1/ch/{c}"), name: format!("Chapter {c}"), ..Default::default() }).collect();
        reader.sync_chapters(m, &list).unwrap();
        reader.set_favorite(m, true).unwrap();
        reader.set_setting("sync_folder", folder.path().to_str().unwrap()).unwrap();
        reader.set_setting("sync_key", &SyncKey::generate().to_text()).unwrap();
        let ch1 = reader.chapters(m).unwrap().into_iter().find(|c| c.url == "/manga/1/ch/1").unwrap().id;
        let phone_side = profiles.open_store(id).unwrap();
        std::thread::scope(|s| {
            let phone = s.spawn(move || {
                for i in 1..=50 {
                    phone_side.phone_take(Some(&upload(i, i)), wall()).unwrap();
                    phone_side.phone_take(None, wall()).unwrap();
                }
            });
            for i in 1..=50 {
                reader.record_progress(ch1, 100 + i, false, 1_000).unwrap();
                reader.sync_now().unwrap();
            }
            phone.join().unwrap();
        });
        reader.sync_now().unwrap();
        assert_eq!((page_here(&reader, 0), page_here(&reader, 1)), (50, 150));
        // And another computer gets both through the folder.
        let other = profiles.create("Other", None).unwrap().id;
        let other = profiles.open_store(other).unwrap();
        other.set_setting("sync_folder", folder.path().to_str().unwrap()).unwrap();
        other.set_setting("sync_key", &reader.setting("sync_key").unwrap().unwrap()).unwrap();
        other.sync_now().unwrap();
        assert_eq!((page_here(&other, 0), page_here(&other, 1)), (50, 150));
    }
}
