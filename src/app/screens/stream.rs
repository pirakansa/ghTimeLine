use std::collections::HashSet;

use eframe::egui;

use super::saved_query_manager;
use super::status_log;
use crate::app::components;
use crate::app::screens::saved_query_manager::SavedQueryManagerState;
use crate::app::screens::status_log::StatusLogState;
use crate::app::StatusEntry;
use crate::models::{
    AppConfig, FontSize, LibraryCounts, LibraryView, SavedQuery, Selection, SortOrder,
    StreamFilter, StreamItem, StreamSource, Theme,
};

pub struct StreamState {
    pub selection: Selection,
    pub filter: Option<StreamFilter>,
    pub local_filter: Option<String>,
    pub local_filter_input: String,
    pub(in crate::app) reset_item_list_scroll: bool,
    pub(in crate::app) pending_remote_item_ids: HashSet<i64>,
    pub(in crate::app) polling_interval_draft: u32,
    pub(in crate::app) saved_query_manager: SavedQueryManagerState,
    pub(in crate::app) status_log: StatusLogState,
    pub(in crate::app) avatar_cache: components::author_avatar::AvatarCache,
    pub(in crate::app) item_list: components::item_list::ItemListState,
}

impl Default for StreamState {
    fn default() -> Self {
        Self {
            selection: Selection::Library(LibraryView::Inbox),
            filter: None,
            local_filter: None,
            local_filter_input: String::new(),
            reset_item_list_scroll: false,
            pending_remote_item_ids: HashSet::new(),
            polling_interval_draft: 0,
            saved_query_manager: SavedQueryManagerState::default(),
            status_log: StatusLogState::default(),
            avatar_cache: components::author_avatar::AvatarCache::default(),
            item_list: components::item_list::ItemListState::default(),
        }
    }
}

pub enum StreamEvent {
    Select(Selection),
    SetFilter(Option<StreamFilter>),
    SetLocalFilter(Option<String>),
    AddLocalFilterInputTerm(String),
    AddFilterStream {
        saved_query_id: i64,
        name: String,
        filter_query: String,
        enabled: bool,
    },
    UpdateFilterStream {
        id: i64,
        name: String,
        filter_query: String,
        enabled: bool,
    },
    AddQuery {
        name: String,
        query: String,
        source: StreamSource,
        enabled: bool,
    },
    PreviewQuery {
        query: String,
        source: StreamSource,
    },
    UpdateQuery {
        id: i64,
        name: String,
        query: String,
        source: StreamSource,
        enabled: bool,
    },
    DeleteFilterStream(i64),
    DeleteQuery(i64),
    MoveQueryUp(i64),
    MoveQueryDown(i64),
    MarkLibraryRead(LibraryView),
    MarkFilterStreamRead(i64),
    MarkSavedQueryRead(i64),
    ExportQueries(String),
    ImportQueries(String),
    RefreshNow,
    ShowRemoteUpdates,
    SetDefaultSort(SortOrder),
    SetPollingInterval(u32),
    SetTheme(Theme),
    SetFontSize(FontSize),
    OpenSetup,
    ItemAction(ItemAction),
}

pub enum ItemAction {
    MarkRead(i64),
    MarkUnread(i64),
    Bookmark(i64, bool),
    Archive(i64, bool),
    MarkDone { id: i64, updated_at_github: String },
    UndoDone(i64),
    Snooze(i64, SnoozeDuration),
    UndoSnooze(i64),
    Open { id: i64, url: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnoozeDuration {
    Hour,
    Day,
    Week,
}

impl SnoozeDuration {
    pub(in crate::app) const ALL: [Self; 3] = [Self::Hour, Self::Day, Self::Week];

    pub(in crate::app) fn label(self) -> &'static str {
        match self {
            Self::Hour => "1 hour",
            Self::Day => "24 hours",
            Self::Week => "1 week",
        }
    }

    pub(in crate::app) fn seconds(self) -> i64 {
        match self {
            Self::Hour => 3_600,
            Self::Day => 86_400,
            Self::Week => 604_800,
        }
    }
}

pub(in crate::app) fn show(
    ui: &mut egui::Ui,
    state: &mut StreamState,
    config: &AppConfig,
    library_counts: &LibraryCounts,
    saved_queries: &[SavedQuery],
    items: &[StreamItem],
    status_history: &[StatusEntry],
) -> Option<StreamEvent> {
    if state.polling_interval_draft == 0 {
        state.polling_interval_draft = config.refresh.polling_interval_seconds;
    }
    let mut event = None;

    if state.saved_query_manager.open {
        saved_query_manager::show(ui, state, saved_queries, &mut event);
        return event;
    }

    if state.status_log.open {
        status_log::show(ui, state, status_history);
        return event;
    }

    components::menu_bar::show(ui, state, config, &mut event);
    components::status_bar::show(ui, state, status_history);
    components::left_pane::show(ui, state, library_counts, saved_queries, &mut event);

    egui::CentralPanel::default().show(ui, |ui| {
        components::toolbar::show(ui, state, config, &mut event);
        ui.separator();
        components::remote_updates_banner::show(
            ui,
            state.pending_remote_item_ids.len(),
            &mut event,
        );
        components::item_list::show(
            ui,
            items,
            &mut state.avatar_cache,
            &mut state.item_list,
            &mut state.reset_item_list_scroll,
            &mut event,
        );
    });

    event
}
