// Copyright (c) 2002-2026 Brent Simmons, Ranchero Software
// Copyright (c) 2026 Brandon LaRocque
// Licensed under the MIT License. See LICENSE in the project root for details.

//! Keyboard / menu actions for the main window.
//!
//! Port of NNW's `Shared/Resources/GlobalKeyboardShortcuts.plist` bindings
//! plus the Mac `MainWindowController` IBActions they drive. Every action is
//! a `gio::SimpleAction` on the window's `"win"` group; the application
//! installs accelerators via `gtk::Application::set_accels_for_action`.
//!
//! The action bodies themselves live as methods on `ViaductWindow` (see
//! `window.rs`). This module is purely wiring.

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

use crate::ui::window::ViaductWindow;

/// Registers every window-scoped action and sets its default accelerators.
///
/// Must be called after `ViaductWindow::new` has constructed the widget
/// (we store weak refs on the window inside each closure).
pub fn install(window: &ViaductWindow, app: &gtk::Application) {
    // Navigation
    register(window, "smart-read", |w| w.act_smart_read());
    register(window, "scroll-up", |w| w.act_scroll_up());
    register(window, "next-unread", |w| w.act_next_unread());
    register(window, "prev-unread", |w| w.act_prev_unread());
    register(window, "select-next", |w| w.act_select_next());
    register(window, "select-prev", |w| w.act_select_prev());

    // Status
    register(window, "toggle-read", |w| w.act_toggle_read());
    register(window, "mark-unread-advance", |w| {
        w.act_mark_unread_advance()
    });
    register(window, "toggle-star", |w| w.act_toggle_star());
    register(window, "mark-all-read", |w| w.act_mark_all_read());
    register(window, "mark-all-read-advance", |w| {
        w.act_mark_all_read_advance()
    });
    register(window, "mark-older-read", |w| w.act_mark_older_read());

    // Open / external
    register(window, "open-in-browser", |w| w.act_open_in_browser());
    register(window, "open-enclosure", |w| w.act_open_enclosure());
    register(window, "copy-url", |w| w.act_copy_url());
    register(window, "toggle-reader", |w| w.act_toggle_reader());
    register(window, "close-article", |w| w.act_close_article());
    // v2.2.0
    register(window, "print-article", |w| w.act_print_article());

    // App chrome
    register(window, "refresh", |w| w.act_refresh());
    register(window, "focus-search", |w| w.act_focus_search());
    register(window, "focus-article", |w| w.act_focus_article());
    register(window, "toggle-sidebar", |w| w.act_toggle_sidebar());
    register(window, "shortcuts", |w| w.act_shortcuts());
    register(window, "preferences", |w| w.act_preferences());
    register(window, "add-miniflux-account", |w| {
        crate::ui::miniflux_account_dialog::present(w);
    });
    register(window, "update-credentials", |w| {
        crate::ui::update_credentials_dialog::present(w);
    });
    register(window, "activity-log", |w| w.act_activity_log());

    // v2.6.25 share / send-to surface.
    register(window, "copy-title-and-url", |w| w.act_copy_title_and_url());
    register(window, "share-email", |w| w.act_share_email());
    register(window, "share-instapaper", |w| w.act_share_instapaper());

    // v2.7.0 — custom Smart Feeds.
    register(window, "new-smart-feed", |w| w.act_new_smart_feed());
    register(window, "delete-smart-feed", |w| {
        w.act_delete_clicked_smart_feed()
    });

    // Feed management
    register(window, "add-feed", |w| w.act_add_feed());

    // Context-menu actions on the right-clicked sidebar feed / folder.
    // Read the `right_clicked_feed` / `right_clicked_folder` RefCell
    // populated by the gesture handler before the popover was shown.
    register(window, "refresh-feed", |w| w.act_refresh_clicked_feed());
    register(window, "copy-feed-url", |w| w.act_copy_clicked_feed_url());
    register(window, "delete-feed", |w| w.act_delete_clicked_feed());
    register(window, "mark-feed-read", |w| w.act_mark_clicked_feed_read());
    register(window, "mark-folder-read", |w| {
        w.act_mark_clicked_folder_read()
    });
    // v2.1.0 sidebar editing
    register(window, "rename-feed", |w| w.act_rename_clicked_feed());
    register(window, "move-feed", |w| w.act_move_clicked_feed());
    register(window, "new-folder", |w| w.act_new_folder());
    // v2.4.0 per-feed settings
    register(window, "feed-settings", |w| w.act_feed_settings());
    // v2.6.0: drag-and-drop sidebar reorder fires this action after a
    // successful drop to repopulate the tree.
    register(window, "reload-sidebar", |w| {
        w.reload_sidebar_after_opml_change()
    });

    // OPML import/export — menu only, no accelerators (NNW does the same).
    register(window, "import-opml", |w| w.act_import_opml());
    register(window, "export-opml", |w| w.act_export_opml());
    register(window, "about", |w| w.act_about());
    register(window, "quit", |w| w.act_quit());

    if crate::is_debug_mode() {
        // Debug
        register(window, "debug-crash", |w| w.act_debug_crash());
        register(window, "debug-clear-caches", |w| w.act_debug_clear_caches());
        register(window, "debug-memory-snapshot", |w| {
            w.act_debug_memory_snapshot()
        });
    }

    // v2.6.22: stateful timeline-sort action backing the
    // `view-sort-descending-symbolic` MenuButton in the timeline
    // header. Initial state pulled from `timeline-sort-order`
    // GSetting; on activate the parameter is the next state (one of
    // "newest-first" / "oldest-first" / "title-ascending" /
    // "title-descending", the four nicks since v4.1.0). We propagate
    // the change back to the GSetting so the choice persists across
    // runs and any external dconf flip syncs the action state. The
    // window's sidebar-selection handler reads the GSetting fresh each
    // cycle (`current_timeline_sort()`), so a flip + reload-current-
    // timeline picks up the new sort order on the very next click.
    register_stateful_timeline_sort(window);
    register_stateful_show_read(window);

    // Accelerators. NNW-exact where available; roadmap's additions stacked
    // on top as alternates so both muscle memories work.
    //
    // gtk-rs accelerator strings use GTK's shorthand: "<Ctrl>r", "space",
    // "<Shift>space", "question", etc. — see gtk_accelerator_parse.
    // Space / Shift+Space stay unbound at the window level: WebKit pages
    // the article natively, and it can only do that while the WebView holds
    // focus. Phase 19 makes that reachable without a mouse — `j`/`k`/`n`
    // hand focus to the body (`advance_unread`), and `win.focus-article`
    // does it on demand — while the capture-phase nav shortcuts installed
    // on the WebView keep Down/Up/j/k/n navigating from there.
    // Still missing versus NNW: the "advance to next unread at bottom" half
    // of Smart Read needs an at-bottom scroll monitor, which needs a JS
    // bridge that §7.4's lockdown disables. So Space pages but never
    // advances; the smart-read / scroll-up actions stay registered as the
    // landing site for that work.
    set_bare_key_accels(app, true);
    app.set_accels_for_action("win.mark-all-read", &["<Ctrl>k"]);
    app.set_accels_for_action("win.open-enclosure", &["<Ctrl>Return"]);
    app.set_accels_for_action("win.copy-url", &["<Ctrl><Shift>c"]);
    app.set_accels_for_action("win.toggle-reader", &["<Ctrl><Shift>r"]);
    app.set_accels_for_action("win.print-article", &["<Ctrl>p"]);
    app.set_accels_for_action("win.add-feed", &["<Ctrl>n"]);
    app.set_accels_for_action("win.refresh", &["<Ctrl>r"]);
    app.set_accels_for_action("win.focus-search", &["<Ctrl>f"]);
    // F6 is the desktop convention for moving focus between panes, and is
    // free here. Escape (win.close-article) is the way back out.
    app.set_accels_for_action("win.focus-article", &["F6"]);
    app.set_accels_for_action("win.toggle-sidebar", &["F9"]);
    app.set_accels_for_action("win.shortcuts", &["<Ctrl>question"]);
    app.set_accels_for_action("win.quit", &["<Ctrl>q"]);

    // While a text field has the focus (the search field, a rename), the
    // bare keys are typing: take their accelerators off, and put them
    // back when the focus moves on.
    let app = app.downgrade();
    window.connect_notify_local(Some("focus-widget"), move |window, _| {
        if let Some(app) = app.upgrade() {
            let typing = gtk::prelude::GtkWindowExt::focus(window)
                .is_some_and(|widget| widget.is::<gtk::Text>() || widget.is::<gtk::TextView>());
            set_bare_key_accels(&app, !typing);
        }
    });
}

/// The accelerators that are bare keys, with no Ctrl or Alt. GTK runs
/// application accelerators before the focused widget sees the key, so
/// while these are on, typing "Bondi" into the search field fires
/// next-unread for the `n` and mark-older-read for the `o` instead of
/// typing them (and Return opens the browser, Escape closes the article).
const BARE_KEY_ACCELS: &[(&str, &[&str])] = &[
    ("win.next-unread", &["n"]),
    ("win.prev-unread", &["minus"]),
    ("win.select-next", &["Down", "j"]),
    ("win.select-prev", &["Up", "k"]),
    ("win.toggle-read", &["r", "m"]),
    ("win.mark-unread-advance", &["<Shift>m"]),
    ("win.toggle-star", &["s"]),
    ("win.mark-all-read-advance", &["l"]),
    ("win.mark-older-read", &["o"]),
    ("win.open-in-browser", &["b", "Return"]),
    ("win.close-article", &["Escape"]),
];

/// Put the bare-key accelerators on, or take them off while typing.
fn set_bare_key_accels(app: &gtk::Application, on: bool) {
    let (first, _) = BARE_KEY_ACCELS[0];
    if !app.accels_for_action(first).is_empty() == on {
        return;
    }
    for (action, accels) in BARE_KEY_ACCELS {
        app.set_accels_for_action(action, if on { accels } else { &[] });
    }
}

fn register<F>(window: &ViaductWindow, name: &str, body: F)
where
    F: Fn(&ViaductWindow) + 'static,
{
    let action = gio::SimpleAction::new(name, None);
    let weak = window.downgrade();
    action.connect_activate(move |_, _| {
        if let Some(w) = weak.upgrade() {
            body(&w);
        }
    });
    window.add_action(&action);
    // Silence unused-import on glib if nothing else references it.
    let _ = glib::MainContext::default();
}

/// v2.6.22: install the `win.timeline-sort` stateful action.
/// Parameter type `"s"` (a string nick — "newest-first" /
/// "oldest-first" / "title-ascending" / "title-descending" since
/// v4.1.0). Initial state read from the `timeline-sort-order`
/// GSetting; activation writes the new state back to the GSetting
/// and re-fetches the timeline so the user sees the new order
/// immediately. External flips of the GSetting (dconf, another
/// process) sync via `connect_changed`.
fn register_stateful_timeline_sort(window: &ViaductWindow) {
    let initial: glib::Variant = crate::preferences::settings()
        .map(|s| s.string(crate::preferences::keys::TIMELINE_SORT_ORDER))
        .map(|s| s.as_str().to_variant())
        .unwrap_or_else(|| "newest-first".to_variant());

    let action =
        gio::SimpleAction::new_stateful("timeline-sort", Some(glib::VariantTy::STRING), &initial);

    // Activation: GMenu sends the radio target as `parameter`. Hand
    // it to `change_state` so the standard activate→change-state
    // chain fires.
    action.connect_activate(|action, parameter| {
        if let Some(target) = parameter {
            action.change_state(target);
        }
    });

    let weak = window.downgrade();
    action.connect_change_state(move |action, value| {
        let Some(value) = value else { return };
        let Some(nick) = value.str() else { return };
        action.set_state(value);
        if let Some(s) = crate::preferences::settings()
            && s.string(crate::preferences::keys::TIMELINE_SORT_ORDER)
                .as_str()
                != nick
            && let Err(e) = s.set_string(crate::preferences::keys::TIMELINE_SORT_ORDER, nick)
        {
            tracing::warn!(?e, "failed to write timeline-sort-order");
        }
        if let Some(w) = weak.upgrade() {
            w.reload_current_timeline();
        }
    });

    // External flips sync the action state back so the menu's radio
    // mark stays accurate.
    if let Some(settings) = crate::preferences::settings() {
        let action_weak = action.downgrade();
        settings.connect_changed(
            Some(crate::preferences::keys::TIMELINE_SORT_ORDER),
            move |s, _| {
                let nick = s.string(crate::preferences::keys::TIMELINE_SORT_ORDER);
                if let Some(action) = action_weak.upgrade() {
                    action.set_state(&nick.as_str().to_variant());
                }
            },
        );
    }

    window.add_action(&action);
}

/// `win.show-read`'s initial state: a plain boolean (`b`), true when
/// there is no setting. An `Option<bool>` turned straight into a variant
/// is a maybe-boolean (`mb`): every later `true`/`false` then fails
/// GLib's type check, so the toggle never flips and menus show no check
/// mark.
fn show_read_state(setting: Option<bool>) -> glib::Variant {
    setting.unwrap_or(true).to_variant()
}

/// The `win.show-read` stateful boolean backing the timeline menu's
/// "Show read articles" check item (the NNW readFilter toggle, the
/// Mac `readFilteredButton`). Default true = today's behavior (read
/// articles visible, dimmed); off hides them from feed and folder
/// timelines. The window's fetch paths read the GSetting fresh on every
/// fetch (`current_show_read()`), so a flip + reload-current-timeline
/// applies immediately; external dconf flips sync the check mark back.
fn register_stateful_show_read(window: &ViaductWindow) {
    let initial = show_read_state(
        crate::preferences::settings()
            .map(|s| s.boolean(crate::preferences::keys::TIMELINE_SHOW_READ)),
    );

    let action = gio::SimpleAction::new_stateful("show-read", None, &initial);

    // Menu check items activate with a NULL parameter; flip the stored
    // state through the standard change-state chain.
    action.connect_activate(|action, _parameter| {
        let current = action.state().and_then(|v| v.get::<bool>()).unwrap_or(true);
        action.change_state(&(!current).to_variant());
    });

    let weak = window.downgrade();
    action.connect_change_state(move |action, value| {
        let Some(value) = value else { return };
        let show = value.get::<bool>().unwrap_or(true);
        action.set_state(value);
        if let Some(s) = crate::preferences::settings()
            && s.boolean(crate::preferences::keys::TIMELINE_SHOW_READ) != show
            && let Err(e) = s.set_boolean(crate::preferences::keys::TIMELINE_SHOW_READ, show)
        {
            tracing::warn!(?e, "failed to write timeline-show-read");
        }
        if let Some(w) = weak.upgrade() {
            w.reload_current_timeline();
        }
    });

    if let Some(settings) = crate::preferences::settings() {
        let action_weak = action.downgrade();
        settings.connect_changed(
            Some(crate::preferences::keys::TIMELINE_SHOW_READ),
            move |s, _| {
                if let Some(action) = action_weak.upgrade() {
                    action.set_state(
                        &s.boolean(crate::preferences::keys::TIMELINE_SHOW_READ)
                            .to_variant(),
                    );
                }
            },
        );
    }

    window.add_action(&action);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only keys without Ctrl or Alt go off while typing: the modified
    /// shortcuts (Ctrl+F, Ctrl+R, ...) keep working from a text field.
    #[test]
    fn only_bare_keys_go_off_while_typing() {
        for (action, accels) in BARE_KEY_ACCELS {
            assert!(action.starts_with("win."));
            for accel in *accels {
                assert!(
                    !accel.contains("<Ctrl>") && !accel.contains("<Alt>"),
                    "{action}: {accel}"
                );
            }
        }
    }

    /// The show-read action takes boolean changes, as its toggles and
    /// menu check item send them.
    #[test]
    fn show_read_flips_as_a_boolean() {
        for setting in [None, Some(true), Some(false)] {
            let initial = show_read_state(setting);
            assert_eq!(initial.type_(), glib::VariantTy::BOOLEAN);
            let action = gio::SimpleAction::new_stateful("show-read", None, &initial);
            let flipped = !setting.unwrap_or(true);
            action.connect_change_state(|action, value| {
                if let Some(value) = value {
                    action.set_state(value);
                }
            });
            action.change_state(&flipped.to_variant());
            assert_eq!(action.state().and_then(|v| v.get::<bool>()), Some(flipped));
        }
    }
}
