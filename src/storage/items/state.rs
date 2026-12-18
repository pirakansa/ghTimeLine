use rusqlite::{params, OptionalExtension};

use super::{github_updated_at_advanced, now_rfc3339};
use crate::models::LibraryView;
use crate::storage::{Result, Storage, StorageError};

impl Storage {
    pub fn record_saved_query_match(
        &self,
        saved_query_id: i64,
        stream_item_id: i64,
        search_rank: Option<i64>,
    ) -> Result<bool> {
        let now = now_rfc3339();
        let existed = self
            .connection()
            .query_row(
                "SELECT 1
                 FROM saved_query_matches
                 WHERE saved_query_id = ?1 AND stream_item_id = ?2",
                params![saved_query_id, stream_item_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        self.connection().execute(
            "INSERT INTO saved_query_matches (
                saved_query_id, stream_item_id, first_seen_at, last_seen_at, search_rank
             ) VALUES (?1, ?2, ?3, ?3, ?4)
             ON CONFLICT(saved_query_id, stream_item_id)
             DO UPDATE SET last_seen_at = excluded.last_seen_at,
                           search_rank = excluded.search_rank",
            params![saved_query_id, stream_item_id, now, search_rank],
        )?;
        Ok(!existed)
    }

    pub fn list_unread_item_ids_for_saved_query(&self, saved_query_id: i64) -> Result<Vec<i64>> {
        let mut statement = self.connection().prepare(
            "SELECT stream_item_id
             FROM saved_query_matches
             WHERE saved_query_id = ?1
               AND stream_item_id IN (
                   SELECT stream_item_id
                   FROM item_state
                   WHERE is_unread = 1 AND is_archived = 0 AND done_at_remote_update IS NULL
                     AND snoozed_until IS NULL
               )",
        )?;
        let rows = statement.query_map([saved_query_id], |row| row.get::<_, i64>(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn list_unread_item_ids_for_filter_stream(
        &self,
        filter_stream_id: i64,
    ) -> Result<Vec<i64>> {
        self.list_item_ids_for_filter_stream(
            filter_stream_id,
            Some(crate::models::StreamFilter::Unread),
        )
    }

    pub fn list_unread_item_ids_for_library(
        &self,
        host_id: i64,
        library: LibraryView,
    ) -> Result<Vec<i64>> {
        let sql = format!(
            "SELECT DISTINCT s.stream_item_id
             FROM item_state s
             JOIN stream_items i ON i.id = s.stream_item_id
             WHERE i.host_id = ?1
               AND s.is_unread = 1
               AND {}
               AND EXISTS (
                   SELECT 1
                   FROM saved_query_matches m
                   JOIN saved_queries q ON q.id = m.saved_query_id
                   WHERE m.stream_item_id = i.id AND q.enabled = 1
               )",
            library_state_clause(library)
        );
        let mut statement = self.connection().prepare(&sql)?;
        let rows = statement.query_map([host_id], |row| row.get::<_, i64>(0))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn set_read_state(&self, stream_item_id: i64, unread: bool) -> Result<()> {
        let now = now_rfc3339();
        let read_at = if unread { None } else { Some(now.as_str()) };
        let unread_at = if unread { Some(now.as_str()) } else { None };
        self.connection().execute(
            "UPDATE item_state
             SET is_unread = ?1, read_at = ?2, unread_at = ?3, updated_at = ?4
             WHERE stream_item_id = ?5",
            params![i64::from(unread), read_at, unread_at, now, stream_item_id],
        )?;
        Ok(())
    }

    pub fn mark_saved_query_read(&self, saved_query_id: i64) -> Result<usize> {
        let now = now_rfc3339();
        let updated = self.connection().execute(
            "UPDATE item_state
             SET is_unread = 0, read_at = ?1, unread_at = NULL, updated_at = ?1
             WHERE is_unread = 1
               AND is_archived = 0
               AND done_at_remote_update IS NULL
               AND snoozed_until IS NULL
               AND stream_item_id IN (
                   SELECT stream_item_id
                   FROM saved_query_matches
                   WHERE saved_query_id = ?2
               )",
            params![now, saved_query_id],
        )?;
        Ok(updated)
    }

    pub fn mark_filter_stream_read(&self, filter_stream_id: i64) -> Result<usize> {
        let unread_item_ids = self.list_unread_item_ids_for_filter_stream(filter_stream_id)?;
        if unread_item_ids.is_empty() {
            return Ok(0);
        }

        let now = now_rfc3339();
        let placeholders = vec!["?"; unread_item_ids.len()].join(", ");
        let sql = format!(
            "UPDATE item_state
             SET is_unread = 0, read_at = ?1, unread_at = NULL, updated_at = ?1
             WHERE stream_item_id IN ({placeholders})"
        );
        let mut params = vec![rusqlite::types::Value::Text(now)];
        params.extend(
            unread_item_ids
                .iter()
                .copied()
                .map(rusqlite::types::Value::Integer),
        );
        self.connection()
            .execute(&sql, rusqlite::params_from_iter(params))
            .map_err(Into::into)
    }

    pub fn mark_library_read(&self, host_id: i64, library: LibraryView) -> Result<usize> {
        let now = now_rfc3339();
        let sql = format!(
            "UPDATE item_state
             SET is_unread = 0, read_at = ?1, unread_at = NULL, updated_at = ?1
             WHERE is_unread = 1
               AND {}
               AND stream_item_id IN (
                   SELECT i.id
                   FROM stream_items i
                   WHERE i.host_id = ?2
                     AND EXISTS (
                         SELECT 1
                         FROM saved_query_matches m
                         JOIN saved_queries q ON q.id = m.saved_query_id
                         WHERE m.stream_item_id = i.id AND q.enabled = 1
                     )
               )",
            library_state_clause(library)
        );
        let updated = self.connection().execute(&sql, params![now, host_id])?;
        Ok(updated)
    }

    pub fn set_bookmarked(&self, stream_item_id: i64, bookmarked: bool) -> Result<()> {
        let now = now_rfc3339();
        let bookmarked_at = if bookmarked { Some(now.as_str()) } else { None };
        self.connection().execute(
            "UPDATE item_state
             SET is_bookmarked = ?1, bookmarked_at = ?2, updated_at = ?3
             WHERE stream_item_id = ?4",
            params![i64::from(bookmarked), bookmarked_at, now, stream_item_id],
        )?;
        Ok(())
    }

    pub fn mark_done(&self, stream_item_id: i64, displayed_timestamp: &str) -> Result<()> {
        self.with_immediate_transaction(|storage| {
            let current_timestamp = storage.connection().query_row(
                "SELECT updated_at_github FROM stream_items WHERE id = ?1",
                [stream_item_id],
                |row| row.get::<_, String>(0),
            )?;
            if github_updated_at_advanced(displayed_timestamp, &current_timestamp) {
                return Err(StorageError::ItemUpdatedBeforeDone);
            }
            storage.set_done_baseline(stream_item_id, Some(displayed_timestamp))
        })
    }

    pub fn undo_done(&self, stream_item_id: i64) -> Result<()> {
        self.set_done_baseline(stream_item_id, None)
    }

    fn set_done_baseline(&self, stream_item_id: i64, baseline: Option<&str>) -> Result<()> {
        self.connection().execute(
            "UPDATE item_state
             SET done_at_remote_update = ?1, updated_at = ?2,
                 snoozed_until = CASE WHEN ?1 IS NOT NULL THEN NULL ELSE snoozed_until END
             WHERE stream_item_id = ?3",
            params![baseline, now_rfc3339(), stream_item_id],
        )?;
        Ok(())
    }

    pub fn snooze_item(&self, stream_item_id: i64, until: i64) -> Result<()> {
        let count = self.connection().execute(
            "UPDATE item_state SET snoozed_until = ?1, updated_at = ?2
             WHERE stream_item_id = ?3 AND done_at_remote_update IS NULL AND is_archived = 0",
            params![until, now_rfc3339(), stream_item_id],
        )?;
        if count == 0 {
            return Err(StorageError::ItemCannotBeSnoozed);
        }
        Ok(())
    }

    pub fn undo_snooze(&self, stream_item_id: i64) -> Result<()> {
        self.connection().execute(
            "UPDATE item_state SET snoozed_until = NULL, updated_at = ?1 WHERE stream_item_id = ?2",
            params![now_rfc3339(), stream_item_id],
        )?;
        Ok(())
    }

    pub fn next_snooze_deadline(&self) -> Result<Option<i64>> {
        Ok(self.connection().query_row(
            "SELECT MIN(snoozed_until) FROM item_state WHERE snoozed_until IS NOT NULL",
            [],
            |row| row.get(0),
        )?)
    }

    pub fn expire_snoozes(&self, now: i64) -> Result<Vec<i64>> {
        let mut statement = self.connection().prepare(
            "UPDATE item_state SET snoozed_until = NULL, updated_at = ?1
             WHERE snoozed_until <= ?2 RETURNING stream_item_id",
        )?;
        let ids = statement.query_map(params![now_rfc3339(), now], |row| row.get(0))?;
        ids.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn set_archived(&self, stream_item_id: i64, archived: bool) -> Result<()> {
        let now = now_rfc3339();
        let archived_at = if archived { Some(now.as_str()) } else { None };
        self.connection().execute(
            "UPDATE item_state
             SET is_archived = ?1, archived_at = ?2, updated_at = ?3
             WHERE stream_item_id = ?4",
            params![i64::from(archived), archived_at, now, stream_item_id],
        )?;
        Ok(())
    }
}

fn library_state_clause(library: LibraryView) -> &'static str {
    match library {
        LibraryView::Inbox => {
            "is_archived = 0 AND done_at_remote_update IS NULL AND snoozed_until IS NULL"
        }
        LibraryView::Bookmark => "is_bookmarked = 1 AND is_archived = 0",
        LibraryView::Archived => "is_archived = 1",
        LibraryView::Done => "done_at_remote_update IS NOT NULL",
        LibraryView::Snoozed => "snoozed_until IS NOT NULL",
    }
}
