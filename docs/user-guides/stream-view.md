# Stream View

This guide explains the main stream window, filters, sorting, item actions, and
status messages.

## Main Window

The main window uses two panes:

- The left pane contains library entries and saved queries.
- The right pane contains the item list for the selected library entry or saved
  query.

The library section contains:

- **Inbox**: items that are neither archived, Done, nor snoozed across enabled saved queries
- **Bookmark**: bookmarked, non-archived items across enabled saved queries
- **Archived**: archived items across enabled saved queries
- **Done**: items marked Done across enabled saved queries
- **Snoozed**: items snoozed across enabled saved queries

Saved queries can also contain **filter streams**. A filter stream reuses the
parent saved query's locally cached items and adds another local filter layer,
so opening it does not create extra GitHub traffic by itself.

Each saved query entry shows its unread count. Archived, Done, and snoozed items are
excluded.

Right-click a Library entry or saved query with unread items and select
**Mark all as read** to clear its unread count. For Library entries, this
affects unread items in the selected library scope across enabled saved queries.

## Filtering And Sorting

The toolbar supports these filters:

- **All**: no additional filter
- **Open**: open issues, open unmerged pull requests, and discussions
- **Unread**: unread items
- **Bookmarked**: bookmarked items

The toolbar also includes a temporary **Local filter** field. It narrows the
currently visible list from the local database only, so applying it does not
trigger a GitHub refresh.

Supported local filter terms:

- `author:<login>`
- `assignee:<login>`
- `draft:true` or `draft:false`
- `involves:<login>`
- `is:issue`, `is:pr`, `is:discussion`, `is:open`, `is:closed`, or `is:merged`
- `label:<name>`
- `org:<owner>`
- `repo:<owner/name>`
- `review-requested:<login>`
- `reviewed-by:<login>`
- `user:<owner>`

`involves:` is broader than the other people filters. It matches authors,
assignees, requested reviewers, reviewers, stored participants/commenters, and
users mentioned in the fetched body or comment text.

You can combine different keys with spaces. Different keys are matched together,
repeated values of the same key are matched as alternatives, repeated `is:`
terms narrow by category such as `is:pr is:open`, and repeated `label:` terms
must all be present. Use **Apply** to activate the filter and **Clear** to
remove it.

Select an author, assignee, requested-reviewer, or reviewer avatar in an item
card to append its matching term to the **Local filter** input. Selecting an
avatar whose term is already present does not add a duplicate term.

Select the repository reference in an item header to append `repo:<owner/name>`,
or select its type icon to append `is:issue`, `is:pr`, or `is:discussion`.
Icon and header clicks only prepare the input; select **Apply** to filter the
visible item list.

Filter streams use the same local filter syntax, but they persist under a saved
query in the left pane and saved query manager.

The sort selector supports:

- Updated at
- Created at
- Read at
- Closed at
- Merged at

Library views, saved query views, and filter stream views use the toolbar sort,
which is saved as the default sort in the YAML configuration. Sorting changes
the stored item list display; refreshes always retrieve recently updated GitHub
items first.

When either manual refresh or automatic polling finds remote changes that
affect the currently visible list, the app keeps your current reading position
and displays an update banner above the list. Select **Show updates** to load
the new ordering and contents. Actions you make directly on an item, such as
marking it read or archiving it, remain immediately visible.

## Item Actions

Each list item shows the repository, item type, number, title, update time,
unread state, the author avatar, assignee avatars, reviewer avatars and review
status when available, comment count, state, and labels.

The list supports direct actions:

- **Mark read**
- **Mark unread**
- **Bookmark**
- **Remove bookmark**
- **Archive**
- **Mark Done** or **Undo Done**
- **Snooze** or **Undo Snooze**
- **Open**

**Open** launches the item URL in the system default web browser. The app does
not include an embedded detail browser in v1.

Use **Mark Done** to remove an item from Inbox and your query streams. Find it
in **Done**, where **Undo Done** restores its usual visibility. Done preserves
the existing read, bookmark, and archive state. If a newer update is waiting,
select **Show updates** before marking the item Done.

When a later sync finds a newer update, the item leaves Done and becomes unread.
Archived items stay archived, and bookmarked items remain bookmarked. Done state
is local to this database and is lost if the database is deleted.

Use **Snooze** on an active item to hide it from Inbox and query streams for
one hour, 24 hours, or one week. Find it in **Snoozed**, where the deadline is
shown in UTC and **Undo Snooze** returns it early. A snoozed item returns when
its deadline passes, even if no GitHub query runs. If **Show updates** is
already visible, use it to see returning items in the refreshed list.

Snoozing keeps the current read and bookmark state. Marking the item Done
cancels snooze. If you archive it while it is snoozed, it stays archived
after the deadline. Snooze state is local to the database.

## Keyboard Shortcuts

Open **Help** to see the item shortcuts. Press **J** or **K** to highlight the
next or previous item. The list scrolls to the highlighted item. With no
highlight, **J** starts at the first item and **K** starts at the last item.

| Key | Action on the highlighted item |
| --- | --- |
| **O** | Open in the browser |
| **M** | Toggle read or unread |
| **D** | Mark Done or undo Done |
| **S** | Snooze for one hour or undo Snooze |

Press **Esc** to clear the highlight without scrolling or changing read state.
If an input has focus or a menu is open, the first **Esc** leaves the input
or closes the menu. Press **Esc** again to clear the highlight.

If a shortcut removes an item from the current list, the
highlight moves to the next item, or the previous item at the end of the list.

## Status Messages

The bottom status bar shows the latest lightweight status message for setup,
refresh, preferences, errors, host name, and redacted token state. Errors are
shown without clearing the current item list.

Select the status indicator to open the **Status log** and review recent
messages.

## Preferences

Use **Preferences** in the top menu bar for:

- **Host settings** to reopen the setup screen
- **Theme** to switch between system, light, and dark
- **Font size** to switch between X-Small, Small, Default, Large, and X-Large
- **Polling interval** to change automatic refresh timing
