#[path = "support/toolbar.rs"]
mod support;

use egui_kittest::kittest::Queryable as _;
use egui_kittest::Harness;
use ghtl::app::components;
use ghtl::app::screens::stream::StreamEvent;

use crate::support::{sample_toolbar_harness, ToolbarHarness};

#[test]
fn toolbar_buttons_emit_refresh_and_filter_events() {
    let mut harness = Harness::new_ui_state(
        |ui, state: &mut ToolbarHarness| {
            components::toolbar::show(ui, &mut state.stream, &state.config, &mut state.event);
        },
        sample_toolbar_harness(),
    );

    harness.get_by_label("Refresh").click();
    harness.run();
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::RefreshNow)
    ));

    harness.state_mut().event = None;
    harness.get_by_label("Unread").click();
    harness.run();
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::SetFilter(Some(
            ghtl::models::StreamFilter::Unread
        )))
    ));
}

#[test]
fn toolbar_apply_local_filter_emits_event() {
    let mut harness = Harness::new_ui_state(
        |ui, state: &mut ToolbarHarness| {
            components::toolbar::show(ui, &mut state.stream, &state.config, &mut state.event);
        },
        sample_toolbar_harness(),
    );

    harness.state_mut().stream.local_filter_input = "author:octo".to_owned();
    harness.get_by_label("Apply").click();
    harness.run();

    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::SetLocalFilter(Some(ref value))) if value == "author:octo"
    ));
}

#[test]
fn remote_updates_banner_emits_show_updates_event() {
    let mut harness = Harness::new_ui_state(
        |ui, state: &mut ToolbarHarness| {
            components::remote_updates_banner::show(ui, 2, &mut state.event);
        },
        sample_toolbar_harness(),
    );

    harness.get_by_label("2 updated items available.");
    harness.get_by_label("Show updates").click();
    harness.run();

    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::ShowRemoteUpdates)
    ));
}

#[test]
fn preferences_menu_emits_open_setup_event() {
    let mut harness = Harness::new_ui_state(
        |ctx, state: &mut ToolbarHarness| {
            components::menu_bar::show(ctx, &mut state.stream, &state.config, &mut state.event);
        },
        sample_toolbar_harness(),
    );

    harness.get_by_label("Preferences").click();
    harness.run();
    harness.get_by_label("Host settings").click();
    harness.run();

    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::OpenSetup)
    ));
}

#[test]
fn help_menu_shows_app_version_and_item_shortcuts() {
    let mut harness = Harness::new_ui_state(
        |ctx, state: &mut ToolbarHarness| {
            components::menu_bar::show(ctx, &mut state.stream, &state.config, &mut state.event);
        },
        sample_toolbar_harness(),
    );

    harness.get_by_label("Help").click();
    harness.run();

    let expected_version_label = format!("Version {}", env!("CARGO_PKG_VERSION"));
    harness.get_by_label(&expected_version_label);
    harness.get_by_label("J · Next item");
    harness.get_by_label("S · Snooze for 1 hour or undo");
    assert!(harness.state().event.is_none());
}
