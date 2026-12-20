// Copyright (c) 2002-2026 Brent Simmons, Ranchero Software
// Copyright (c) 2026 Brandon LaRocque
// Licensed under the MIT License. See LICENSE in the project root for details.

//! Add / update a Miniflux account (the second supported remote; port
//! of NNW PR #5405's account-setup half). Fields: the server endpoint
//! (normalized per `Miniflux.normalizedEndpointURL`), an API token, or
//! a username + password for Basic auth. Save validates the endpoint
//! shape, verifies the credentials against `/v1/me` and the server
//! version floor, then stores credentials in the Secret Service and
//! the endpoint in the account's `db_info` table. A failed verification
//! leaves everything untouched.

use gtk::glib;
use gtk::prelude::*;

use crate::ui::rows;
use crate::ui::window::ViaductWindow;

/// Outcome of the verify+store leg, handed from the tokio-side task back
/// to the main-loop future over a oneshot. Both legs need the tokio
/// runtime (reqwest for the server check, oo7/zbus for the keyring);
/// running either under `spawn_future_local` panicked with "there is no
/// reactor running" (issue #1). The endpoint store rides the Account's
/// DB channel, so it happens on the caller side after the dialog
/// closes.
enum SaveOutcome {
    Stored,
    StoreFailed(String),
    VerifyFailed(String),
}

/// Which credential case the Save leg validated, so the caller stores
/// under the right keyring id ("miniflux" vs "miniflux-basic") and the
/// startup sniff activates the same backend the user configured.
enum CredentialCase {
    ApiToken,
    Basic,
}

/// Build and present the dialog. Fields pre-fill from the Secret
/// Service and the stored endpoint where they exist; Save verifies
/// against the server and only then stores.
pub fn present(parent: &ViaductWindow) {
    let group = rows::group(
        Some("Miniflux account"),
        Some(
            "Your self-hosted Miniflux server (for example https://rss.example.com), and either its API token (Settings \u{2192} API keys) or a username and password. Saving verifies against the server first; a failed verification leaves the stored credentials untouched.",
        ),
    );
    let (endpoint_row, endpoint_entry) = rows::entry_row(
        Some("Server URL"),
        None,
        None,
        Some("https://rss.example.com"),
    );
    let (token_row, token_entry) = rows::entry_row(
        Some("API token"),
        None,
        None,
        Some("leave blank to sign in with username and password"),
    );
    let (user_row, user_entry) =
        rows::entry_row(Some("Username (Basic auth)"), None, None, Some("you"));
    let (password_row, password_entry) =
        rows::entry_row(Some("Password (Basic auth)"), None, None, None);
    group.add(&endpoint_row);
    group.add(&token_row);
    group.add(&user_row);
    group.add(&password_row);

    let status = gtk::Label::builder()
        .halign(gtk::Align::Start)
        .wrap(true)
        .visible(false)
        .build();

    // Pre-fill from the stored credentials + endpoint (best-effort; a
    // locked or empty keyring just leaves the fields blank). The reads
    // are oo7/zbus + SQLite work that needs a tokio reactor, so they
    // run on the library runtime and hand results back over oneshots;
    // the entries cross only those channel awaits, so the widget work
    // stays on the main loop (issue #1).
    let endpoint_for_prefill = endpoint_entry.clone();
    let token_for_prefill = token_entry.clone();
    let user_for_prefill = user_entry.clone();
    let password_for_prefill = password_entry.clone();
    let account = parent.account();
    let account_for_prefill = account.clone();
    let (prefill_tx, prefill_rx) = tokio::sync::oneshot::channel();
    crate::spawn_on_runtime(async move {
        let account = account_for_prefill;
        let token_creds = crate::network::credentials::fetch_credentials("miniflux")
            .await
            .ok()
            .flatten();
        let basic_creds = if token_creds.is_some() {
            None
        } else {
            crate::network::credentials::fetch_credentials("miniflux-basic")
                .await
                .ok()
                .flatten()
        };
        let endpoint = account
            .db_info_get("miniflux-endpoint")
            .await
            .ok()
            .flatten();
        let _ = prefill_tx.send((token_creds, basic_creds, endpoint));
    });
    glib::spawn_future_local(async move {
        if let Ok((token_creds, basic_creds, endpoint)) = prefill_rx.await {
            if let Some(url) = endpoint {
                endpoint_for_prefill.set_text(&url);
            }
            if let Some(creds) = token_creds {
                token_for_prefill.set_text(creds.password.as_deref().unwrap_or_default());
            } else if let Some(creds) = basic_creds {
                user_for_prefill.set_text(&creds.username);
                password_for_prefill.set_text(creds.password.as_deref().unwrap_or_default());
            }
        }
    });

    let buttons = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .halign(gtk::Align::End)
        .spacing(12)
        .build();
    let cancel = gtk::Button::builder().label("Cancel").build();
    let save = gtk::Button::builder()
        .label("Verify and Save")
        .css_classes(["suggested-action"])
        .build();
    buttons.append(&cancel);
    buttons.append(&save);

    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(24)
        .margin_top(24)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();
    content.append(group.widget());
    content.append(&status);
    content.append(&buttons);

    let window = gtk::Window::builder()
        .title("Add Miniflux Account")
        .transient_for(parent)
        .modal(true)
        .default_width(480)
        .default_height(420)
        .child(&content)
        .build();
    crate::ui::close_on_escape(&window);

    let window_for_cancel = window.clone();
    cancel.connect_clicked(move |_| {
        window_for_cancel.close();
    });

    let window_for_save = window.clone();
    let status_for_save = status.clone();
    let save_for_save = save.clone();
    save.connect_clicked(move |_| {
        let endpoint_text = endpoint_entry.text().trim().to_string();
        let token = token_entry.text().trim().to_string();
        let username = user_entry.text().trim().to_string();
        let password = password_entry.text().trim().to_string();
        let window = window_for_save.clone();
        let status = status_for_save.clone();
        let save_btn = save_for_save.clone();

        let normalized =
            crate::network::miniflux::normalized_endpoint_url(&endpoint_text);
        let normalized = match normalized {
            Some(url) => url,
            None => {
                status.set_text("Enter your Miniflux server URL (for example https://rss.example.com).");
                status.set_visible(true);
                return;
            }
        };
        let credentials = if !token.is_empty() {
            crate::network::miniflux::MinifluxCredentials::ApiToken {
                username: username.clone(),
                token: token.clone(),
            }
        } else if !username.is_empty() && !password.is_empty() {
            crate::network::miniflux::MinifluxCredentials::Basic {
                username: username.clone(),
                password: password.clone(),
            }
        } else {
            status.set_text(
                "Enter an API token, or both a username and a password for Basic auth.",
            );
            status.set_visible(true);
            return;
        };
        let case = if !token.is_empty() {
            CredentialCase::ApiToken
        } else {
            CredentialCase::Basic
        };

        // Verify against the server; store only on success. The button
        // disables for the round trip so a slow check can't be
        // double-submitted. The verify (reqwest) and store (keyring)
        // legs run on the library runtime and hand a SaveOutcome back
        // over a oneshot; only the widget updates stay on the main loop
        // (issue #1).
        save_btn.set_sensitive(false);
        status.set_text("Verifying against your Miniflux server…");
        status.set_visible(true);
        let endpoint_clone = normalized.clone();
        let (outcome_tx, outcome_rx) = tokio::sync::oneshot::channel();
        crate::spawn_on_runtime(async move {
            let caller = crate::network::miniflux::MinifluxAPICaller::new();
            let outcome = match caller
                .validate_credentials(&endpoint_clone, &credentials)
                .await
            {
                // Store the server-filled username when /v1/me supplied
                // one (the caller returns the validated credentials).
                Ok(validated) => {
                    let (id, creds) = match &validated {
                        crate::network::miniflux::MinifluxCredentials::ApiToken {
                            username,
                            token,
                        } => (
                            "miniflux",
                            crate::network::credentials::Credentials {
                                username: username.clone(),
                                password: Some(token.clone()),
                            },
                        ),
                        crate::network::miniflux::MinifluxCredentials::Basic {
                            username,
                            password,
                        } => (
                            "miniflux-basic",
                            crate::network::credentials::Credentials {
                                username: username.clone(),
                                password: Some(password.clone()),
                            },
                        ),
                    };
                    // The delegate prefers a stored token over a Basic
                    // login, so a password login saved after a token kept
                    // using the old token. The other kind's secret is
                    // removed once the new one is stored.
                    let other = if id == "miniflux" {
                        "miniflux-basic"
                    } else {
                        "miniflux"
                    };
                    match crate::network::credentials::store_credentials(id, &creds).await {
                        Ok(()) => match crate::network::credentials::delete_credentials(other)
                            .await
                        {
                            Ok(()) => SaveOutcome::Stored,
                            Err(e) => SaveOutcome::StoreFailed(format!(
                                "the previous login could not be removed: {e}"
                            )),
                        },
                        Err(e) => SaveOutcome::StoreFailed(format!("{e}")),
                    }
                }
                Err(e) => SaveOutcome::VerifyFailed(format!("{e}")),
            };
            let _ = outcome_tx.send((case, normalized, outcome));
        });
        let account_for_store = account.clone();
        glib::spawn_future_local(async move {
            let account = account_for_store;
            match outcome_rx.await {
                Ok((case, endpoint, SaveOutcome::Stored)) => {
                    // Stamp the endpoint into the account's db_info so
                    // the delegate finds it on the next start. The DB
                    // channel is on the account; a store failure here
                    // is recoverable by re-running Save (the credentials
                    // are already in the keyring).
                    let endpoint_string = endpoint.as_str().trim_end_matches('/').to_string();
                    // A different server: its entry ids and fetch history
                    // aren't the old server's, so start over with it.
                    let previous = account.db_info_get("miniflux-endpoint").await.ok().flatten();
                    let moved = previous
                        .as_deref()
                        .is_some_and(|p| !p.is_empty() && p != endpoint_string);
                    let mut store_result = Ok(());
                    if moved {
                        store_result =
                            crate::database::delegate::forget_miniflux_server_state(&account).await;
                    }
                    if store_result.is_ok() {
                        store_result = account
                            .db_info_set("miniflux-endpoint", &endpoint_string)
                            .await;
                    }
                    let _ = case;
                    window.close();
                    if let Some(parent) = window
                        .transient_for()
                        .and_then(|p| p.downcast::<crate::ui::window::ViaductWindow>().ok())
                    {
                        let msg = match store_result {
                            Ok(()) => {
                                if parent.account().is_local_account() {
                                    "Miniflux account stored. Restart viaduct, then refresh, to pull your subscriptions.".to_string()
                                } else if parent.account().is_miniflux_account() {
                                    "Miniflux credentials updated.".to_string()
                                } else {
                                    "Miniflux account stored. Inoreader credentials are also present, so Inoreader stays active until they are removed; restart applies Miniflux only after that.".to_string()
                                }
                            }
                            Err(e) => format!(
                                "Verified, but storing the server URL failed: {e}. Run Save again to finish."
                            ),
                        };
                        parent.show_toast_public(&msg);
                    }
                }
                Ok((_, _, SaveOutcome::StoreFailed(e))) => {
                    save_btn.set_sensitive(true);
                    status.set_text(&format!("Verified, but storing failed: {e}"));
                    status.set_visible(true);
                }
                Ok((_, _, SaveOutcome::VerifyFailed(e))) => {
                    save_btn.set_sensitive(true);
                    status.set_text(&format!("Your Miniflux server rejected these credentials: {e}"));
                    status.set_visible(true);
                }
                Err(_) => {
                    // The runtime leg died before answering; let the
                    // user retry instead of leaving the dialog stuck.
                    save_btn.set_sensitive(true);
                    status.set_text("Verification did not complete; try again.");
                    status.set_visible(true);
                }
            }
        });
    });

    window.present();
}
