//! Saved searches: a Source's search text and filters under a name, per Profile (Komikku's
//! saved searches; they travel in Backups). The filters are Komikku's JSON, kept as text.

use rusqlite::params;

use crate::{Result, library::ProfileStore};

#[derive(Clone, Debug, PartialEq)]
pub struct SavedSearch {
    pub id: i64,
    pub source: i64,
    pub name: String,
    pub query: String,
    pub filters_json: String,
}

impl ProfileStore {
    /// This Source's saved searches, in the order they were first saved.
    pub fn saved_searches(&self, source: i64) -> Result<Vec<SavedSearch>> {
        let mut stmt =
            self.db.prepare("SELECT id, source, name, query, filters_json FROM saved_search WHERE source = ?1 ORDER BY id")?;
        let rows = stmt.query_map([source], |r| {
            Ok(SavedSearch { id: r.get(0)?, source: r.get(1)?, name: r.get(2)?, query: r.get(3)?, filters_json: r.get(4)? })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn saved_search_exists(&self, source: i64, name: &str) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM saved_search WHERE source = ?1 AND name = ?2)",
            params![source, name.trim()],
            |r| r.get(0),
        )?)
    }

    /// Saves, or replaces the query and filters of the one with this name (keeping its place).
    pub fn save_search(&self, source: i64, name: &str, query: &str, filters_json: &str) -> Result<i64> {
        Ok(self.db.query_row(
            "INSERT INTO saved_search (source, name, query, filters_json) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (source, name) DO UPDATE SET query = excluded.query, filters_json = excluded.filters_json
             RETURNING id",
            params![source, name.trim(), query, filters_json],
            |r| r.get(0),
        )?)
    }

    /// `Ok(false)` when another saved search on the same Source has that name.
    pub fn rename_saved_search(&self, id: i64, name: &str) -> Result<bool> {
        let name = name.trim();
        let taken: bool = self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM saved_search o JOIN saved_search s ON s.id = ?1
                            WHERE o.source = s.source AND o.name = ?2 AND o.id != ?1)",
            params![id, name],
            |r| r.get(0),
        )?;
        if taken {
            return Ok(false);
        }
        self.db.execute("UPDATE saved_search SET name = ?1 WHERE id = ?2", params![name, id])?;
        Ok(true)
    }

    pub fn delete_saved_search(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM saved_search WHERE id = ?1", [id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{DataDir, Profiles, ProfileStore};

    fn store() -> (tempfile::TempDir, ProfileStore) {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        let profiles = Profiles::open(data.clone()).unwrap();
        let p = profiles.create("A", None).unwrap();
        let store = ProfileStore::open(&data, p.id).unwrap();
        (dir, store)
    }

    fn names(store: &ProfileStore, source: i64) -> Vec<String> {
        store.saved_searches(source).unwrap().into_iter().map(|s| s.name).collect()
    }

    #[test]
    fn saves_lists_and_replaces_per_source() {
        let (_tmp, store) = store();
        store.save_search(1, "A", "one", "[]").unwrap();
        store.save_search(1, " B ", "two", "[]").unwrap();
        store.save_search(2, "C", "", "[]").unwrap();
        assert_eq!(names(&store, 1), ["A", "B"]);

        let id = store.save_search(1, "a", "uno", r#"[{"_type":"TEXT"}]"#).unwrap();
        let list = store.saved_searches(1).unwrap();
        assert_eq!(list.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["A", "B"]);
        assert_eq!(list[0].id, id);
        assert_eq!((list[0].query.as_str(), list[0].filters_json.as_str()), ("uno", r#"[{"_type":"TEXT"}]"#));
        assert_eq!(list[0].source, 1);

        assert!(store.saved_search_exists(1, "b").unwrap());
        assert!(!store.saved_search_exists(2, "b").unwrap());
        assert_eq!(names(&store, 2), ["C"]);
    }

    #[test]
    fn rename_refuses_a_name_taken_on_the_same_source() {
        let (_tmp, store) = store();
        let a = store.save_search(1, "A", "", "[]").unwrap();
        let b = store.save_search(1, "B", "", "[]").unwrap();
        store.save_search(2, "A2", "", "[]").unwrap();
        assert!(!store.rename_saved_search(b, "a").unwrap());
        assert!(store.rename_saved_search(b, "A2").unwrap(), "another Source's name is free");
        assert!(store.rename_saved_search(a, " a ").unwrap(), "its own name, recased");
        assert_eq!(names(&store, 1), ["a", "A2"]);
    }

    #[test]
    fn delete_removes_only_that_one() {
        let (_tmp, store) = store();
        let a = store.save_search(1, "A", "", "[]").unwrap();
        store.save_search(1, "B", "", "[]").unwrap();
        store.delete_saved_search(a).unwrap();
        assert_eq!(names(&store, 1), ["B"]);
    }
}
