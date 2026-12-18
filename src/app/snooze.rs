use std::time::Duration;

use chrono::{DateTime, Utc};
use eframe::egui;

use crate::app::{AppMode, GhStreamApp};

const RETRY_DELAY: Duration = Duration::from_secs(5);

impl GhStreamApp {
    pub(super) fn maintain_snoozes(&mut self, ctx: &egui::Context, now: DateTime<Utc>) {
        let AppMode::Main(runtime) = &self.mode else {
            return;
        };
        let storage = &runtime.storage;
        let result = (|| {
            let mut deadline = storage.next_snooze_deadline()?;
            let mut expired = Vec::new();
            if deadline.is_some_and(|until| until <= now.timestamp()) {
                expired = storage.expire_snoozes(now.timestamp())?;
                deadline = storage.next_snooze_deadline()?;
            }
            Ok::<_, crate::storage::StorageError>((expired, deadline))
        })();
        match result {
            Ok((expired, deadline)) => {
                if !expired.is_empty() {
                    let has_pending_updates = !self.stream.pending_remote_item_ids.is_empty();
                    self.reload_queries();
                    self.reload_current_view_for_changed_items(&expired);
                    if has_pending_updates {
                        self.defer_current_view_updates(&expired);
                    }
                }
                if let Some(until) =
                    deadline.and_then(|timestamp| DateTime::from_timestamp(timestamp, 0))
                {
                    let delay = (until - now).to_std().unwrap_or_default();
                    ctx.request_repaint_after(delay);
                }
            }
            Err(error) => {
                Self::replace_status_error(
                    &mut self.status,
                    &mut self.status_history,
                    format!("Could not check snoozed items: {error}"),
                );
                ctx.request_repaint_after(RETRY_DELAY);
            }
        }
    }
}
