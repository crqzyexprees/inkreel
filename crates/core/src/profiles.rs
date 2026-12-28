//! Profiles: separate people sharing one computer, each with an optional PIN.
//!
//! A PIN keeps people out of a Profile at the picker; it does not encrypt anything (see GLOSSARY).
//! A hidden Profile is left off the picker and opened by typing its PIN alone. Wrong PINs
//! (for any Profile) lock PIN entry for a while, doubling each time.
use std::path::PathBuf;

use argon2::{
    Argon2, PasswordHash, PasswordHasher, PasswordVerifier,
    password_hash::SaltString,
};
use rand_core::OsRng;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{DataDir, Error, Result, library::ProfileStore, now_millis, schema};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub id: i64,
    pub name: String,
    pub has_pin: bool,
    /// Index into the UI's avatar palette.
    pub color: i64,
    /// Left off the picker; always has a PIN.
    pub hidden: bool,
}

/// Wrong PINs allowed before PIN entry locks.
const FREE_TRIES: i64 = 3;
const FIRST_LOCK_MS: i64 = 30_000;
const MAX_LOCK_MS: i64 = 3_600_000;
/// Wrong tries are forgotten after this long without one.
const FORGET_AFTER_MS: i64 = 3_600_000;

pub struct Profiles {
    data: DataDir,
    db: Connection,
}

impl Profiles {
    pub fn open(data: DataDir) -> Result<Self> {
        std::fs::create_dir_all(data.path())?;
        let db = Connection::open(data.path().join("app.db"))?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        // Two windows of Inkreel may start at once: see `while_busy`.
        use crate::library::while_busy;
        while_busy(|| db.execute_batch(schema::APP))?;
        let has_hidden = || -> rusqlite::Result<bool> {
            while_busy(|| db.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('profile') WHERE name = 'hidden')", [], |r| r.get(0)))
        };
        if !has_hidden()?
            && let Err(e) = while_busy(|| db.execute_batch("ALTER TABLE profile ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0"))
            // Another start of Inkreel may have added it just now.
            && !has_hidden()?
        {
            return Err(e.into());
        }
        Ok(Self { data, db })
    }

    pub fn data_dir(&self) -> &DataDir {
        &self.data
    }

    /// A setting for this computer as a whole (not one Profile).
    pub fn app_setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.db.query_row("SELECT value FROM app_setting WHERE key = ?1", [key], |r| r.get(0)).optional()?)
    }

    pub fn set_app_setting(&self, key: &str, value: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO app_setting (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<Profile>> {
        let mut stmt = self
            .db
            .prepare("SELECT id, name, pin_hash IS NOT NULL, color, hidden FROM profile ORDER BY created_at, id")?;
        let rows = stmt.query_map([], |r| {
            Ok(Profile { id: r.get(0)?, name: r.get(1)?, has_pin: r.get(2)?, color: r.get(3)?, hidden: r.get(4)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The Profiles shown on the picker (everything but hidden ones).
    pub fn visible(&self) -> Result<Vec<Profile>> {
        Ok(self.list()?.into_iter().filter(|p| !p.hidden).collect())
    }

    /// Hide a Profile from the picker, or show it again. Hiding needs a PIN.
    pub fn set_hidden(&self, id: i64, hidden: bool) -> Result<()> {
        if hidden && !self.get(id)?.has_pin {
            return Err(Error::HiddenNeedsPin);
        }
        self.db.execute("UPDATE profile SET hidden = ?1 WHERE id = ?2", params![hidden, id])?;
        Ok(())
    }

    /// Open hidden Profiles by PIN alone: every hidden Profile that PIN opens (usually one).
    /// All of them are checked (plus a dummy when there are none), so neither the answer nor
    /// the time taken says how many exist. PINs aren't required to differ between hidden
    /// Profiles: refusing a duplicate would tell someone that PIN opens another Profile.
    pub fn unlock_hidden(&self, pin: &str) -> Result<Vec<Profile>> {
        self.check_lock()?;
        let hidden: Vec<Profile> = self.list()?.into_iter().filter(|p| p.hidden).collect();
        if hidden.is_empty() {
            let _ = hash_pin("000000");
        }
        let mut found = Vec::new();
        for p in hidden {
            if self.pin_matches(p.id, pin)? {
                found.push(p);
            }
        }
        self.record_try(!found.is_empty())?;
        if found.is_empty() { Err(Error::WrongPin) } else { Ok(found) }
    }

    /// Seconds left before PIN entry unlocks again, if it's locked.
    pub fn locked_for(&self) -> Result<Option<u64>> {
        let (failures, until): (i64, i64) = self
            .db
            .query_row("SELECT failures, locked_until FROM pin_guard WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .unwrap_or((0, 0));
        let left = if failures >= FREE_TRIES { until - now_millis() } else { 0 };
        Ok((left > 0).then(|| (left as u64).div_ceil(1000)))
    }

    fn check_lock(&self) -> Result<()> {
        match self.locked_for()? {
            Some(s) => Err(Error::TooManyTries(s)),
            None => Ok(()),
        }
    }

    fn record_try(&self, ok: bool) -> Result<()> {
        if ok {
            self.db.execute("DELETE FROM pin_guard", [])?;
            return Ok(());
        }
        let now = now_millis();
        let (failures, until): (i64, i64) = self
            .db
            .query_row("SELECT failures, locked_until FROM pin_guard WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .unwrap_or((0, 0));
        // `locked_until` is the end of the lock, or the last wrong try when not locked. An hour
        // after that with no wrong tries, start counting again from zero.
        let failures = if now - until > FORGET_AFTER_MS { 1 } else { failures + 1 };
        let until = if failures >= FREE_TRIES {
            now + (FIRST_LOCK_MS << (failures - FREE_TRIES).min(10)).min(MAX_LOCK_MS)
        } else {
            now
        };
        self.db.execute(
            "INSERT OR REPLACE INTO pin_guard (id, failures, locked_until) VALUES (1, ?1, ?2)",
            params![failures, until],
        )?;
        Ok(())
    }

    pub fn get(&self, id: i64) -> Result<Profile> {
        self.list()?.into_iter().find(|p| p.id == id).ok_or(Error::NoSuchProfile)
    }

    pub fn create(&self, name: &str, pin: Option<&str>) -> Result<Profile> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::EmptyName);
        }
        let exists: bool = self
            .db
            .query_row("SELECT EXISTS(SELECT 1 FROM profile WHERE name = ?1)", [name], |r| r.get(0))?;
        if exists {
            return Err(Error::ProfileExists(name.to_owned()));
        }
        let pin_hash = pin.map(hash_pin).transpose()?;
        let count: i64 = self.db.query_row("SELECT COUNT(*) FROM profile", [], |r| r.get(0))?;
        self.db.execute(
            "INSERT INTO profile (name, pin_hash, color, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![name, pin_hash, count % 8, now_millis()],
        )?;
        let id = self.db.last_insert_rowid();
        // Create the Profile's own storage right away.
        ProfileStore::open(&self.data, id)?;
        self.get(id)
    }

    pub fn rename(&self, id: i64, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::EmptyName);
        }
        let taken: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM profile WHERE name = ?1 AND id != ?2)",
            params![name, id],
            |r| r.get(0),
        )?;
        if taken {
            return Err(Error::ProfileExists(name.to_owned()));
        }
        self.db.execute("UPDATE profile SET name = ?1 WHERE id = ?2", params![name, id])?;
        Ok(())
    }

    pub fn set_color(&self, id: i64, color: i64) -> Result<()> {
        self.db.execute("UPDATE profile SET color = ?1 WHERE id = ?2", params![color, id])?;
        Ok(())
    }

    /// The Profile's picture, if it has one (a PNG in its folder; the name changes with each
    /// new picture so image caches never show an old one).
    pub fn avatar(&self, id: i64) -> Option<PathBuf> {
        let dir = self.data.profile_dir(id);
        std::fs::read_dir(dir)
            .ok()?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("avatar-") && n.ends_with(".png")))
            .max()
    }

    /// Replace the Profile's picture with these PNG bytes (`None` removes it).
    pub fn set_avatar(&self, id: i64, png: Option<&[u8]>) -> Result<()> {
        let dir = self.data.profile_dir(id);
        std::fs::create_dir_all(&dir)?;
        let old = self.avatar(id);
        if let Some(bytes) = png {
            std::fs::write(dir.join(format!("avatar-{:013}.png", crate::now_millis())), bytes)?;
        }
        if let Some(old) = old {
            let _ = std::fs::remove_file(old);
        }
        Ok(())
    }

    /// Set or clear (`None`) a Profile's PIN.
    pub fn set_pin(&self, id: i64, pin: Option<&str>) -> Result<()> {
        if pin.is_none() && self.get(id)?.hidden {
            return Err(Error::HiddenNeedsPin);
        }
        let hash = pin.map(hash_pin).transpose()?;
        self.db.execute("UPDATE profile SET pin_hash = ?1 WHERE id = ?2", params![hash, id])?;
        Ok(())
    }

    /// Check a PIN. Profiles without a PIN accept anything. Wrong PINs count towards the lock.
    pub fn verify_pin(&self, id: i64, pin: &str) -> Result<()> {
        self.check_lock()?;
        let ok = self.pin_matches(id, pin)?;
        self.record_try(ok)?;
        if ok { Ok(()) } else { Err(Error::WrongPin) }
    }

    fn pin_matches(&self, id: i64, pin: &str) -> Result<bool> {
        let hash: Option<String> = self
            .db
            .query_row("SELECT pin_hash FROM profile WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or(Error::NoSuchProfile)?;
        let Some(hash) = hash else { return Ok(true) };
        let Ok(parsed) = PasswordHash::new(&hash) else { return Ok(false) };
        Ok(Argon2::default().verify_password(pin.as_bytes(), &parsed).is_ok())
    }

    /// Delete a Profile and everything it owns. Files in its Local Library are not touched:
    /// the Profile only ever stored links to them.
    pub fn delete(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM profile WHERE id = ?1", [id])?;
        let dir = self.data.profile_dir(id);
        if dir.exists() {
            std::fs::remove_dir_all(dir)?;
        }
        Ok(())
    }

    pub fn open_store(&self, id: i64) -> Result<ProfileStore> {
        self.get(id)?;
        ProfileStore::open(&self.data, id)
    }
}

fn hash_pin(pin: &str) -> Result<String> {
    if !(4..=6).contains(&pin.len()) || !pin.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::BadPin);
    }
    let salt = SaltString::generate(&mut OsRng);
    Ok(Argon2::default()
        .hash_password(pin.as_bytes(), &salt)
        .map_err(|_| Error::BadPin)?
        .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profiles() -> (tempfile::TempDir, Profiles) {
        let dir = tempfile::tempdir().unwrap();
        let p = Profiles::open(DataDir::new(dir.path())).unwrap();
        (dir, p)
    }

    #[test]
    fn avatar_replace_and_remove() {
        let (_d, p) = profiles();
        let me = p.create("Me", None).unwrap();
        assert!(p.avatar(me.id).is_none());
        p.set_avatar(me.id, Some(b"one")).unwrap();
        let first = p.avatar(me.id).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        p.set_avatar(me.id, Some(b"two")).unwrap();
        let second = p.avatar(me.id).unwrap();
        assert_ne!(first, second);
        assert!(!first.exists());
        assert_eq!(std::fs::read(&second).unwrap(), b"two");
        p.set_avatar(me.id, None).unwrap();
        assert!(p.avatar(me.id).is_none());
        p.set_color(me.id, 5).unwrap();
        assert_eq!(p.get(me.id).unwrap().color, 5);
    }

    #[test]
    fn hidden_profiles_and_lockout() {
        let (_d, p) = profiles();
        let me = p.create("Secret", None).unwrap();
        p.create("Open", None).unwrap();
        assert!(matches!(p.set_hidden(me.id, true), Err(Error::HiddenNeedsPin)));
        p.set_pin(me.id, Some("482913")).unwrap();
        p.set_hidden(me.id, true).unwrap();
        assert!(matches!(p.set_pin(me.id, None), Err(Error::HiddenNeedsPin)));
        assert_eq!(p.visible().unwrap().iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Open"]);
        assert_eq!(p.unlock_hidden("482913").unwrap(), [p.get(me.id).unwrap()]);
        // Same PIN on two hidden Profiles: both come back, to choose from.
        let two = p.create("Two", Some("482913")).unwrap();
        p.set_hidden(two.id, true).unwrap();
        assert_eq!(p.unlock_hidden("482913").unwrap().len(), 2);
        // Three wrong PINs lock PIN entry, even for the right one.
        assert!(matches!(p.unlock_hidden("111111"), Err(Error::WrongPin)));
        assert!(matches!(p.unlock_hidden("222222"), Err(Error::WrongPin)));
        assert!(matches!(p.verify_pin(me.id, "333333"), Err(Error::WrongPin)));
        assert!(matches!(p.unlock_hidden("482913"), Err(Error::TooManyTries(s)) if s > 20));
        assert!(p.locked_for().unwrap().is_some());
        // An hour after the lock ends, one wrong try doesn't lock again.
        p.db.execute("UPDATE pin_guard SET locked_until = ?1", [now_millis() - FORGET_AFTER_MS - 1]).unwrap();
        assert!(matches!(p.unlock_hidden("999999"), Err(Error::WrongPin)));
        assert!(p.locked_for().unwrap().is_none());
    }

    #[test]
    fn pin_lifecycle() {
        let (_d, p) = profiles();
        let me = p.create("Sahaj", Some("1234")).unwrap();
        assert!(me.has_pin);
        assert!(p.verify_pin(me.id, "1234").is_ok());
        assert!(matches!(p.verify_pin(me.id, "0000"), Err(Error::WrongPin)));
        p.set_pin(me.id, None).unwrap();
        assert!(p.verify_pin(me.id, "anything").is_ok());
        assert!(matches!(p.create("x", Some("12ab")), Err(Error::BadPin)));
    }

    #[test]
    fn names_unique_case_insensitive_and_delete_removes_data() {
        let (_d, p) = profiles();
        let a = p.create("Sibling", None).unwrap();
        assert!(matches!(p.create("sibling", None), Err(Error::ProfileExists(_))));
        let dir = p.data_dir().profile_dir(a.id);
        assert!(dir.exists());
        p.delete(a.id).unwrap();
        assert!(!dir.exists());
        assert!(p.list().unwrap().is_empty());
    }
}
