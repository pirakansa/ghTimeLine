use crate::app::{screens::stream, AppMode, GhStreamApp};

impl GhStreamApp {
    pub(super) fn item_action(&mut self, action: stream::ItemAction) {
        if let AppMode::Main(runtime) = &mut self.mode {
            if let stream::ItemAction::Open { id, url } = action {
                let read_result = runtime.storage.set_read_state(id, false);
                let open_result = open::that(url);
                let read_succeeded = read_result.is_ok();

                match (read_result, open_result) {
                    (Ok(()), Ok(())) => {
                        Self::replace_status(
                            &mut self.status,
                            &mut self.status_history,
                            "Opened in external browser.",
                        );
                    }
                    (Err(err), Ok(())) => {
                        Self::replace_status_error(
                            &mut self.status,
                            &mut self.status_history,
                            format!(
                                "Opened in external browser, but could not mark item read: {err}"
                            ),
                        );
                    }
                    (Ok(()), Err(err)) => {
                        Self::replace_status_error(
                            &mut self.status,
                            &mut self.status_history,
                            format!("Could not open browser: {err}"),
                        );
                    }
                    (Err(read_err), Err(open_err)) => {
                        Self::replace_status_error(
                            &mut self.status,
                            &mut self.status_history,
                            format!(
                                "Could not open browser: {open_err}; could not mark item read: {read_err}"
                            ),
                        );
                    }
                };

                if read_succeeded {
                    self.reload_queries();
                    self.reload_current_view_for_changed_items(&[id]);
                }
                return;
            }

            let item_id = match action {
                stream::ItemAction::MarkRead(id)
                | stream::ItemAction::MarkUnread(id)
                | stream::ItemAction::Bookmark(id, _)
                | stream::ItemAction::Archive(id, _)
                | stream::ItemAction::MarkDone { id, .. }
                | stream::ItemAction::UndoDone(id)
                | stream::ItemAction::Snooze(id, _)
                | stream::ItemAction::UndoSnooze(id) => id,
                stream::ItemAction::Open { .. } => unreachable!(),
            };
            let result = match action {
                stream::ItemAction::MarkRead(id) => runtime.storage.set_read_state(id, false),
                stream::ItemAction::MarkUnread(id) => runtime.storage.set_read_state(id, true),
                stream::ItemAction::Bookmark(id, bookmarked) => {
                    runtime.storage.set_bookmarked(id, bookmarked)
                }
                stream::ItemAction::MarkDone {
                    id,
                    updated_at_github,
                } => runtime.storage.mark_done(id, &updated_at_github),
                stream::ItemAction::UndoDone(id) => runtime.storage.undo_done(id),
                stream::ItemAction::Snooze(id, duration) => runtime
                    .storage
                    .snooze_item(id, chrono::Utc::now().timestamp() + duration.seconds()),
                stream::ItemAction::UndoSnooze(id) => runtime.storage.undo_snooze(id),
                stream::ItemAction::Archive(id, archived) => {
                    runtime.storage.set_archived(id, archived)
                }
                stream::ItemAction::Open { .. } => unreachable!(),
            };
            match result {
                Ok(()) => {
                    Self::replace_status(
                        &mut self.status,
                        &mut self.status_history,
                        "Item state updated.",
                    );
                    self.reload_queries();
                    self.reload_current_view_for_changed_items(&[item_id]);
                }
                Err(err) => Self::replace_status_error(
                    &mut self.status,
                    &mut self.status_history,
                    format!("Could not update item state: {err}"),
                ),
            }
        }
    }
}
