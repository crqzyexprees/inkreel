//! Feeds: a Source's Latest list or one of its saved searches, shown as a row of covers on
//! Browse's Feed page (Komikku's Feed; they travel in Backups, field 610). Per Profile.

use rusqlite::{OptionalExtension, params};

use crate::{Result, library::ProfileStore, saved_search::SavedSearch};

/// How many Feeds can be added by hand (Komikku's limit). A Restore or a Sync can bring more.
pub const MAX_FEEDS: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Feed {
    pub id: i64,
    pub source: i64,
    /// `None`: the Source's Latest list (Popular when it has no Latest).
    pub saved: Option<SavedSearch>,
    /// Komikku's `global`: on the Feed page. `false` is its per-Source feed page, which
    /// Inkreel keeps and passes on but doesn't show.
    pub global: bool,
}

impl ProfileStore {
    /// The Feeds on the Feed page, in their order.
    pub fn feeds(&self) -> Result<Vec<Feed>> {
        Ok(self.all_feeds()?.into_iter().filter(|f| f.global).collect())
    }

    /// Every feed, shown or not, in order.
    pub fn all_feeds(&self) -> Result<Vec<Feed>> {
        let mut stmt = self.db.prepare(
            "SELECT f.id, f.source, f.global, s.id, s.source, s.name, s.query, s.filters_json
             FROM feed f LEFT JOIN saved_search s ON s.id = f.saved_search
             ORDER BY f.position, f.id",
        )?;
        let rows = stmt.query_map([], |r| {
            let saved = match r.get::<_, Option<i64>>(3)? {
                Some(id) => Some(SavedSearch { id, source: r.get(4)?, name: r.get(5)?, query: r.get(6)?, filters_json: r.get(7)? }),
                None => None,
            };
            Ok(Feed { id: r.get(0)?, source: r.get(1)?, saved, global: r.get::<_, i64>(2)? != 0 })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Adds a feed at the end. `None` when it's already there.
    pub fn add_feed(&self, source: i64, saved_search: Option<i64>, global: bool) -> Result<Option<i64>> {
        Ok(self
            .db
            .query_row(
                "INSERT OR IGNORE INTO feed (source, saved_search, global, position)
                 VALUES (?1, ?2, ?3, (SELECT COALESCE(MAX(position), 0) + 1 FROM feed))
                 RETURNING id",
                params![source, saved_search, global],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Swaps a Feed with the one shown above (or below) it; nothing happens at an end.
    pub fn move_feed(&self, id: i64, up: bool) -> Result<()> {
        let shown = self.feeds()?;
        let Some(i) = shown.iter().position(|f| f.id == id) else { return Ok(()) };
        let j = if up { i.checked_sub(1) } else { (i + 1 < shown.len()).then_some(i + 1) };
        let Some(j) = j else { return Ok(()) };
        // Positions can tie (rows from before a Restore or a Sync), so every feed is renumbered.
        let mut order: Vec<i64> = self.all_feeds()?.into_iter().map(|f| f.id).collect();
        let (a, b) = (order.iter().position(|x| *x == shown[i].id), order.iter().position(|x| *x == shown[j].id));
        if let (Some(a), Some(b)) = (a, b) {
            order.swap(a, b);
        }
        self.set_feed_order(&order)
    }

    /// Numbers the feeds 1, 2, 3… in this order.
    pub fn set_feed_order(&self, ids: &[i64]) -> Result<()> {
        let tx = self.write_tx()?;
        for (n, id) in ids.iter().enumerate() {
            tx.execute("UPDATE feed SET position = ?1 WHERE id = ?2", params![n as i64 + 1, id])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn remove_feed(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM feed WHERE id = ?1", [id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{DataDir, ProfileStore, Profiles};

    fn store() -> (tempfile::TempDir, ProfileStore) {
        let dir = tempfile::tempdir().unwrap();
        let data = DataDir::new(dir.path().join("data"));
        let profiles = Profiles::open(data.clone()).unwrap();
        let p = profiles.create("A", None).unwrap();
        let store = ProfileStore::open(&data, p.id).unwrap();
        (dir, store)
    }

    /// "source" or "source:saved search name", in order.
    fn shown(store: &ProfileStore) -> Vec<String> {
        store.feeds().unwrap().into_iter().map(|f| match f.saved {
            Some(s) => format!("{}:{}", f.source, s.name),
            None => f.source.to_string(),
        }).collect()
    }

    #[test]
    fn adds_in_order_and_refuses_a_duplicate() {
        let (_tmp, store) = store();
        let romance = store.save_search(1, "Romance", "love", "[]").unwrap();
        assert!(store.add_feed(1, None, true).unwrap().is_some());
        assert!(store.add_feed(1, None, true).unwrap().is_none(), "Latest twice");
        assert!(store.add_feed(1, Some(romance), true).unwrap().is_some(), "Latest and a saved search on one Source");
        assert!(store.add_feed(1, Some(romance), true).unwrap().is_none(), "the same saved search twice");
        assert!(store.add_feed(2, None, true).unwrap().is_some());
        assert_eq!(shown(&store), ["1", "1:Romance", "2"]);
        let f = &store.feeds().unwrap()[1];
        assert_eq!(f.saved.as_ref().map(|s| (s.id, s.query.as_str())), Some((romance, "love")));
    }

    #[test]
    fn moves_up_and_down_and_stops_at_the_ends() {
        let (_tmp, store) = store();
        let a = store.add_feed(1, None, true).unwrap().unwrap();
        store.add_feed(2, None, true).unwrap();
        let c = store.add_feed(3, None, true).unwrap().unwrap();
        store.move_feed(a, true).unwrap();
        store.move_feed(c, false).unwrap();
        assert_eq!(shown(&store), ["1", "2", "3"]);
        store.move_feed(c, true).unwrap();
        assert_eq!(shown(&store), ["1", "3", "2"]);
        store.move_feed(a, false).unwrap();
        assert_eq!(shown(&store), ["3", "1", "2"]);
        store.remove_feed(a).unwrap();
        assert_eq!(shown(&store), ["3", "2"]);
    }

    #[test]
    fn deleting_a_saved_search_removes_its_feed() {
        let (_tmp, store) = store();
        let romance = store.save_search(1, "Romance", "", "[]").unwrap();
        store.add_feed(1, Some(romance), true).unwrap();
        store.add_feed(1, None, true).unwrap();
        store.delete_saved_search(romance).unwrap();
        assert_eq!(shown(&store), ["1"]);
    }

    #[test]
    fn non_global_feeds_are_kept_but_not_listed() {
        let (_tmp, store) = store();
        let a = store.add_feed(1, None, true).unwrap().unwrap();
        assert!(store.add_feed(1, None, false).unwrap().is_some(), "the per-Source one is another feed");
        let c = store.add_feed(3, None, true).unwrap().unwrap();
        assert_eq!(shown(&store), ["1", "3"]);
        assert_eq!(store.all_feeds().unwrap().len(), 3);
        store.move_feed(c, true).unwrap();
        assert_eq!(shown(&store), ["3", "1"]);
        store.move_feed(a, true).unwrap();
        assert_eq!(shown(&store), ["1", "3"]);
        assert_eq!(store.all_feeds().unwrap().iter().filter(|f| !f.global).count(), 1);
    }
}
