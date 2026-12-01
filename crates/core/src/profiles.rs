//! Profiles: separate people sharing one computer, each with an optional PIN.
//!
//! A PIN keeps people out of a Profile at the picker; it does not encrypt anything (see GLOSSARY).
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
}

pub struct Profiles {
    data: DataDir,
    db: Connection,
}

impl Profiles {
    pub fn open(data: DataDir) -> Result<Self> {
        std::fs::create_dir_all(data.path())?;
        let db = Connection::open(data.path().join("app.db"))?;
        db.execute_batch(schema::APP)?;
        Ok(Self { data, db })
    }

    pub fn data_dir(&self) -> &DataDir {
        &self.data
    }

    pub fn list(&self) -> Result<Vec<Profile>> {
        let mut stmt = self
            .db
            .prepare("SELECT id, name, pin_hash IS NOT NULL, color FROM profile ORDER BY created_at, id")?;
        let rows = stmt.query_map([], |r| {
            Ok(Profile { id: r.get(0)?, name: r.get(1)?, has_pin: r.get(2)?, color: r.get(3)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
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
        let hash = pin.map(hash_pin).transpose()?;
        self.db.execute("UPDATE profile SET pin_hash = ?1 WHERE id = ?2", params![hash, id])?;
        Ok(())
    }

    /// Check a PIN. Profiles without a PIN accept anything.
    pub fn verify_pin(&self, id: i64, pin: &str) -> Result<()> {
        let hash: Option<String> = self
            .db
            .query_row("SELECT pin_hash FROM profile WHERE id = ?1", [id], |r| r.get(0))
            .optional()?
            .ok_or(Error::NoSuchProfile)?;
        let Some(hash) = hash else { return Ok(()) };
        let parsed = PasswordHash::new(&hash).map_err(|_| Error::WrongPin)?;
        Argon2::default().verify_password(pin.as_bytes(), &parsed).map_err(|_| Error::WrongPin)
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
