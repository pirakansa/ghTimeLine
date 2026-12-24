use eframe::egui;

use crate::app::screens::stream::{ItemAction, SnoozeDuration};
use crate::models::StreamItem;

#[derive(Clone, Copy)]
pub(super) enum Command {
    Next,
    Previous,
    ClearSelection,
    Open,
    Read,
    Done,
    Snooze,
}

const SHORTCUTS: [(egui::Key, Command, &str); 7] = [
    (egui::Key::J, Command::Next, "Next item"),
    (egui::Key::K, Command::Previous, "Previous item"),
    (
        egui::Key::Escape,
        Command::ClearSelection,
        "Clear item highlight",
    ),
    (egui::Key::O, Command::Open, "Open in browser"),
    (egui::Key::M, Command::Read, "Toggle read state"),
    (egui::Key::D, Command::Done, "Mark or undo Done"),
    (egui::Key::S, Command::Snooze, "Snooze for 1 hour or undo"),
];

pub(in crate::app) fn show_shortcut_help(ui: &mut egui::Ui) {
    ui.separator();
    ui.strong("Item shortcuts");
    for (key, _, description) in SHORTCUTS {
        ui.label(format!("{} · {description}", key.name()));
    }
    ui.label("Esc leaves a focused control or closes a menu first.");
}

pub(super) fn shortcuts_blocked(ui: &egui::Ui) -> bool {
    egui::Popup::is_any_open(ui.ctx())
        || ui.memory(|memory| memory.focused().is_some() || memory.top_modal_layer().is_some())
}

pub(super) fn command(ui: &egui::Ui, was_blocked: bool) -> Option<Command> {
    if shortcuts_blocked(ui) {
        return None;
    }

    ui.input(|input| {
        input.events.iter().find_map(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } = event
            else {
                return None;
            };
            // egui may already have dismissed the control by the time the list sees Esc.
            if modifiers.any() || (was_blocked && *key == egui::Key::Escape) {
                return None;
            }
            SHORTCUTS
                .iter()
                .find(|(shortcut, _, _)| shortcut == key)
                .map(|(_, command, _)| *command)
                .filter(|command| !repeat || matches!(command, Command::Next | Command::Previous))
        })
    })
}

impl Command {
    pub(super) fn navigation_target(self, selected: Option<usize>, len: usize) -> Option<usize> {
        match self {
            Self::Next => Some(selected.map_or(0, |index| (index + 1).min(len - 1))),
            Self::Previous => Some(selected.map_or(len - 1, |index| index.saturating_sub(1))),
            _ => None,
        }
    }

    pub(super) fn item_action(self, item: &StreamItem) -> Option<ItemAction> {
        match self {
            Self::Open => Some(super::open_action(item)),
            Self::Read if item.is_unread => Some(ItemAction::MarkRead(item.id)),
            Self::Read => Some(ItemAction::MarkUnread(item.id)),
            Self::Done => Some(super::done_action(item)),
            Self::Snooze if item.snoozed_until.is_some() => Some(ItemAction::UndoSnooze(item.id)),
            Self::Snooze if !item.is_done && !item.is_archived => {
                Some(ItemAction::Snooze(item.id, SnoozeDuration::Hour))
            }
            _ => None,
        }
    }
}
