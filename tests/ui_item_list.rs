#[path = "support/item_list.rs"]
mod support;

use egui_kittest::kittest::Queryable as _;
use egui_kittest::Harness;
use ghtl::app::components;
use ghtl::app::screens::stream::{ItemAction, StreamEvent};

use crate::support::{sample_archived_stream_item, sample_stream_item, ItemListHarness};

#[test]
fn item_list_action_buttons_emit_item_events() {
    let mut harness = Harness::new_ui_state(
        |ui, state: &mut ItemListHarness| {
            components::item_list::show(
                ui,
                &state.items,
                &mut state.avatar_cache,
                &mut state.list_state,
                &mut state.reset_scroll_to_top,
                &mut state.event,
            );
        },
        ItemListHarness::new(vec![sample_stream_item()]),
    );

    // Hover over the item card to reveal the action overlay
    harness.get_by_label("Improve stream").hover();
    harness.run_steps(10);

    harness.get_by_label("Mark read").click();
    harness.run_steps(10);
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::ItemAction(ItemAction::MarkRead(42)))
    ));

    harness.state_mut().event = None;
    harness.get_by_label("Bookmark").click();
    harness.run_steps(10);
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::ItemAction(ItemAction::Bookmark(42, true)))
    ));

    harness.state_mut().event = None;
    harness.get_by_label("Archive").click();
    harness.run_steps(10);
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::ItemAction(ItemAction::Archive(42, true)))
    ));

    harness.state_mut().event = None;
    harness.get_by_label("Mark Done").click();
    harness.run_steps(10);
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::ItemAction(ItemAction::MarkDone { id: 42, .. }))
    ));

    harness = Harness::new_ui_state(
        |ui, state: &mut ItemListHarness| {
            components::item_list::show(
                ui,
                &state.items,
                &mut state.avatar_cache,
                &mut state.list_state,
                &mut state.reset_scroll_to_top,
                &mut state.event,
            );
        },
        ItemListHarness::new(vec![sample_archived_stream_item()]),
    );

    // Hover over the item card to reveal the action overlay
    harness.get_by_label("Improve stream").hover();
    harness.run_steps(10);

    harness.get_by_label("Unarchive").click();
    harness.run_steps(10);
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::ItemAction(ItemAction::Archive(42, false)))
    ));
}

#[test]
fn snooze_menu_emits_a_duration_without_opening_the_item() {
    use ghtl::app::screens::stream::SnoozeDuration;

    let mut harness = Harness::new_ui_state(
        |ui, state: &mut ItemListHarness| {
            components::item_list::show(
                ui,
                &state.items,
                &mut state.avatar_cache,
                &mut state.list_state,
                &mut state.reset_scroll_to_top,
                &mut state.event,
            );
        },
        ItemListHarness::new(vec![sample_stream_item()]),
    );

    harness.get_by_label("Improve stream").hover();
    harness.run_steps(10);
    harness.get_by_label("Snooze").click();
    harness.run_steps(10);
    assert!(harness.state().event.is_none());
    harness.get_by_label("1 hour").click();
    harness.run_steps(10);
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::ItemAction(ItemAction::Snooze(
            42,
            SnoozeDuration::Hour
        )))
    ));
}

#[test]
fn item_list_item_click_emits_open_event() {
    let mut harness = Harness::new_ui_state(
        |ui, state: &mut ItemListHarness| {
            components::item_list::show(
                ui,
                &state.items,
                &mut state.avatar_cache,
                &mut state.list_state,
                &mut state.reset_scroll_to_top,
                &mut state.event,
            );
        },
        ItemListHarness::new(vec![sample_stream_item()]),
    );

    harness.get_by_label("Improve stream").click();
    harness.run();
    assert!(matches!(
        &harness.state().event,
        Some(StreamEvent::ItemAction(ItemAction::Open { id: 42, url }))
            if url == "https://github.example.test/owner/repo/pull/7"
    ));
    assert!(harness.query_by_label("Open").is_none());
}

#[test]
fn clicking_person_avatar_emits_matching_local_filter_input_add_without_opening_item() {
    for term in [
        "author:octo",
        "assignee:dev",
        "review-requested:triage",
        "reviewed-by:reviewer",
    ] {
        let mut harness = Harness::new_ui_state(
            |ui, state: &mut ItemListHarness| {
                components::item_list::show(
                    ui,
                    &state.items,
                    &mut state.avatar_cache,
                    &mut state.list_state,
                    &mut state.reset_scroll_to_top,
                    &mut state.event,
                );
            },
            ItemListHarness::new(vec![sample_stream_item()]),
        );

        let label = format!("Add to local filter: {term}");
        let avatar = harness.get_by_label(&label);
        let avatar_rect = avatar.rect();
        avatar.click();
        harness.run();

        match &harness.state().event {
            Some(StreamEvent::AddLocalFilterInputTerm(actual)) => assert_eq!(actual, term),
            Some(StreamEvent::ItemAction(_)) => {
                panic!("avatar click opened the item for {term} at {avatar_rect:?}")
            }
            Some(_) => panic!("avatar emitted another event for {term} at {avatar_rect:?}"),
            None => panic!("avatar emitted no event for {term} at {avatar_rect:?}"),
        }
    }
}

#[test]
fn clicking_header_metadata_adds_repo_and_item_type_filter_input_without_opening_item() {
    for term in ["repo:owner/repo", "is:pr"] {
        let mut harness = item_list_harness(sample_stream_item());

        harness
            .get_by_label(&format!("Add to local filter: {term}"))
            .click();
        harness.run();

        assert!(matches!(
            &harness.state().event,
            Some(StreamEvent::AddLocalFilterInputTerm(actual)) if actual == term
        ));
    }

    let mut issue = sample_stream_item();
    issue.item_type = ghtl::models::ItemType::Issue;
    let mut harness = item_list_harness(issue);
    harness
        .get_by_label("Add to local filter: is:issue")
        .click();
    harness.run();

    assert!(matches!(
        &harness.state().event,
        Some(StreamEvent::AddLocalFilterInputTerm(actual)) if actual == "is:issue"
    ));
}

#[test]
fn item_list_hides_user_names_when_avatars_are_present() {
    let harness = Harness::new_ui_state(
        |ui, state: &mut ItemListHarness| {
            components::item_list::show(
                ui,
                &state.items,
                &mut state.avatar_cache,
                &mut state.list_state,
                &mut state.reset_scroll_to_top,
                &mut state.event,
            );
        },
        ItemListHarness::new(vec![sample_stream_item()]),
    );

    assert!(harness.query_by_label("octo").is_none());
    assert!(harness.query_by_label("dev").is_none());
    assert!(harness.query_by_label("triage").is_none());
    assert!(harness.query_by_label("reviewer").is_none());
}

#[test]
fn item_list_shows_labels_as_badges_without_heading() {
    let harness = Harness::new_ui_state(
        |ui, state: &mut ItemListHarness| {
            components::item_list::show(
                ui,
                &state.items,
                &mut state.avatar_cache,
                &mut state.list_state,
                &mut state.reset_scroll_to_top,
                &mut state.event,
            );
        },
        ItemListHarness::new(vec![sample_stream_item()]),
    );

    harness.get_by_label("enhancement");
    assert!(harness.query_by_label("Labels: enhancement").is_none());
    assert!(harness.query_by_label("Labels:").is_none());
}

#[test]
fn item_list_keeps_comment_count_and_reviewer_row_visible() {
    let harness = Harness::new_ui_state(
        |ui, state: &mut ItemListHarness| {
            components::item_list::show(
                ui,
                &state.items,
                &mut state.avatar_cache,
                &mut state.list_state,
                &mut state.reset_scroll_to_top,
                &mut state.event,
            );
        },
        ItemListHarness::new(vec![sample_stream_item()]),
    );

    let comment_right = harness.get_by_label("5").rect().right();
    let reviewer_right = harness
        .get_by_label("Add to local filter: reviewed-by:reviewer")
        .rect()
        .right();
    harness.get_by_label("←");

    assert!(
        (comment_right - reviewer_right).abs() < 40.0,
        "review avatars must stay aligned to the card's right edge"
    );
}

#[test]
fn item_list_shows_requested_reviewer_row_without_completed_reviews() {
    let mut item = sample_stream_item();
    item.reviewers.clear();

    let harness = Harness::new_ui_state(
        |ui, state: &mut ItemListHarness| {
            components::item_list::show(
                ui,
                &state.items,
                &mut state.avatar_cache,
                &mut state.list_state,
                &mut state.reset_scroll_to_top,
                &mut state.event,
            );
        },
        ItemListHarness::new(vec![item]),
    );

    harness.get_by_label("←");
}

#[test]
fn item_list_places_following_item_below_a_measured_tall_item() {
    let mut tall_item = sample_stream_item();
    tall_item.title = "A title long enough to wrap in the card ".repeat(10);
    tall_item.labels = vec!["end-of-tall-item".to_owned()];

    let mut next_item = sample_stream_item();
    next_item.id = 43;
    next_item.title = "Next item".to_owned();
    next_item.labels.clear();

    let harness = Harness::new_ui_state(
        |ui, state: &mut ItemListHarness| {
            components::item_list::show(
                ui,
                &state.items,
                &mut state.avatar_cache,
                &mut state.list_state,
                &mut state.reset_scroll_to_top,
                &mut state.event,
            );
        },
        ItemListHarness::new(vec![tall_item, next_item]),
    );

    let tall_item_bottom = harness.get_by_label("end-of-tall-item").rect().bottom();
    let next_item_top = harness.get_by_label("Next item").rect().top();
    assert!(next_item_top > tall_item_bottom);
}

#[test]
fn item_list_scroll_reset_waits_for_a_populated_list() {
    let items = (0..20)
        .map(|index| {
            let mut item = sample_stream_item();
            item.id = index;
            item.title = format!("Item {index}");
            item.author_avatar_url = None;
            for person in item.assignees.iter_mut().chain(&mut item.review_requests) {
                person.avatar_url = None;
            }
            for reviewer in &mut item.reviewers {
                reviewer.avatar_url = None;
            }
            item
        })
        .collect();
    let mut harness = Harness::new_ui_state(
        |ui, state: &mut ItemListHarness| {
            components::item_list::show(
                ui,
                &state.items,
                &mut state.avatar_cache,
                &mut state.list_state,
                &mut state.reset_scroll_to_top,
                &mut state.event,
            );
        },
        ItemListHarness::new(items),
    );

    for _ in 0..3 {
        harness.get_by_label("Item 0").scroll_down();
    }
    harness.run();
    assert!(harness.query_by_label("Item 0").is_none());

    let items = std::mem::take(&mut harness.state_mut().items);
    harness.state_mut().reset_scroll_to_top = true;
    harness.run();
    harness.get_by_label("0 items");
    assert!(harness.state().reset_scroll_to_top);

    harness.state_mut().items = items;
    harness.run();
    harness.get_by_label("Item 0");
    assert!(!harness.state().reset_scroll_to_top);
}

fn item_list_harness(item: ghtl::models::StreamItem) -> Harness<'static, ItemListHarness> {
    Harness::new_ui_state(
        |ui, state: &mut ItemListHarness| {
            components::item_list::show(
                ui,
                &state.items,
                &mut state.avatar_cache,
                &mut state.list_state,
                &mut state.reset_scroll_to_top,
                &mut state.event,
            );
        },
        ItemListHarness::new(vec![item]),
    )
}

#[test]
fn escape_clears_keyboard_selection_without_scrolling_or_acting() {
    use eframe::egui::Key;

    let items = (0..35)
        .map(|index| keyboard_item(index, format!("Keyboard item {index}")))
        .collect();
    let mut harness = Harness::new_ui_state(show_keyboard_list, ItemListHarness::new(items));
    harness.key_press(Key::K);
    harness.run_steps(10);
    let before = harness.get_by_label("Keyboard item 34").rect();

    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(harness.get_by_label("Keyboard item 34").rect(), before);
    harness.key_press(Key::M);
    harness.run();
    assert!(harness.state().event.is_none());

    harness.key_press(Key::J);
    harness.run_steps(10);
    harness.key_press(Key::M);
    harness.run();
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::ItemAction(ItemAction::MarkRead(0)))
    ));
}

#[test]
fn escape_dismisses_a_menu_before_clearing_keyboard_selection() {
    use eframe::egui::Key;

    let mut harness = Harness::new_ui_state(
        |ui, state: &mut ItemListHarness| {
            ui.menu_button("Help", |ui| {
                ui.label("Item shortcuts");
            });
            show_keyboard_list(ui, state);
        },
        ItemListHarness::new(vec![keyboard_item(42, "Keyboard row")]),
    );
    harness.key_press(Key::J);
    harness.run();
    harness.get_by_label("Help").click();
    harness.run();
    harness.get_by_label("Item shortcuts");
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.query_by_label("Item shortcuts").is_none());
    harness.key_press(Key::M);
    harness.run();
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::ItemAction(ItemAction::MarkRead(42)))
    ));
}

#[test]
fn keyboard_scrolls_to_an_unrendered_row_and_applies_actions_to_it() {
    let items = (0..35)
        .map(|index| keyboard_item(index, format!("Keyboard item {index}")))
        .collect();
    let mut harness = Harness::new_ui_state(show_keyboard_list, ItemListHarness::new(items));
    assert!(harness.query_by_label("Keyboard item 34").is_none());

    harness.key_press(eframe::egui::Key::K);
    harness.run_steps(10);
    harness.get_by_label("Keyboard item 34");
    harness.key_press(eframe::egui::Key::O);
    harness.run();
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::ItemAction(ItemAction::Open { id: 34, .. }))
    ));

    harness.state_mut().event = None;
    harness.key_press(eframe::egui::Key::M);
    harness.run();
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::ItemAction(ItemAction::MarkRead(34)))
    ));
}

#[test]
fn keyboard_keeps_triage_position_when_an_action_removes_its_item() {
    use eframe::egui::Key;
    use ghtl::app::screens::stream::SnoozeDuration;

    let items = vec![
        keyboard_item(41, "First keyboard row"),
        keyboard_item(42, "Second keyboard row"),
    ];
    let mut harness = Harness::new_ui_state(
        |ui, state: &mut ItemListHarness| {
            let previous_event = state.event.take();
            show_keyboard_list(ui, state);
            if let Some(StreamEvent::ItemAction(ItemAction::MarkDone { id, .. })) = &state.event {
                state.items.retain(|item| item.id != *id);
            }
            if state.event.is_none() {
                state.event = previous_event;
            }
        },
        ItemListHarness::new(items),
    );
    harness.key_press(Key::J);
    harness.run();
    harness.key_press(Key::D);
    harness.run();
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::ItemAction(ItemAction::MarkDone { id: 41, .. }))
    ));

    harness.state_mut().event = None;
    harness.run();
    harness.key_press(Key::S);
    harness.run();
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::ItemAction(ItemAction::Snooze(
            42,
            SnoozeDuration::Hour
        )))
    ));
}

#[test]
fn keyboard_has_no_effect_during_text_entry_or_with_modifiers() {
    use eframe::egui::{Key, Modifiers, TextEdit};
    let mut text = String::new();
    let focus_filter = std::cell::Cell::new(false);
    let mut harness = Harness::new_ui_state(
        |ui, state: &mut ItemListHarness| {
            let filter = ui.add(TextEdit::singleline(&mut text));
            if focus_filter.replace(false) {
                filter.request_focus();
            }
            show_keyboard_list(ui, state);
        },
        ItemListHarness::new(vec![keyboard_item(42, "Keyboard row")]),
    );
    harness.key_press(Key::J);
    harness.run();
    focus_filter.set(true);
    harness.run();
    harness.key_press(Key::D);
    harness.run();
    assert!(harness.state().event.is_none());

    harness.key_press(Key::Escape);
    harness.run();
    harness.key_press_modifiers(Modifiers::CTRL, Key::D);
    harness.run();
    assert!(harness.state().event.is_none());

    harness.key_press(Key::D);
    harness.run();
    assert!(matches!(
        harness.state().event,
        Some(StreamEvent::ItemAction(ItemAction::MarkDone { id: 42, .. }))
    ));
}

fn show_keyboard_list(ui: &mut eframe::egui::Ui, state: &mut ItemListHarness) {
    components::item_list::show(
        ui,
        &state.items,
        &mut state.avatar_cache,
        &mut state.list_state,
        &mut state.reset_scroll_to_top,
        &mut state.event,
    );
}

fn keyboard_item(id: i64, title: impl Into<String>) -> ghtl::models::StreamItem {
    ghtl::models::StreamItem {
        id,
        title: title.into(),
        author_avatar_url: None,
        assignees: Vec::new(),
        review_requests: Vec::new(),
        reviewers: Vec::new(),
        ..sample_stream_item()
    }
}
