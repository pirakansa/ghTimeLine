use std::sync::mpsc;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::app::{AppMode, GhStreamApp};
use crate::models::{SavedQuery, Selection};
use crate::sync;

pub(super) struct RefreshOutcome {
    pub label: String,
    pub processed_count: usize,
    pub changed_count: usize,
    pub failed_count: usize,
    pub limited_query_count: usize,
    pub changed_item_ids: Vec<i64>,
}

impl GhStreamApp {
    pub(super) fn refresh_now(&mut self, ctx: egui::Context) {
        self.refresh_selected_scope("Manual refresh", ctx);
    }

    pub(super) fn maybe_poll(&mut self, ctx: &egui::Context) {
        let AppMode::Main(runtime) = &self.mode else {
            return;
        };
        let interval =
            Duration::from_secs(u64::from(runtime.config.refresh.polling_interval_seconds));
        let now = Instant::now();
        let last_poll_at = *self.last_poll_at.get_or_insert(now);
        let elapsed = now.duration_since(last_poll_at);
        let delay = if elapsed >= interval {
            self.last_poll_at = Some(now);
            self.refresh_all_queries("Polling refresh", ctx.clone());
            interval
        } else {
            interval - elapsed
        };
        ctx.request_repaint_after(delay);
    }

    /// Check if a background refresh has completed and apply the result.
    pub(super) fn poll_refresh_result(&mut self) {
        let Some(rx) = &self.refresh_rx else {
            return;
        };
        let outcome = match rx.try_recv() {
            Ok(outcome) => outcome,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.refresh_rx = None;
                Self::replace_status_error(
                    &mut self.status,
                    &mut self.status_history,
                    "Refresh failed because the background worker exited without a result. Try refreshing again.",
                );
                return;
            }
        };
        self.refresh_rx = None;
        Self::replace_status(
            &mut self.status,
            &mut self.status_history,
            refresh_status(
                &outcome.label,
                outcome.processed_count,
                outcome.changed_count,
                outcome.failed_count,
                outcome.limited_query_count,
            ),
        );
        if !outcome.changed_item_ids.is_empty() || outcome.failed_count > 0 {
            self.reload_queries();
        }
        if !outcome.changed_item_ids.is_empty() {
            self.defer_current_view_updates(&outcome.changed_item_ids);
        }
    }

    fn refresh_selected_scope(&mut self, label: &str, ctx: egui::Context) {
        let queries = match &self.mode {
            AppMode::Main(runtime) => match self.stream.selection {
                Selection::SavedQuery(id) => runtime
                    .saved_queries
                    .iter()
                    .find(|query| query.id == id)
                    .cloned()
                    .into_iter()
                    .collect::<Vec<_>>(),
                Selection::FilterStream(id) => runtime
                    .saved_queries
                    .iter()
                    .find(|query| query.filter_streams.iter().any(|stream| stream.id == id))
                    .cloned()
                    .into_iter()
                    .collect::<Vec<_>>(),
                Selection::Library(_) => runtime.saved_queries.clone(),
            },
            AppMode::Setup { .. } => Vec::new(),
        };
        self.refresh_queries(label, &queries, ctx);
    }

    fn refresh_all_queries(&mut self, label: &str, ctx: egui::Context) {
        let queries = match &self.mode {
            AppMode::Main(runtime) => runtime.saved_queries.clone(),
            AppMode::Setup { .. } => Vec::new(),
        };
        self.refresh_queries(label, &queries, ctx);
    }

    fn refresh_queries(&mut self, label: &str, queries: &[SavedQuery], ctx: egui::Context) {
        if queries.is_empty() {
            Self::replace_status(
                &mut self.status,
                &mut self.status_history,
                format!("{label}: no saved queries to refresh."),
            );
            return;
        }

        // Skip if a refresh is already in progress.
        if self.refresh_rx.is_some() {
            return;
        }

        let AppMode::Main(runtime) = &self.mode else {
            return;
        };

        let config = runtime.config.clone();
        let database_path = self.database_path.clone();
        let host_id = runtime.host_id;
        let queries = queries.to_vec();
        let label = label.to_owned();

        Self::replace_status(
            &mut self.status,
            &mut self.status_history,
            format!("{label}: refreshing..."),
        );

        let (tx, rx) = mpsc::channel();
        self.refresh_rx = Some(rx);

        std::thread::spawn(move || {
            let outcome = match crate::storage::Storage::open(&database_path) {
                Err(_) => RefreshOutcome {
                    failed_count: queries.len(),
                    limited_query_count: 0,
                    label,
                    processed_count: 0,
                    changed_count: 0,
                    changed_item_ids: Vec::new(),
                },
                Ok(storage) => {
                    let results = sync::refresh_saved_queries(&config, &storage, host_id, &queries);
                    let mut changed_item_ids = results
                        .iter()
                        .filter_map(|(_, r)| r.as_ref().ok())
                        .flat_map(|stats| stats.changed_item_ids.iter().copied())
                        .collect::<Vec<_>>();
                    changed_item_ids.sort_unstable();
                    changed_item_ids.dedup();
                    RefreshOutcome {
                        processed_count: results
                            .iter()
                            .filter_map(|(_, r)| r.as_ref().ok())
                            .map(|stats| stats.processed_count)
                            .sum(),
                        changed_count: results
                            .iter()
                            .filter_map(|(_, r)| r.as_ref().ok())
                            .map(|stats| stats.changed_count)
                            .sum(),
                        failed_count: results.iter().filter(|(_, r)| r.is_err()).count(),
                        limited_query_count: results
                            .iter()
                            .filter(|(_, result)| {
                                result.as_ref().is_ok_and(|stats| stats.search_limited)
                            })
                            .count(),
                        label,
                        changed_item_ids,
                    }
                }
            };
            let _ = tx.send(outcome);
            ctx.request_repaint();
        });
    }
}

fn refresh_status(
    label: &str,
    processed_count: usize,
    changed_count: usize,
    failed_count: usize,
    limited_query_count: usize,
) -> String {
    let mut status = format!("{label}: processed {processed_count} items; {changed_count} changed");
    if failed_count > 0 {
        status.push_str(&format!("; {failed_count} query refreshes failed"));
    }
    status.push('.');
    if limited_query_count > 0 {
        let limit = crate::github::rest::SEARCH_RESULT_LIMIT;
        status.push_str(&format!(
            " Fetched only the latest {limit} items for {limited_query_count} saved queries."
        ));
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AppConfig;
    use crate::storage::Storage;

    #[test]
    fn refresh_stays_busy_until_worker_disconnects_without_a_result() {
        let config = AppConfig::default_with_pat("ghp_test".to_owned());
        let storage = Storage::in_memory().expect("storage");
        let mut app = GhStreamApp::from_storage(config, storage, "Manual refresh: refreshing...")
            .expect("app");
        let (tx, rx) = mpsc::channel();
        app.refresh_rx = Some(rx);

        app.poll_refresh_result();

        assert!(app.refresh_rx.is_some());
        assert_eq!(app.status, "Manual refresh: refreshing...");
        assert_eq!(app.status_history.len(), 1);

        drop(tx);
        app.poll_refresh_result();

        assert!(app.refresh_rx.is_none());
        assert_eq!(
            app.status,
            "Refresh failed because the background worker exited without a result. Try refreshing again."
        );
        let entry = app.status_history.last().expect("refresh error");
        assert_eq!(entry.message, app.status);
        assert!(matches!(entry.level, crate::app::StatusLevel::Error));
    }

    #[test]
    fn polling_schedules_repaints_at_each_deadline() {
        let mut config = AppConfig::default_with_pat("ghp_test".to_owned());
        config.refresh.polling_interval_seconds = 60;
        let storage = Storage::in_memory().expect("storage");
        let mut app = GhStreamApp::from_storage(config, storage, "Ready").expect("app");
        let scheduled_delay = |app: &mut GhStreamApp| {
            let ctx = egui::Context::default();
            let (tx, rx) = mpsc::channel();
            ctx.set_request_repaint_callback(move |request| {
                tx.send(request.delay).expect("repaint receiver");
            });
            app.maybe_poll(&ctx);
            rx.try_recv().expect("scheduled repaint")
        };

        assert!((Duration::from_secs(59)..=Duration::from_secs(60))
            .contains(&scheduled_delay(&mut app)));
        assert_eq!(app.status, "Ready");

        let last_poll_at = Instant::now() - Duration::from_secs(30);
        app.last_poll_at = Some(last_poll_at);
        assert!((Duration::from_secs(29)..=Duration::from_secs(30))
            .contains(&scheduled_delay(&mut app)));
        assert_eq!(app.last_poll_at, Some(last_poll_at));
        assert_eq!(app.status, "Ready");

        app.last_poll_at = Some(Instant::now() - Duration::from_secs(60));
        assert!((Duration::from_secs(59)..=Duration::from_secs(60))
            .contains(&scheduled_delay(&mut app)));
        assert_eq!(app.status, "Polling refresh: no saved queries to refresh.");
    }

    #[test]
    fn refresh_status_reports_processed_and_changed_counts() {
        assert_eq!(
            refresh_status("Polling refresh", 51, 1, 0, 0),
            "Polling refresh: processed 51 items; 1 changed."
        );
    }

    #[test]
    fn refresh_status_reports_queries_limited_to_recent_matches() {
        assert_eq!(
            refresh_status("Polling refresh", 2000, 1, 0, 2),
            "Polling refresh: processed 2000 items; 1 changed. Fetched only the latest 1000 items for 2 saved queries."
        );
    }

    #[test]
    fn refresh_status_reports_failures_with_processed_and_changed_counts() {
        assert_eq!(
            refresh_status("Polling refresh", 51, 1, 2, 0),
            "Polling refresh: processed 51 items; 1 changed; 2 query refreshes failed."
        );
    }
}
