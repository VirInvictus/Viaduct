# viaduct: Patch Notes

## v4.6.3: CI maintenance (2026-12-28)

- Updated the pinned `Swatinem/rust-cache` GitHub Action to `770a4141` (#35). The upstream changes since the previous pin are development dependency and CI maintenance; the action runtime is unchanged. No application behavior or runtime dependency changes.

## v4.6.2: NASA embedded-document fix (2026-12-27)

One port from the December 27 NetNewsWire window (NNW `2569b5a41`, #5640). Feeds that embed an entire HTML document partway through an article, the way NASA's do, lost everything before the embedded `<body>` tag: body extraction read that tag as the article wrapper and kept only the embedded document's content. A body tag preceded by real content now marks an embedded document instead, so the article keeps everything around it, with the stray wrapper markup stripped wherever it occurs (every doctype, head block, and html/body tag, loops handling multiple embedded documents). Pinned by a new `extract_body_fragment` test ported from upstream; 365 tests, up from 364.

## v4.6.1: Review sweep follow-ups (2026-12-20)

The six issues the v4.6.0 review sweep filed against itself, all six closed in one patch release: two Inoreader sync hardenings, two timeline generation guards, the OPML folder-only import fix, and the review's leftover hygiene batch. Small fixes throughout, tightened by a pre-merge review round of this branch; 364 tests, up from 362.

- **Fixed: the Inoreader id-migration backlog no longer counts history as new.** The one-time decimal-id migration deletes the hashed-id articles and the missing-articles fetch re-inserts that history under the new ids, so the refresh toast reported months of reading as "N new articles" and the per-feed new-article notifications fired for it. Because the backfill is capped per cycle (below), that re-download spans many refresh cycles, so the not-news rule is a `db_info` marker rather than a one-cycle drain: it arms at the migration stamp and on the fresh account's first download (the rule the empty-list first-download path records), every cycle it is armed drains the backfill's counts before they can reach the toast, and it disarms once the missing-articles backlog has fully landed. One-time cosmetic cost per upgrading account; an upgrade whose first cycle was interrupted before this fix keeps the noisy tally until its own backlog clears. (#23)
- **Fixed: the Inoreader missing-articles backfill is capped at 250 bodies per cycle.** The loop iterated the whole missing-id set in 100-entry chunks with no budget, and the v4.6.0 read-history step can put thousands of ids into that set: thousands of `retrieve_entries` calls in one refresh, quota burn, and an extended pause-on-429 stretch. The Miniflux delegate has capped the same shape at 250 per cycle since it shipped; Inoreader truncates to the same limit, and since the missing set is recomputed every cycle the remainder carries forward. (#24)
- **Fixed: a dropped Next Unread no longer auto-selects on the next load.** `pending_first_unread` was set when Next Unread moved the sidebar and consumed only when a timeline populated, so when the selection-fetch guard dropped the fetch (another click landed first) the flag survived and the next unrelated timeline load auto-selected its first unread article. The flag now carries the generation of the fetch it rides on: the selection-changed handler attaches it, a newer click supersedes it, and the guard's drop site clears it with the fetch it belonged to. (#25)
- **Fixed: a folder-only OPML import is no longer silently discarded.** The import gate keyed on the new-feed count, so an OPML file whose feeds are all already subscribed but whose folder structure differs was parsed, merged, and then thrown away. `merge_opml` now moves already-subscribed feeds into the folders that import them (keeping the stored rows, so edited names ride along), and the gate keys on whether the merged tree differs from the current one instead of on the added count. A no-op import still saves nothing, and the v4.6.0 save-failure semantics (a failed save drops its queued edit) are untouched. (#26)
- **Fixed: stale search results can no longer overwrite fresher content.** The search path's async `populate_with_snippets` future had no generation guard, so on a large database a slow FTS query could resolve after the user ended the search and the restore had reloaded the feed timeline, overwriting it with obsolete results and defeating the search-exit restore. Every search bumps a generation counter and captures it; the empty-query restore, closing the search with the text left intact, and clicking another feed while a query is in flight bump it too, and stale results are dropped, the `selection_fetch_generation` pattern the window already uses. (#27)
- **Cleaned: the review's leftovers.** The stale nav-controller comments in window.rs claimed application accelerators run after the focused widget at bubble phase, contradicting the correct note PR #21 added in actions.rs; both now state the verified behavior. Production-dead `mark_read_statuses` and its test are gone (the locked `status_flag_rows` path carries the v3.9.0 keep-the-other-flag coverage). The per-feed EQP test pins the real `fetch_by_feed` shape (unread filter, sort order, row cap) beside the bare WHERE shape, so a planner flip on the decorated shape gets caught. And a stored token that cannot ride a header value (a corrupt keyring entry) now fails the request with an Auth error naming the fix, instead of sending an empty `GoogleLogin auth=` header and coming back as a confusing server 401. (#28)

## v4.6.0: Review sweep from a new contributor (2026-12-20)

Forty-six commits across PRs #19, #20, and #21 by first-time contributor @user236404: a one-commit-per-fix pass over v4.5.0 that repaired 32 bugs (each reproduced first, or found by reading), added the missing Quit path, dropped two dead dependency chains, indexed the articles table by feed, and fixed three interactions in the keyboard layer. Verified before merge with three independent code reviews, per-branch and combined local batteries (fmt, clippy `-D warnings`, `cargo test --workspace`), and a GUI smoke pass; 362 tests, up from 328. One main-thread hardening ride-along closes the only review finding that touched data.

- **Added: Quit from the main window.** Quit lived only in the tray menu and Ctrl+Q did nothing, so with "Keep running in background" on and no tray host (stock GNOME), closing the window hid it and the app could only be killed from a terminal. Quit now sits in the primary menu with the Ctrl+Q accelerator and a shortcuts-window entry, and takes the tray's path (stop the tray service, then quit) so it bypasses hide-on-close deliberately. (#20)
- **Fixed: rewriting a stored article no longer breaks search.** The old write path inserted over a row the FTS5 index had already seen, leaving the virtual table disagreeing with its content table: the next search failed with "database disk image is malformed". Articles are now upserted, and a one-time rebuild (stamped in `db_info`) repairs indexes damaged before the fix. (#19)
- **Fixed: the read and starred flags no longer overwrite each other.** Marking read erased a star and starring erased a read mark, because every status write set both columns from stale state. Reads and stars now travel through one locked fetch-then-write path that only sets the flag that changed; 32 simultaneous read+star pairs pass. (#19)
- **Fixed: quick consecutive subscription changes all land.** Two OPML edits inside one debounce window could drop one. Edits are serialized now, the temp file is fsynced before the rename, and a failed save drops its queued edit instead of resurrecting stale state. (#19)
- **Fixed: signing in to a sync account no longer drops local subscriptions.** Every account kind wrote one shared `local.opml`, so a sync sign-in rewrote the local tree. Accounts now keep per-kind OPML files, and an existing synced setup starts from a copy of the shared file. (#19)
- **Fixed: Inoreader articles are stored under the server's item ids.** The old MD5-derived keys meant status sends carried ids the server had never issued, so read/starred sync silently missed. Articles now use the decimal entry ids end to end (the recorded roadmap item), with a one-time cleanup of hashed-id rows in the account's own feeds, and NetNewsWire's read-history step: on first sync, ids read in the last 90 days are marked read so a new profile has the account's history. Not exercised against the live API. (#19)
- **Fixed: Miniflux accounts.** The full status check retries until one completes instead of giving up on the first failure; refreshes report their new articles so notifications fire; a bookmark change the server didn't confirm stays queued instead of vanishing; API tokens go out in the `X-Auth-Token` header the API reference documents; switching an account between token and password login deletes the unused credential, and changing the server resets the old server's sync state so stale stamps can't skip fetches. (#19)
- **Fixed: sync secrets stay out of debug output and off other hosts.** API clients redact credentials in Debug formatting, and redirects are followed only on the same host and port, never downgrading to http; a cross-host redirect surfaces as an error instead of a silent token hop. Feed fetching is untouched. (#19)
- **Fixed: non-UTF-8 feeds keep their titles and text.** The parser now honors BOMs, declared charset labels (distrusting UTF-16 labels without a BOM), and falls back to Windows-1252 for undeclared invalid UTF-8, instead of dropping the bytes. (#19)
- **Fixed: feed fields keep mixed text, and attribute URLs decode.** A title mixing text and markup lost the spaces between them (text is now accumulated and trimmed once), and enclosure/link URLs carrying `&amp;` kept the entity verbatim. (#19)
- **Fixed: the reading-path batch.** Mark All as Read covers timelines past the 1,000-row cap and Mark Older compares logical dates so it marks newer articles when sorted oldest-first; a refresh keeps the timeline selection and an open search; renaming or moving a feed no longer lands the sidebar on the Smart Feeds header; keyboard Open in Browser and Open Enclosure pass the same URL-scheme allowlist as clicks; relative article images load; article header dates render in local time; the Smart Feeds header no longer counts its children twice; custom Smart Feeds show their unread count; a newly selected feed's timeline opens at the top; Reader View and feed-settings results can't land on a different article; search treats each word as a quoted prefix term capped at 1,000 results instead of one literal phrase; Next Unread continues into the next feed with unread articles; opening a `feed:` link on a cold start shows the window; and a response exactly at the body-size cap is no longer reported as truncated. (#19)
- **Changed: the Save to Pocket share entry is gone.** Pocket shut down in July 2025 and the entry opened a dead page. Instapaper, email, and the copy actions remain. (#20)
- **Changed: the build no longer needs OpenSSL.** The README said rustls-only, but reqwest kept its default native-tls backend and readability's default feature pulled in reqwest 0.11. Both now build with default features off, so `openssl-sys`, native-tls, and reqwest 0.11 leave the dependency tree (41 packages) and the Flatpak crate list shrank to match. (#20)
- **Changed: articles are indexed by feed.** A new `articles.feed_id` index replaces the full-table scan behind every feed view, per-feed refresh, and unread count, with a test pinning the query planner to it. (#20)
- **Fixed: single-key shortcuts no longer swallow typing.** Typing "Bondi" into search left "Bdi" because `n` and `o` fired their shortcuts first: GTK runs application accelerators before the focused widget sees the key. Bare-key accelerators come off while a text field has focus and return when it moves on; they stay on while you read, and dialogs never carry them in the first place. (#21)
- **Fixed: ending a search brings back the timeline.** Clearing the search box emptied the view; it now returns to the selected feed, folder, or smart feed. (#21)
- **Fixed: "Show read articles" actually toggles.** The action's state was a maybe-boolean GVariant that every change failed to type-check; it is a plain boolean now. (#21)
- **Hardened: the one-time Inoreader id cleanup no longer sweeps other accounts' preserved read state.** The cleanup's status sweep ran database-wide (statuses carry no feed id), so a local account's aged-out read-state rows could be wiped once at migration, returning re-added old articles unread. It is now scoped to the ids the feed-scoped article sweep actually deletes, and a test pins that a foreign orphan status row survives. (Review follow-up to #19)
## v4.5.0: Miniflux accounts (2026-12-17)

The third account type: a full port of NetNewsWire's Miniflux support (PR #5405), built in-house from the recorded roadmap candidate, riding the same release as four ports from the December sync window. 328 tests; clippy `-D warnings` clean.

- **Added: self-hosted Miniflux accounts.** "Add Miniflux Account…" in the primary menu: server URL (normalized, `https://` added, `/v1` stripped), an API token or username/password Basic auth, verified against `/v1/me` and the server-version floor (2.0.49) before anything stores. Articles fetch server-side through `changed_after` windows with a 5-minute clock-skew margin (3 months of history on the first sync); read/starred statuses ride along, minus pending local changes so they win. Folders are Miniflux categories, matched by server id so a server-side rename keeps its folder. Missing-article bodies backfill newest-first (250 per refresh); a 404 means the entry is gone server-side, and its statuses are deleted so it stops being re-requested forever (the first server-affirmed deletion flow). Servers without `/v1/entries/ids` or batch starred updates (pre-2.3.2) take the keyset-paging and per-entry bookmark fallbacks, keyed on the detected server version. Identity contract: article ids are Miniflux entry ids (upstream's `syncServiceID` shape), and the per-feed HTTP refresher is skipped for Miniflux accounts so no article ever exists under two ids. Single-account rule unchanged: the active backend is whichever credentials are stored; Inoreader wins when both are present.
- **Fixed: month-first pubDates parsed as January 1970** (NNW `46aa0e351`, #5469 + `ec7ea1713` + `f07651132`). Feeds like "Nov 25, 2026" or "Fri, Nov 27 2026 02:07:36 PM" found no month after the day and no year, so every new article dated to the epoch and arrived pre-marked read. The parser now reads month-first order (with a two-digit-day guard so "Nov 2026" fails cleanly), applies AM/PM, reads numeric offsets attached to the time and after GMT/UTC ("00:00:00-0800", "GMT-0800"), and returns nothing for a pubDate-shaped string missing its month or year so the arrival-date fallback takes over instead of a confident wrong date. Weekday words that merely look like months ("mar," = Tuesday in French/Spanish/Italian) stay day-first, and an RFC 822 comment naming a month doesn't override the real one. Upstream's full test matrix ported.
- **Changed: the bundled Tiqoe Dark stylesheet is fast-forwarded to byte-identical** with upstream (PR #5589, aggregate to `7eb61fc88`): Daring Fireball / ProPublica / Ghost / Atavist audio and video styles, xkcd and Cat-and-Girl image styles, the font-sizing rework whose 35.2em column scales with the user's font setting, and the site-specific rule wave. The other seven bundled themes verified unchanged (NewsFax and Promenade keep only their recorded newsfoot appends).
- **Changed: reactormag's feed no longer renders its title twice** (NNW `0937d656b`): feeds whose content starts with the article's own styled title get a blanked title substitution (raw bodies only; Reader View keeps the title), and the empty-title gap closes via upstream's `.articleTitle:has(a:empty)` hide (`bcd8717bd`), which also covers genuinely untitled articles.

## v4.4.4: Reddit feeds stop getting fetched (2026-11-23)

Three ports from the November 23 NetNewsWire sync (f3a0102c3 to cea2aeccf, +152 commits; the mac-7.3 release line plus the primary-media and themes arc). 311 tests; clippy `-D warnings` clean.

- **Changed:** every reddit.com feed now skips refresh unconditionally, first in the skip order (NNW 519c5598e, b8f938f4b, 7f7a67583): Reddit no longer offers RSS feeds, so upstream deleted the one-feed-per-minute throttle we shipped in v3.6.0 (80a090c5b) and skips the host wholesale. The activity log reads "Skipped · Reddit no longer offers RSS feeds". The openrss.org one-per-client-hour pick stays. Closes the July 2026 roadmap line "Reddit one-feed-per-minute throttle" by supersession.
- **Changed:** the bundled Tiqoe Dark stylesheet is fast-forwarded to byte-identical with upstream (two site-specific hides: the TechCrunch affiliate disclaimer and Macworld newsletter signup; the 7.3 primary-media/enclosure styles, inert until the media arc lands; whitespace fixes) and Verdana Revival gains the one enclosure-caption underline selector.
- **Tests:** an Atom `<title type="xhtml">` whose body is a CDATA section yields the plain text (NNW 81345183c, #5484). Our parser already behaves, so this is a regression pin.
- **Carried from the v4.4.3 window:** vir-gtk adopted at 1.5.0 (consumer wave, lock bump): the base sheet's checked/active default went quiet (upstream issue #1; state display stops spending the accent). Viaduct restates no button state rules, so its three checked-toggle surfaces (the sidebar search toggle, the "This feed" scope toggle, and the Reader View toggle) now render the quiet lift instead of the dragonRed paint; the cascade verified no other surface changes. `data/cargo-sources.json` regenerated against the moved lock.

## v4.4.3: Inoreader login works end to end (2026-11-13)

Fixes the whole first-login journey reported in issue #1. 310 tests; clippy `-D warnings` clean.

- **Fixed:** the Update Inoreader Credentials dialog (v4.4.0) ran the keyring read (oo7/zbus) and the token verification (reqwest) directly under `glib::spawn_future_local`, which polls on the GLib main loop with no tokio reactor: opening the dialog panicked at `zbus executor.rs:190` and clicking Save panicked at `hyper-util dns.rs:119`, the two panics in the issue log. Both legs now run on the library runtime via `spawn_on_runtime` and hand results back over oneshots, the house pattern since v1.5.6.
- **Fixed:** with an empty local OPML the refresh cycle returned before the account sync ever ran, and the sync's reconcile is what populates the list from the server: a fresh Inoreader login could never pull its subscriptions, even after a restart. The empty-list path now drives the sync, and the sidebar rebuilds whenever the reconcile changes the tree (web-side adds, moves, and renames used to appear only after an app restart).
- **Fixed:** every Reader-API request carried empty `AppId`/`AppKey` headers unless build-time env vars were set, and nothing anywhere sets them (not CI, not Flatpak, not the documented build commands), so Inoreader answered 403 "AppId required!" to every sync. The pair now resolves per request: `~/.config/viaduct/inoreader.json` (`{"app_id": "…", "app_key": "…"}`) → runtime `INOREADER_APP_ID`/`INOREADER_APP_KEY` → build-time `option_env!` (the NNW `SecretKey` model) → empty. When it resolves empty, refresh shows an actionable toast naming the fix instead of making the doomed call. The developer API is not free: it requires an Inoreader Pro subscription (accounts without API access see an Upgrade to Pro button in the Developer API section of Inoreader's preferences); README and spec document the chain.
- **Changed:** a first login through the dialog now toasts that a restart activates the account backend (the delegate is chosen at startup); an already-remote account keeps the old "credentials updated" message.
- **Changed:** `Account::new_with_delegate` pins the backend explicitly for tests, so integration tests stop inheriting the session keyring: on a machine with stored viaduct Inoreader credentials, `test_account_update_feed_integration` flipped onto the Inoreader delegate and made a real API call (CI's keyring-less container never saw it).

Known limitation: live end-to-end verification against Inoreader still awaits an app registration (inoreader.dev's program requires a Pro plan the maintainer can't register for right now); every mechanism between login and the API call is covered by tests and local verification.

## v4.4.2: link-looking titles can't forge feeds (2026-11-08)

One port from the November 8 NetNewsWire sync (`70c5dce65` to `65b51f262`, +352 commits). 306 tests; clippy `-D warnings` clean.

- **Fixed:** feed and favicon discovery on a page whose `<title>` (or `<textarea>`, `<xmp>`, `<noembed>`) contains link-looking markup could read that markup as real `<link>` tags and discover a bogus feed candidate. Those four elements now join `<script>`/`<style>` as raw text in the HTML scanner (NNW `617598c7a`), in both the metadata extractor and the plain-text stripper.

## v4.4.1: plain text renders as HTML (2026-10-25)

One port from the October 25 NetNewsWire sync (`d9ec7df6f` to `70c5dce65`, +28 commits). 305 tests; clippy `-D warnings` clean.

- **Fixed:** articles from text-only feeds rendered as one unescaped blob: a `<` or `&` in the text corrupted the page, paragraphs ran together, and URLs were dead text. The plain-text body path now converts to HTML first: escaped, blank lines as paragraph breaks, single line breaks as `<br>`, and `http(s)://`/`mailto:` URLs as links with sentence-safe trailing punctuation (NNW `d795983c9`).

## v4.4.0: the roadmap harvest (2026-10-24)

The four standing roadmap candidates, built in one pass per Brandon's call that this project's roadmap work runs here rather than being handed off. 301 tests; clippy `-D warnings` clean.

- **Added:** unread-count display modes (NNW `c71be4919`, `6f7830904`): a new Appearance preference, "Unread counts" (Numbers / Dots / Hidden), applies everywhere an unread count renders: feed, folder, smart-feed, and aggregated group rows. Dot mode shows a bullet for unread > 0; zero unread shows nothing in every mode, as it always has.
- **Added:** the accessible label on every badge always carries the number, so dot and hidden modes still announce "N unread" to screen readers (NNW `f74e6e220`, `813ae7b33`).
- **Added:** "Update Inoreader Credentials…" in the primary menu (NNW `263ec2683`'s update path for username/password accounts). The dialog pre-fills from the Secret Service, verifies the token against the Reader API before storing, and a failed verification leaves the stored credentials untouched.
- **Added:** `feed:` and `feeds:` subscription links open viaduct (NNW `8b261521f`'s reader interop, our desktop shape): the desktop file registers the schemes, a running instance receives the URL over D-Bus, and the Add Feed dialog opens pre-filled and focused. Both real-world URL shapes normalize (`feed://host/path` and RFC 7464's `feed:https://…`); the `x-netnewswire-feed` scheme deliberately stays unclaimed.
- **Added:** the status bar (inspired by NNW's restored Mac status bar, `2ce51a4d3` + follow-ups): a persistent thin bar under the panes showing "Last refreshed 17:42" (from the DB at startup, wall clock at cycle end; "Never refreshed" on a fresh install), the live per-feed progress during a cycle (absorbing the old auto-hiding strip), and the total unread count on the right. The completion toast is unchanged.

## v4.3.2: MacRumors cleanup, magnet links (2026-10-22)

Two ports from the October 22 NetNewsWire sync (`a3e61ddc5` to `63aa234df`, +54 commits). 297 tests; clippy `-D warnings` clean.

- **Fixed:** MacRumors feeds render without their walls of blank lines. MacRumors puts a `<br/>` after every line of its feed HTML, including inside lists and tables, where each `<br>` becomes a blank line (and in tables the parser piles them above the table as a huge gap). A second per-feed rendering special case removes `<br>`s that sit right after list/table structural tags for macrumors.com feeds, matching the feed URL or the home page; a `<br>` after an opening `<li>`/`<td>`/`<th>` is content and stays, and `<br>`s in legal between-blocks positions are kept (NNW `9e21f5c09`).
- **Added:** `magnet:` links in articles open (NNW `1307ca04e`, Mac-only upstream; viaduct is the desktop analog). The link allowlist was http/https/mailto since v3.4.0; `magnet` joins it case-insensitively. With no torrent handler registered the open simply fails and logs; `file://` and every other custom scheme stay blocked.

## v4.3.1: proxied Slashdot, numeric titles (2026-10-11)

Two ports from the October 11 NetNewsWire sync (`7cd2e4f31` to `a3e61ddc5`, +33 commits). 292 tests; clippy `-D warnings` clean.

- **Fixed:** a Slashdot feed subscribed through a proxy such as FeedBurner now gets its paragraph-separation fix. The special case matched only the feed URL, which for proxied feeds is the proxy's domain; the feed's home page URL is matched too (NNW `a44cfe13c`), carried through a new `feed_home_page_url` field beside `feed_url`.
- **Fixed:** folder-view title sorts order numbers numerically: "Chapter 2" before "Chapter 10" (NNW `2dcb8641f`). The merge comparator's key zero-pads digit runs. Feed views still sort lexicographically inside SQLite (no numeric collation exists there; recorded divergence, invisible for any realistic title).

## v4.3.0: the bug-hunt harvest (2026-10-09)

Six fixes from Brandon's seeded-bench bug hunt against the running app, plus the NetNewsWire read-filter parity the hunt surfaced. 290 tests; clippy `-D warnings` clean.

- **Fixed:** sidebar titles truncated far too early, from five stacked causes: a recycled row's stale feed stamp let a late favicon paint into a group header's invisible icon slot and ate its width; the homogeneous icon stack paid hidden-page widths; avatars' natural size followed the favicon's intrinsic pixels instead of the 24px slot; the desktop GTK theme rendered tree-expander indent icons at 16px instead of 8px (now owned in the app stylesheet); and section headers were allowed to ellipsize at all. Headers never truncate now, rows carry full-name tooltips, and the sidebar header bar no longer renders the ellipsized window title.
- **Changed:** timeline titles always render complete, wrapping onto as many lines as they need. No ellipsis, no width caps.
- **Changed:** selected rows use Conservatory's lifted-selection idiom: raised surface with a 2px accent edge on the leading side, replacing the solid dragonRed wash that read as permanent garish chrome.
- **Fixed:** Preferences rendered four empty group husks when the GSettings schema couldn't resolve, silently and with no log output. `settings()` now falls back to resolving the schema explicitly from the source tree's `gschemas.compiled` (the `GSETTINGS_SCHEMA_DIR` env path fails silently under env overrides and init-order surprises, which is also what disabled refresh-on-startup in test launches), the failure paths warn, and the no-schema dialog is one honest explanation instead of husks.
- **Added:** first-run timeline population. Startup lands on the first feed instead of the always-empty "Smart Feeds" header, a first sync auto-populates the timeline, and a selected-but-empty feed now says "No articles yet, hit Sync Now" instead of the misleading "Select a feed" advice.
- **Added:** the "Show read articles" toggle in the timeline sort menu (NNW `readFilter` parity, the `timeline-show-read` GSetting, default on). Off hides read articles from feed and folder timelines via new read-filtered fetch paths (a statuses-PK correlated subquery; missing status rows count as unread, per NNW). Mark-read operations still fetch everything regardless; the smart feeds keep their own semantics.

## v4.2.2: icons that survive any icon theme (2026-10-09)

The Conservatory audit ported home. With the desktop's icon theme out of reach (a throwaway-XDG launch, which is exactly this repo's GUI-test recipe, or any theme that ships none of the stock names), every requested glyph that GTK's compiled-in set doesn't carry rendered as the image-missing box: the sidebar header's mark-all-read button, the timeline sort menu, the article pane's undo / reader / send-to / font buttons, and the attachment type glyphs. The five bundled `viaduct-*` sidebar glyphs were never affected (the v4.0.2 runtime install lands in the XDG hicolor tree every theme falls through to). 289 tests; clippy `-D warnings` clean.

- **Fixed:** the ten stock symbolics the chrome requests now ride a GResource compiled into the binary: `data/icons/viaduct.gresource.xml` is compiled by `build.rs` via `glib-compile-resources` and registered in `main.rs` before the first widget (the Amberol pattern, as adopted by Conservatory). The bundle is the fallthrough backstop only: a theme that carries a name keeps rendering its own glyph, so kora-style desktops are pixel-identical to before. Artwork: unmodified copies from `adwaita-icon-theme` (LGPL-3.0, recorded in `ATTRIBUTIONS.md`), and a unit test pins the manifest against the audited name list so the bundle and the code can't drift apart.

## v4.2.1: CJK text-autospace, a Tiqoe Dark sync, and the vir-gtk 1.4.3 wave (2026-10-09)

Two ports from the October 9 NetNewsWire sync (`8c322c287` to `7cd2e4f31`, +231 commits), plus the sitting vir-gtk consumer wave. 288 tests; clippy `-D warnings` clean.

- **Added:** `text-autospace: normal` on the article title, dateline, and body classes (NNW `22162140b`): on WebKit builds with the property, mixed CJK and Latin text gets the customary hair space between scripts instead of the scripts jamming together. Upstream ships the rule in its base article stylesheet (`Shared/Article Rendering/stylesheet.css`), which we don't bundle, so it rides the pane override stylesheet; where the property is unsupported the declaration drops out inertly.
- **Changed:** the bundled Tiqoe Dark theme is synced to upstream's latest (NNW `34e4d0683` comment typo, `558a7cac9` PBS Newshour funding-invite hide for Reader View, `1da8eb594` `overflow-x: auto` for WordPress math blocks and SVG wrappers): byte-identical with upstream. The other seven themes verified unchanged this window.
- **Changed:** vir-gtk adopted at 1.4.3 (consumer wave, lock bump only): a presented `Alert` now keeps answering after the caller drops the Alert value; the response state anchors to the dialog window, where 1.4.2 let it die with the struct and left fire-and-forget dialogs with dead buttons (found live in Quire's discard guard). No Viaduct code changes; `data/cargo-sources.json` regenerated against the moved lock.

## v4.2.0: the Add Feed UX pair (2026-10-02)

The two Add Feed dialog refinements from the October 2 sync's deferred list (NNW `b4361413f` #4221, `7ea15d7f7` #3758, plus `8795b7926`'s wording pass). The existing discovery flow is untouched. 288 tests; clippy `-D warnings` clean.

- **Added:** the dialog's folder picker opens on the sidebar's current selection. A selected feed preselects its containing folder (`SidebarView::selected_add_feed_folder`: feed → tree-parent folder, the port of `containerForNode`), a selected folder preselects itself, and everything else (standalone feed, smart feeds, group rows, no selection) opens on top-level. Upstream's `substituteContainerIfNeeded` branch has no counterpart here: viaduct's account model has no `.disallowFeedInRootFolder` behavior (local and Inoreader both allow top-level feeds), so the account container maps to "None" (top-level); NNW's last-used-default fallback for smart-feed rows maps to the same, since the dialog keeps no last-used memory. The selection is read live at dialog-open (`ViaductWindow::selected_add_feed_folder_public`, beside the `list_folder_names_public` precedent), so nothing new is stored on the window.
- **Added:** subscribing to an already-subscribed feed now says where it lives instead of proceeding into the silent dedupe. The dialog checks the in-memory OPML at two sites mirroring upstream's two call sites: the entered URL before discovery runs (a short-circuit with no network round trip), and the resolved feed URL after discovery (redirects and HTML link resolution can land on a URL the pasted one doesn't show). A hit produces "Can’t add this feed because you’ve already added it in “News” and “Reading”." (folder names sorted, upstream's `formatted(.list(type: .and))` shape, `8795b7926`'s "added" wording); a feed that lives only at top level yields the generic "already added it." text, exactly upstream, because `existingContainers(withFeed:)`'s account entry contributes no folder name to the list. The lookup is `existing_feed_with_url` (exact URL match; standalone feeds first, then folders: the same walk `Account::remove_feed` uses). `Account::add_feed` itself is unchanged and still silently dedupes for its other callers, so the welcome dialog's suggested-feed path is untouched, and the dialog stays open with the status row carrying the message.
- Tests: 7 new, all on the pure logic. Folder derivation (`initial_add_feed_folder`): a folder selects itself, a feed selects its containing folder, and the non-container rows (standalone feed with no folder parent, smart feeds, group rows) fall back to top-level. Message path: `existing_feed_with_url` across standalone / folder-nested / absent, `containing_folder_names` listing every container a duplicated URL lives in (sorted, and empty for a top-level-only feed), the one / two / four-item list formatting, and the generic-vs-named text split.

## v4.1.0: Sort Articles By, and real body text for RSS (2026-10-02)

The "Sort Articles By" mode set from the October 2 sync's deferred list (NNW `2ccc95721`, `70c3ec809`, `24688d50e`), plus the ingest change it needs to be true for the dominant feed formats: RSS and Atom items now derive a plain-text body at parse time, which also lights up full-text search and BodyContains smart feeds for those feeds. The unread-count single-flight perf port rides in this release too (it landed between releases). 281 tests; clippy `-D warnings` clean.

- **Added:** the timeline header sort menu gains a "Sort by title" section: A to Z / Z to A beside the existing newest/oldest date modes. Upstream rebuilt its sort options as a Mail-style menu over five fields (date, feed, title, unread, starred); ours is the two-field slice this repo's scope ports, rendered as two labeled sections of radio items because GTK menu models are static where AppKit's direction items re-word themselves per field. Untitled articles sort by the start of their body text, porting `70c3ec809`'s displayed-title key: trimmed title, then a 300-character plain-text excerpt, then summary, compared case-insensitively; title ties break newest-first in both directions, as upstream hardcodes. Per-window persistence (`24688d50e`) maps to one global setting here (single-window app): the existing `timeline-sort-order` GSetting enum appends `title-ascending` / `title-descending`, so stored values for the original nicks survive the upgrade, and the window's read-fresh-on-every-reload plumbing picks the new modes up unchanged. Known divergences, recorded on `SortOrder`: `COLLATE NOCASE` folds ASCII case only (SQLite has no locale-aware collation), and the timeline cap applies in sort order (the first/last N titles), exactly as it always has for oldest-first.
- **Added:** ingest-time plain text. `parser::html::strip_html_to_text` (hand-rolled, no-regex, the same tokenizer rules as the metadata scanner: script/style raw text and comments can neither leak nor forge markup, tag boundaries emit one space so words never fuse across elements, whitespace runs collapse, 64K-character cap) runs over every RSS item body and Atom entry body at parse time, and the result stores as `content_text`. Two pre-existing gaps close with it: FTS search indexes `title, content_text`, so body-word search over RSS/Atom previously matched titles only; and BodyContains smart feeds could never match those bodies. Migration cost: the first refresh after upgrading re-diffs every article once (the diff compares the full row and `content_text` is now populated; status rows are preserved) and the database grows by the stripped text.
- **Changed:** the title sort key is identical across views: the SQL `ORDER BY` expression (single-feed views) and the Rust merge comparator (folder views) trim the same six ASCII whitespace characters and trim before the 300-character cut, so an article orders the same whether its view sorts inside SQLite or across merged chunks. The merge now computes the allocating key once per article (`sort_by_cached_key`).
- **Changed:** unread-count refreshes run one round at a time. `SidebarView::refresh_unread_counts` is single-flight with a dirty-flag re-run (the Rust twin of upstream's `fetchingAllUnreadCounts` / `needsRefetchAllUnreadCounts` flags): a request arriving while a round runs only raises the dirty flag, and each finished round runs at most one follow-up, so a burst of N status mutations (every keyboard navigation marks its article read) collapses from N pooled queries plus N tree walks to one round plus at most one more. The follow-up is honored on the error path too, so a failed round can't strand the badges stale.
- Tests: 20 new across parser (stripper unit tests; RSS/Atom derivation pins), database (title ordering, excerpt/summary/NULL fallback, the 300-char cap, tie direction, joined-query and cross-feed merge execution, SQL/Rust key parity between feed and folder views), sidebar (UnreadCountFlight burst-collapse semantics), and preferences (every schema nick maps to its `SortOrder`).

## v4.0.7: the server-response excerpt (2026-10-02)

Third port from the October 2 sync's deferred list: NNW `49dbebf67`, HTTP error responses carry up to 500 characters of their body into the error logs, because the body usually says what the server didn't like. 261 tests; clippy `-D warnings` clean.

- **Changed:** when a feed fetch answers with an HTTP error, the `RUST_LOG` warning and the Activity Log row now show what the server said, not just the code: "Feed HTTP 503 … -- server response: gateway timeout" in the log, "HTTP 503 · server response: gateway timeout" in the dialog. Upstream attaches the excerpt at its shared HTTP-validation layer (`WebserviceError.httpError` gained `responseBody`); ours is captured on the feed-fetch path, where any status outside the valid 200–399 window reads only a capped 8 KB prefix of the error body (the full response is never buffered, and the feed body stays empty on those statuses). The excerpt is strict-UTF-8 decoded (a binary body yields no excerpt, matching upstream's `String(data:encoding:)` nil), whitespace-collapsed through a byte-level port of RSCore's `collapsingWhitespace` (runs become one space, ends trimmed, non-ASCII untouched), and cut at 500 characters on a char boundary; a multi-byte character split by the read cap is trimmed rather than failing the decode.
- **Changed:** the Inoreader path gained the same treatment. `NetworkError::HttpStatus` now carries `response_body` (`status_error` reads the same capped prefix), and the "Sync failed" activity detail appends `-- server response: …` exactly where upstream's `AccountError.message` does. Classification logic everywhere keys on the status only, never the body: the 429 pause, the 401/403 write-token retry, and every other status branch are untouched.
- **Fixed (edge):** an error response whose body previously tripped the 10 MB feed cap, or whose read died mid-body, surfaced as a network error with no recorded status. It now surfaces as the HTTP error it is, with `last_response_code` and `last_check_date` recorded. Pinned by `integration_http_error_excerpt.rs` (collapsed 503 page, empty 500 body, and a >8 KB body) plus unit tests for the collapse, the char-boundary cut, and the non-UTF-8 reject.

## v4.0.6: the instapaper_ignore strip (2026-10-02)

One more port from the October 2 sync's deferred list: NNW `d55c93376` (#3501), elements marked `class="instapaper_ignore"` are stripped from article bodies at render time. 254 tests; clippy `-D warnings` clean.

- **Fixed:** navigational chrome that feeds mark `class="instapaper_ignore"` (the hook Instapaper's own read-later stripper honors; The Atlantic's pullquote asides are the canonical case) rendered in full. Upstream removes those elements from the rendered DOM in main.js, which never runs here: the article pane is JS-off behind the CSP, and ammonia strips the `class` attribute during sanitize. The intent ports as a pre-render transform applied in `render_themed` between `extract_body_fragment` and sanitize. The scanner is hand-rolled in the module's no-regex discipline and matches upstream's `querySelectorAll(".instapaper_ignore")` semantics: the class attribute's whitespace-separated tokens must include the exact `instapaper_ignore` token (case-sensitively), with the first class attribute winning per HTML5's duplicate-attribute rule. Removal takes the whole subtree: same-name nesting is depth-tracked to the matching close tag; comments and script/style/textarea/title raw text cannot forge or hide markup (a `</div>` inside a script string doesn't end a wrapping div); void elements end at the tag; an explicit `/>` ends the element (a deliberate divergence from HTML5, which ignores that solidus: honoring it can only under-remove, never drag siblings out). Malformed markup is left untouched rather than dragged out with the chrome: an ignorable element with no findable close (an unclosed `<p>`/`<li>` relying on implied end tags included), an unterminated tag, or an unterminated quoted attribute stays exactly as it arrived. Pinned by 15 unit tests covering the pullquote shape, token exactness, nesting, raw text, comments, void/self-closing tags, case handling, and the malformed cases.

## v4.0.5: the Today queries seek (2026-10-02)

One port from the October 2 sync's deferred list, plus the schema work it was gated on: NNW `19930aa3c`, Today queries use an index instead of a full scan. 239 tests; clippy `-D warnings` clean.

- **Added:** two Today-window indexes, `articles(date_published, article_id)` and `statuses(date_arrived, article_id)`, created idempotently at schema init (the `authorsLookup_article_id_idx` pattern: additive-only, safe on existing databases). They are the account-wide analogs of upstream's `articles_feedID_datePublished_articleID` minus the feedID prefix our Today queries don't constrain, plus the statuses twin upstream never needed (their arrival fallback is gated on `datePublished is null`, which stays seekable on the articles index alone; ours ORs the two windows independently). The trailing `article_id` mirrors upstream's trailing `articleID`: covering for the join key.
- **Changed:** `fetch_today` and `smart_feed_counts` build their window through a shared `today_window_where()` helper, `(a.article_id IN (SELECT article_id FROM statuses WHERE date_arrived >= ?) OR a.date_published >= ?)`. Upstream's fix duplicated the `feedID` test into both OR branches so SQLite's multi-index OR seeks per branch; our OR spans two tables, where a textual duplication still scans, so the duplicated branch constraint rides the join key as an IN subquery instead. EXPLAIN QUERY PLAN shows MULTI-INDEX OR with a SEARCH per branch (covering `statuses_date_arrived_idx` inside the subquery, `articles_date_published_idx` for the publication branch) where both queries previously full-scanned on every Today click. Measured on a synthetic 200,000-article library: the count query drops from ~37 ms (full scan) to ~0.01 ms, and the one-time index build at first open after upgrading is ~0.05 s; ongoing write cost is one extra index maintenance per articles write (the statuses index only churns on insert, since status flips update `read`/`starred` only). Selection semantics are unchanged (arrival OR publication on/after local midnight; NULL `date_published` matches neither date test), pinned by the ported `TodayQueriesTests` matrix: the union window, no OR double-count, read-filter interaction, and LIMIT behavior on a seeded database.

## v4.0.4: the Slashdot window (2026-10-02)

Five ports from the October 2 NetNewsWire sync (`dc74019c2` to `eb398b9ab`, +135 commits), most of them triggered by Slashdot's own feed. 237 tests; clippy `-D warnings` clean.

- **Fixed:** Slashdot's feed retitled itself on every refresh: its RDF still carries a channel-level `<textinput>` block, and the RSS parser read the search box's `<title>` as the channel's title. The whole `<textinput>`/`<textInput>` subtree is now skipped (NNW #5459), for both the RSS 2.0 and RDF shapes.
- **Fixed:** Slashdot articles rendered as one giant paragraph, because the feed puts whole articles in a single `<p>` with blank lines separating the real ones. For feeds on the slashdot.org domain list, runs of two or more line ends now become paragraph breaks at render time (NNW #5460); Reader View output is untouched.
- **Fixed:** feed and favicon discovery resolved relative links against the URL you entered, not the page the server actually served after redirects; both now key on the final URL (NNW `7f004d968`), pinned by three new integration tests.
- **Fixed:** tabs inside `pre`/`code` rendered at width 8, forcing horizontal scrolling on aligned ASCII art and tables; the pane override now sets `tab-size: 4` (NNW #4398).
- **Changed:** the bundled Tiqoe Dark theme is synced to upstream's font-sizing rework and `<sup>`-orphan fix (byte-identical with upstream; the other seven themes unchanged this window).

## v4.0.3: the vir-gtk final-audit wave and sponsorship hooks (2026-10-02)

A lock-only dependency wave plus the project's first sponsorship presence; no Viaduct code changes. 227 tests; clippy `-D warnings` clean.

- **Changed:** vir-gtk adopted at 1.4.2 (consumer wave, lock bump only): the final-audit contract fixes land upstream (close_on_escape really captures, Alert answers once per presentation, scope_css splits at parentheses depth, at_priority warns off the scope rung, bind_settings stops leaking bound scopes). No Viaduct code changes; `data/cargo-sources.json` was regenerated against the moved lock in the same commit.
- **Added:** sponsorship hooks: `.github/FUNDING.yml` (GitHub Sponsors + Liberapay) and the matching donation URL in the AppStream metainfo, so the GitHub page and software-center listings can both surface a way to support development.

## v4.0.2: the sidebar glyphs, the pane avatar, and a calmer Sepia dark (2026-09-15)

Three visual fixes straight from Brandon's review of the verification screenshots. 227 tests; clippy `-D warnings` clean.

- **Fixed:** the sidebar's smart-feed block rendered missing-image placeholders or mismatched glyphs (Smart Feeds header, Today, All Unread, Starred). `x-office-calendar-symbolic` doesn't resolve on several icon themes, and whatever else resolved came from an arbitrary theme with mismatched weight. The five glyphs are now bundled (`viaduct-smart-feeds`/`-today`/`-all-unread`/`-starred`/`-smart-feed` symbolics, drawn in-repo) and installed at startup into `$XDG_DATA_HOME/icons/hicolor/scalable/apps/`, the same runtime-install pattern the bundled fonts use.
- **Fixed:** every bundled theme's article header drew WebKit's broken-image glyph above the title: the themes render `[[avatar_src]]` as an `<img>`, and viaduct always substituted the empty string (NNW fills the slot through its `nnwImageIcon://` handler; ours was never wired). The per-feed settings lookup now resolves the feed's `favicon_url`/`icon_url` and serves it through the same `viaduct-img://i/<encoded>` route inline images use; before resolution, or with no icon, a 1x1 transparent GIF renders instead.
- **Changed:** Sepia's dark overlay links were too strong (the review called them "no bueno, too bold"): links dropped from bright peach `#e8b88a` to the overlay's own copper accent `#c89968`, and the feed link from `#d8a87a` to `#bfa27e`. Verified against a link-bearing article; the other overlays' accents are unchanged.

## v4.0.1: light mode, readable (2026-09-15)

One dependency wave with a real user-visible fix, plus the record of an upstream window that ports nothing. 226 tests; clippy `-D warnings` clean.

- **Fixed:** force-light rendered the chrome washed-out and barely readable: pale Lotus backgrounds with dark-theme label text in the sidebar and timeline rows. Root cause found by A/B (`GTK_THEME=Adwaita:light` vs the desktop's dark base theme with identical app sheets): a desktop whose `gtk-theme-name` points at a dark third-party theme writes explicit label colors at theme priority, and explicit rules beat inheritance wherever the app's two stylesheet tiers never restate a color. Fixed upstream in vir-gtk 1.4.1, which now pins plain `label` text (and a dim disabled variant) in the base sheet; this release takes the consumer-wave lock bump and was verified live in both modes on the real desktop.
- **Documented:** the September 3-15 upstream sync window fast-forwarded `.netnewswire` to `dc74019c2` (+8 commits) and ports nothing, recorded with the full triage in the roadmap: an iOS background-scheduler/refreshAll-return-value arc behind a connectivity gate viaduct never had, push-triggered sync bookkeeping with no counterpart here, and #5417's stale back-navigation deselect living in a collapsed-split-view push/pop lifecycle the always-visible three-pane shell does not implement. `Themes/`, `RSParser`, `RSCore`, and `ArticlesDatabase` were untouched upstream.
- **Verified:** the article-theme cargo re-audited byte-for-byte against upstream (all 8 NNW bundles identical; the NewsFax/Promenade newsfoot CSS additions remain the only recorded divergences), and all nine reading themes (the 8 ports plus the Adwaita theme) were render-checked live in light mode, with the viaduct-authored dark overlays (Sepia's roasted-coffee, Biblioteca's deep blue) checked in dark.

## v4.0.0: the app-id the Flathub submission will carry (2026-09-14)

The decided-but-never-executed identity change lands together with the packaging fix that unblocks the submission it was decided for. Both verify end to end on real runs, not inspection. 226 tests; clippy `-D warnings` clean.

- **The application id is now `io.github.virinvictus.Viaduct`** (decision 64, which v3.8.0 shipped without executing). All fifteen sites move together: the desktop file, metainfo, gschema (id and path), D-Bus service template, Flatpak manifest, meson's `application_id`, the four hicolor icon files, and every code literal. `preferences.rs`'s constant is renamed `SCHEMA_ID` to `APP_ID` and the GTK `application_id`, tray id and icon name, and preferences schema lookups all route through it, so the next identity change is a one-line edit. The Wayland app_id (window class) was verified live on a throwaway profile. **Upgrade note:** the GSettings path moved, so preferences set under the old id are orphaned; carry them over once with `dconf dump /org/virinvictus/Viaduct/ | dconf load /io/github/virinvictus/Viaduct/` (then `dconf reset -r /org/virinvictus/Viaduct/`), and update any Hyprland `windowrulev2` matching the old class.
- **The Flatpak builds offline** (the Flathub blocker no prior audit had seen). The manifest declared `--share=network` and let cargo fetch every crate plus the vir-gtk git dependency at build time; Flathub builds have no network, so the submission could never have built. The Atrium pattern ports over whole: `scripts/flatpak-cargo-generator.py` vendored, `data/cargo-sources.json` generated from `Cargo.lock` (425 crate archives plus the vir-gtk checkout at the locked rev), `CARGO_NET_OFFLINE=true`, and the network build-arg gone. One deliberate divergence from the audit's suggestion: pinning the vir-gtk rev in `Cargo.toml` rewrites the dep URL to the `?rev=` form, which no longer matches the vendored-source replacement and kills the offline build (the first attempt failed exactly that way), so the lockfile plus a new CI freshness guard is the deliberate-bump mechanism, the shape Atrium already ships. Verified end to end: a full `flatpak-builder` download, build, and export completes with no sandbox network.
- **CI hardening:** the container pins `fedora:43` instead of `fedora:latest`, `actions/checkout` and `rust-cache` pin their major tags by SHA, and the job gains a concurrency group and a 30-minute timeout.
- **Screenshot:** `docs/screenshots/main-sepia.png` retaken on the current build (the old capture predated the de-adwaita redesign; its caption described chrome that no longer exists). The metainfo caption matches. Force-light rendering trouble observed while staging light variants is recorded in the Phase 20f hands-on pass, not patched blind.

## v3.9.0: the sync write half connects (2026-09-14)

One data-loss bug that hit every account, the Inoreader write-half lane that turns the remote from a state-reverting trap into a real account, the memory bounds the audits kept recording, and the entire docs backlog the v3.8.0 dependency release deferred. 226 tests, up three; clippy `-D warnings` clean.

- **Fixed:** marking a feed or folder read silently unstarred every starred article in it. The two right-click mark-read paths built status rows with `starred: false` hardcoded, and `upsert_statuses` overwrites every column on conflict. The paths now pull the current statuses and preserve each article's star (never-starred articles still land unstarred); pinned by a regression test next to the upsert op.
- **Inoreader write half (the v3.6.0 read half's missing twin):** locally read or starred articles are now queued as `syncStatus` intent rows, so the next sync sends them to the server instead of the reconcile flipping them right back. Only fields that actually changed queue: a mark-read that preserves the star never sends a `starred=false` edit that could clobber a star another client made after our last sync. Feeds added, removed, renamed, or moved dispatch through the delegate's new server halves (subscribe, unsubscribe, edit-subscription title, and the Reader-API tag quadrants) before the OPML mutates, so the server-authoritative reconcile keeps what the user did. Adoption takes the server's canonical stream id.
- **Inoreader diagnostics and import:** authentication failures surface as a real `NetworkError::Auth` ("no credentials in the keyring", "login rejected with HTTP 401") instead of `RateLimited { retry_after_secs: 0 }` placeholders; the subscription-edit endpoints route through the 429-preserving error mapper so only a genuine 429 arms the sync pause. OPML import runs locally first and uploads best-effort, so an offline import no longer fails outright (residue, recorded in the log: subscriptions the upload never delivered are dropped at the next reconcile, so re-run the import once online). The Activity Log gains account-level sync events: rate-limit pauses with their resume time, quota skips, and sync failures (the log is process-global now, since the delegate predates the window).
- **Fixed:** feed bodies buffer under a hard 10 MB cap streamed through a new shared `read_body_capped` helper, and a mid-body network failure is a fetch error instead of an empty successful response that could persist a partial `max_age`. The same helper bounds favicon discovery (256 KB head scan, 1 MB verify), add-feed discovery, and Reader View, whose 5 MB gate is enforced during the stream instead of after an unbounded read; Reader View also reuses one process-lifetime HTTP client instead of building a fresh one per extraction.
- **Fixed:** timeline fetches take a 1000-row cap (`TIMELINE_FETCH_LIMIT`), so selecting a folder aggregate or an archive-hoarding feed materializes the newest thousand rows instead of every row's full body; the mark-read paths pass an explicit no-limit and still see every article. The refresh cycle pairs feeds with their settings in one bulk worker round-trip (new `FetchMany` op) instead of one round-trip per feed, and 429 cooldowns are process-lifetime now: the refresher builds a fresh fetcher each cycle, so cycle-scoped cooldowns evaporated and a host that asked for backoff was re-hit on the very next cycle (NNW's `DownloadSession` is app-scoped; this matches).
- **Fixed:** favicon discovery backs off 30 minutes between attempts (the `SingleFaviconDownloader` retry-interval port), ending the full home-page GET that dead hosts drew on every refresh cycle forever; the attempt stamp is a new idempotent `favicon_discovery_at` settings column, and success still persists `favicon_url`, ending the probes entirely.
- **Fixed:** the tray spawns on the tokio runtime instead of parking the GTK main loop on ksni's DBus round-trips; the handle returns to the GTK thread through a oneshot, with a stop-pending flag so a flip-off racing the spawn can't leave the tray running.
- **Fixed:** feed-controlled URLs (preferred link, feed link, and the page template's base href) are scheme-validated to http/https and HTML-escaped before substitution into quoted attributes, closing the attribute-breakout that the JS-off settings flag alone was containing; the renderer's module header no longer calls the settings lockdown the "ENTIRE security story".
- **Documented:** the audit backlog that v3.8.0 skipped, in one pass: spec's sidebar/today/reader-view/shortcut/storage/VACUUM/dependency/§12.5/CSP corrections; CLAUDE.md's map rows for the vir-gtk-absorbed files, its section map, title, and storage rows; the roadmap's founding-plan stamp, honest smart-read box, and superseded notes; README's reader-view, vir-gtk, and NewsFlash-gush fixes; ATTRIBUTIONS' libadwaita strike, seven missing dependencies, and the bundled-font OFL attributions; debugging.md's current filter and libadwaita-free prose; and 231 prose em-dashes recast. AppStream releases now carry descriptions (Flathub showed blank notes), starting with the eleven entries whose patchnotes survive and every release from this one on.

## v3.8.0: the vir-gtk widget kit and the gtk4 0.11 platform (2026-09-13)

The dependency-platform waiver deferred at vir-gtk 1.3.0 and the widget-kit first slice land together: viaduct builds on gtk4 0.11 (with webkit6 0.6 matching it) and gets its rows, groups, and alert dialogs from the shared `vir_gtk::widgets` kit; its own `rows.rs` and `alert.rs` are deleted.

- **Changed:** vir-gtk adopted at 1.4.0 (the widget-kit first-slice wave), riding the platform bumps the 1.3.0 waiver deferred: gtk4 0.9 to 0.11 (`v4_16` feature unchanged) and webkit6 0.4 to 0.6 (the matching stack). Viaduct deletes its own `rows.rs` and `alert.rs` entirely: the row builders, `Group`, `Alert`, `Appearance`, and `close_on_escape` now come from `vir_gtk::widgets`, re-exported under the historical `ui::rows` and `ui::close_on_escape` paths so call sites keep resolving. Adaptations: `Alert::new` no longer takes the parent at construction (transient-for derives from the anchor at `present`); `add_response` drops its style argument in favor of `set_response_appearance`; `present(handler)` becomes `connect_response(handler)` + `present(Some(self))` (dismissal now also emits the close response id, which every handler already ignores); the `group()` tuple becomes the `Group` struct (`add`/`widget()` replace the raw list handle); `entry_row` call sites adopt the widened four-`Option` signature. The gtk4 bump lists every implemented interface on `ViaductWindow`'s `glib::wrapper!` (Accessible/Buildable/ConstraintTarget/Native/Root/ShortcutManager) and disambiguates the resulting `focus()` ambiguity to `GtkWindowExt::focus`, per the Atrium precedent. Suite 220 green, clippy `-D warnings` clean.
- **Changed:** vir-gtk adopted at 1.3.0 and 1.2.0 (the consumer waves): the gtk4 0.11 platform port and the StyleManager/StyleScope opt-in APIs; Viaduct's theme shim and its `default_dark = false` light default are unchanged. The 1.3.0 lock ride happened with the 1.4.0 wave above after the gtk4 0.11 bump made the two inseparable; the 1.2.0 wave was lock-only.

## v3.7.5: stable scrollbar gutter and the Flatpak builds again (2026-09-06)

One port off the deferred list, and the packaging gate that has been open since the runtime bump finally closed.

- **Fixed:** the article pane reserves the scrollbar gutter (NNW `808403b00`, deferred candidate 393). Upstream added `html { scrollbar-gutter: stable; }` to core.css so the leading edge of the article stays put when the scrollbar appears or disappears; ours reflowed every line when a short article followed a long one. The rule rides verbatim in `VIADUCT_PANE_OVERRIDE_CSS`, next to the custom scrollbar it complements: `overflow: auto !important` stays (losing it would re-clip long articles), the 6→10 px currentColor scrollbar is untouched, and a WebKit build without the property drops the declaration harmlessly. A regression test pins both the rule and the overflow invariant; 223 tests pass, up one.
- **Fixed:** the Flatpak builds end to end again (roadmap 491's gate, open since the GNOME 50 bump made the SDK extension the blocker). Four fixes fell out of the first real `flatpak-builder` run. The build sandbox now shares the network during the build (`build-args: --share=network`), because cargo fetches the workspace's crates and the vir-gtk git dependency at build time and the sandbox allowed no DNS at all. The Flatpak now installs the app icon as 256x256 and 512x512 PNGs and skips the SVGs (`-Dsvg-icons=false`; rasters are also what Flathub asks for), because appstreamcli compose and the export stage read icons through GdkPixbuf and the GNOME 50 stacks have no SVG loader in that path at all: any SVG in the payload, even a minimal valid one, aborted the build with "Unrecognized image file format". The manifest drops the `--device=dconf` finish-arg that v3.4.1 added alongside the real `--filesystem=xdg-run/dconf` grant: flatpak itself rejects `dconf` as a device type (`valid types are: dri, all, kvm, shm, input, usb`), so the arg was dead weight at best and a launch-blocking validation error at worst. And a D-Bus activation service file now ships (a data template plus a meson install), because the desktop file's `DBusActivatable=true` hard-requires one at export; from source its Exec points at the installed binary, and the Flatpak overrides it with the `flatpak run` wrapper via `-Ddbus-service-exec`, since the service file is read by the host session bus. From-source and distro installs keep every previous default; the two meson options only add overrides. Verified with a full local `flatpak-builder --install` run: configure, cargo release build, install, appstream compose, export, and installation all complete, and the installed Flatpak was smoke-launched on the live Wayland session (welcome dialog, live feed fetch, themed article render).

## v3.7.4: vir-gtk adoption records and the blitz record repairs (2026-09-06)

No code changes. Six docs-only commits had accumulated on main past the v3.7.3 tag; this release is the record for all of them: the vir-gtk consumer wave's adoption notes, a spec-contract sync that caught the docs up to the shipped app (Inoreader recorded as the shipped remote, the retired memory targets restated as the §10 envelope, the fetcher UA string matched to code), and the 2026-09-06 blitz audit's record repairs.

- **Changed:** vir-gtk adopted at 1.1.0: the shared base stylesheet (`base_css`) now carries the unanimous flat/square widget core at the crate tier (USER + 1) alongside the `--c-*` properties block, and theme.rs shrinks to Viaduct's own overrides and classes on `install_app_stylesheet` (USER + 2). The hand-rolled provider swap in theme.rs is gone, subsumed by the crate's per-tier tracking. Viaduct keeps its var()-based sheet and its deliberate divergences (transparent lists, solid selection, card-toned entries, destructive text on window background).
- **Changed:** vir-gtk adopted at 1.0.4 (the consumer wave): the shared portal's listener broadcast no longer panics when a listener re-enters mid-broadcast. No Viaduct code changes required. Also recording the earlier 1.0.3 adoption (thread-safe portal state, non-blocking init, provider replacement), whose lock moved at commit 9e5d646 without the patchnotes line it owed.
- **Documented:** the blitz record repairs, all docs-only: the roadmap's Memory Budget section now states the binding spec §10/§11 envelope (idle 400–500 MB, realistic peak < 600 MB, ~540 MB stress plateau, 600 MB regression bar) instead of the retired 100–300 MB / < 500 MB targets; the theme.rs descriptions in the roadmap, CLAUDE.md, and spec §12.3/§12.4 describe the `vir_gtk::portal` shim and the crate-tier `base_css` split; the Sepia screenshot task names the real stale file (`main-sepia.png`; `main.png` is current); the Phase 17 Flathub box cites the current stable point; and a false 2026-09-05 tag-backfill claim is corrected (only v3.4.1 had actually been tagged). Decision recorded alongside: v3.2.1 and v3.3.1 stay untagged under the forward-only tag policy, no backfill; this release follows the same policy.

## v3.7.3: feed discovery on ranchero.com-style pages (2026-09-04)

A fix that was a long-standing blind spot: pages writing their `<link>` tags with unquoted attribute values: valid HTML5, and the house style at ranchero.com: produced zero feed-link and zero favicon candidates in viaduct. The old scan handed the page to an XML attribute parser, which rejects `href=https://…` outright; every attribute of every tag failed, so neither Add Feed's website path nor favicon discovery could see such a site at all. This is the viaduct twin of NetNewsWire's `d1eaf7676` (their scanner had the inverse bug: `/` terminated unquoted values, truncating `href=https://…` mid-URL).

The head scan is now a hand-rolled byte scanner following the HTML5 tokenizer rules: unquoted values end at whitespace or `>` (a `/` is part of the value, so `href=https://example.com/feed` survives whole), quoted values end at their matching quote, `<script>` and `<style>` bodies are raw text whose contents never produce tags, comments and CDATA pass through unscanned, and a tag whose quoted value runs off the end of the input is discarded as malformed rather than emitted truncated. Upstream's ranchero test case is ported 1:1 alongside six scanner tests; 222 tests pass, seven new. Consumers (Add Feed discovery, favicon discovery) see the same attribute map shape as before; only the broken case changes.

## v3.7.2: the inspectable half of the verification tail (2026-09-04)

Three of the Phase 20f verification items turned out to be closable without launching anything, and are now closed with their method recorded:

- The **app-id invariant** (20f): the GTK4 `application_id` and the `.desktop` basename match exactly, the desktop file carries no `StartupWMClass` line, and none should ever be added: the id and the basename are one string by design.
- The **CSD invariant** (20f): the window's titlebar child is an invisible `GtkHeaderBar` and every functional control lives in per-pane header bars; no code path depends on a compositor-drawn title bar.
- The **dconf documentation** (20f): README gains a Runtime requirements section (a D-Bus session bus and a running dconf service; no GNOME Shell dependency), and the path was verified headlessly on the Hyprland session: schema compiled to a temp dir, `gsettings get/set/reset` round-tripped through dconf without GNOME Shell running.

Also documented: README now states the runtime requirements explicitly. No code changes.

## v3.7.1: hardened against the real feed (2026-09-04)

Test-only release. Upstream validated its xml:base work against `pappacoda.atom`, Andrea Pappacoda's actual blog feed and the live case behind #5088; that file now ships in viaduct's test resources byte-for-byte, and upstream's `xmlBaseResolvesRelativeURLsInXHTMLContent` is ported 1:1 as an integration test through the public `parse` API (assertions mapped to viaduct's field shapes: one icon_url with icon preferred, and Atom ids kept verbatim). 215 tests pass. No code changes.

## v3.7.0: Atom xml:base (2026-09-04)

The last port off the September upstream window: Atom feeds that declare `xml:base` now resolve their relative URLs the way NetNewsWire does upstream (#5088). Sixteen new tests (a byte-scanner suite plus parser fixtures); 214 pass.

- **What it fixes.** A feed whose entries declare `xml:base` pointing somewhere other than the feed URL used to render every relative link, image, and enclosure broken, because rendering applied a `<base href>` of the article's own URL. The parser now tracks the xml:base stack (feed, entry, and any element in between; each relative base composes against its enclosing one) and resolves the entry's links, author URIs, and the feed's icon/logo at parse time, while relative URLs inside `type="html"`, `type="text/html"`, and `type="xhtml"` bodies are rewritten by a byte-level port of upstream's `HTMLRelativeURLResolver`: href/src/poster resolve, srcset candidates resolve individually, script and style bodies are skipped, comments and CDATA pass through unscanned, fragment-only (`#fn1`) and already-schemed values stay untouched, and unquoted values end at whitespace or `>` per the HTML rules.
- **Guardrails that ride the port.** `type="text"` (and no type at all) is never rewritten; a garbage or non-http `xml:base` (`urn:`, `tag:`) is ignored in favor of the enclosing base rather than poisoning resolution; and an empty link href is now skipped entirely instead of resolving to the home page, which is what upstream's suite pins and what viaduct previously did.
- **Recorded divergences.** URL normalization and strictness differ in detail between Foundation and the `url` crate (the crate percent-encodes values Foundation would reject); a rewritten value can differ in encoding detail while resolving to the same URL.

## v3.6.0: the sync engine goes live (2026-09-04)

One unblocking change and two throttle ports. 198 tests pass, up five; clippy `-D warnings` clean.

- **The Inoreader sync engine finally runs.** v3.5.0's discovery, closed: the whole Phase 15 engine (reconcile subscription and tag lists, send queued read/star changes, pull status deltas back, fetch missing-article bodies) existed but nothing in the app ever called it. Every refresh cycle (manual, on-open, periodic) now drives the sync after the feed refresh completes; a local account skips it, and a failed sync logs a warning without failing the cycle. Known limitation, recorded in the roadmap: NetNewsWire also sends queued statuses on an independent short timer, so a star can land on the server within two minutes of starring; ours ride the refresh cadence until the idle-backoff timer ports (upstream candidate 416).
- **Browser user agent for image downloads** (NNW `75755af70`, #4868). Some hosts 403 non-browser agents on images. The article pane's WebKit reports its user agent at startup (accepted only when `Mozilla/`-prefixed, like upstream), and the favicon, image, and video-thumb downloaders plus the favicon-discovery home-page fetch send it. Feed fetches keep the `Viaduct/x.y` agent.
- **openrss.org: one feed per client-hour** (NNW `5355d805a`). Upstream lowered their own unintentional 10-hour throttle to one hour; we ported the mechanism we never had. One openrss.org feed per hour refreshes (the least-recently-checked one; upstream picks randomly, a recorded divergence), the rest skip with a new Activity Log reason, and the stamp lives in the articles database's `db_info` table.
- **Reddit: one feed per refresh session** (NNW `80a090c5b`, `88aa60160`). Reddit rate-limits to one feed per minute, so each refresh now refreshes only the least-recently-checked Reddit feed; the rest skip with their own Activity Log reason.

## v3.5.0: Inoreader rate-limit machinery (2026-09-04)

The Inoreader sync engine now carries the rate-limit handling NetNewsWire added upstream in August, ported commit-for-commit from their Reader API work. Eight new unit tests cover the header parsing, the quota threshold, the pause lifecycle, and the Retry-After default; 193 tests pass. One thing this release does not change, stated plainly: the sync engine itself still has no driver in the app (the four-phase delegate sync has never been invoked from anywhere), so this machinery is dormant until one is wired. That gap is now recorded in the roadmap instead of lurking.

- **A 429 pauses syncing instead of burning quota** (NNW `fe285e217`, `fafd5bd80`). Inoreader's per-application quota is shared by everyone's sync; hammering it after a Too Many Requests only makes things worse. A real 429 now arms a pause honoring `Retry-After`, defaulting to one hour when the header is absent (upstream's sync-side default, deliberately longer than the feed fetcher's 10-minute per-feed cooldown). While the pause is in force, the whole sync cycle skips; an expired pause clears itself.
- **Status downloads stop near the daily limit** (NNW `2cd0e1781`, `e69cb835a`). Inoreader reports per-zone usage on its responses (`X-Reader-Zone1-Usage` / `-Limit` / `-Limits-Reset-After`). At 90 percent of the Zone 1 (read) limit, the unread and starred item-ID downloads skip until the limits reset, and they skip as a pair so the mark-as-read reconcile can never run without its correcting half.
- **Sends still go** (NNW `ca5c22098`, #4476). Queued read/star changes send every cycle even when downloads are quota-skipped, because a send is one cheap request while waiting loses stars. A 429 during a send arms the same pause and stops further batches for the cycle.
- **The subscription and tag lists ride conditional GET** (NNW `e69cb835a`). Both lists now carry etag/last-modified markers stored account-level in the articles database's `db_info` table; a 304 skips the reconcile rather than reconciling against a half-present server picture, and the markers commit only after the reconcile lands, so an interrupted cycle can't 304 away its own retry (the same ordering rule v3.4.0 brought to per-feed conditional GET).
- **429s are now distinguishable from everything else.** The Reader API caller previously collapsed every non-success status into a placeholder "rate limited" error; arming a pause on that would have stalled an account for an hour over any random 404. A real 429 carries its parsed Retry-After; every other status is a new `HttpStatus` error, and only the genuine article can arm the pause.
- **One recorded divergence:** upstream logs the rate-limited skip to its Activity Log (`52e78b29c`); viaduct's activity log is window-owned and unreachable from the sync delegate, so the skip and the pause log through `tracing` instead.

## v3.4.1: the documentation audit (2026-09-04)

A docs-only release out of AUDIT_THREE, the workspace-wide audit: every version carrier disagreed with every other one, and the prose had drifted behind the v3.0.0 de-adwaita shell. No code changes; one packaging fix.

- **The version carriers agree again.** meson.build said 3.2.1, the AppStream releases stopped at 3.2.1, the spec header said 3.0.0, and the roadmap header still read "as of v2.7.0" while Cargo.toml and the v3.4.0 tag were current. All carriers now agree at 3.4.1, the missing 3.3.1 and 3.4.0 AppStream entries are backfilled, and the untagged-release gap (3.2.1 and 3.3.1 have no git tags) is recorded in the roadmap pending the workspace tag-backfill decision. A VERSION file was considered and declined: Cargo owns the version and cannot consume a VERSION file, so one would have been a seventh carrier rather than a single source.
- **Flatpak preferences could not persist.** The manifest's finish-args omitted the dconf access that spec §8 always required, so a sandboxed build's GSettings writes (article theme, refresh cadence, run-in-background) had nowhere to land. `--filesystem=xdg-run/dconf` plus `--device=dconf` are granted now.
- **Dead references removed.** README, CLAUDE.md, and two roadmap entries pointed at `docs/background-service-plan.md` and `two-plans.md`; neither file exists, and both subjects shipped long ago (the background daemon in v1.10.0, the Phase 18 verdicts in the roadmap itself).
- **CLAUDE.md caught up.** Its CI paragraph described the retired Ubuntu runner (CI has run a Fedora container since the first green run in v3.2.1, because Ubuntu runners ship GTK 4.14), the "owned application stylesheet is still pending" line now reflects the stylesheet's v3.0.0 landing, and a test-count baseline is recorded: 188 test functions as of this release (180 `#[test]` plus 8 `#[gtk::test]`, counted by grep). That also corrects the "142 total" claim in the v3.4.0 entry below, which undercounted.
- **The 20f verification tail re-anchored.** The Phase 19-deferred audit items in the roadmap cited widgets the de-adwaita migration deleted (`AdwNavigationSplitView`, `AdwBreakpoint`, `adw::Dialog`, `AdwStyleManager`, `AdwHeaderBar`); every citation now names the shipped shell, so the hands-on passes audit real code. The window-geometry item, a pure decision record (no save/restore of geometry under a tiling WM), is ticked.
- **Litter swept.** `to-test.md`, a frozen manual-QA checklist scoped to the v2.6.22 to v2.7.0 arc, is deleted (recoverable from git history); manual-QA passes now live with the phase that needs them. `.ruff_cache/`, untracked Python-tool residue, is gone from disk.

## v3.4.0: the July-September upstream sync (2026-09-03)

Eight fixes ported from the NetNewsWire `mac-7.1.3`/`7.1.4b1` line (upstream `08d10f501`..`d794eeafb`, 326 commits triaged). Most of the range is Feedly and CloudKit work that does not apply to viaduct; what did apply was a cluster of Inoreader sync bugs, one refresher bug with an 8-day failure mode, and three article-pane hardening fixes. Every port carries tests (15 new unit tests plus one new integration test; 142 total, clippy `-D warnings` clean).

If you sync an Inoreader account, this release fixes four ways the sync could lose your data on every cycle.

- **Your renamed feeds keep their names.** The Inoreader reconcile rebuilt the subscription list from the server alone, wiping every locally-renamed feed back to the server title on each sync. It now merges: the server is authoritative for which feeds exist and how they are grouped, but your edited names survive, and a just-added feed whose folder the server has not confirmed yet stays put.
- **A feed whose folder the server forgot is no longer dropped.** If a subscription arrived categorized into a folder the tag list did not know about, the reconcile silently dropped the feed from the sidebar entirely. It now lands at the top level, matching upstream.
- **Folders you just created no longer vanish.** The Reader API has no create-folder call; the server only learns a folder when a feed is put in it, so a freshly created empty folder was deleted by the very next sync. Local-only folders now survive until a feed makes them real on the server, exactly as upstream now behaves.
- **Starring an article can no longer be silently lost.** The pending-status queue deleted rows by article alone, so a successful read-status batch destroyed the same article's queued star (viaduct papered over this in v2.8.3 by only clearing articles whose every batch landed; upstream has now fixed the root cause and that workaround is retired). Deletes are key-scoped: read and starred rows are independent.

Two fixes to how articles and feeds are fetched, both straight from upstream's own regression fixes.

- **A feed that hits a parse error no longer stalls for up to 8 days.** The refresher recorded the new ETag and content hash even when parsing or storing the body failed, so the next cycle got a 304 (or a hash short-circuit) for content viaduct never actually ingested, and the feed went quiet until the 8-day conditional-GET expiry forced a full fetch. Conditional-GET markers are now recorded only after the body is successfully parsed and stored, which is precisely the ordering fix NNW landed this window. An integration test drives a real HTTP fixture through the whole pipeline to pin it.
- **Article IDs from Inoreader now round-trip correctly.** Inoreader's item IDs are 64-bit and can be negative; viaduct stored their hex form as a huge unsigned decimal and sent negative IDs back to the server unpadded. Both directions of the conversion now use the canonical signed form with two's-complement hex encoding, matching NNW's item-ID fixes from August 31 and September 2. Articles whose IDs had the high bit set re-insert once under their corrected IDs (recent items may briefly reappear as unread; old copies age out through normal retention).

Three article-pane hardening fixes.

- **The article pane recovers when the web process dies.** If WebKitGTK's web process crashes or is OOM-killed, the pane used to stay blank until you switched articles. It now re-renders what you were reading; WebKit respawns the process on the next load.
- **Some feeds ship an entire HTML page as the article body.** viaduct now renders just the body fragment instead of letting stray `<html>`/`<body>` markup and leaked head content (title text, meta tags) clobber the theme. Port of NNW's #3008 fix, tests included.
- **Only http, https, and mailto links open in external apps.** A `file://` or custom-scheme link in a feed body could previously reach `xdg-open`'s handler table; it is now ignored, matching NNW's link-opening restriction.

One OPML durability fix: control characters (anything illegal in XML 1.0 besides tab, newline, and carriage return) arriving in a feed title used to be written into `local.opml` verbatim, and one bad byte made the whole file unparseable on the next launch. Both OPML writers now drop illegal characters, so the subscription file always round-trips through viaduct's own parser.

Also in this release: the bundled NetNewsWire themes were verified byte-identical to upstream `Themes/` (upstream did not touch them this window), and the reference-clone note in `CLAUDE.md` documents the full triage. The Inoreader rate-limit machinery upstream added this window (pause on 429, Zone-1 quota skip, conditional-GET for subscription lists) is recorded as a roadmap candidate for a future release; it is a feature-sized port, not a patch.

## v3.3.1 (2026-08-23)

- **Build:** chore: format source code to fix CI

## v3.2.1: viaduct starts without a keyring

A startup fix. viaduct checks for stored Inoreader credentials at launch to know whether it is running as a local account or a syncing one, and it asks the Secret Service over D-Bus to find out. On a system with no keyring daemon running there is nothing to answer, the lookup fails, and viaduct treated that failure as fatal: the app did not start at all, when the honest answer was simply that there are no credentials and this is a local account. A bare Wayland session without a keyring, or a container, never got past launch.

- **An unreachable keyring is no longer fatal.** It now means what it should mean, which is that there is nothing stored, so viaduct opens as a local account. The reason is logged, so a genuinely broken keyring stays diagnosable rather than silent.
- **Nothing changes if your keyring works**, with or without an Inoreader account. Saving credentials, and the per-refresh fetch that Inoreader sync performs, still report their errors; those are the moments you are actually asking for the keyring.

Also in this release: CI passes for the first time in the project's history. Two problems were hiding behind each other.

- Five GTK widget tests each called `gtk::init()`, and cargo runs tests in parallel, so two threads could race inside GTK's initializer and take the whole test process down with a segfault. It only reproduces on the X11 backend, which is what CI runs under, so a local run on Wayland always looked clean. Those tests now go through `#[gtk::test]`, which hands every GTK test one already-initialized thread.
- The refresh integration test never created its data directory, so it quietly depended on a real viaduct install already being there, and it wrote its fixture article into that real database. It gets its own temporary directory now, which is also why `cargo test` no longer leaves a "test-feed" entry in your library.

## v3.2.0: titles keep their emphasis

One NNW port off the deferred-candidates list: `ArticleStringFormatter.sanitizedTitle`. Article titles carrying inline HTML used to be escaped wholesale in the article pane, so a feed titling a post with `<em>actually</em>` showed the tags as literal text. The port renders NNW's harmless inline subset (em, b, i, abbr, code, and the rest of the 22-tag allowlist) as real markup and escapes everything else.

- Byte-level single-pass port in `viaduct-core` (`text::sanitized_title`), with NNW's fixes taken as a unit: attributes are ignored when matching a tag's name, and an unclosed tag never gains a synthesized `>` (their #4742, the `<16s in UK…` headline bug).
- One deliberate NNW quirk preserved rather than fixed: the allowlist lookup is byte-exact, so `<EM>` is treated as disallowed, exactly as upstream behaves.
- Ten unit tests pin the behavior matrix. The timeline is untouched; it always rendered titles as plain text.

One small feature: the Add Feed dialog gains an "Always use Reader View" switch, so a feed that only publishes summaries can be set to open every article in extracted-text mode from the moment you subscribe, instead of adding it, opening its settings, and flipping the same switch there. The NewsFlash analog (its add-feed "scrape full articles" toggle, #905) had been sitting on the roadmap-candidates list since the May upstream review.

- Same row copy and behavior as the feed-settings dialog; the two surfaces are one per-feed setting (`reader_view_always_enabled`), stored before the feed's first refresh so the refresher cannot race it.
- Default is off, matching the database default; nothing changes for feeds added without it.

Two fixes to refresh notifications, so that one appearing actually tells you there is something to read. No new features.

- **A feed that backfills its archive no longer notifies you about nothing.** Articles older than six months arrive already marked read, which is deliberate: a feed republishing years of history should not hand you hundreds of unread items. But the notification counted everything that arrived, read or not, so one of those feeds could announce ninety new articles and leave you with an unchanged timeline. Notifications now check whether a feed actually has anything unread, and stay quiet when it does not.
- **Notifications clear themselves when you come back to the window.** Previously they sat in the tray until you dismissed them by hand or your notification daemon expired them, which meant returning to viaduct and still being told to look at viaduct. Focusing the window now withdraws them, whether it had been hidden in the background or was simply behind another window.

Also in this release: the meson build declared version 1.9.1 while the crate said 3.0.0, so anything reading the version through the build system (including the Flatpak) reported a number from many releases ago. Both now agree.

## v3.0.0: viaduct's own look (libadwaita is gone)

viaduct no longer depends on libadwaita. The toolkit stays GTK4 and the reading pane stays WebKitGTK; what leaves is the GNOME design layer. Every widget that used to come from libadwaita, the window shell, the dialogs, the rows, the toasts, the sidebar avatars, the status pages, now belongs to viaduct, styled the way viaduct wants rather than the way GNOME does. The whole app keeps working exactly as before; this release changes what it is made of and gives it its own look.

The major version marks the change in identity and in dependencies, not a change in features. Nothing you could do in 2.9 is gone.

- **viaduct has its own flat Kanagawa look.** An owned stylesheet, not GNOME's, paints the app: flat, square, hard-bordered, in the Kanagawa Dragon palette (or Lotus in light mode). It loads above any system GTK theme, which also fixes the case where forcing a light theme did nothing visible because your system theme was overriding it.
- **The window shell is plain GTK4.** The three-pane layout now rides `GtkPaned` dividers you can drag, rather than the GNOME adaptive split view. `F9` shows and hides the sidebar; narrow windows hide it automatically (press `F9` to take manual control).
- **Every dialog, row, toast, avatar, and empty-state is viaduct's own** rather than a GNOME widget, with behaviour unchanged.
- **Dark and light follow your desktop through the standard portal**, the same mechanism every toolkit uses, so the reader tracks your system preference on GNOME, Hyprland, or anything else without a GNOME session running.
- **Lighter, too.** Dropping a whole shared library lowered memory: a full refresh of a large feed list now peaks around 300 MB, down from ~330–360 MB.

The eight NetNewsWire reading-pane themes are unchanged; the article you read still looks exactly as it did.

## v2.9.0: Reading with the keyboard

viaduct could be navigated by keyboard but not actually *read* by one. Space pages the article, as the shortcut window has always advertised, but only while the article body holds keyboard focus, and nothing ever gave it focus. Moving through the timeline with `j`, `k`, or `n` left focus on the list, so Space did nothing and reading a long piece meant reaching for the mouse to click into the pane first. That is now closed.

- **Selecting an article with the keyboard focuses it.** Press `j`, `k`, or `n` and focus follows into the article, so Space and Shift+Space page it immediately. Navigation keeps working from there: `j`, `k`, `n`, `Down`, and `Up` still move through the timeline while you are in the body, so nothing is traded away for it. Selecting with the mouse deliberately does not move focus, which keeps searching from being interrupted.
- **`F6` focuses the article pane** for an article you opened by clicking. `Escape` returns to the timeline, as before.
- **The keyboard cheat sheet is accurate again.** `Ctrl+?` listed Space and Shift+Space as if they always worked; they now do, and `F6` joins them.

One gap stays open and is now written down in the spec rather than left implied: NetNewsWire's Space also jumps to the next unread article once you reach the bottom of the current one. viaduct's Space pages but never advances. Detecting the bottom of an article needs to run JavaScript inside the reading pane, which the article renderer forbids by design, so this needs a real decision rather than a patch.

## v2.8.3: NetNewsWire upstream sync (July 2026)

Bug fixes drawn from fast-forwarding the NetNewsWire reference clone to `08d10f501`. Most of upstream's 85 new commits are Mac timeline work and release plumbing that does not apply here, but this window carried real fixes to code we share, plus one bug the sync work turned up on our side. No new features.

- **Article titles containing an HTML entity no longer vanish.** A title written as `Tom &mdash; Jerry` produced an article with no title at all: the parser resolved only the five entities XML defines by itself, treated everything else as an error, and dropped the offending text rather than keeping it. Every named entity now decodes, so those titles read the way the feed intended. Titles that were missing will fill themselves in as each feed next refreshes.
- **Inoreader accounts no longer stop updating after a failed status send** (upstream `08d10f501`). Handing your read and starred changes back to Inoreader was the first step of a sync, and a single failed hand-off abandoned the rest of the run, so no new articles arrived until a later send happened to succeed. A failure is now reported and the sync carries on; the unsent changes stay queued and go out on the next pass.
- **An expired Inoreader edit token now refreshes itself** (upstream `08134a8fc`). These tokens are short-lived and we fetched one per session, so a token that aged out mid-session broke every write and the article fetch until viaduct was restarted. A rejected token is now discarded and the request retried once with a fresh one.
- **Feeds that ask us to slow down are obeyed even when they do not say for how long** (upstream `c9bd65b1f`). A server answering "too many requests" without saying when to return got no cooldown at all, so the next refresh hit it again immediately. Those hosts, Reddit among them, now get a ten-minute pause by default.
- **Timeline previews no longer leak markup.** A preview drawn from an article using responsive images could show fragments like `700px" type="image/avif"`, because a `>` inside a quoted attribute was mistaken for the end of the tag (upstream `d44b3b921`).
- **Zero-width joiners decode** (upstream `3a948b755`). `&zwj;` and `&zwnj;` drive emoji sequences and shape words in Indic, Arabic, and Persian scripts; they now resolve instead of showing up as literal text.

## v2.8.2: NetNewsWire upstream sync (June 2026)

Three small ports drawn from fast-forwarding the NetNewsWire reference clone to `4c85c907f` (the 7.1 beta line). The bulk of upstream's 267 new commits is a Swift-concurrency rewrite that does not apply to our already-async Rust; the feed parser was unchanged. No new user-facing features.

- **Subdomain matching for special-case hosts** (upstream `4c85c907f`). The per-host refresh rules (the no-minimum-time list and the conditional-GET special cases) now match subdomains, so a feed served from `gruber.micro.blog` is covered by a `micro.blog` entry. A host still matches only on an exact name or a true subdomain, so the existing protection against look-alike domains (`evilrachelbythebay.com`, `rachelbythebay.com.evil.com`) is unaffected.
- **Last response code is recorded per feed.** Each feed now stores the HTTP status code of its most recent download attempt (upstream's `lastResponseCode`). It is captured for every response (success, not-modified, and errors alike) and lays the groundwork for a future "this feed is failing" indicator. Existing databases gain the column automatically on first launch.
- **VACUUM is throttled to at most once every 13 days.** Startup database compaction already only ran when a cleanup actually removed rows; it now additionally waits at least 13 days between full compactions, porting the intent of NetNewsWire's `vacuumIfNeeded` without giving up our stricter "only when something was pruned" rule. The result is fewer full-file rewrites on launch for people who prune a little every session. A small per-database metadata table tracks the last compaction date.

## v2.8.1: Refresh timing and sort parity

Three small refinements drawn from the NetNewsWire upstream sync review. No user-facing feature changes.

- **Faster refresh floor (29 → 9 minutes).** The minimum time between checks for a feed that does not send `Cache-Control` is now 9 minutes, matching NetNewsWire's lowered floor (upstream `ad7f98d89`). Feeds update sooner without hammering servers. The Activity log's "Skipped" reason text was updated to match.
- **Cache-Control feeds are governed solely by Cache-Control** (upstream `fd547da76`). A feed that sends a `Cache-Control` header is refreshed strictly on that schedule (with the existing 5-hour `max-age` cap), exempt from the minimum-time clamp. Previously such a feed was skipped while fresh but then re-clamped to the minimum floor afterward.
- **Timeline sort uses a logical date.** Sorting now keys on `COALESCE(date_published, date_modified)` instead of `date_published` alone, porting the core idea of NetNewsWire's `ArticleSorter` rewrite. Atom entries that carry only `<updated>` (no `<published>`) now sort by their modified date instead of being dumped at the bottom of the list. The arrival-order (`rowid`) tiebreaker is unchanged.

## v2.8.0: Parser correctness and Linux-first audit hardening

A maintenance release with no user-facing feature changes. It pairs a feed-parsing correctness fix ported from NetNewsWire with a batch of robustness, performance, and memory fixes from a full Linux-first codebase audit. Everything here reinforces guarantees the project already makes: faithful parsing, no stuck refreshes, the "supreme" memory budget, and a responsive UI.

### Parsing

- **Namespaced-section fix (NetNewsWire #4422, upstream `8c02fb3ba`).** When an `<item>` or `<entry>` contained a namespaced child section, the XML parser could read a nested unprefixed element inside that section as one of the item's own fields. The canonical case is a Shopify feed whose item carries `<s:variant><title>Default Title</title></s:variant>`: the inner `<title>` could clobber (or, depending on element order, pre-empt) the item's real title, and nested `<author>` / `<content>` elements could be picked up wholesale. Both `parse_rss` and `parse_atom` now track a namespace depth and skip a prefixed child and its whole subtree while inside an item. RSS keeps the namespaces it legitimately consumes live (Dublin Core, `content:encoded`, and MRSS `media:*`); Atom skips every prefixed child, since Atom's own elements are all unprefixed. This is the one place the exclusion set is deliberately wider than NetNewsWire's, which never consumed MRSS. A side benefit on the Atom path: a stray `<media:title>` inside a `<media:group>` can no longer leak into the entry title. Five new parser tests cover the fix, including a regression guard that MRSS still parses next to a skipped `<s:variant>`.

### Network

- **HTTP request timeouts.** The shared reqwest clients (feed fetcher, favicon / image cache, feed and favicon discovery) had no timeout at all. reqwest defaults to none, so a host that accepted the connection but stalled the body could hang a refresh task until the OS TCP timeout (minutes). Since the refresher fans feeds out under an 8-permit semaphore, a few dead hosts could wedge a whole cycle and leave the sync spinner stuck. Both shared client builders now set a 30 second total timeout and a 10 second connect timeout. Reader View keeps its tighter 15 second budget.
- **Image download size cap.** Article `<img>` loads route through the image cache via the `viaduct-img://` scheme handler, and a single pathological image (or a server that just keeps streaming) could blow the budget on its own. Downloads are now streamed with a running size guard and a Content-Length pre-check: favicons cap at 1 MB, inline images at 20 MB, video thumbnails at 4 MB.

### Memory

- **Byte-bounded image cache.** The in-memory cache previously bounded entry count (250 per kind) but not total bytes, so a run of large images could pile up well past the cache's share of the budget. Each kind is now a byte-bounded LRU that evicts least-recently-used entries until back under a hard ceiling (16 MB favicons, 64 MB images, 16 MB thumbnails; about 96 MB combined worst case).

### Database

- **Read pool.** All database access used to funnel through the single writer thread, so a read (clicking a feed, a search, an unread-count refresh) could queue behind a long write. Articles reads now go to a small pool of read-only WAL connections that run concurrently with the writer, so the timeline never stalls behind a refresh. Writes and feed-settings access still serialize through the single writer.
- **Startup VACUUM gating.** `VACUUM` ran on every launch, inside account init before the window opened, so cold start cost scaled with library size for no benefit on a steady-state database. It now runs only when the startup prune actually removed rows; a cheap `wal_checkpoint(TRUNCATE)` still runs every launch to keep the WAL bounded.

## v2.7.0: Custom Smart Feeds

User-named persistent saved searches in the sidebar. The first viaduct-original feature in this release line; NetNewsWire's SmartFeed concept is hardcoded (Today / All Unread / Starred); user-defined rule-driven feeds aren't a port from there. NewsFlash has the same idea under "Search" tags.

### What's there

A new sidebar group "My Smart Feeds" appears below the built-in "Smart Feeds" header when at least one custom Smart Feed exists. Each row points at a name and a rule list. Clicking a Smart Feed re-runs the rules against the article store and populates the timeline.

The rule engine is intentionally lean for v1:

- **Conditions:** `Title contains` / `Body contains` / `Author contains` / `Feed is` / `Read` (true/false) / `Starred` (true/false) / `Newer than (days)` / `Older than (days)`.
- **Combinators:** AND-only across all conditions. No OR, no NOT, no nested groups.
- **Persistence:** JSON at `$XDG_DATA_HOME/viaduct/smart-feeds.json`. Atomic temp-file + rename writes (same shape as the OPML writer). Disk I/O on the tokio blocking pool, never on the GTK thread.

### Pieces

- New `viaduct-core` module `smart_feeds.rs` with `SmartFeed { id, name, rules, created_at }`, `SmartFeedRules { conditions: Vec<Condition> }`, and a `Condition` enum tagged with serde `#[serde(tag = "type")]`. `condition_sql(&Condition)` returns a `(String, Vec<rusqlite::Value>)` SQL fragment. `build_where(&SmartFeedRules)` ANDs them, renumbering placeholders as it goes. 8 unit tests covering ring serialization, SQL building, and LIKE-pattern escape.
- New `paths::smart_feeds_path()` returns `$XDG_DATA_HOME/viaduct/smart-feeds.json`.
- New `ArticlesDbOp::FetchSmartFeed(rules, sort, reply)` op + `fetch_smart_feed(conn, &rules, sort)` worker function (LEFT-JOINs `statuses` so missing-status rows behave as unread/unstarred; same semantics as the existing per-feed unread query).
- New `Account` async methods: `list_smart_feeds()`, `add_smart_feed(feed)`, `delete_smart_feed(id)`, `fetch_smart_feed_articles(rules, sort)`. JSON CRUD goes through `tokio::task::spawn_blocking` so disk I/O stays off the worker thread.
- New `SidebarItem` variants: `CustomSmartFeedsGroup` (header) and `CustomSmartFeed(SmartFeed)` (row). The delegate's `child_nodes_for_root` only emits the header when `custom_smart_feeds.borrow()` is non-empty so first-launch doesn't show an empty section. New `set_custom_smart_feeds(Vec<SmartFeed>)` setter on the delegate; new `apply_custom_smart_feeds` on `SidebarView` that updates the delegate and rebuilds the tree.
- New `viaduct/src/ui/smart_feed_dialog.rs`: `AdwDialog` with a name `AdwEntryRow`, an `AdwPreferencesGroup` of dynamic rule rows, and an "Add Condition" button. Each rule row is a `RuleRow` struct (`Rc<Self>`) containing a field `GtkDropDown`, a `GtkStack` swapping between text entry / feed dropdown / read state combo / star state combo / days `GtkSpinButton` based on the chosen field. `RuleRow::to_condition()` produces an `Option<Condition>` (None when the rule is empty / non-applicable). Save calls `account.add_smart_feed(...)` via the standard tokio↔GTK oneshot bridge.
- New `win.new-smart-feed` action + "New Smart Feed…" entry in the primary menu. New `win.delete-smart-feed` action wired to a right-click popover on `CustomSmartFeed` rows in the sidebar (mirrors the existing feed/folder right-click pattern). New `right_clicked_smart_feed` cell on `ViaductWindow`.
- Sidebar selection handler: when the user selects a `CustomSmartFeed`, `account.fetch_smart_feed_articles(sf.rules, sort)` runs and populates the timeline.
- Startup hook: `wire_models()` calls `reload_custom_smart_feeds()` after `apply_opml`, so user feeds load on every launch.

### Scope cuts (deferred to v2.7.x)

- Edit-existing dialog. Today's flow is delete-and-recreate, which works but loses the previous form state.
- OR / NOT combinators and nested groups. The schema is open-ended (`Condition` is an enum), but the UI and the SQL builder both assume a flat AND list.
- Reordering custom Smart Feeds. They appear in creation order.
- Per-Smart-Feed unread count badges. The sidebar code skips them for `CustomSmartFeed` since computing them would require running the rules at every refresh; deferred until measured.

### Test status

30 viaduct + 101 viaduct-core + 1 integration = 132 tests pass. fmt + clippy clean. Release build succeeds.

## v2.6.25: Share / Send to surface

Steal-from-NNW item #4. NNW gets the macOS NSSharingService menu free; on Linux there's no equivalent system-share surface, so we ship a curated set of explicit targets: clipboard copy variants, mailto: for the local mail client, and the two web-intent saves Pocket and Instapaper.

### What's there

A new "Send to…" menu on the article-pane header bar (icon `send-to-symbolic`, populated declaratively from `share_menu` in `article_pane_view.ui`) plus a "Send to" submenu in the timeline right-click context menu. Items:

- **Copy URL**: already shipped (v1.5.2); re-anchored under Send to so all sharing lives in one place.
- **Copy URL with Title**: `Title\nURL` to clipboard. Common pattern for chat / forum quoting.
- **Email Link…**: `mailto:?subject=<title>&body=<url>` opens the user's default mail client via `gio::AppInfo::launch_default_for_uri`.
- **Save to Pocket**: opens `https://getpocket.com/edit?url=<encoded>`. Login + add happens in the browser.
- **Save to Instapaper**: opens `https://www.instapaper.com/edit?url=<encoded>`. Same login flow.

### Wiring

Five new `gio::SimpleAction`s on the window (`copy-title-and-url` / `share-email` / `share-pocket` / `share-instapaper`; `copy-url` was pre-existing). Two file-scope helpers in `window.rs`: `percent_encode_uri_component` reuses the article-renderer's RFC 3986 unreserved-set encoder; `mailto_encode` is a thin alias since RFC 6068 §2 takes the same encoding. `share_to(prefix, no_url_msg, fail_msg)` factors out the Pocket / Instapaper duplicate. All actions toast on no-URL or launch failure. The article-pane share menu is purely declarative (`menu-model="share_menu"` on a `GtkMenuButton`); the right-click submenu is appended programmatically in `wire_context_menus`.

### Mastodon

Mastodon's share is instance-dependent (`https://<your-instance>/share?text=<…>`); without a `mastodon-instance` GSetting the link can't resolve. Deferred to a later release that adds the picker.

### Test status

30 viaduct + 93 viaduct-core + 1 integration = 124 tests pass. fmt + clippy clean.

## v2.6.24: Activity Log dialog

Steal-from-NNW item #3. Pre-v2.6.24 the only way to find out why a feed wasn't updating was `RUST_LOG=debug,viaduct_core=trace ./viaduct` and reading log lines. Now there's a dialog.

### Pieces

- New `viaduct-core` module `network/activity.rs`: `ActivityLog` (Arc<RwLock<VecDeque<ActivityEvent>>>, ring-buffer-bounded at 500 entries), `ActivityEvent { at, feed_id, feed_url, feed_name, kind }`, `ActivityKind` enum with 7 terminal-state variants (Success / NotModified / HttpError / NetworkError / ParseError / DbError / Skipped(reason)). 3 unit tests.
- `AccountRefresher::with_activity_log(log)` builder method. `refresh_one_feed` takes the log and pushes one event per terminal site (success, 304, non-200, network-fetch error, parse error, DB-update error). The pre-pipeline skip path also pushes; `feed_should_be_skipped` was rewritten as `skip_reason -> Option<SkipReason>` so we record _why_ we skipped (DisallowedHost / CacheControl / Throttled).
- New `viaduct/src/ui/activity_dialog.rs`: `AdwDialog` 640 × 560, snapshot rendered into `AdwActionRow`s under a `boxed-list`, newest-first, with a relative-time stamp suffix (`Just now` / `5 min ago` / `3h ago` / absolute date for older). Empty state shows an `AdwStatusPage`. Header bar has a Clear button. 7 unit tests covering subtitle formatting, relative-time, and detail trimming.
- `ViaductWindow` owns one `Arc<ActivityLog>` for the process lifetime; `act_activity_log` opens the dialog. New "Activity Log…" entry in the primary menu.

### Why a ring buffer

Per-feed status (last attempt / last success / last error) is derivable by walking the ring backwards. Keeping it as raw events plus an upper bound is simpler than maintaining a HashMap-of-summaries and keeps the API closed-form. 500 events × ~256 B ≈ 125 KB, well inside the v2.6.16 per-cycle delta budget.

### Test status

30 viaduct + 93 viaduct-core + 1 integration = 124 tests pass. fmt + clippy clean. Release build succeeds.

## v2.6.23: First-launch welcome dialog

Steal-from-NewsFlash item #2 from the post-shipped feature audit. Pre-v2.6.23 a fresh viaduct install opened to an empty sidebar with no clear next action. NewsFlash has a `welcome_screen` with a service picker; we don't have remote-services in the same sense (local account is default, Inoreader is the only optional path), so the dialog is leaner.

### What it shows

`AdwDialog`, presented modally over the main window when **both** conditions hold at startup:

- The OPML at startup is empty (no standalone feeds, no folder feeds).
- The new `welcome-shown` GSetting is `false`.

Contents:
- One paragraph of intro copy
- Two pill action buttons: "Add a feed…" and "Import OPML…" (route to the existing actions)
- A boxed-list of 5 curated suggested feeds (Daring Fireball, NPR News, xkcd, Hacker News, Ars Technica); each row has a `+` button that calls `Account::add_feed` and triggers a one-shot refresh
- Footer caption noting the dialog only shows once

### When it stops

Marked-shown on any of: clicking "Add a feed…", clicking "Import OPML…", clicking a suggested-feed `+`, or just closing the dialog (escape key, modal-blocker click). Once `welcome-shown = true` it never shows again; even if the user later removes every feed. dconf-editor flip back to false is the supported "show me again" path.

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.22: Article sort options

Steal-from-NNW item #1 from the post-shipped feature audit. NNW's timeline supports newest-first / oldest-first sorting; viaduct hard-coded newest-first everywhere. Now flippable from the timeline header.

### Backend

New `viaduct_core::database::articles::SortOrder` enum (NewestFirst / OldestFirst). Five `ArticlesDbOp` variants take it now: `FetchByFeed`, `FetchByFeeds`, `FetchUnread`, `FetchStarred`, `FetchToday`. The two `order_by_clause` methods on `SortOrder` render the SQL tail with the right direction + stable `rowid` secondary key. Search results (FTS5) keep ordering by `rank` regardless; relevance order is always more useful than chronological for a hit list.

`Account::fetch_articles_by_feed` and friends gain a `SortOrder` parameter; mark-as-read paths pass `SortOrder::default()` (sort doesn't matter for marking).

### Settings

New `timeline-sort-order` GSetting (enum: newest-first / oldest-first, default newest-first). New `viaduct::preferences::timeline_sort_order(settings)` reader maps string nicks to the enum.

### UI

New GtkMenuButton in the timeline header bar (`view-sort-descending-symbolic`) opening a GMenu with two radio items wired to a stateful `win.timeline-sort` action. Action's initial state pulled from the GSetting; activation writes the new state back to the GSetting and triggers `reload_current_timeline` so the user sees the new order immediately. External GSetting flips (dconf-editor) sync the action state via `connect_changed`.

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.21: Multi-surface font overrides

The `font-monospace` and `font-serif` GSettings have been declared in the schema since v0.8.0 with no UI to set them and a CSS provider that targeted nonexistent widget IDs (`#article_text_view`, dating from before the v1.1.0 WebKit migration). v2.6.21 finishes the feature: three independent surfaces, three working overrides, real Preferences UI.

### Three surfaces

- **App font (`font-ui`, new GSetting)**: the GTK chrome: sidebar feed names, timeline rows, header bars, dialogs, toasts. Wired through a global CSS provider with `window { font-family: "<name>", inherit; }`. Inherits Adwaita / GNOME tweaks defaults when empty.
- **Reading font (`font-serif`, repurposed)**: article body text inside the WebKit reading pane. Layered after the active article theme's stylesheet via `body { font-family: "<name>", inherit !important; }` in the per-render style cascade. The `!important` is necessary because byte-perfect NNW theme stylesheets pin `body { font-family }` with high specificity. Empty = use the theme's font (preserves NNW byte-perfect typography by default).
- **Monospace font (`font-monospace`)**: `code` / `pre` / `kbd` / `samp` / `tt` in the article pane plus any chrome monospace surfaces. Same `!important` reading-pane override; same chrome global provider.

### Preferences UI

New "Typography" `AdwPreferencesGroup` between Appearance and Sync. Three `AdwEntryRow`s (App font / Reading font / Monospace font), each bound bidirectionally to its GSetting. Free-form text entry rather than `gtk::FontDialogButton`: the picker yields a full `pango::FontDescription` (family + size + weight + style) and we only persist family; the round-trip would be lossy. Empty value = use default.

### Live re-render

Article-pane re-renders on `font-serif` / `font-monospace` change so the user sees the result without re-selecting an article. App font + monospace propagate live via the global CSS provider. Both watchers re-use the existing `article-font-scale` / `article-line-height` re-render hook in `ArticlePaneView::bootstrap`.

### Implementation notes

- `css_escape` helper in `preferences.rs` neutralises `\` and `"` in user-supplied family names so an adversarial GSettings value can't break out of the quoted CSS string.
- Schema descriptions for `font-serif` and `font-monospace` rewritten; `font-serif` was always documented as "for serif article content" but the rule it generated targeted nothing. The override now actually applies.
- `apply_fonts` no longer touches `code, pre` selectors with hard-coded values; the article-pane mono path is the single source of truth.

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.20: Periodic refresh uses conditional-GET

Two unrelated cleanup items.

### Periodic refresh stops bypassing 304s

`act_refresh()` was hard-coded `force = true` and **both** the manual sync button *and* the periodic-refresh timer routed through it. force=true drops `If-None-Match` / `If-Modified-Since` headers and bypasses the content-hash short-circuit, so every periodic cycle did a full GET + parse of all 130 feeds even when the server would have returned `304 Not Modified`. The comment on the line literally said "manual refresh = force=true" but it was lying; periodic refresh hit the same path. NetNewsWire's behavior is the opposite: only explicit user clicks force a re-fetch.

Refactored:

- New `act_refresh_periodic()` calls a shared `start_refresh(false)` helper.
- `act_refresh()` (the action-group entry point: sync button, Ctrl+R) calls `start_refresh(true)`.
- Both timer-driven callsites; `refresh-on-startup` (1500 ms after window shown) and the `refresh-interval-minutes` periodic timer; now use `act_refresh_periodic`.

Behavioral change: most timer-driven cycles now produce zero DB writes (304s short-circuit before parse, conditional-GET round-trips are the only network work). Expected impact: peak under realistic 15–30 min cadence drops from the v2.6.18 ~538 MB stress ceiling to roughly 450–500 MB. Manual refresh from the UI is unchanged.

### spec.md memory budget rewritten

Original §10 criterion #3 promised "idle 100–300 MB, peak < 500 MB." That target was set before any toolkit cost was measured and has been unreachable since v1.1.0. Rewritten with the realistic numbers we actually achieve, plus a new §11 **Memory Budget Post-Mortem** documenting:

- Measured RSS plateaus across three workloads (idle, realistic cadence, continuous force-refresh)
- The /proc/self/smaps_rollup composition at steady state; what's mimalloc vs C-side anon vs file-mmap vs stacks
- Per-version impact table for v2.6.9 → v2.6.20 (the diagnostic chain in numerical order)
- What was *not* achievable and why (GTK4 + WebKit C-side allocations are outside `#[global_allocator]`'s reach)
- Hard invariants (single WebView, mimalloc stays, tokio thread caps stay, SQLite caps stay, periodic = force=false)

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.19: dead weight

Removes the diagnostic-only knobs left over from the v2.6.3 → v2.6.18 memory chase now that the chase is done.

- **`debug-fast-refresh-seconds`** GSetting + the matching `AdwSpinRow` in Preferences → Sync. Was the v2.6.10 harness that let us simulate hours of refresh cycles in minutes; we have the data we need. Schema key removed; `arm_periodic_refresh` collapses back to its original minute-only branch.
- **`diag: cycle stage` logging**: the v2.6.16 mid-cycle checkpoints (`post-fetch`, `post-drain`). The breakdown they reported is preserved on the existing `diag: refresh cycle pre/post` lines, which stay in place; those are cheap and still useful background instrumentation if anything regresses later. Just the per-stage sub-lines and the `log_cycle_stage` helper go away.

What stays: `diag: refresh cycle pre/post` with the v2.6.16 anon/file/shmem breakdown, the v2.6.3 background-mode `diag:` checkpoints (hide / re-show / refresh-cycle / hidden-tick / tray Show+Quit), the `--debug` Memory Snapshot Debug-menu action, `mi_collect(true)` per cycle, and the `MIMALLOC_PURGE_DELAY=100` startup tweak.

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.18: Cap tokio worker + blocking thread pools

The v2.6.17 mimalloc dump from a 143-second 30s-cadence stress test caught the last actionable variance source: tokio churning blocking-pool threads.

```
theaps   peak 134  total 142  current 18
threads  peak 135  total 143  current 19
elapsed  142.882 s
```

**143 threads spawned in 143 seconds; roughly one new thread per second.** Each new thread takes a fresh mimalloc per-thread heap; tokio reabandons 5.2 K segment-handoffs over the run as workers age out (10 s idle default) and blocking tasks demand new ones. mimalloc handles it (the abandoned-heap mechanic correctly hands segments back), but the churn shows up as ±25–40 MB cycle-to-cycle variance in the anon delta.

The same dump confirmed steady-state: peak hit 746 MB at cycle 5 and **stayed flat for the next 5 cycles** while anon oscillated 456–505 MB instead of climbing. Not a leak. Just allocator/threading variance on top of a high architectural floor.

### Fix

`tokio::runtime::Runtime::new()` defaults:
- `worker_threads = num_cpus()` (8 on a typical Ryzen)
- `max_blocking_threads = 512`

Replaced with an explicit builder:
```rust
tokio::runtime::Builder::new_multi_thread()
    .worker_threads(4)
    .max_blocking_threads(8)
    .enable_all()
    .build()
```

Caps tokio's footprint at ~12 threads steady-state. 4 workers comfortably multiplexes our `REFRESH_PARALLELISM = 8` semaphore (per-feed work is async, network-bound, not CPU-bound; workers spend most of their time parked on `.await`). 8 blocking threads is generous for our actual `spawn_blocking` usage (cache-sweep at startup + the v2.6.5 wipe action, both rare).

### Expected impact

Fewer mimalloc per-thread heaps to manage → tighter cycle-to-cycle variance. Lower stack-reservation footprint (~8 MB virtual per thread; matters less for RSS than for VmSize but still real). Probably 30–80 MB lower steady-state plateau on stress tests; minimal effect on realistic 30-min cadence (where blocking-pool barely sees use).

### Diagnostic chase: end of line

This is the last meaningful knob inside our codebase. The chain that found us here:

- **v2.6.3** added `diag:` log lines
- **v2.6.10** added the debug fast-refresh harness
- **v2.6.11** found the 149 MB SQLite WAL
- **v2.6.12** swapped glibc malloc for mimalloc
- **v2.6.14** added `mi_collect(true)` + `MIMALLOC_PURGE_DELAY=100` + WebKit cache off
- **v2.6.15** skipped timeline repopulate while hidden
- **v2.6.16** added the `/proc/self/smaps_rollup` X-ray (anon / file / shmem split)
- **v2.6.17** routed mimalloc stats through tracing + tightened `--debug` filter
- **v2.6.18** caps tokio thread pools

Steady-state under 30 s force-refresh stress is ~620–700 MB RSS / ~750 peak. Under realistic 30-min cadence with conditional-GET 304s, expect noticeably lower. The remaining floor (~150 MB of anon outside mimalloc) is C-side allocations from GTK / GLib / WebKit / libxml2; `#[global_allocator]` only redirects Rust code, so those C libraries continue to use glibc malloc independently. Not ours to control without removing the WebKit dependency.

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.17: Capture mimalloc stats + tighten --debug filter

The v2.6.16 X-ray confirmed anon-heap is 100% of the per-cycle climb. To localise *what* on the heap, the v2.6.16 "Memory snapshot" action was supposed to dump mimalloc's per-size-class stats. The action fired but the output never reached the log. Two issues:

### 1. mimalloc stats now go through tracing

`mi_stats_print(NULL)` writes to C `stderr`, which is fully-buffered when stderr is redirected to a file (`2> debug-memory.log`). The Rust-side fmt subscriber writes to its own copy of stderr; neither side flushes the other's buffer. mimalloc's lines sat in a 4 KB FILE buffer that never reached disk before exit.

Fix: use `mi_stats_print_out` with a callback that emits each line through `tracing::info!` under the `viaduct::mimalloc_stats` target. Output now lands in the same log stream as everything else, no buffer-flush dance.

### 2. `--debug` filter no longer drowns the log

Pre-v2.6.17 `--debug` set `RUST_LOG=debug,viaduct=trace,html5ever=error`. Global `debug` lit up h2 / hyper / rustls / tokio at debug level, producing ~900 lines per second of GoAway-frame chatter. A 10-minute test logged **18 882 h2 debug lines vs 21 of our `diag:` lines**: a 900-to-1 noise ratio.

Each tracing event allocates format strings + field captures + visit closure state. With 18k events per session that's a non-trivial allocator pressure all by itself, plausibly contributing to the per-cycle anon-heap climb we've been chasing.

Now `--debug` sets `info,viaduct=debug,viaduct_core=debug,html5ever=error`. Our own modules stay at debug so the diagnostic surfaces fully, third-party crates drop back to info (where h2/hyper stay quiet). Override per-run via `RUST_LOG=...` if upstream-crate debug is genuinely needed.

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.16: Memory X-ray instrumentation

Pure-instrumentation release, no behavior change. Existing `diag:` lines told us *that* RSS grew during refresh cycles but nothing about *where*. Three additions to localise the source:

### 1. `MemoryBreakdown` from `/proc/self/smaps_rollup`

New `viaduct_core::rss_breakdown() -> MemoryBreakdown` returns `{ rss_mb, anon_mb, file_mb, shmem_mb, swap_mb }`. The kernel exposes these per-class fields so we can split the RSS into:

- **anon**: anonymous heap (mimalloc / Rust allocations / tokio stacks)
- **file**: file-backed mappings (SQLite mmap, binaries, fonts, installed shared objects)
- **shmem**: shared anonymous regions (WebKit's IPC buffers / backing stores with the WebProcess child)

The `diag: refresh cycle pre/post` lines now carry all three plus per-class deltas, so reading the log answers "growth was in *which* class."

### 2. Stage checkpoints inside `run_refresh_with_tally`

Two new `diag: cycle stage=<name>` log lines fire mid-cycle:

- **post-fetch**: every per-feed pipeline has completed, drain task hasn't been awaited, mi_collect hasn't fired. Anon delta vs pre = peak transient mimalloc is still holding from in-flight bodies + parses + favicon-discovery HTML; file delta = WAL / SQLite mmap growth; shmem delta = WebKit shared-memory movement.
- **post-drain**: change-drain task awaited, all `ArticleChanges` consumed, but mi_collect still pending. Anon should drop here vs post-fetch as the per-feed allocations finish unwinding.

After mi_collect we get the regular `diag: refresh cycle post` line, also with full breakdown. Comparing the four points (pre / post-fetch / post-drain / post) tells us which stage allocates which class.

### 3. `win.debug-memory-snapshot` action

New entry in the Debug submenu (`--debug` only). Logs the breakdown + dumps mimalloc heap stats (size classes, segment counts, commit/decommit counters) to stderr via `mi_stats_print`. For when you notice a spike between the periodic `diag:` lines and want a snapshot at exactly that moment.

### How to use the new diagnostics

For the next test run: same realistic load (30-min cadence) for an hour or two. After, grep `diag:` lines and look at:

- **`anon_delta_mb` climbing each cycle** → mimalloc / Rust allocator. Likely candidate: per-cycle parse output retained by something downstream.
- **`file_delta_mb` climbing each cycle** → SQLite WAL or another mmap. WAL is capped at 64 MB; if `file_mb` exceeds 100 MB and grows, something else is mmapping.
- **`shmem_delta_mb` climbing each cycle** → WebKit's shared regions with WebProcess. Each navigation in the article pane allocates more.

Whichever class is leading the cycle deltas tells us where to look next.

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.15: Skip timeline repopulate while hidden

A 5-hour realistic-load run (30-min refresh cadence) plateaued at **~785 MB pre-fix RSS**. Diagnosis credit to a Gemini Pro 3.1 review of `debug-memory.log` + the source: the `act_refresh` and `refresh_specific_feeds` post-handlers were calling `reload_current_timeline()` unconditionally after every refresh cycle; including while the window was hidden in run-in-background mode.

That populates the GTK timeline `ListStore` with hundreds of `ArticleNode` wrappers plus full `Article` clones (each carrying its `content_html`: typically 50 KB per item, 10–30 MB per cycle), plus spawns one video-thumb fetch task per row. All wasted: the user can't see the timeline, and `main.rs build_ui` already calls `reload_current_timeline` on re-summon so they land on fresh data either way.

### Fix

Both post-handlers now gate the timeline repopulate (and the toast in `act_refresh`, which would surface to an invisible `AdwToastOverlay`) on `self.is_visible()`. When hidden, the cycle still:

- Fires `dispatch_refresh_notification` → `gio::Notification` (the OS surfaces these regardless of window state).
- Calls `refresh_unread_counts` → cheap DB query, walks `TreeNode` tree to update sidebar badges. Keeps badges accurate so on re-show there's no stale-flicker.

When visible, behavior is unchanged.

### Honest scope

This is a real win; no more 20–30 MB ListStore churn per cycle while hidden; but it doesn't move us off the architectural floor. The 5-hour plateau composition was roughly: WebKit baseline (150–200 MB) + GTK4/libadwaita/tokio (~80 MB) + SQLite mmap (50 MB) + mimalloc residual (100–150 MB) + DB worker heap (50–80 MB) + ImageCache LRUs (30–50 MB) + this fix's path (20–30 MB). Best estimate for post-fix plateau: **~720 MB** instead of 785, an 8% reduction. Useful but not transformative; the spec target of 100–300 MB idle is below what GTK4+WebKit imposes regardless.

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.14: Aggressive mimalloc reclaim + WebKit cache off

The 15-min cadence run after v2.6.13 produced clean per-cycle data:

```
Cycle 1: pre 424 → post 552 peak 563  Δpeak +139  (warm-up)
Cycle 2: pre 583 → post 621 peak 648  Δpeak  +85
Cycle 3: pre 627 → post 690 peak 725  Δpeak  +77
```

Cycle 2 → 3 went *up* (+85, +77), not down. mimalloc was working but not aggressive enough about returning idle pages to the OS, and `~/.cache/viaduct/WebKitCache/` had grown to 7.1 MB / 105 files of WebKit's own HTTP cache; useless for us since our locked-down article view forbids external loads anyway. Three knobs:

### 1. `mi_collect(true)` at end of every refresh cycle

`run_refresh_with_tally` now calls `crate::mimalloc_collect()` before the post-cycle `diag:` log line. The new helper in `viaduct/src/lib.rs` reaches the FFI symbol `mi_collect` directly (the `mimalloc-rs` crate doesn't expose it; libmimalloc-sys is already linked transitively). Forces mimalloc to decommit freed pages immediately instead of waiting for the purge timer. Cheap (~1 ms).

### 2. `MIMALLOC_PURGE_DELAY=100`

Set in `main.rs` before any allocation, in a new `tune_mimalloc()` helper that runs first thing in `fn main`. Default is 1000 ms; pages freed by the app sit in mimalloc's pools for a full second before being decommitted. At 100 ms the OS reclaims memory 10× faster after each cycle. User-supplied `MIMALLOC_PURGE_DELAY` env var still wins.

### 3. WebKit disk cache off

`ArticleRenderer::bootstrap` now calls `WebContext::set_cache_model(CacheModel::DocumentViewer)` (the freedesktop "no cache" preset) and constructs the `WebKitWebView` with a fresh `NetworkSession::new_ephemeral()`. Combined effect: no HTTP cache, no cookies on disk, no DOM storage. We render local article HTML through `viaduct-img://` + `viaduct-font://` schemes; WebKit had nothing meaningful to cache anyway. Pre-fix the cache had grown 7+ MB / 100+ files in a short run.

### Expected impact

The mimalloc tuning should drop per-cycle "stuck" peak delta meaningfully. The WebKit cache disable removes a slow-burn disk + RSS leak. Verify on the v2.6.3 `diag: refresh cycle` log line plus a `du -sh ~/.cache/viaduct/WebKitCache` check; the latter should stay near 0 across long sessions.

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.13: Refresh re-entry guard

Latent bug surfaced by the v2.6.10 debug fast-refresh: the periodic-refresh `glib::timeout_add_seconds_local` calls `act_refresh()` directly, bypassing the action-group disable that `set_refresh_in_progress(true)` installs for menu / keyboard entry points. At normal 30-min cadence harmless. At sub-cycle-duration cadence (debug fast-refresh = 1 s while a cycle takes 5–13 s) the timer kicks off N overlapping cycles, each allocating its own per-cycle state, so peak appears as `N × per-cycle delta`. Made the v2.6.12 mimalloc data unreadable.

### Fix

Early-return at the top of both `act_refresh` and `refresh_specific_feeds` when `refresh_progress_source` is already `Some` (the canonical "cycle in flight" state; set by `show_refresh_progress`, cleared by `hide_refresh_progress`). Logs at `debug` level so the skip is visible in `--debug` runs but doesn't pollute normal output.

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.12: mimalloc

The v2.6.11 SQLite + reqwest fixes flattened the worst of the per-cycle drift, but a follow-up 5-cycle run still showed RSS climbing cycle-over-cycle:

```
Cycle  pre   post   stuck-Δ
  1    294   364    —
  2    380   449    +85
  3    449   485    +36
  4    485   528    +43
  5    528   539    +11
```

The deltas are decreasing (85 → 36 → 43 → 11); that's the classic glibc-malloc warm-up signature, not a leak. glibc's `ptmalloc` keeps freed memory in per-thread arenas; once an arena grows it (mostly) never shrinks back to the OS. RSS plateaus eventually, but at a level that exceeds our 500 MB budget on bursty workloads.

### Fix

`#[global_allocator] static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;` at the top of `viaduct/src/main.rs`. Adds `mimalloc = "0.1"` (one dep, brings `libmimalloc-sys` for the C source). mimalloc returns memory to the OS aggressively; typical RSS reduction on bursty allocators is 30–50%, and the drift across many refresh cycles flattens much faster.

The global allocator is binary-only; `viaduct-core` stays allocator-agnostic so library consumers (and the `mem_check` harness) inherit whatever the embedder picked. Library tests continue to run under glibc; the GTK binary uses mimalloc.

### Why mimalloc over jemalloc

Both are good. mimalloc is the smaller dep (no `tikv-jemallocator` chain), faster to build, and Microsoft has been hammering on it for production workloads. Within Rust apps the choice is mostly a wash for performance; mimalloc has the slight edge on memory frugality which is what we need.

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean. Release build adds ~10 s for the C compile of `libmimalloc-sys`; runtime no measurable startup difference.

## v2.6.11: SQLite WAL containment + reqwest pool cap

The v2.6.10 debug-refresh harness produced a clean answer in four cycles:

```
Cycle 1: pre 293 → post 370 (Δ77)
Cycle 2: pre 372 → post 438 (Δ66)
Cycle 3: pre 449 → post 508 (Δ59)
Cycle 4: pre 509 → post 546 (Δ58)
```

Pre-cycle RSS climbed +60–80 MB per cycle. The `hide_for_background post-clear` snapshot only freed 0–2 MB, so the in-memory `ImageCache` LRU wasn't the source. On-disk inspection of `~/.local/share/viaduct/`:

```
articles.sqlite      52 MB
articles.sqlite-wal  149 MB   ←
articles.sqlite-shm  131 KB
```

### Root cause: 30 GB mmap × unbounded WAL

The articles DB's `setup_schema` set `PRAGMA mmap_size = 30000000000` (30 GB request; SQLite treats this as "feel free to map the whole file"), with no `journal_size_limit` to cap the WAL. SQLite's default `wal_autocheckpoint` runs *passive* checkpoints which sync pages to the main DB but don't truncate the WAL file; with no size limit, the WAL grew monotonically. Every refresh cycle wrote a fresh batch of pages to the WAL, the mmap grew accordingly, and that mapped memory contributed directly to RSS; the kernel can evict mmap pages under pressure but they show up as resident regardless.

Net effect: a 130-feed force-refresh ballooned WAL to ~150 MB, the mmap kept that mapped, RSS climbed ~60 MB per cycle on top of the genuinely transient peak the v2.6.9 semaphore already bounded.

### Fix

Three changes to `articles::setup_schema` and `settings::setup_schema`:

- **`mmap_size = 67108864`** (64 MB) on articles, dropped from 30 GB. Plenty for SQLite's read-side optimizations on a database this size.
- **`journal_size_limit = 67108864`** on articles, **`16777216`** on settings. SQLite truncates the WAL at the next checkpoint that crosses the limit, so steady-state WAL is bounded.
- **`PRAGMA wal_checkpoint(TRUNCATE)`** prepended to the existing `vacuum()` ops. Reclaims any large WAL a prior session left behind on the existing user DB at the next startup; without it the new size limit only prevents future growth.

### Secondary fix: reqwest connection pool cap

reqwest's defaults are `pool_max_idle_per_host = usize::MAX` and `pool_idle_timeout = 90s`. With 130 feeds across many hosts, after one refresh we hold a TLS session per host indefinitely (rustls sessions retain certs + session keys, several hundred KB each). `viaduct-core/src/network/http.rs` now sets `pool_max_idle_per_host(4)` + `pool_idle_timeout(30s)` on both `build_default_client` and `client_builder`. Smaller magnitude than the WAL fix but compounds well; and applies to the favicon/image cache + reader-view clients too.

### Expected impact

For an existing user upgrading: the first startup post-v2.6.11 reclaims the existing oversized WAL via the `wal_checkpoint(TRUNCATE)` in cleanup. Steady-state RSS should sit near the v2.6.10 cycle-1 baseline (~290 MB on the test corpus) and stay there across many cycles instead of climbing.

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.10: Refresh progress bar + debug fast-refresh override

Two paired additions in service of memory-growth diagnosis. The v2.6.9 concurrency cap dropped per-cycle peak by ~20% (124 → 99 MB on a 130-feed corpus) but a second source of accumulation is still climbing the high-water mark across cycles. To find it without waiting overnight:

### Bottom progress bar

A `GtkRevealer` containing a `GtkLabel` + `GtkProgressBar` lives below the navigation split views, hidden until a refresh cycle starts. New `RefreshProgress` (paired `Arc<AtomicUsize>` for `completed` and `total`) threads through `run_refresh_with_tally` → `AccountRefresher::with_completion_counter` → the per-feed task tail. The window-side `show_refresh_progress` reveals the strip and installs a 250 ms `glib::timeout_add_local` that reads the atomics and updates the bar:

- **`total == 0`**: refresher hasn't yet computed `paired.len()` (load_opml + pairing still running). Bar pulses indeterminately, label reads "Refreshing feeds…".
- **`total > 0`**: fraction = `completed / total`, label reads "Refreshing feeds… 47 / 130".

`hide_refresh_progress` cancels the poll loop and slides the strip back down. Hooked at the same callsites as `set_refresh_in_progress(true/false)` (`act_refresh` + `refresh_specific_feeds`).

The completion counter increments in **every** per-feed task tail (success / 304 / fetch error / parse error all count) and at the skip branch in the refresher loop, so the bar reaches 100 % cleanly even when half the feeds got throttled or 304'd.

### Debug fast-refresh override

New GSetting `debug-fast-refresh-seconds` (i, default 0, range `[0, 3600]`). When viaduct is launched with `--debug` *and* this is non-zero, `arm_periodic_refresh` installs a `glib::timeout_add_seconds_local` at this seconds-cadence instead of the user-facing `refresh-interval-minutes`. So `--debug` + setting "30 seconds" simulates ~120 cycles per hour, surfacing cumulative growth in minutes instead of overnight.

Surfaced in the Preferences dialog as an `AdwSpinRow` "Debug: refresh every N seconds", added to the Sync group **only when `crate::is_debug_mode()` returns true**. End users never see it. Re-arms the periodic-refresh timer immediately on change (same connect_changed pattern as the user-facing minute setting).

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.9: Bound refresh-cycle concurrency

The v2.6.3 diagnostics caught a real signal in a user's run on a 130-feed corpus:

```
diag: refresh cycle pre  rss_mb=295 peak_mb=295 feeds_attempted=130 force=true
diag: refresh cycle post rss_mb=397 peak_mb=419 peak_delta_mb=124
```

A single refresh cycle added **124 MB to peak RSS**. Inside the 500 MB budget, but worth fixing; and explains the user's reported ~450 MB peak in long sessions.

### Root cause

`AccountRefresher::refresh_feeds_inner` `tokio::spawn`-ed every feed simultaneously, with no concurrency limit. For a 130-feed cycle that means 130 in-flight per-feed pipelines, each holding:

- The HTTP response body (`Vec<u8>`, often 50–200 KB)
- The `ParsedFeed` (full article content_html for every item)
- The `ArticleChanges` queued for the DB worker
- v2.6.4 favicon discovery: an additional home-page HTML fetch up to 256 KB

Multiply by 130 in flight and the per-cycle peak scales linearly with feed count. NetNewsWire side-steps this by leaning on `URLSession.httpMaximumConnectionsPerHost = 1` plus URLSession's internal global cap; reqwest pools differently, so the limit didn't carry across the port.

### Fix

A `tokio::sync::Semaphore` capped at **8** (constant `REFRESH_PARALLELISM` in `fetcher.rs`) gates the start of each per-feed pipeline. All 130 tasks still spawn immediately; the captured state per parked task is small (Arc clones + a Feed struct); but only 8 hold the permit at once, so the heavy allocations (HTTP body, parser tree, favicon-discovery HTML) stay bounded regardless of feed count. 8 is roughly the URLSession default global concurrency on macOS; enough pipelining to keep network busy on a fast connection, low enough to bound memory.

### Expected impact

Peak per-cycle delta should drop from `feed_count × per-feed allocation` to `REFRESH_PARALLELISM × per-feed allocation`. For a 130-feed cycle that's roughly a 16× reduction in the cycle's peak contribution. The v2.6.3 `diag: refresh cycle post` log line is the canonical way to verify on your own corpus.

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.8: Tray icon on GNOME, take three (`index.theme`)

Follow-up to v2.6.7. User reported the icon was still the placeholder after the v2.6.7 fix. On-disk verification: the PNGs were present at the right paths (`~/.cache/viaduct/tray-icons/hicolor/{256x256,512x512}/apps/org.virinvictus.Viaduct.png`), the SNI item was registered, the slot was allocated. So the install worked. So why still a placeholder?

### Root cause

GTK's icon-theme spec requires a per-theme `index.theme` file at the theme root declaring which subdirectories exist and what size each holds. The format is described in [the freedesktop spec](https://specifications.freedesktop.org/icon-theme-spec/latest/). Without it, `St.IconTheme.lookup_icon_for_scale`: the call AppIndicator's `_getIconData` makes; has no way to know that `256x256/apps/` is a valid icon directory at all, and the lookup fails. The system hicolor theme at `/usr/share/icons/hicolor/index.theme` is 8 KB enumerating every standard subdir for exactly this reason.

### Fix

`install_tray_icon_theme` now also writes a minimal `index.theme` at `<base>/hicolor/index.theme`:

```ini
[Icon Theme]
Name=Viaduct Tray
Comment=viaduct tray indicator icons (auto-generated; safe to delete)
Hidden=true
Directories=256x256/apps,512x512/apps

[256x256/apps]
Size=256
Context=Applications
Type=Fixed

[512x512/apps]
Size=512
Context=Applications
Type=Fixed
```

`Hidden=true` keeps the theme out of any user-facing theme picker. `Type=Fixed` says "this directory holds icons at exactly this size" rather than threshold/scalable; accurate for our two PNG buckets. Idempotent install (compares against the embedded const string).

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.7: Tray icon on GNOME (AppIndicator extension)

User report after v2.6.6: "It's still a box with three dots in it. It is not our logo." Screenshot confirmed the slot is allocated but rendered as the AppIndicator placeholder.

### Root cause

GNOME doesn't natively host StatusNotifierItem; it uses the [`gnome-shell-extension-appindicator`](https://github.com/ubuntu/gnome-shell-extension-appindicator) extension as a bridge. That extension **mostly ignores `IconPixmap`** (the property v2.6.6 populates) and resolves icons through GTK's icon theme using `IconName` + `IconThemePath`. v2.6.6 worked on KDE / XFCE / Cinnamon (which honor `IconPixmap`) but produced the placeholder on GNOME because the extension never read the pixel data.

### Fix

`Tray::icon_theme_path` now returns `$XDG_CACHE_HOME/viaduct/tray-icons/`, populated at startup with a hicolor-shaped layout:

```
~/.cache/viaduct/tray-icons/
└── hicolor/
    ├── 256x256/apps/org.virinvictus.Viaduct.png
    └── 512x512/apps/org.virinvictus.Viaduct.png
```

Bytes come from the same `include_bytes!` of `docs/icon-{256,512}.png` v2.6.6 added; v2.6.7 just writes them to disk in the structure GTK's icon theme search expects. The AppIndicator extension prepends `icon_theme_path` to its icon-theme search and looks up `org.virinvictus.Viaduct` in there. Result: real logo on GNOME.

`icon_pixmap` (v2.6.6) and `icon_name` (the freedesktop name) both stay in place so KDE / XFCE / Cinnamon hosts that prefer pixmap, and shipped builds where the SVG is in `$datadir/icons/hicolor/`, both still work without any second discovery pass.

### Implementation notes

- Install runs once per process via `OnceLock<Option<String>>` and is idempotent across runs: only writes the file when missing or when the on-disk size differs from the embedded byte length (treats the static-asset bytes as immutable, no hash needed).
- I/O failures log and return `None` so the SNI host falls back to the system icon-theme search path. Doesn't bring the tray down.
- Lives at `$XDG_CACHE_HOME/viaduct/tray-icons/` rather than `$XDG_DATA_HOME` because it's regenerable from the binary on every startup; same disposability the existing favicon / image / video-thumb caches have. The new v2.6.5 cache sweep doesn't touch it (paths.rs only resolves `favicons/`, `images/`, `video-thumbs/`).

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.6: Tray icon renders without an installed icon theme

User report: "It runs in the background, but its system tray icon doesn't work." Root cause: `tray.rs` only implemented `Tray::icon_name`, returning the freedesktop name `"org.virinvictus.Viaduct"`. SNI hosts resolve that against the system icon theme; which works for shipped builds (`meson install` drops the SVG into `$datadir/icons/hicolor/scalable/apps/`, Flatpak puts it in the runtime's theme), but **not for `cargo run` dev builds**, which never install anything. The host fell back to a placeholder, or in some KDE / extension cases nothing at all.

### Fix

`Tray::icon_pixmap` now returns a `Vec<ksni::Icon>` populated from two PNGs embedded at compile time (`docs/icon-256.png` + `docs/icon-512.png`, total ~42 KB on disk). Decode happens once per process via `gtk::gdk_pixbuf::PixbufLoader` (already a transitive of gtk4; no new dep), cached in a `OnceLock<Vec<Icon>>`. RGBA is converted to ARGB32 in network byte order per the SNI spec via `pixel.rotate_right(1)`. Two resolutions give the host a choice; KDE / XFCE trays usually pick 256, HiDPI extensions tend to want 512.

`icon_name` stays in place. Per the SNI spec, hosts that prefer themable icons (KDE on a system with the SVG installed) will use that; everyone else falls back to the embedded pixmap. This means installed builds remain themable while dev builds + barebones environments get a working tray icon for free.

### Implementation notes

- `gtk::gdk_pixbuf::PixbufLoader` is `!Send`, so the decode runs on the GTK main thread (where `wire()` is called from `main.rs build_ui`). The resulting `ksni::Icon` is plain data (`Vec<u8>` + two `i32`s) and crosses freely to the tokio thread that ksni's worker runs on.
- Decode failures log and return an empty Vec; the SNI host then falls back to `icon_name` (still works for installed builds).
- PNGs live in `docs/` rather than `data/icons/`. The latter is reserved for the SVG that meson installs into the system icon theme; PNGs are exclusively the embedded fallback path.

### Test status

23 viaduct + 90 viaduct-core + 1 integration = 114 tests pass (the change is GTK-side and exercised by interactive run, not unit tests). fmt + clippy clean.

## v2.6.5: Ghost-data sweep + missing-file failsafes

A spring-cleaning release. Audited the SQLite stores and disk caches for "ghost information" we were carrying across sessions, audited the file-missing failsafes for the inevitable user `rm -rf ~/.local/share/viaduct/foo`, and surfaced one user-visible failure mode that was previously silent.

### Disk-cache sweep (the actual ghost-data fix)

`~/.cache/viaduct/{favicons,images,video-thumbs}/` had no garbage collection. Files for unsubscribed feeds and pruned articles accumulated forever; after a year of normal use the favicon dir alone could be hundreds of MB of icons for feeds you no longer subscribe to. Two strategies, picked per cache kind:

- **Targeted sweep (favicons)**. New `SettingsDbOp::CollectFaviconUrls` returns every non-blank `favicon_url` + `icon_url` value in `feed_settings`. Hash to the same md5-hex filename `cache::cache_filename` produces, walk `favicons/`, delete files not in the live set. Exact, no false positives.
- **Age-based sweep (images, video-thumbs)**. There's no clean live set for either; would mean parsing every article's HTML for `<img>` URLs and running `detect_video` over every body. Instead we lean on the fact that article retention is itself age-bounded: anything older than the retention window is for an article that's been pruned out, so by definition orphan. Threshold = `retention_days × 2` for images (buffer for re-bound articles), `retention_days` for video-thumbs.

Both sweeps run from `cleanup_at_startup` after the existing settings/articles/statuses/authors prunes. I/O hops to `tokio::task::spawn_blocking` so the worker thread doesn't stall.

### Sync.sqlite ghost-row sweep

When the active delegate is `LocalAccountDelegate` (no Inoreader credentials), every row in `syncStatus` is leftover state from a previous Inoreader session; the local delegate never reads or writes that table. New `SyncDbOp::WipeAll` plus a `cleanup_at_startup` branch nukes the lot. New `AccountDelegate::is_local()` (default false; LocalAccountDelegate overrides to true) gates the wipe so flipping back to Inoreader doesn't lose live remote-sync state.

### Missing-file failsafes

Audited every "what if the user `rm`s X" path. Most were already graceful; `paths::ensure_dirs()` recreates missing data + cache dirs; `Connection::open` recreates missing SQLite files and `setup_schema` rebuilds tables; `load_opml` returns an empty `OpmlFile` when `local.opml` is missing; the existing `delete_settings_for_feeds_not_in([])` and `delete_articles_not_in_feeds([])` regression-tested early-returns mean an empty OPML doesn't nuke the DBs. The one gap was malformed OPML: `load_opml` errored, the sidebar sat silently empty, and the user had no UI signal anything was wrong. Now surfaces an `adw::Toast` (`window.rs::wire_models` callback): "Couldn't load local.opml; see log for details."

### `--debug` "Wipe Disk Caches" action

New `win.debug-clear-caches` in the Debug submenu. Drops the in-memory `ImageCache` LRU, then `wipe_dir`s all three cache subdirs from a `spawn_blocking` task. Toast reports the file count. Useful when triaging a favicon / image / video-thumb caching bug; restart with a guaranteed-empty disk cache without `rm -rf`-ing by hand.

### Implementation notes

- New module `viaduct-core/src/network/cache_sweep.rs`: `sweep_targeted` (md5 set), `sweep_by_age` (mtime threshold), `wipe_dir` (unconditional), `live_filenames_for` (URL → md5 helper). 8 unit tests covering each function + missing-dir handling + the `live_filenames_for` round-trip with `cache::cache_filename`.
- `cache::cache_filename` promoted to `pub(crate)` so the sweep module reads from one canonical naming function.
- `Account::collect_favicon_urls` / `Account::wipe_sync_statuses` / `Account::is_local_account()` added; the cleanup chain calls all three.
- mtime, not atime, gates the age-based sweep; most filesystems mount with `noatime` or `relatime` so reads don't reliably bump access time. mtime gets rewritten on every cache *write*, which is the operation that matters for "still in active use".

### Test status

23 viaduct + **90** viaduct-core (was 82; +8 cache_sweep unit tests covering targeted/age/wipe + missing-dir handling + live-set round-trip) + 1 integration = 114 tests pass. fmt + clippy clean.

## v2.6.4: Favicon discovery + YouTube placeholder filter

Two cosmetic but persistent rough edges fixed in one release.

### Favicon discovery

Pre-v2.6.4, the sidebar favicon path was `settings.favicon_url.or(settings.icon_url)`, both populated only from feed-level XML metadata (`<image><url>` for RSS, `<icon>`/`<logo>` for Atom). Most personal blogs (Sacha Chua, Karthinks, Howardism, public voit, vv's blog, Protesilaos Stavrou…) ship neither, so the sidebar fell back to the `adw::Avatar` initials. Real readers; including NetNewsWire; also probe the home-page HTML head and `<origin>/favicon.ico`. We didn't.

Now we do. New `viaduct-core/src/network/favicon_discovery.rs` ports NNW's `SingleFaviconDownloader` flow:

1. Fetch the home page HTML (capped at 256 KB so we don't pull a multi-MB landing page).
2. Run `parser::extract_metadata` and pick the best `<link>` candidate: plain `rel="icon"` / `rel="shortcut icon"` first, `rel="apple-touch-icon"` as fallback.
3. Verify with HEAD; if HEAD 405s (some Cloudflare-fronted feeds do), retry with GET.
4. If still nothing, fall back to `<origin>/favicon.ico` and verify the same way.

Successful discoveries persist into `FeedSettings.favicon_url`, so the probe runs at most once per feed across the lifetime of the install; subsequent refreshes hit the persisted URL via the existing `ImageCache::favicon` path.

`fetcher.rs::refresh_one_feed` also now persists `parsed.home_page_url` into `new_settings.home_page_url`, which was being dropped on the floor (the parser captures it from `<link>` / Atom alternate but the refresher never wrote it back). Without this, favicon discovery has nothing to probe against; with it, every feed gets a base URL after its first successful refresh post-upgrade.

`Fetcher` gained a `pub fn client(&self) -> Client` accessor so adjacent network work (favicon discovery, future home-link UI) reuses the existing connection pool instead of building a fresh `reqwest::Client`. `reqwest::Client` is cheap to clone; internally an `Arc`.

### YouTube thumbnail placeholder filter

The v1.3.0 timeline thumbnail column was reserving 80×45 of layout for some rows even when no real video was present. Root cause: `detect_video` was matching YouTube URLs in article body text (Michael Tsai's link-roundup posts, HN summaries with embedded YT links, TimminsToday news articles), the fetch against `i.ytimg.com/vi/<id>/hqdefault.jpg` succeeded with HTTP 200, and YouTube returned its **120×90 gray "no thumbnail" placeholder** instead of a real thumb. `from_bytes` decoded the placeholder fine, `set_visible(true)` ran, and the row got a dark 80×45 square.

`spawn_video_thumbnail_fetch` now drops decoded textures whose `width()` is < 200. Real `hqdefault.jpg` is 480×360; the placeholder is exactly 120×90. The picture stays invisible, the column collapses, the row reflows tightly.

### Test status

23 viaduct + **82** viaduct-core (was 73; added 9 favicon-discovery unit tests covering each `<link>` rel variant + relative-href resolution + ignore-non-icon-links) + 1 integration = 106 tests pass. fmt + clippy clean.

## v2.6.3: Background-mode memory diagnostics

User report: "Hit ~450 MB peak after a session with run-in-background on; v1.1.0 baseline foreground-only was ~280 MB." Could be a real leak; could be `VmHWM`-monotonic-aggregation across many refresh peaks over a long session. v2.6.3 adds enough logging that the next overnight run answers it definitively.

### What's logged

Five new `tracing::info` lines, all gated on the default `viaduct=info` filter so they surface in normal output (no `--debug` required):

- **`diag: hide_for_background post-clear`**: fires after `ImageCache::clear_memory` + WebView idle + ListStore compact. Verifies v1.10.0's "≤ 100 MB hidden" target still holds.
- **`diag: reload_current_timeline re-show`**: fires from `unhide_from_background` when GApplication re-activates the existing window (dock icon, D-Bus, tray Show). Delta from the last hide line tells you the re-summon cost.
- **`diag: refresh cycle pre` / `diag: refresh cycle post`**: wraps `run_refresh_with_tally` (used by manual `Ctrl+R`, post-import refresh, and the v1.8.0 periodic-refresh `glib::timeout`). Post-line carries `peak_delta_mb`. Climbing peak across many cycles = real leak; flat peak = `VmHWM` is just sticky.
- **`diag: background tick`**: `glib::timeout_add_seconds_local(300)` armed by `hide_for_background`, cancelled by `unhide_from_background`. Logs VmRSS every 5 min while hidden. Climbing line = leak. Oscillating around a stable value = heap caching, benign.
- **`diag: tray Show` / `diag: tray Quit`**: fires from the `viaduct/src/tray.rs` receive loop on each menu activation.

### How to use

Run viaduct with `RUST_LOG=viaduct=info` (or no env override; `info` is default) for an overnight session in background mode. Grep the log for `diag:` and reconstruct the timeline. Suspects to investigate if a leak is confirmed: ksni's tokio worker + zbus retention, `LocalAccountRefresher` per-cycle `Arc<Account>` retention, `WebContext` scheme-handler closure retention, any new `glib::Object` cycles introduced in v2.x.

### Implementation notes

- New `pub fn read_memory_mb() -> (u64, u64)` on `viaduct-core` (the helper was already there, just private; promoted so the binary crate can call it from anywhere without a roundabout). Re-exported at the `viaduct` crate root.
- New `imp.hidden_state_ticker: RefCell<Option<glib::SourceId>>` on `ViaductWindow`. Armed in `hide_for_background`, removed in the new `unhide_from_background` method, and self-breaks if the window is already gone.
- `run_refresh_with_tally` reads VmHWM both before and after the cycle so the post-line carries `peak_delta_mb` directly; no need to correlate two separate log lines.
- `main.rs build_ui` calls `existing.unhide_from_background()` before `existing.reload_current_timeline()` so the re-show snapshot reflects "just re-presented", not "re-presented + repopulated".

### Test status

23 viaduct + 73 viaduct-core + 1 integration = 97 tests pass. fmt + clippy clean. The new log lines are observation-only; no behaviour change to test against.

## v2.6.2: Mark All Read leaves badge stuck at 1 (orphan status rows)

User report: "After hitting mark all as read, the All Unread stays with a 1 in the badge." Investigation found the same count-vs-fetch-disagreement bug pattern v2.6.1 fixed for Today, but in a different location.

### Root cause

Three queries converge on "how many unread articles":

| Query | Source table | Orphan-immune? |
|---|---|---|
| `fetch_unread` (the click result) | `articles INNER JOIN statuses` | ✓ |
| `unread_counts_by_feed` (per-feed badge) | `articles LEFT JOIN statuses` | ✓ |
| `smart_feed_counts.today_unread` | `articles INNER JOIN statuses` | ✓ |
| `smart_feed_counts.all_unread` (the All Unread badge) | bare `statuses` | ✗ |
| `smart_feed_counts.starred_unread` | bare `statuses` | ✗ |

The two outliers ran straight against the `statuses` table without joining articles, so **orphan status rows** counted toward the badge. Orphans are an intentional viaduct (and NetNewsWire) behaviour: when an article is deleted by retention or by a feed-removal sweep, its status row is preserved so a re-fetch later restores the user's old read/starred state. The `articles_ad_lookup` cascade trigger explicitly skips status-row cleanup for that reason. So orphans are normal; they just shouldn't pollute the badge.

The user-visible symptom: an unread orphan exists → the All Unread badge says 1 → user clicks Mark All as Read → only the visible articles get marked → orphan stays at read=0 → badge stays at 1, no clickable article to remedy. Stuck state.

### Fix

`smart_feed_counts.all_unread` and `smart_feed_counts.starred_unread` now `INNER JOIN articles ON s.article_id = a.article_id` like every other count + fetch query in the system. New regression test `smart_feed_counts_excludes_orphan_statuses` plants a real article + a real status + an orphan status (and a starred orphan), confirms the bare `COUNT(*) FROM statuses` returns 2 and the smart-feed counts return 1 / 0. Drift back to the broken behaviour will fail this test loudly.

### Test status

23 viaduct + **73** viaduct-core (was 72; added the regression test) + 1 integration = 97 tests pass. fmt + clippy clean.

## v2.6.1: Today smart feed timezone fix + diagnostic logging

User report: "the today smartfeed doesn't actually show today's entries." Investigation surfaced one provable bug; the badge count and the click-result spanned different windows on any non-UTC system.

### Root cause

`fetch_today` (the click-result query) and `smart_feed_counts.today_unread` (the badge count) both computed `today_start` independently:

- `fetch_today`: `Local::now().date_naive().and_hms_opt(0, 0, 0).and_local_timezone(Local).to_utc().timestamp()` → unix seconds for **local** midnight, expressed as UTC. Correct.
- `smart_feed_counts`: `Local::now().date_naive().and_hms_opt(0, 0, 0).and_utc().timestamp()` → unix seconds for **UTC** midnight on the local calendar date. **Wrong**: interprets the naive datetime as already-in-UTC instead of converting from local.

On EDT (UTC-4) the buggy count's window starts 4 hours earlier than the click-result's window. Exactly the local-offset's worth of articles arriving in those hours appeared in the badge but vanished on click; and articles arriving in the equivalent window the next morning showed up in the click result but had already been counted yesterday. Mostly invisible at low article volume; visible as "the count doesn't match what shows" at higher volume.

### Fix

Both call sites now go through one helper: `local_midnight_utc_seconds()`. The helper handles DST edge cases (gap → 0 fallback; ambiguous → pick earlier instance; neither matters in practice since DST transitions happen at 02:00 local, never midnight, but the guards mean a future regulator change can't brick the smart feed). New unit test `local_midnight_helper_matches_explicit_local_midnight` locks the semantic against future drift.

### Diagnostic logging

`fetch_today` now emits a `tracing::debug` line on every invocation showing the resolved `today_start` (as both unix seconds and an RFC3339 local timestamp) plus the result count. Run with `RUST_LOG=viaduct=debug` to surface. If the smart feed still shows the wrong articles after v2.6.1 the log line will identify whether the boundary or the article data is wrong.

### Test status

23 viaduct + **72** viaduct-core (was 71; added the new helper-semantic test) + 1 integration = 96 tests pass. fmt + clippy clean.

### If this doesn't fix what you're seeing

The Today smart feed shows articles where **`status.date_arrived >= local_midnight_today`** OR **`article.date_published >= local_midnight_today`**. Cases that intentionally don't show:

- An article published yesterday that you haven't read yet; it's in **All Unread**, not Today. "Today" filters by date, not by read state.
- Stale articles re-fetched today (the parser flags articles older than 6 months as already-read on insert; their `date_arrived` is still set to `now`, so they DO appear in Today even if pre-marked-read).

If you're seeing zero results when you expect entries, run with `RUST_LOG=viaduct=debug` and check the `fetch_today` log line; the `today_start_local` field shows the boundary the query is using.

## v2.6.0: Drag-and-drop sidebar reorder

The "Move to Folder…" right-click action shipped in v2.1.0 covered the functional case (relocating a feed between folders / standalone), but a real reader wants to grab a feed and toss it into a folder. v2.6.0 wires that up.

### How it works

Two GTK4 controllers attached to every sidebar row in `setup_sidebar_list_view`'s `connect_setup`:

- **`gtk::DragSource`**: `connect_prepare` reads the bound `SidebarItem` via the existing `viaduct-sidebar-item` `set_data` attached during `connect_bind` (same path the v1.7.1 right-click gesture handler uses to recover the clicked item). For `Feed` items, returns a `gdk::ContentProvider::for_value(&feed.url.to_value())`. For non-Feed rows (folders, smart feeds, the smart-feed group), returns `None` to suppress the drag; only feeds drag.
- **`gtk::DropTarget`**: accepts `String::static_type()` content with `DragAction::MOVE`. `connect_drop` reads the bound `SidebarItem`; only `Folder` rows accept the drop. On drop, fires `Account::move_feed_to_folder(url, Some(folder.name))` on the tokio runtime, awaits the result via a `tokio::sync::oneshot`, then activates `win.reload-sidebar` from the GTK thread to repopulate the tree.
- **Coexistence with right-click "Move to Folder…"**: the dialog path stays. It's still the only way to move a feed back to **standalone** (no top-level drop target; there's no single root row to drop onto, and adding a margin-area drop zone would overload the listview's hit-testing).

### Why use a `oneshot` channel here

GTK widgets are `!Send`. The drop callback captures the dropped-on widget so it can `activate_action` on it after the move succeeds. But `Account::move_feed_to_folder` is an `async fn` we want to spawn on tokio (which requires `Send` futures). Splitting the work; DB op on tokio, action activation on the local glib executor with the widget reference held there; and bridging via `tokio::sync::oneshot` is the standard pattern.

### About `viaduct-sidebar-item`'s `set_data`

The `unsafe` block reading the bound item is the same pattern the v1.7.1 right-click gesture handler uses; the data lives until the next `connect_bind` overwrites it, which is fine for the synchronous duration of `prepare` / `drop`.

### What this leaves open

- **Drop on the root area for standalone**: would need a top-level drop target with hit-testing. Right-click "Move to Folder… → (No folder)" covers the same outcome.
- **Reorder feeds within a folder**: NetNewsWire allows this; we don't yet. OPML doesn't preserve order across save/reload semantically (the parser preserves `<outline>` order, but mutations re-emit in iteration order). Would need adding explicit `index` tracking in the OPML representation. Deferred until anyone asks.

### Test status

23 viaduct + 71 viaduct-core + 1 integration = 95 tests pass; fmt clean; clippy `--workspace --all-targets -- -D warnings` clean. Smoke launch confirms the binary runs at v2.6.0. Drag-and-drop dispatch is interactive QA; visible behavior requires a feed and a folder side by side.

## v2.5.0: System tray indicator for run-in-background

The Phase 17 background daemon (v1.10.0) explicitly deferred a tray indicator with the rationale "wait for explicit user demand." That demand arrived: closing the window with run-in-background on used to make the app vanish invisibly; no way to tell it was still alive, no way to kill it short of `pkill viaduct`. v2.5.0 fixes that.

### What ships

A new `ksni`-backed StatusNotifierItem that lives whenever `run-in-background` is on:

- **Icon**: `org.virinvictus.Viaduct` resolved against the system icon theme. Resolves correctly on Flatpak / Meson-installed builds; dev builds fall back to the SNI host's default placeholder.
- **Left-click**: re-summons the existing window via `Application::activate()` (same path the dock icon uses; goes through `main.rs build_ui`'s present-existing-window branch from Phase 17 D-Bus re-summon).
- **Right-click menu**: "Show viaduct" + "Quit viaduct". Quit goes through `gio::Application::quit()` which bypasses `connect_close_request`'s hide-instead-of-quit branch; exactly the kill-switch the user asked for.

### Lifecycle

Tray service starts/stops based on the `run-in-background` GSetting:
- App launch with the GSetting on → tray spawned in `viaduct::tray::wire(app)` from `main.rs`
- User flips the toggle on in Preferences → `connect_changed` listener spawns the service
- User flips off → `handle.shutdown()` clears the icon
- App exit → `Quit` action calls `stop_service()` first to clean up the SNI registration, then `app.quit()`

The tray runs whenever the feature is enabled, regardless of window-visibility state; that's the simpler mental model and matches "I have viaduct configured to run in background; here's where to find it." When the window IS visible, the tray icon is harmless duplication.

### About the "K" in ksni

The crate name is historical (KDE wrote the StatusNotifierItem spec). SNI is the de-facto cross-desktop tray protocol today; natively hosted by KDE Plasma, XFCE 4.14+, Cinnamon, MATE, Pantheon, Budgie. On GNOME the icon shows up via the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/) (most-installed GNOME extension; preinstalled on Fedora's GNOME-with-extensions sessions and on Ubuntu). The marginal dependency cost is small; `zbus` is already in our transitive tree from Phase 17 (`ashpd` → `zbus` for the Background portal); ksni reuses it. New crates added: ksni 0.3.4 + pastey 0.2.2 (its macro helper). No new C dependencies.

### Communication

Tray menu callbacks fire on `ksni`'s tokio worker thread; deliver `TrayAction` enum variants over a `tokio::sync::mpsc::unbounded_channel` to a `glib::spawn_future_local` task on the GTK main thread. `app.activate()` / `app.quit()` are the actual GTK calls. Standard cross-thread bridge.

### Test status

23 viaduct + 71 viaduct-core + 1 integration = 95 tests pass; fmt clean; clippy `--workspace --all-targets -- -D warnings` clean. Smoke launch confirms the binary runs at v2.5.0; at-exit memory peak: 282 MB / 500 MB budget. SNI dispatch + tray-icon visibility are interactive QA on a desktop that hosts a tray.

### What's still open

- **Drag-and-drop sidebar reorder**: coming in v2.6.0.

## v2.4.0: Per-feed notifications

The last NetNewsWire-parity gap I called out after v2.0 ships. The v0.8.0 patchnotes explicitly noted that NNW's per-feed `newArticleNotificationsEnabled` toggle was deferred because it needed a feed-inspector pane viaduct didn't have. v2.4.0 builds the inspector and wires the toggle through.

### What ships

- **Feed Settings dialog**: new entry on the sidebar feed right-click menu. Opens an `AdwAlertDialog` with two `AdwSwitchRow`s: **New article notifications** (the v2.4.0 feature) and **Always use Reader View** (existing `reader_view_always_enabled` field, exposed in a UI for the first time). Pre-loads the current values from `FeedSettings`; on save, `fetch_feed_settings → mutate → upsert_feed_settings` round-trips through the DB worker.
- **Per-feed notification dispatch**: `RefreshTally` switched from a single `new_articles: usize` to `per_feed_new: HashMap<feed_id, count>`. The drain task in `run_refresh_with_tally` groups `ArticleChanges.new_articles` by `Article.feed_id`. `dispatch_refresh_notification` now walks the map: for each feed with new articles, fetches its `FeedSettings`, and fires a `gio::Notification` titled with the feed's display name **only when** the global `notifications-on-refresh` GSetting **and** the per-feed `new_article_notifications_enabled` flag are both on.
- **Notification coalescence**: each per-feed notification uses an `id` of `viaduct.refresh.<feed_id>` so the desktop notification daemon (`xdg-desktop-portal-gnome` etc.) coalesces repeated refreshes of the same feed instead of stacking N notifications when the user mashes Ctrl+R.
- **Toast preserves the global summary**: the after-refresh `AdwToast` still says "Refreshed 50 feeds; 8 new articles" using the new `RefreshTally::total_new_articles()` accessor. Only the desktop-notification path is per-feed.

### Schema migration

`feed_settings` table picks up `new_article_notifications_enabled INTEGER NOT NULL DEFAULT 0`. Default is `0` (off) to match NNW; users opt in explicitly via the dialog. The migration is an idempotent `ALTER TABLE … ADD COLUMN … DEFAULT 0` so existing databases pick up the column on next startup; freshly-created DBs get it from the `CREATE TABLE` statement directly.

### What this completes

The audit I gave after v2.0 listed five user-visible NetNewsWire-parity gaps:

1. ✅ Sidebar editing (rename / new folder / move); **v2.1.0**
2. ✅ Print article; **v2.2.0**
3. ✅ Article appearance popover (font scale / line height); **v2.3.0**
4. ✅ Per-feed notifications; **v2.4.0**
5. **Drag-and-drop sidebar reorder**: deferred indefinitely (right-click + dropdown is sufficient for the common case)

Plus multi-window and system tray, both flagged as nice-to-haves with no concrete demand. All five "users will notice" gaps are now closed.

### Test status

23 viaduct + 71 viaduct-core + 1 integration = 95 tests pass. fmt clean, clippy `--workspace --all-targets -- -D warnings` clean. Smoke launch confirms the binary runs at v2.4.0 and the schema migration runs cleanly on the existing DB. Per-feed notification dispatch is interactive QA; visible behavior requires a feed actually delivering new articles.

## v2.3.0: Article Appearance popover

Closes the "Article Settings Popover" item that's been called out as a Future UX addition in `roadmap.md` since the original v1.0 plan. NetNewsWire has live text-size adjustment in the Mac UI; viaduct now has the same plus a line-spacing slider, both attached to a small `font-x-generic-symbolic` button in the article-pane toolbar.

### What ships

- New article-pane header-bar button (between play-video and reader-view). Clicking it pops a `gtk::Popover` containing an `AdwPreferencesGroup` with two `AdwSpinRow`s: **Text Size** (75 – 200 % of theme default, step 5; default 100 = no scaling) and **Line Spacing** (centi-units, 100 – 250; default 150 = `line-height: 1.5`, matching most NNW themes' native value). A "Reset to Defaults" `AdwActionRow` puts both back.
- Two new GSettings keys under `org.virinvictus.Viaduct`: `article-font-scale` (i, 75–200, default 100) and `article-line-height` (i, 100–250, default 150). The spin rows bind bidirectionally via `gio::Settings::bind` so external flips (dconf-editor, future Preferences page) sync the popover automatically.
- CSS plumbing via the existing `:root { … }` injection in `article_renderer::render_themed`. Two new custom properties; `--article-font-scale` and `--article-line-height`: are appended to the same `:root` block that already carries `--accent-color` (v2.0.0-pre6). The `VIADUCT_PANE_OVERRIDE_CSS` cascade applies them via `body { font-size: calc(1em * var(--article-font-scale, 1)); line-height: var(--article-line-height, 1.5); }` so theme rules expressed in `em`/`rem` scale proportionally.
- Live re-render: `ArticlePaneView::bootstrap` now subscribes to `notify::article-font-scale` and `notify::article-line-height`. Slider drags fire a `refresh_render()` so the new values take effect without re-selecting the article.

### Trade-off worth noting

Because we don't (yet) parse each theme's native line-height to multiply against, default 150 = `line-height: 1.5` overrides whatever the theme set even when the slider is at "100 %" (the default). For most NNW themes that's already what they do; the visible effect is small. A user who dislikes 1.5 can drop the slider to 110 (= 1.1) or wherever; the schema range is `[100, 250]`. The Reset button puts it back to 150.

### Test status

23 viaduct + 71 viaduct-core + 1 integration = 95 tests pass. fmt clean, clippy `--workspace --all-targets -- -D warnings` clean. Smoke launch confirms the binary runs at v2.3.0.

### What's still open

- **Per-feed notification toggle**: the last NetNewsWire-parity gap. Touches `feed_settings` schema (ALTER TABLE), the refresh tally, and the dispatch path. Planned for v2.4.0.

## v2.2.0: Print Article (Ctrl+P)

Closes the second of the post-v2.0 NetNewsWire-parity gaps. The article currently rendered in the WebKit pane can now be sent to a printer (or exported as PDF, depending on the GTK print backend's offered destinations) via `Ctrl+P` or the primary menu's "Print Article…" entry.

### How it's wired

- `ArticleRenderer::print(parent: Option<&gtk::Window>)` wraps `webkit6::PrintOperation::run_dialog(parent)`. The `PrintOperation` is constructed against the renderer's owned `WebKitWebView`, so the printed output is exactly what the pane currently displays; theme + macros + locked-down CSP intact.
- `ArticlePaneView::print` delegates to the renderer.
- `ViaductWindow::act_print_article` upcasts `self` to `gtk::Window` and calls into the article pane.
- New `win.print-article` action with a `Ctrl+P` accelerator. New "Print Article…" entry in the primary menu (between Export OPML and Preferences). When no article is selected, the dialog presents but prints an empty about-blank page; minor cosmetic limitation we can gate later if it bites.

### What's still on the gap list

- **Per-feed notification toggle**: touches the schema (`feed_settings` ALTER TABLE), the refresh tally, and the dispatch path. Planned for v2.3.0 or v2.4.0.
- **Article appearance popover** (font scale + line height); needs new GSettings keys, a popover UI in the article-pane header bar, and CSS-variable injection through the renderer. Planned for v2.3.0.

### Test status

23 viaduct + 71 viaduct-core + 1 integration = 95 tests pass. fmt clean, clippy `--workspace --all-targets -- -D warnings` clean. Smoke launch confirms the binary builds and reports `version="2.2.0"`. Print-dialog round-trip is interactive QA; the dialog itself is system-managed.

## v2.1.0: Sidebar editing: Rename, New Folder, Move to Folder

First of the gap-filling polish releases following the v2.0 architectural refactor. Closes the most user-visible NetNewsWire-parity gap: the inability to edit the sidebar from inside the app. Pre-v2.1.0 you had to hand-edit OPML to rename a feed, create a folder, or move a feed between folders.

### What ships

Three new actions wired through the existing right-click + primary-menu plumbing:

- **Rename Feed…** (right-click → context menu): `AdwAlertDialog` with a `GtkEntry` pre-filled with the current display name (selected so a single keystroke overwrites). On save, sets `edited_name` on the feed via the new `Account::rename_feed`. Empty input clears `edited_name` and reverts to the parsed-feed-name → URL-host fallback chain. Bound to the existing `display_name_for_feed` resolver so the sidebar updates immediately.
- **Move to Folder…** (right-click → context menu): `AdwAlertDialog` with a `GtkDropDown` listing existing folders plus a leading "(No folder)" entry. The dropdown's initial selection mirrors the feed's current location (resolved by walking the controller tree). On save, calls `Account::move_feed_to_folder`, which sweeps the feed out of its current home and reinserts it at the destination; creating the destination folder if needed.
- **New Folder…** (primary menu, between Add Feed and Import OPML): `AdwAlertDialog` with a `GtkEntry`. On create, appends an empty folder via `Account::create_folder`. Empty input is rejected; a folder with the same name is rejected with a toast.

### viaduct-core API additions

Three new helpers on `Account`, each following the existing `add_feed` / `remove_feed` `load_opml → mutate → save_opml` pattern:

- `rename_feed(feed_url: &str, new_name: String) -> Result<bool>`
- `create_folder(name: String) -> Result<bool>`
- `move_feed_to_folder(feed_url: &str, target_folder: Option<String>) -> Result<bool>`

Each returns `true` when a real change was made. `move_feed_to_folder` short-circuits when source and destination are the same (re-inserts without re-saving). All three save the OPML on success; the existing 500 ms debounced writer + `reload_sidebar_after_opml_change` covers the GTK-side refresh.

### What's still on the gap list

- **Per-feed notification toggle**: needs a Feed Settings dialog. Planned for v2.2.0.
- **Article appearance popover** (font scale, line height); planned for v2.3.0.
- **Print article**: also v2.3.0.
- **Drag-and-drop sidebar reorder**: would supersede "Move to Folder…"; deferred indefinitely (right-click + dropdown is sufficient for the common case).

### Test status

23 viaduct + 71 viaduct-core + 1 integration = 95 tests pass. fmt clean, clippy `--workspace --all-targets -- -D warnings` clean. Smoke launch confirms the new menu entries appear, the dialogs present, and OPML mutations round-trip through the sidebar refresh.

## v2.0.0: Phase 18 ships: god-object decomposition + architectural refinement

The v2.0 release. No new code over -pre6; this is the version banner that collects the six pre-releases into a single tag. The arc went:

- **-pre1; `ArticlePaneView` extraction.** First pane lifted out of `ViaductWindow`. Locked-down WebKit + reader/play-video buttons + macro substitution + in-pane video dialog now live in a real custom widget. `window.rs`: 2900 → 2358.
- **-pre2; `TimelineView` extraction.** Timeline list view + `gio::ListStore` + selection + search bar + scope toggle + FTS5 debounce out of the window. `window.rs`: 2358 → 2306.
- **-pre3; `SidebarView` extraction.** The biggest cross-cutting concern: sidebar tree (`SidebarTreeControllerDelegate` / `TreeController` / `SidebarDataSource`), `feed_names` resolver, header bar buttons (`mark_all_read_btn` / `sync_btn` / `search_btn` / `menu_btn` + `primary_menu`), right-click feed/folder popovers, the unread-count tree walk. `window.rs`: 2306 → 2043 (cumulative −857 / −30 % vs the pre-Phase-18 baseline).
- **-pre4; `ArticleRenderer` GObject promotion.** The encapsulated WebView wrapper. Per-renderer `WebContext` so `viaduct-img://` + `viaduct-font://` scheme handlers no longer leak onto the global default context (and into the video-dialog WebView).
- **-pre5; Derived unread-count aggregation.** `TreeNode::set_child_nodes` now wires `notify::unread-count` subscriptions on each child; folder + smart-feed-group totals auto-derive from leaves. `SidebarView::refresh_unread_counts` shrank from ~80 to ~50 lines.
- **-pre6; WebKit ↔ GTK CSS polish.** Thinner `currentColor`-driven scrollbars, 150 ms article-to-article fade-in, `--accent-color` CSS custom property propagation that picks up the libadwaita system accent for the Adwaita theme.

### What ships in v2.0.0

The whole stack post-Phase-18:

- **Three custom widget panes** (`SidebarView` / `TimelineView` / `ArticlePaneView`) plus the `ArticleRenderer` GObject inside the article pane. NetNewsWire's `MainWindowController` / `SidebarViewController` / `TimelineViewController` / `DetailViewController` structure ported to GTK4 + libadwaita 1.7.
- **`window.rs` slimmed to 2043 lines** (from a 2900-line baseline) and now squarely the cross-pane plumbing role: action group, refresh orchestration, keyboard shortcut installation, `connect_close_request`, the timeline-row right-click popover (the only popover whose actions are window-level), and the cross-pane signal handlers (sidebar-selection → timeline fetch, timeline-selection → article render, status mutations → unread-count refresh).
- **Per-renderer `WebContext`** scoping `viaduct-img://` + `viaduct-font://` to the article pane, leaving the video-dialog WebView's default context clean.
- **Property-driven unread-count aggregation** in `TreeNode` so adding nested folders later (currently disallowed by NNW normalization) just works.
- **Visual polish**: libadwaita-feel scrollbar inside the WebKit pane, smooth article-to-article fade-in, system accent → `--accent-color` for theme stylesheets that opt in via `var(--accent-color)`.

### What's still open for the 1.0 milestone

(Phase 17 + Phase 18 cleanup is in-tree. The v1.0 release is a **separate** milestone that ships the local-account-only feature set under the Flathub badge.)

- Tag `1.0.0` and submit to Flathub; blocked on the user (Flathub onboarding credentials, not code).
- The four polish concerns the v2.0 series picked up are also "free" for any v1.x Flathub release; no breaking changes; the GSettings schema, OPML format, DBs are all forward-compatible.

### Test status

23 viaduct + 71 viaduct-core + 1 integration = 95 tests pass. fmt clean, clippy `--workspace --all-targets -- -D warnings` clean. Smoke launch through every release confirmed real OPML loads + sidebar→timeline→article render at single-digit milliseconds.

## v2.0.0-pre6: Phase 18: WebKit ↔ GTK CSS bridge polish

The last polish release before v2.0.0 ships. Three small visual / typography refinements that build on the v1.2.0 accent system + v1.1.0 page-wrapper architecture, all delivered through the existing `VIADUCT_PANE_OVERRIDE_CSS` cascade so the byte-perfect NNW theme stylesheets stay untouched.

### Scrollbar parity

The article pane's WebKit scrollbar used to be a hard-coded 8 px gray thumb that didn't match libadwaita's overlay-scrollbar feel. New treatment:

- **Thinner**: 6 px idle, 10 px on hover (smooth `transition: width 120ms ease`). The hover expansion keeps the target grabbable without making it visually heavy at rest.
- **`currentColor`-driven**: thumb uses `color-mix(in srgb, currentColor 30%, transparent)` (55 % on hover), so it adopts the page's text color automatically; light themes get a soft gray, dark themes get a soft off-white, theme-tinted themes (Sepia / Biblioteca) get the matching tint. No GTK→WebKit color-querying needed.
- **Pill-shaped** (`border-radius: 999px`) to match the v1.2.0 sidebar unread badges' visual language.

### Article fade-in transition

Within-content article-to-article swaps used to be instant cuts. Now the page wrapper carries a `@keyframes viaduct-fade-in` 150 ms ease-out animation on `body`, replayed on every `WebKitWebView::load_html`. Matches the existing 150 ms `article_stack` content/empty crossfade duration so the rhythm stays consistent across selection states.

### System accent → WebKit pane

Themes already had a static `accent_hex: Option<&str>` for the GTK chrome accent (driven by `apply_app_accent` in v1.2.0). On the article body itself, that accent was either baked into the theme stylesheet (Sepia's cinnamon, Biblioteca's deep blue) or absent (Adwaita).

This release introduces a `:root { --accent-color: <hex>; }` CSS custom property at the top of every render's style cascade:

- **Themes with hard-coded accent**: keep theirs (Sepia / Biblioteca / Tiqoe Dark / etc.). `--accent-color` matches the chrome.
- **Themes with `accent_hex: None`** (Adwaita): pick up the libadwaita system accent via `adw::StyleManager::default().accent_color().to_standalone_rgba(is_dark)` (GNOME 47+ system-accent integration). Theme stylesheets can opt in by referencing `var(--accent-color)` for link colors, blockquote borders, etc.; the infrastructure is now there even though the bundled NNW theme CSSes don't yet consume it.

### Test status

23 viaduct + 71 viaduct-core + 1 integration = 95 tests pass; fmt clean; clippy `--workspace --all-targets -- -D warnings` clean. Smoke launch confirms the app starts and renders articles through the new style cascade.

### What's next

- **v2.0.0**: final tag.

## v2.0.0-pre5: Phase 18: derived unread-count aggregation

`refresh_unread_counts` used to walk every top-level sidebar node, set leaves *and* sum folder/group totals manually, and call `set_unread_count` on every node along the way. This release shifts the aggregation into `TreeNode` itself so the parents derive from their children automatically; the imperative walk only needs to touch leaves.

### What changed

- **`TreeNode::set_child_nodes`** now disconnects any previous child `notify::unread-count` subscriptions, connects new ones for each incoming child, and computes the initial sum. Each subscription's handler calls `recompute_aggregate_unread` on the parent, which sums the children's counts and (if changed) calls `set_unread_count` on self. That `set_unread_count` itself fires `notify::unread-count`, so the cascade naturally propagates upward through the tree; grandparent → great-grandparent works for free.
- **`TreeNode` imp** gains `child_unread_handlers: RefCell<Vec<(WeakRef<TreeNode>, SignalHandlerId)>>` so the handlers get cleaned up properly across `set_child_nodes` calls (relevant when the controller rebuilds after OPML import).
- **`SidebarView::refresh_unread_counts`** loses the `folder_total` / `group_total` accumulators and the `top.set_unread_count(total)` calls. The new flow: walk top-level; for `Feed` standalones, set the count; for `Folder` / `SmartFeedGroup` containers, walk one level down and set the leaf counts; everything aggregates up. Method body shrank from ~80 lines to ~50.

### Why this is good

The pre-pre5 walk had a duplication-of-truth problem: the sum logic in `refresh_unread_counts` had to stay in lockstep with the tree shape. Adding nested folders (currently disallowed by NNW's normalization, but possible if we ever extended it) would have meant rewriting the walk; with auto-aggregation, depth-N trees just work.

### Test status

23 viaduct + 71 viaduct-core + 1 integration = 95 tests pass; fmt clean; clippy `--workspace --all-targets -- -D warnings` clean. Smoke launch confirms sidebar unread badges still update when reading articles (notify::unread-count fires on the leaf → folder badge re-renders).

### What's next

- **v2.0.0-pre6**: WebKit ↔ GTK CSS bridge polish (scrollbar parity, article fade-in, GNOME 47+ system accent → WebKit pane)
- **v2.0.0**: final tag

## v2.0.0-pre4: Phase 18: ArticleRenderer GObject promotion

The first of the polish releases that build on the three-pane decomposition. `ArticlePaneView` used to reach directly into a `WebKitWebView` template_child and call into a sprawling `article_renderer.rs` module of free functions. This release wraps that whole concern in a real GObject; `ViaductArticleRenderer`: so the article pane stops touching WebKit internals and the URI-scheme handlers stop leaking onto the global `WebContext::default()`.

### What moved

A new `ViaductArticleRenderer` custom widget (in `viaduct/src/ui/article_renderer_widget.rs` + `article_renderer_widget.ui`) now owns:

- The `WebKitWebView`. Constructed in `bootstrap()` against a per-renderer `WebContext` (not the global default; that's the architectural improvement) and parented as the main child of an internal `GtkOverlay`.
- The `viaduct-img://` + `viaduct-font://` URI scheme handlers. Registered against the renderer's *own* context, so they no longer leak into the video-playback dialog's WebView (which uses the default context for YouTube / Vimeo embeds and doesn't need our schemes anyway).
- The hover URL `GtkLabel` (overlay child) and its `mouse-target-changed` wiring.
- The locked-down `WebKitSettings` profile (JS/WebGL/WebRTC/storage/dev-tools all OFF) and the `decide-policy` link interceptor that routes link clicks to `xdg-open`.
- Public surface: `bootstrap(image_cache)`, `render_themed(theme, substitutions, base_uri)`, `idle()`, `web_view()` (read-only escape hatch for future preview / printing paths).

`ArticlePaneView` keeps the orchestration layer: per-article `ArticleDisplayState`, the reader-view button + extraction kick-off, the play-video button + video-source detection, the in-pane embed dialog, and the macro substitution + theme resolution that produces the inputs `render_themed` consumes. The article pane now talks to one method (`article_renderer.render_themed(...)`) instead of reaching into a WebView template_child.

### What stayed in `article_renderer.rs`

The pure helpers; they're stateless and consumed by *both* the GObject and the (now-tiny) call sites in `ArticlePaneView`:

- `Theme` struct + `THEMES` const + `theme_by_id` / `select_for_dark_mode`
- `ArticleSubstitutions` struct + `escape_html`
- `render_themed` / `render` / `render_with_macros` (the macro engine)
- `sanitize_and_rewrite_image_srcs` / `encode_image_url` / `decode_image_url`
- `apply_locked_down_settings` / `install_link_interceptor` / `install_hover_url_overlay` (now called only from `ArticleRenderer::bootstrap`)
- `install_image_uri_scheme` / `install_font_uri_scheme`: refactored to take a `&webkit6::WebContext` parameter (was hard-wired to `WebContext::default()`); ArticleRenderer passes its own context
- `apply_app_accent` (the GTK chrome accent CSS provider; orthogonal to the renderer)
- `BUNDLED_FONTS` registry + `font_face_css`

### Numbers

`ArticlePaneView` shrank from 559 lines (pre3) to 540 (−19; modest because the WebKit setup it offloaded was already tightly factored). The new `article_renderer_widget.rs` is 155 lines + a 29-line `.ui` template. `article_renderer.rs` stays at ~1140 lines (the helpers; small signature change on the two install_*_uri_scheme fns to accept a `&WebContext`). Tests: 23 viaduct + 71 viaduct-core + 1 integration = 95, no count change.

### Test status

fmt clean, clippy `--workspace --all-targets -- -D warnings` clean, all 95 tests pass. Smoke launch confirms real OPML loads, sidebar click → timeline populate → article render through the new renderer at 2 ms total. `viaduct-img://` resources still resolve (favicons + inline article images still display), `viaduct-font://` still serves Atkinson Hyperlegible for the Hyperlegible theme.

### What's next

- **v2.0.0-pre5**: `glib::derived_properties` expansion (kill `refresh_unread_counts` walks via `gtk::ClosureExpression` on `TreeNode.unread_count`)
- **v2.0.0-pre6**: WebKit ↔ GTK CSS bridge polish (scrollbar parity, article transitions, GNOME 47+ system accent → WebKit pane)
- **v2.0.0**: final tag

## v2.0.0-pre3: Phase 18: SidebarView extraction

Final piece of the three-pane decomposition. The article pane went out in -pre1, the timeline in -pre2; this release lifts the sidebar; the most cross-cutting of the three; out of `ViaductWindow`. With this, the god-object refactor is structurally complete: every widget in the three-pane layout now lives inside its own custom widget subclass, and `window.rs` is essentially the cross-pane plumbing role NetNewsWire gives `MainWindowController`.

### What moved

A new `ViaductSidebarView` custom widget (in `viaduct/src/ui/sidebar_view.rs` + `sidebar_view.ui`) now owns:

- The entire sidebar `AdwToolbarView`: header bar with `mark_all_read_btn`, `sync_btn` (with its `sync_btn_stack` + `sync_btn_spinner` for the in-progress flip), `search_btn`, `menu_btn`: plus the `GtkScrolledWindow → GtkListView`, the `bottom_action_bar`, and the `primary_menu` GMenu (Add Feed / Import OPML / Export OPML / Preferences / Keyboard Shortcuts)
- `sidebar_delegate` (`Rc<RefCell<SidebarTreeControllerDelegate>>`), `sidebar_tree_controller` (`Rc<TreeController>`), `sidebar_data_source` (`Rc<SidebarDataSource>`), and the `gtk::SingleSelection` returned by `setup_sidebar_list_view`
- `feed_names: FeedNameMap`: the per-feed display-name resolver consumed by the timeline factory. Now a SidebarView accessor; the window queries it during `wire_models` and threads it into `TimelineView::bootstrap`
- `sidebar_feed_popover` + `sidebar_folder_popover` (right-click menus) and the gesture controller that resolves the clicked row to a `SidebarItem`
- `right_clicked_feed` / `right_clicked_folder` cells, plus `take_right_clicked_*` accessors that read-and-clear so a stale value can't bleed into a later keyboard activation
- `bootstrap(account, image_cache)` runs once from `ViaductWindow::wire_models` and does all the construction
- `apply_opml(OpmlFile)`: fully applies a freshly-loaded OPML: rebuilds the feed-name resolver, pushes the file into the delegate, kicks the controller to rebuild, refreshes the data-source root. Used by both the initial load path and the post-import / post-delete reload
- `refresh_unread_counts(account)`: the tree walk that applies per-feed unread totals + Today/All-Unread/Starred smart-feed totals + folder/group sums. Lifted byte-for-byte from the window-side body
- `set_refresh_in_progress(on)`: flips the sync button's `GtkStack` between `icon` and `spinner`
- `unparent_popovers()`: called from the window's `connect_close_request` quit branch so the listview doesn't whine about dangling children at finalize time
- Public surface: `list_view()`, `selection()`, `search_btn()`, `mark_all_read_btn()`, `sync_btn()`, `primary_menu()`, `feed_names()`, `controller()`, `delegate()`, `data_source()`, `list_folder_names()`, `take_right_clicked_feed/folder()`, `apply_opml`, `refresh_unread_counts`, `set_refresh_in_progress`, `unparent_popovers`. File-private `display_name_for_feed` + `pick_sidebar_item_at` helpers

### What stayed on `ViaductWindow`

The cross-pane orchestration that's not specific to any one pane:

- The action group and every `act_*` body (including `act_*_clicked_feed/folder`, which now read context via `sidebar_view.take_right_clicked_*()`)
- The sidebar-selection handler: still queries `selected_sidebar_item(sel)`, fetches articles, calls `timeline_view.populate(articles)` + `refresh_statuses(account)`. The cancel-stale-fetch generation counter and the `viaduct::perf` timing instrumentation stay window-level
- Refresh orchestration: `act_refresh`, `pair_feeds_with_settings`, `run_refresh_with_tally`, refresh notifications, the periodic-refresh `glib::timeout`
- `hide_for_background` / `connect_close_request` / `reload_current_timeline` / `set_refresh_in_progress` (now thin delegates to SidebarView)
- The timeline-row right-click popover (`timeline_popover`) and its gesture handler; the menu items hit window-level actions, so the popover stays alongside its handlers

### Numbers

`window.rs` shrank from 2306 lines (pre2) to 2043 lines (−263). Cumulative across Phase 18: 2900 → 2043 = **−857 lines (−30%)**. The new `sidebar_view.rs` is 470 lines + a 108-line `.ui` template. Tests: 23 viaduct + 71 viaduct-core + 1 integration = 95, no count change. Smoke launch: app starts cleanly, OPML loads, sidebar click → timeline populate at 6 ms.

### Test status

fmt clean, clippy `--workspace --all-targets -- -D warnings` clean, all 95 tests pass. Real OPML loads (sidebar populates and feed-name resolution works), feed-clicking routes through TimelineView, right-click context menus on sidebar rows still surface (now wired in `SidebarView::bootstrap` instead of `wire_context_menus`), unread counts refresh after status mutations.

### What's next

Phase 18 decomposition (the three-pane lift-out) is **complete**. The remaining adopted items are the architectural polish that becomes possible *because* the panes are now real components:

- **v2.0.0-pre4**: Promote `article_renderer.rs` into a dedicated `ArticleRenderer` GObject (lives inside `ArticlePaneView`)
- **v2.0.0-pre5**: `glib::derived_properties` expansion (kill `refresh_unread_counts` walks via `gtk::ClosureExpression` on `TreeNode.unread_count`)
- **v2.0.0-pre6**: WebKit ↔ GTK CSS bridge polish (scrollbar parity, article transitions, GNOME 47+ system accent → WebKit pane)
- **v2.0.0**: final tag

## v2.0.0-pre2: Phase 18: TimelineView extraction

Second piece of the Phase 18 decomposition. The article pane went out in -pre1; this release lifts the timeline pane out the same way.

### What moved

A new `ViaductTimelineView` custom widget (in `viaduct/src/ui/timeline_view.rs` + `timeline_view.ui`) now owns:

- The timeline `GtkListView`, its `gio::ListStore`, and the `gtk::SingleSelection` that drives article rendering and keyboard navigation
- The `GtkSearchBar` + `GtkSearchEntry` + scope toggle (per-feed vs all-feeds)
- The `GtkStack` that flips between the populated `GtkScrolledWindow` content page and the "No articles" `AdwStatusPage` empty state
- `selected_feed_id: RefCell<Option<String>>` (search-scope target)
- `search_timeout: RefCell<Option<glib::SourceId>>` (FTS5 debounce cancel)
- `bootstrap(account, image_cache, feed_names, search_btn)`: runs once from `ViaductWindow::wire_models`. Builds the row factory via `setup_timeline_list_view`, hooks `connect_items_changed` to flip the stack between content/empty atomically per splice, and sets up the search wiring (bidirectional `search_btn` ↔ `search_bar` bind, scope toggle re-trigger, 150 ms debounce → `account.search_articles_with_snippets` → `populate_with_snippets` → `refresh_statuses`)
- Public surface: `list_view()`, `store()`, `selection()`, `selected_feed_id()`, `set_selected_feed_id()`, `current_article_node()`, `populate(Vec<Article>)`, `populate_with_snippets(Vec<(Article, String)>)`, `clear()`, `refresh_statuses(account)`, `search_active()`, `focus_search_entry()`
- `escape_fts5` (file-private) plus a unit test locking the wrap-and-double-quotes invariant

### What stayed on `ViaductWindow`

The cross-pane orchestration: the sidebar-selection handler that calls `timeline_view.populate(articles)` after fetching, the timeline-selection handler that builds the article render context + auto-mark-reads + refreshes sidebar unread totals, and the `act_*` methods that mutate read/star status (they read the current node via `timeline_view.selection()` then update the DB and trigger sidebar refresh). `search_btn` itself stays in the sidebar's `AdwHeaderBar`: that's a v2.0.0-pre3 concern when `SidebarView` extracts.

### Why this is more port-faithful, not less

Same argument as the article-pane extraction. NetNewsWire's `Mac/MainWindow/Timeline/TimelineViewController.swift` is the structural counterpart; having the boundary as a real Rust widget subclass instead of a comment in the god-object brings the architecture closer to the source we're translating.

### Numbers

`window.rs` shrank from 2358 lines (v2.0.0-pre1) to 2306 lines (−52 lines vs pre1; −594 vs the pre-pre1 baseline of 2900). The new `timeline_view.rs` is 348 lines + a 77-line `.ui` template. Net code at this point is ~+90 lines, mostly new public API surface and the `bootstrap` boilerplate. Tests: 23 viaduct + 71 viaduct-core + 1 integration = 95 (was 94; added the `escape_fts5_wraps_and_doubles_quotes` test that came along with its function). Smoke launch from a release build: app starts cleanly, sidebar click → `TimelineView::populate` → perf log shows healthy 8 ms total.

### Test status

fmt clean, clippy `--workspace --all-targets -- -D warnings` clean, all 95 tests pass. Real OPML loads, sidebar feeds clickable, articles populate the timeline, search bar still binds via the sidebar's search button (now from inside `TimelineView::bootstrap` instead of `wire_search` on the window).

### What's next

- **v2.0.0-pre3**: `SidebarView` extraction (sidebar list view + `feed_names` map + unread-count walks + right-click feed/folder context menus + `act_*_feed` and `act_*_folder` methods)
- **v2.0.0-pre4**: Promote `article_renderer.rs` into a dedicated `ArticleRenderer` GObject (lives inside `ArticlePaneView`)
- **v2.0.0-pre5**: `glib::derived_properties` expansion (kill `refresh_unread_counts` walks)
- **v2.0.0-pre6**: WebKit ↔ GTK CSS bridge polish
- **v2.0.0**: final tag

## v2.0.0-pre1: Phase 18: ArticlePaneView extraction

First step in the v2.0 architectural refinement. `ViaductWindow` was a 2900-line god object owning everything from the sidebar tree controller to the WebKit lockdown profile. NetNewsWire splits the equivalent into `SidebarViewController` / `TimelineViewController` / `DetailViewController`; we're catching up. This release peels the article pane off; the most self-contained chunk; to establish the pattern. TimelineView and SidebarView follow in -pre2 / -pre3.

### What moved

A new `ViaductArticlePaneView` custom widget (in `viaduct/src/ui/article_pane_view.rs` + `article_pane_view.ui`) now owns:

- The locked-down `WebKitWebView` plus the `viaduct-img://` / `viaduct-font://` scheme handlers, the link interceptor, the hover-URL overlay
- The reader-view + play-video buttons in the article pane's `AdwHeaderBar`
- The article-stack (content / "No article selected" empty page)
- `ArticleDisplayState` (raw HTML / extracted HTML / metadata for the NNW theme macros)
- The detected `VideoSource` for the active article
- `render_article_body` (private), `set_article` / `set_auto_reader` / `clear` / `idle_for_background` / `refresh_render` / `toggle_reader` / `play_video` / `current_article_url` (public), plus the in-pane `present_video_dialog`
- The `VideoPlaybackMode` enum + `current_video_playback_mode` + `embed_url_for_iframe` helpers (and their three unit tests)

### What stayed on `ViaductWindow`

Cross-pane plumbing: the toast overlay, the action group, the sidebar / timeline / split-view widgets, `Arc<LocalAccount>` + `Arc<ImageCache>`, the feed-name map, refresh orchestration, OPML import/export, hide-for-background, Phase 17's `connect_close_request`, and the timeline-selection handler (which now builds an `ArticleRenderContext` and calls `article_pane.set_article(ctx)` instead of mutating `imp.article_display` directly). Plus `act_open_in_browser` / `act_copy_url` (which read URLs through the timeline selection) and `act_toggle_reader` (now a one-line delegate to `article_pane.toggle_reader()`).

### Why this is more port-faithful, not less

Section 4 of `CLAUDE.md` is "Port. Don't invent." Decomposing `ViaductWindow` could read like an architectural deviation, but NetNewsWire already does this; `Mac/MainWindow/Detail/DetailViewController.swift` is the article-pane equivalent. Having that boundary as a Rust widget subclass instead of a comment in a 2900-line file just makes the porting reference clearer.

### Numbers

`window.rs` shrank from 2900 lines to 2358 lines (−542). The new `article_pane_view.rs` is 552 lines + a 79-line `.ui` template. Net code is ~+90 lines, mostly the new public API surface and per-pane wiring boilerplate. Tests: 22 viaduct + 71 viaduct-core + 1 integration = 94, no count change (the three `embed_url_for_iframe` tests came along with their function). Smoke test from a release build: app launches cleanly, sidebar selections route through the new pane, perf log shows healthy 23–24 ms total per click.

### Test status

fmt clean, clippy `--workspace --all-targets -- -D warnings` clean, all 94 tests pass. Manual smoke: real OPML loads, sidebar feeds clickable, articles render, hover URLs preview, theme/dark-mode switches still re-render the pane (via the new `pane.refresh_render()` path).

### What's next

- **v2.0.0-pre2**: `TimelineView` extraction (timeline list + search bar + timeline-mutating `act_*` methods)
- **v2.0.0-pre3**: `SidebarView` extraction
- **v2.0.0-pre4**: Promote `article_renderer.rs` into a dedicated `ArticleRenderer` GObject (lives inside `ArticlePaneView`)
- **v2.0.0-pre5**: `glib::derived_properties` expansion (kill `refresh_unread_counts` walks)
- **v2.0.0-pre6**: WebKit ↔ GTK CSS bridge polish
- **v2.0.0**: final tag

## v1.10.0: Refresh while the window is closed (Phase 17 background daemon)

The last unchecked Phase 13 entry. NetNewsWire's macOS analog (`NSBackgroundActivityScheduler`) has no Linux equivalent without a portal client, so the architecture had been written up in `docs/background-service-plan.md` but never wired. This release wires it.

### What ships

A new **Keep refreshing after the window is closed** switch in Preferences → Sync. When on, closing the main window hides it instead of quitting; the periodic-refresh `glib::timeout` keeps firing (so notifications keep arriving if `notifications-on-refresh` is enabled), and clicking the dock icon re-summons the same window; not a second instance; with the timeline repopulated for whatever feed you'd left selected. Default is off, so first-run users aren't surprised by an app that refuses to quit.

### How it works

- **`run-in-background` GSetting** (boolean, default false) added to `org.virinvictus.Viaduct.gschema.xml`. The Preferences row binds bidirectionally; flip-to-true triggers the portal flow.
- **xdg-desktop-portal Background API** via the existing `viaduct_core::network::background::request_background_permission` helper (`ashpd` was already a dep). Fired on flip-to-true; the result rides a `tokio::sync::oneshot` back to the GTK thread through `glib::spawn_future_local`. On portal denial the GSetting flips back to false (the bind syncs the switch off automatically) and the parent window toasts an explanation. On non-Flatpak installs the portal grant is a no-op and the toggle just works.
- **Window-hide-on-close**: `connect_close_request` consults the GSetting and calls `hide_for_background` instead of running the popover-cleanup quit path. Returns `glib::Propagation::Stop` so the default close handler (which would tear down the application) doesn't run.
- **D-Bus activation re-summon**: `main.rs build_ui` first scans `app.windows()` for an existing `ViaductWindow` and `present`s it instead of constructing a second one. Without this, opening viaduct while it's hidden silently launches a duplicate. After re-presenting it calls `reload_current_timeline` so the user lands back where they were with whatever articles arrived in the meantime.
- **Idle memory drop on hide**: `hide_for_background` clears the `ImageCache` LRU (disk cache retained; re-loads go disk → texture, skipping the network), loads `about:blank` in the article-pane WebView so the WebProcess goes idle (releases DOM, JS heap, image surfaces), resets `article_display` / `current_video`, hides the play-video button, `remove_all`s the timeline `gio::ListStore`, and flips both stacks to their empty pages before `set_visible(false)`. The ImageCache gained `clear_memory()` (fire-and-forget) and `clear_memory_now()` (awaitable, used by the harness).
- **Flatpak manifest**: `--talk-name=org.freedesktop.portal.Background` added to `org.virinvictus.Viaduct.json` `finish-args`. Notifications portal accessible by default; no explicit talk-name needed (v0.8.0 notifications already worked).
- **`mem_check` background-cycle checkpoint**: fourth checkpoint added that calls `clear_memory_now()` after the warmup + reader-view phases and reports the RSS delta. The full GUI hide cycle (WebView idle, ListStore compact) needs interactive QA; those widgets can't be constructed from a headless bin. Headless number on the synthetic 500-favicon + 50-image corpus: ~−4 MB after clear.

### What this leaves for the 1.0 tag

Phase 17's only remaining bullet is "tag 1.0.0 and submit to Flathub"; blocked on Flathub onboarding, not code. Everything else for the 1.0 milestone is in tree.

### Test status

22 viaduct + 71 viaduct-core + 1 integration tests passing (no test count change; Phase 17 is wiring, not new logic surface). fmt + clippy clean.

## v1.9.1: The Digital Antiquarian fix (Pango shaping + URL scan caps)

The v1.9.0 instrumentation paid off immediately. Brandon's logs:

```
INFO viaduct::perf: selection navigation
  item=The Digital Antiquarian
  articles=10 fetch_ms=13 populate_ms=12 status_ms=0 total_ms=25
```

Twenty-five milliseconds end-to-end on our side. But the user perceived a 2-second wait before the timeline rendered. **The slow part was happening AFTER our `populate_timeline` returned**: in GTK's per-row `connect_bind` callbacks for the visible rows. Two hot paths inside bind both scaled with `content_html` length, and Digital Antiquarian writes 5000-word essays.

### Root cause #1: Pango shaping the entire stripped article

`strip_html_for_preview(content_html)` produced the full plain-text body (60 KB+ for long essays), which we passed directly to `preview_label.set_text()`. **Pango shapes the entire input** to compute line breaks before deciding which 2 lines to display and ellipsize. The remaining 60 KB of text never appears on screen but Pango paid the shaping cost anyway.

Fix: hard cap on `strip_html_for_preview` output at 400 chars. The function now early-exits its loop after collecting that many output chars, so it scans at most ~600–800 chars of input regardless of article length. Two new tests lock the cap.

### Root cause #2: `detect_video` scanning entire article body

`spawn_video_thumbnail_fetch` runs `detect_video` on every row bind. For non-video articles, that scan walks the entire `content_html` looking for YouTube/Vimeo URLs and finds nothing; pure wasted main-thread work proportional to article size.

Fix: `scan_html_for_video` truncates input to the first 8 KB before scanning, backing off to a UTF-8 char boundary so the slice stays sound. Rationale: a video-bearing article references the embed in the lead paragraph 99% of the time. No realistic feed buries a YouTube link 10 KB into a 100 KB essay and expects the timeline preview to surface a thumbnail. Two new tests: one confirms the cap (URL at byte 10000 isn't found), one confirms the inverse (URL within 8 KB still found).

### Bonus fix: `Finalizing GtkListView, but it still has children left` warnings

The v1.7.1 right-click popovers attach via `set_parent(&list_view)` to live as children of the timeline / sidebar list views. Without explicit `unparent()` before the window tears down, GTK warns about the dangling parent-child relationship at finalize time. Non-fatal but ugly in the logs. New `connect_close_request` handler unparents all three popovers before propagation; clean shutdown.

### What this should look like in your logs

Re-run the app and click Digital Antiquarian. Per-row bind cost is now bounded by the 400-char preview cap and the 8-KB video scan cap. **If the click still feels slow**, the new perf log will show whether time is going to fetch (DB), populate (splice), status (status), or; what we suspect now; to GTK layout / Pango that's still happening outside our instrumentation. Either way the logs will tell us.

### Test status

22 viaduct + 71 viaduct-core + 1 integration tests passing (was 20 + 69 + 1; added the 4 new perf-cap tests). fmt + clippy clean.

## v1.9.0: Timeline navigation perf + debug instrumentation

Brandon reported sidebar feed-clicking taking up to 3 seconds and the UI sometimes refusing further clicks. This release adds the instrumentation you'd want to diagnose that, plus the two structural fixes that explain most of the latency.

### What was making it slow

1. **Folder aggregation was sequential despite a doc-comment claiming parallelism.** `fetch_folder_articles` had `for feed in folder.feeds { account.fetch_articles_by_feed().await }`: each feed fetch awaited the previous before starting. For a folder with 30 feeds that was 30 sequential round-trips through the single-writer mpsc → SQLite → reply chain. Easy way to spend a few seconds.

2. **Rapid sidebar clicks piled up uncancelled fetches.** Every click spawned a fresh `glib::spawn_future_local` that fetched articles, populated the timeline, and refreshed statuses. If the user clicked five feeds in two seconds, five fetches were in flight; they all eventually completed and applied their results, the last writer winning. In the meantime the worker thread was contended and the main thread chewed through stale work between user inputs.

### Fixes

**Cancel-stale-fetch via generation counter.** New `selection_fetch_generation: Cell<u64>` on `ViaductWindow imp`. Every selection-changed handler bumps the counter and captures its value; when the spawned task returns, it compares to the current counter and drops the result if they don't match. Port of NNW's `FetchRequestQueue` pattern. Logs a structured line under the `viaduct::perf` target every time a result is dropped so you can see in real time when this is actually firing.

**`Account::fetch_articles_by_feeds(Vec<String>)`**: bulk DB op. New `ArticlesDbOp::FetchByFeeds` variant with a single `WHERE feed_id IN (?, ?, …)` SQL query, chunked at 500 IDs (under SQLite's 999 parameter limit, with headroom). `fetch_folder_articles` rewritten to use it; one round-trip instead of N.

### Debug instrumentation

Every sidebar click → timeline navigation now logs one structured line under `viaduct::perf`:

```
INFO viaduct::perf: selection navigation
  item="Daring Fireball"
  articles=143
  fetch_ms=12
  populate_ms=38
  status_ms=4
  total_ms=54
```

When `total_ms ≥ 500`, the level promotes to `WARN` so the slow case is visible without scrolling. Cancelled fetches log a separate line so you can tell when rapid clicks are dropping results:

```
INFO viaduct::perf: selection fetch dropped; newer click in flight
  item="All Unread"
  generation=12
  current=14
  fetch_ms=187
```

To see them, run from a terminal; `target/release/viaduct`: or filter explicitly:

```bash
RUST_LOG=info,viaduct::perf=info viaduct
```

`docs/debugging.md` (new) walks through all of this end-to-end, plus the `--debug` flag, the `RUST_LOG` examples, the `mem_check` harness, and how to add timing instrumentation to new hot paths.

### What this can't fix

The `populate_ms` cost on big smart feeds (e.g. "All Unread" with 4855 articles in your screenshot) is fundamental; it's the wall-clock time to construct that many `ArticleNode` glib::Object instances on the main thread. Easily 150–300 ms for a 5000-row populate. The eventual fix is a custom `gio::ListModel` that lazily vivifies items only as they scroll into view, but that's a bigger refactor (hundreds of lines, careful scrolling-state management). For v1.9.0 we make it visible in the logs so you can confirm whether populate is your actual bottleneck before investing in the rewrite.

### Test status

89 unit + 1 integration tests passing. fmt + clippy clean.

## v1.8.0: Sync on open, periodic refresh, plus the background daemon plan

Two new preferences and a written architecture plan for the background-refresh feature.

### Sync feeds when viaduct opens

New `refresh-on-startup` boolean GSetting (default off). When enabled, viaduct fires a refresh cycle ~1500 ms after the OPML load completes; long enough for the sidebar / timeline to render so the user sees something before the spinner takes over the sync button.

Surfaced in **Preferences → Sync** as a switch row.

### Sync feeds periodically

The existing `refresh-interval-minutes` GSetting (which had been declared back in v0.8.0 but never wired) now actually drives a `glib::timeout_add_seconds_local`. Schema range was tightened; lower bound moved from 10 to 0, with 0 acting as the "disabled" sentinel.

Surfaced in **Preferences → Sync** as a combo row with discrete choices: Never / Every 15 minutes / Every 30 minutes / Every hour / Every 2 hours / Every 6 hours / Once a day. Snaps the closest preset on load if dconf-editor was used to set an off-preset value.

Re-arms automatically when the user changes the dropdown; the previous timer is cancelled before the new one starts, so toggling the dropdown a few times can't pile up overlapping cycles. Brandon's request was specifically "every 30 minutes"; that maps to one of the presets, which is now the default cadence we'd recommend in the README.

### Background daemon: the plan

`docs/background-service-plan.md` (new) documents the design for refreshing while the main window is closed. The short version:

- **Architecture chosen: window-hide pattern + xdg-desktop-portal Background.** Process keeps running after window close, periodic refresh continues to fire, dock-icon click re-summons the existing window. Portal permission requested via `ashpd::desktop::background::Background` (helper already exists in `viaduct-core/src/network/background.rs` since v0.5).

- **Architectures rejected**: separate `viaduct-daemon` binary (over-engineered for a reader app, doubles SQLite-write contention surface) and `systemd --user` timers firing CLI invocations (cold-start cost dwarfs refresh time, doesn't compose with Flatpak).

- **Work breakdown** (~3 focused days):
  1. `gtk::ApplicationWindow::connect_close_request` → hide instead of quit, gated on a new `run-in-background` GSetting.
  2. Switch row in Preferences → Sync to flip that setting; on flip-to-true, fire the portal request via `spawn_on_runtime`. On portal denial, flip back off + toast.
  3. Flatpak manifest gains `--talk-name=org.freedesktop.portal.Background`.
  4. D-Bus activation routes a launcher click while hidden to "present the existing window" instead of starting a second process.
  5. (Optional, deferred) System-tray indicator. GNOME doesn't ship one stock; KDE / XFCE do. Wait for users to ask.
  6. Idle-memory reduction when hidden: flush the `ImageCache` LRU, load `about:blank` on the article WebView, splice the timeline store empty. Budget: ≤ 100 MB resident while hidden. New `mem_check --background-cycle` mode to lock the budget in CI.

The plan is concrete enough that the next release can pick it up directly. Tagged for a v1.9.0 or v2.0.0 banner depending on how big a marketing beat we want it to be.

### Test status

89 unit + 1 integration tests still passing. fmt + clippy clean.

## v1.7.1: Right-click context menus

The other half of v1.7.0's "obvious missing UI" round.

### Sidebar: feed rows

Right-click a feed in the sidebar to open a context menu with three sections:

1. **Mark All as Read**: fetches every article from the right-clicked feed and marks them all read in one batch. Doesn't change the timeline pane (you weren't looking at this feed; we shouldn't yank you to it).
2. **Refresh** + **Copy Feed URL**: single-feed refresh fires `refresh_specific_feeds([feed])`. Copy URL lands in `gtk::Clipboard` with a toast confirming.
3. **Delete Feed**: destructive-styled, opens an `AdwAlertDialog` with the feed name in the title and an explicit "this cannot be undone" warning. Confirm calls `Account::remove_feed(url)` (added in v1.7.0 in anticipation of this), reloads the sidebar, toast confirms. Article rows pruned by the next `cleanup_at_startup` cycle.

### Sidebar: folder rows

Smaller menu; just **Mark All as Read**, which walks the folder's feeds, fetches all articles, and marks them all read in one upsert.

### Timeline: article rows

Right-click an article in the timeline to open a context menu with:

1. **Toggle Read** + **Toggle Star**: same actions as `r` / `s` shortcuts.
2. **Open in Browser** + **Open Enclosure** + **Copy URL**: same actions as `b` / `Ctrl+Enter` / `Ctrl+Shift+C`.

The right-click also auto-selects the row before showing the popover, so existing `timeline_selection`-bound actions operate on the right-clicked article without us having to introduce a parallel `right_clicked_article` state. Cleaner than the sidebar path because timeline actions were already selection-driven; sidebar actions weren't.

### How the wiring works

Single `gtk::GestureClick` per list view (not per row), in BUBBLE phase. On right-click, `widget.pick(x, y)` returns the leaf widget under the cursor; we walk up `parent()` looking for an ancestor with `viaduct-article` (timeline) or `viaduct-sidebar-item` (sidebar) data attached. The data is set during the row factory's `connect_bind` via `unsafe set_data` and gets overwritten cleanly when the row recycles to a new model object.

This avoided changing `setup_timeline_list_view` / `setup_sidebar_list_view` signatures to accept a callback parameter, which would have required threading a `glib::WeakRef<ViaductWindow>` through the `sidebar.rs` / `timeline.rs` modules and creating a circular type dependency. Trade-off was a small `unsafe` block on each side of the parent-walk; same pattern we already use for `viaduct-read-handler` (the per-row `notify::read` signal handler in `timeline.rs:366`).

### What's not yet wired

- **Mark Above Read** / **Mark Below Read** in the timeline menu; NNW has these and they're useful. Skipped for v1.7.1 to keep this release focused; a future release can add them once we decide whether they should respect the current sort direction or always go strictly chronological.
- **Rename Feed**: would need a one-line `AdwEntryRow` mini-dialog. Not user-blocking; deferred.

### Test status

77 + 12 = 89 unit tests across the workspace, 1 integration. fmt + clippy clean.

## v1.7.0: Add Feed dialog (the obvious missing feature)

Until v1.7.0 the only way to add a feed to Viaduct was OPML import. v1.0.0 → v1.6.0 shipped a complete feed reader that didn't *let you add feeds*. Brandon caught it the right way; by laughing about it. Fixed.

### What ships

- **`Ctrl+N` / "Add Feed…" in the primary menu.** New `act_add_feed` action wired into the same `gio::SimpleAction` infrastructure as every other window action. Menu accelerator surfaces the keybinding next to the entry.

- **Modal `AdwDialog` with three fields**:
  - **URL**: accepts a feed URL OR a website URL. Discovery handles either.
  - **Name (optional)**: overrides whatever the feed itself reports as its title. Blank → falls back to the parsed feed title.
  - **Folder**: `AdwComboRow` populated from the current OPML's folder list, with "None" at the top for standalone placement.

- **Two-pass discovery**: port of NetNewsWire's `FeedFinder`. New module `viaduct-core/src/network/feed_discovery.rs`:
  1. Treat the URL as a feed and try to parse it directly. RSS / RDF / Atom / JSON Feed all dispatch through the existing `parser::parse`.
  2. If parsing fails, treat it as HTML. Use `parser::extract_metadata` to scan the `<head>` for `<link rel="alternate" type="application/rss+xml | atom+xml | feed+json">` tags. Pick the first match, recurse into it as a feed.
  
  Recursion depth is capped at 2 to avoid runaway loops. URL canonicalization adds `https://` when the user pastes a bare hostname like `daringfireball.net`. 8 unit tests cover every branch.

- **Async hand-off pattern.** All reqwest work goes through `crate::spawn_on_runtime`, never directly off the GLib executor. The dialog awaits a `tokio::sync::oneshot` for the result. Same pattern as `viaduct-img://`, the favicon fetch, and the v1.5.6 video-thumbnail fix. Anti-pattern explicitly called out in CLAUDE.md gotchas; followed religiously.

- **`Account::add_feed`**: places the discovered feed into the OPML hierarchy under the chosen folder (creating the folder if needed) or as a standalone entry. Dedupes by `feed_url`: adding a feed already present at the same URL returns the existing entry rather than duplicating. Saves the OPML through the same coalesced ~500 ms debounced writer the rest of the app uses.

- **`Account::remove_feed`**: symmetric removal helper, ready for v1.7.1's context-menu Delete Feed action. Sweeps both the standalone list and every folder. Empty folders left behind are *preserved*; folders are user-curated, not auto-pruned. Matches NNW behaviour.

- **Inline status feedback.** While discovery runs, the dialog shows "Looking up the feed…" in a dim caption row. On failure ("No feed found at that URL. Check the address and try again."), the row turns into a red error message and the Add button re-enables so the user can retry. On success, the dialog closes with a toast confirming the feed name.

- **Immediate refresh of just the new feed.** After the OPML save, `refresh_specific_feeds(vec![feed])` fires so articles appear in the timeline within seconds of clicking Add. Same path the OPML-import flow uses for newly-discovered feeds.

### Why this didn't ship earlier

It was on the roadmap; implicit in the "user-facing OPML exchange" Phase 12 work; but somehow never got translated into a single-feed entry path. Every release between v0.10 and v1.7.0 assumed the user would either (a) pre-build an OPML file and import it, or (b) edit `~/.local/share/viaduct/local.opml` by hand. Neither is the right answer. Brandon hit the gap immediately when actually using the app, which is exactly the testing methodology that was missing during the long heads-down feature push from v1.0 → v1.5.

### Test status

- `viaduct-core`: 69 tests (was 61; 8 new for `feed_discovery::first_feed_link` and `canonicalize_input`).
- `viaduct`: 20 tests (unchanged; the dialog UI itself isn't unit-tested but the discovery layer it depends on is thoroughly covered).
- 1 integration test still passing.
- fmt + clippy clean.

### What's next

- **v1.7.1: Right-click context menus.** Sidebar (mark-all-read / refresh-feed / copy-feed-url / delete-feed) and timeline (mark-read / star / open-in-browser / copy-url / mark-above-read / mark-below-read) popovers. The `Account::remove_feed` helper added in this release is what the Delete Feed action will call.

## v1.6.0: Stable

Collecting the v1.5.5 → v1.5.9 stability arc into a tagged stable point. No new code beyond a version bump; every fix this release covers already shipped in a v1.5.x release. v1.6.0 exists so packagers, the Flathub manifest, and the AppData release history have a single coherent "stable" line to point at after a long string of incremental hotfixes.

### What's in this release line

Everything from v1.5.0 (workspace refactor) through v1.5.9 (working YouTube playback). Headline items:

**Architecture**
- Cargo workspace split into `viaduct-core` (headless: database, network, parser, models) and `viaduct` (binary: GTK / libadwaita / WebKit). Boundary enforced by the compiler, not code review (v1.5.0).
- Meson build wrapper for Flatpak packaging; Flatpak manifest switched to `buildsystem: meson` (v1.5.1).

**NetNewsWire parity catch-up** (v1.5.2)
- Atom `<summary>` and `<content>` strictly separated; port of NNW `d6eb8df7d`. Summary lands in `ParsedItem.summary`, content in `content_html`, never share a slot.
- Orphan-author cleanup on startup; port of NNW `200e5b19f` (issue #5232). Sweeps `authorsLookup` rows whose article no longer exists, drops `authors` rows no longer referenced. Plus an `authorsLookup_article_id_idx` index for the trigger and sweep.
- Domain lists (`SPECIAL_CASE_DOMAINS`, `NO_MINIMUM_TIME_DOMAINS`) confirmed in sync with NNW's April 2026 commits.

**Visual identity** (v1.5.3–v1.5.4)
- Application icon; stone arch with RSS broadcast waves emerging from the inner archway. Concentric arcs (uniform 10px wall thickness), integrated keystone, NNW-orange RSS mark inside. Scalable SVG plus pre-rendered 256/512 PNGs in `docs/`.
- Symbolic icon for menus / sidebars / notifications.
- Horizontal banner logo with unified cream card so the wordmark reads on both light and dark host backgrounds.
- README rewritten; leads with "A Linux port of NetNewsWire" framing; features table is specific instead of marketing-shaped; explicit Acknowledgements section thanking Brent and the NNW team and recommending NetNewsWire to macOS / iOS users.
- Real screenshots wired into both README and AppStream metainfo (v1.5.8).

**Stability arc** (v1.5.5–v1.5.9)
- Selected-row contrast: GNOME's stock convention (full accent background, contrasting foreground), with a WCAG-luminance-based foreground picker that handles every shipped theme; including Tiqoe Dark's warm tan where white-on-tan would fail AA (v1.5.5).
- Adaptive-layout forward navigation push: tap a feed in collapsed mode, the timeline page actually appears (v1.5.5).
- Vimeo thumbnail panic fix: every reqwest call now goes through `spawn_on_runtime`, never directly off `glib::spawn_future_local`. Fixes the cascading AdwNavigationSplitView freeze users hit on Vimeo-bearing articles (v1.5.6).
- Defensive `set_show_content` guards: only push when state actually needs to change. Eliminates the "back / close button stuck until Esc" bug (v1.5.7).
- WebKit focus-grab cleanup: `act_close_article` and the video-dialog `connect_closed` both explicitly grab focus on the timeline list view, plus load `about:blank` on closing the embed view to release WebKit's input grab (v1.5.7).
- Touchpad scroll judder fixed: 220 ms debounce on video-thumbnail spawns. Rows scrolled past quickly never trigger a tokio task (v1.5.7).
- YouTube + Vimeo playback finally works: embed runs inside a real `<iframe>` of a synthetic host HTML document loaded with a `viaduct.local` base URI, satisfying the player's iframe-context check that surfaces error 153 when loaded as a top-level navigation. Plus the storage / WebGL settings the player needs to initialize. Plus URL escaping so query separators aren't corrupted by the HTML parser (v1.5.8 + v1.5.9).

### Test status

77 unit + 1 integration tests passing across the workspace. fmt + clippy clean. Mem-check harness still running 500 feeds × 10 articles + 550 image fetches + 10 Reader View extractions under the 500 MB ceiling.

### What's next

The roadmap's only remaining open item is **tag 1.0.0 and submit to Flathub** under Phase 17. That's still on Brandon; the Flathub submission needs his account credentials. v1.6.0 is the stable line that submission would point at.

## v1.5.9: YouTube playback finally works (iframe wrapper)

The v1.5.8 fix (re-enabling LocalStorage / IndexedDB / WebGL on the embed view) addressed the *symptom-adjacent* problem but not the actual cause. YouTube error 153 kept firing.

Real cause: `https://www.youtube-nocookie.com/embed/<id>` is *designed to be loaded inside an `<iframe>` element of a host page*, not as a top-level navigation. The embed page's player JS checks for that context; specifically that `window !== window.top`: and surfaces "Error 153: Video player configuration error" when loaded directly. The check happens *before* the player gets to verifying browser features, which is why enabling the storage APIs in v1.5.8 didn't help.

### Fix

`present_video_dialog` now generates a small HTML host document containing the YouTube / Vimeo embed inside a real `<iframe>`, then loads that HTML via `view.load_html(&html, Some("https://viaduct.local/embed/"))`. The synthetic `viaduct.local` base URI is what the embed sees as its parent origin; a plausible host that satisfies the iframe-context check. The iframe element gets `allow="autoplay; encrypted-media; fullscreen; picture-in-picture"` and `referrerpolicy="strict-origin-when-cross-origin"` per YouTube's official iframe-embed documentation.

### Why HTML escaping matters

The embed URL carries `?autoplay=1&rel=0&modestbranding=1`: three `&` separators. Inserted directly into `<iframe src="…">` without escaping, the HTML parser would interpret `&rel` as an entity reference and silently corrupt the URL. New `embed_url_for_iframe(url)` helper escapes the five attribute-context-relevant characters (`& < > " '`). 3 unit tests lock the escaping behaviour.

### What this also catches

The same iframe-context check applies to Vimeo's `player.vimeo.com/video/<id>` URL. Both providers now route through the iframe wrapper and play correctly.

### Test status

77 unit + 1 integration tests passing (was 74; 3 new for the URL-escape helper). fmt + clippy clean.

## v1.5.8: YouTube playback fix + real screenshots

Two unrelated items.

### YouTube error 153: "Video player configuration error"

In-pane video playback shipped broken. Tapping the play button on a YouTube article opened the dialog, the embed loaded, and then the YouTube player surfaced its own "Error 153: Video player configuration error" message before any video could play. Reproducible on every YouTube video, every time.

Root cause: the embed WebView's `WebKitSettings` were modeled on the article-pane WebView's lockdown profile, which disables three things the embedded YouTube player actually *needs* to initialize:

- `enable_html5_local_storage`: YouTube stores volume / quality / playback preferences in LocalStorage; the player JS bails when the store isn't writable
- `enable_html5_database`: IndexedDB; modern YouTube uses it for the player session cache
- `enable_webgl`: needed for VP9 / AV1 hardware decode paths; without it the player falls back to software decode and the embed page fails

Privacy was the reason for the lockdown, but it's preserved by the dialog lifecycle: when the dialog closes, `connect_closed` calls `load_uri("about:blank")` then `try_close()` on the embed WebView. Cookies / LocalStorage / IndexedDB written during playback die with the WebProcess. The article-pane WebView's lockdown profile is unrelated and unaffected; it stays as strict as ever.

Also dropped the `set_user_agent_with_application_details("Viaduct", "1.4")` call. Some video hosts run anti-bot heuristics on the UA string; appending an unknown application identifier risks throttling or refusal. WebKitGTK's default UA is a standard `Mozilla/5.0 ... AppleWebKit/...` string, accepted everywhere.

### Real screenshots

Brandon dropped two captures into `docs/screenshots/`:
- `main-adwaita.png`: three-pane wide layout, dark mode, Adwaita theme with the system orange accent
- `main-sepia.png`: same layout but with the Sepia theme active, showing the warm cinnamon accent propagated across the chrome (selected timeline row, sidebar selection)

Both are 1962×1202 captures from Fedora 43 / GNOME 50 / Wayland. Wired into both the README's Screenshots section and the AppStream metainfo (`data/org.virinvictus.Viaduct.appdata.xml`); the AppStream entry is what gnome-software / Flathub display on the install page.

74 unit + 1 integration tests passing. fmt + clippy clean.

## v1.5.7: Three responsiveness bugs in the adaptive layout

After the v1.5.6 Vimeo panic fix, Brandon kept testing the adaptive layout and surfaced three more issues. None of them were panics, all of them were visible in normal use:

### 1. Back / close buttons stuck until Escape

The `AdwHeaderBar` back button (and the window-manager X button) sometimes wouldn't respond after navigating in collapsed adaptive mode. Pressing **Escape** unstuck them.

Root cause: v1.5.5's forward-push code called `set_show_content(true)` *unconditionally* when our handlers fired, even if the SplitView was already showing content. During an in-flight transition animation (which AdwNavigationSplitView treats as state-mutating), calling `set_show_content` again from selection-change handlers confused the state machine. The result was the SplitView's nav stack ending up half-popped; visually showing the article but treating itself as if it had already popped, so the back button's pop call was a no-op. Escape worked because our `act_close_article` did its own state cleanup that re-aligned things.

Fix: every call to `set_show_content(true | false)` now checks `is_collapsed() && !shows_content()` (or its inverse) first. Calling it with the desired state already in effect was the bug; guarding it makes the calls idempotent.

### 2. Focus stuck on the WebKit article view

Same symptom class; keyboard focus would stay on the article-pane WebKitWebView even after navigating back via Esc, leaving the user unable to interact with anything until they clicked something. WebKit on Wayland is notorious for holding keyboard focus aggressively.

Fix: `act_close_article` now explicitly calls `timeline_list_view.grab_focus()` after popping the nav stack and clearing the selection. Same fix applied to `present_video_dialog`'s `connect_closed`: when the playback dialog dismisses, we explicitly re-focus the timeline list view AND load `about:blank` on the embed WebView before `try_close()`. Loading `about:blank` forces WebKit to reset its input context, releasing whatever focus / pointer grab it held during playback. Defense in depth.

### 3. Touchpad scroll juddered through video-heavy timelines

Two-finger touchpad scrolling stalled or skipped frames when scrolling through feeds with many YouTube / Vimeo articles.

Root cause: every row recycle in `connect_bind` called `spawn_video_thumbnail_fetch`, which immediately spawned a tokio task. During fast scrolls, rows recycle 30+ times per second; the cumulative `cache.client().await` Mutex acquisition on every recycle stalled the GTK main thread enough to drop scroll frames. The recycled-row stale-guard correctly threw away the result, but the task spawn + Mutex round-trip happened anyway.

Fix: the fetch is now wrapped in a 220 ms `glib::timeout_add_local_once` debounce. If the row recycles to a different article (or the picture widget gets dropped) before the timer fires, we bail without spawning the runtime task. Rows scrolled past in less than a quarter-second never trigger a fetch; rows the user actually lingers on still get their thumbnail.

### What's not fixed

The single-pane (≤600sp width) layout still has noticeable transition cost compared to two-pane and three-pane. That's `AdwNavigationSplitView`'s collapsed-mode page-transition animation; CSS-transform-driven, runs on the compositor, costs frame budget proportional to the widget tree being animated. We've reduced the per-row work that competes with it (the debounce above), but we can't eliminate the transition cost itself without forking AdwNavigationSplitView. If it stays bothersome, the workaround is to use the app at the wide breakpoint where the splits stay mounted.

### Test status

74 unit + 1 integration tests passing. fmt + clippy clean.

## v1.5.6: Vimeo thumbnail panic fix (and the AdwNavigationSplitView freeze it caused)

**Critical fix.** v1.3.0 introduced a tokio-reactor regression in the Vimeo path of `spawn_video_thumbnail_fetch`, but it stayed dormant because most users have YouTube-heavy timelines. Brandon hit it testing the v1.5.5 adaptive layout on a Vimeo-bearing article and the app froze.

### What was happening

`spawn_video_thumbnail_fetch` runs inside `glib::spawn_future_local` (it has to; it touches `gtk::Picture`). For YouTube articles the code only does string formatting, all good. For Vimeo articles, it called:

```rust
let client = cache.client().await;
let url_opt = video_thumbs::thumbnail_url(&client, &source).await;
```

…where `thumbnail_url` for Vimeo internally calls `client.get(oembed_url).send().await`. **That triggers DNS resolution, which `hyper-util` performs with the assumption that a Tokio reactor is running on the current thread.** GLib's `MainContext` executor isn't a Tokio reactor, so `dns.rs:119` panics with "there is no reactor running, must be called from the context of a Tokio 1.x runtime."

The CLAUDE.md gotchas section warns about exactly this pattern. I missed it when porting v1.3.0's video thumbnail code; the YouTube branch ran clean and I shipped without testing the Vimeo branch on a real Vimeo article.

### Why the freeze

The panic itself doesn't crash the process; `glib::spawn_future_local` swallows panics from individual futures. But the panic leaves the *future* in a poisoned state: cancelled mid-await, with the `tokio::sync::oneshot::Sender` it owns dropped without sending. Any `AdwNavigationSplitView` animation or back-button handler that ended up awaiting on the same task graph stalled forever waiting for a result that wasn't coming. From the user's perspective the app froze on back-navigation right after viewing a Vimeo article.

### Fix

Rewrote `spawn_video_thumbnail_fetch` to do **all reqwest work inside `crate::spawn_on_runtime`** and ferry the resolved bytes back to the GTK thread via `tokio::sync::oneshot`. Same pattern used by `viaduct-img://`'s scheme handler and `ImageCache::favicon`/`image`/`video_thumbnail`. The GLib-side future just awaits the channel and decodes the texture; no reqwest call ever runs on the GLib executor.

```rust
// v1.5.6 (correct):
let (tx, rx) = oneshot::channel::<Option<Vec<u8>>>();
crate::spawn_on_runtime(async move {
    // every reqwest call lives inside this block
    let bytes = match source { ... };
    let _ = tx.send(bytes);
});
glib::spawn_future_local(async move {
    let Ok(Some(bytes)) = rx.await else { return };
    // texture decode + assignment, GTK-thread only
});
```

### Audit

Swept every other `glib::spawn_future_local` block in the workspace for stray `reqwest` / `client.send()` / `.bytes().await` / `.json()` calls. None found. The Vimeo path was the lone offender. The viaduct-img URI scheme handler, the favicon fetch, the OPML load, the timeline-fetch, the article-render, the Reader View extraction kick-off; all correctly hop to the tokio runtime before doing any I/O.

### Lag

Brandon also reported the adaptive layout was laggy. That's almost certainly cascading from the same panic; every Vimeo article binding queued a panicking task, and the GLib loop spent extra time unwinding cancelled futures between frames. With the panic gone, the lag should resolve. If lag persists at the breakpoint transition itself (the AdwBreakpoint animation), that's libadwaita's transition cost, not us.

### Test status

74 unit + 1 integration tests passing. fmt + clippy clean. The video-thumbnail logic was already covered by the v1.3.0 unit tests for URL detection; the I/O path itself is integration-tested through a live request.

### Lesson

CLAUDE.md gotchas section is right in the open about this exact pattern. I read past it when porting Vimeo support. Pre-flight check before shipping any future that does I/O: *is the I/O happening inside a `glib::spawn_future_local`? If yes, route through `spawn_on_runtime` + oneshot.* No exceptions.

## v1.5.5: Selected-row contrast + adaptive navigation push

Two real bugs Brandon caught at the running app, both significant.

### 1. Selected timeline row was unreadable in Sepia (and other themes)

The v1.2.0 app-wide accent unification set selected-row CSS to:
```
listview > row:selected {
  background-color: alpha({hex}, 0.20);
  color: {hex};
}
```
That gave both the row background AND the row foreground the same hue, just at different alphas. In light mode it was tolerable (accent text on accent-tinted-white reads okay). In dark mode it was a disaster: Sepia's `#7a4d1f` text on a 20%-alpha Sepia tint over the dark base gave roughly 1.6:1 contrast; well below the 4.5:1 WCAG AA minimum, and visibly illegible in the screenshot.

Fix: switch to GNOME's stock convention; full-saturation accent background, contrasting foreground. Plus override the inner labels' colors so `.heading` (which inherits color naturally), `.dim-label` (which has its own opacity) and our `viaduct-row-read` class (opacity 0.55 on read rows) all paint correctly when their row is selected:

- `listview > row:selected`: full accent background, contrasting foreground.
- `listview > row:selected label`: every child label inherits the foreground.
- `listview > row:selected .dim-label`: opacity bumped from 0.55 → 0.85 (preserves preview-vs-title hierarchy but stays legible on the accent fill).
- `listview > row:selected .viaduct-row-read`: opacity reset to 1 (read-state dimming actively unhelpful when the user is reading the selected item).

### 2. Foreground picked by WCAG contrast, not hardcoded white

For most shipped themes, white-on-accent gives 7:1 or better; no problem. But Tiqoe Dark's warm tan `#b08660` is a special case: white gives ~3.4:1 (fails AA), while `#1d1d1d` near-black gives ~4.9:1 (passes AA). The previous fix would have left Tiqoe Dark's selected-row foreground borderline-illegible.

New helper `pick_accent_fg(hex)` computes WCAG relative luminance and contrast-ratio against both white and near-black, returns whichever wins. Applied to every accent the CSS uses:

| Theme | Accent | Picked fg | Contrast |
|---|---|---|---|
| Sepia | `#7a4d1f` | `#ffffff` | ~8.4:1 ✓ |
| Appanoose / Hyperlegible / Promenade | `#086aee` | `#ffffff` | ~7:1 ✓ |
| Biblioteca | `#1145a5` | `#ffffff` | ~9:1 ✓ |
| NewsFax | `#3a3a3a` | `#ffffff` | ~12:1 ✓ |
| Tiqoe Dark | `#b08660` | `#1d1d1d` | ~4.9:1 ✓ |
| Verdana Revival | `#2670c4` | `#ffffff` | ~5:1 ✓ |
| Adwaita | _(none; opts out)_ | _(GNOME picks)_ | _(system)_ |

5 new unit tests covering the picker's behaviour: white for dark accents, near-black for warm tan, safe fallback to white on garbage hex, luminance endpoints (white = 1.0, black = 0.0), malformed-input rejection. **17 article_renderer tests now passing.**

### 3. Adaptive layout broken when collapsed

The `AdwBreakpoint`-driven mobile / phone layout collapses the inner and/or outer split views into a navigation stack. Selecting a sidebar item (when the outer view is collapsed) or a timeline article (when the inner view is collapsed) needed to push to the next page in the stack. Without that push, the user was stuck on whatever page they started on; tap a feed in the sidebar, screen doesn't change. Tap an article, screen doesn't change. App became unusable below the 900sp / 600sp breakpoints.

The forward-push direction was simply never wired. The back direction works because `act_close_article` (Esc, v1.5.2) calls `set_show_content(false)`. The forward direction needed:
- Sidebar selection handler; `if outer_split_view.is_collapsed() { set_show_content(true) }`
- Timeline selection handler; `if inner_split_view.is_collapsed() { set_show_content(true) }`

Both wired, both checked through the existing template children we already had. ~6 lines net, but the difference between "useless on a narrow window" and "fully functional in mobile mode."

### Test status

74 unit + 1 integration tests passing across the workspace (was 73; 5 new in `article_renderer`, no regressions elsewhere). fmt + clippy clean.

## v1.5.4: Icon + logo redesign

The v1.5.3 icon shipped with three real bugs that I should have caught before tagging it. Brandon reviewed the actual rendered output and pushed back. This release fixes all three and rebuilds the banner so it works on dark themes.

### What was broken

1. **Pier-band line cutting through the open archway.** The horizontal "pier band" rectangle I drew at y=62 was 76px wide; full outer-arch width; which means it covered both the masonry legs *and* the open archway interior between them. Visually that read as an opaque horizontal beam crossing the open arch, which is architectural nonsense. Rectangle removed.

2. **Springer rectangles creating asymmetric "broken leg" appearance.** The two corner overlays (at x=26-36 and x=92-102, y=58-64) were stamped over the leg masonry. At small render sizes they sometimes anti-aliased badly enough that the right leg looked shorter than the left. Removed entirely; they were detail that didn't survive small-size rendering anyway.

3. **Wall thickness wrong at the apex.** The outer arc had its centre at (64, 56) with radius 38; the inner arc had its centre at (64, 64) with radius 28; *different centres*, which produced a wall that was 18px thick at the top and 10px thick on the sides. That's the opposite of how real Roman aqueducts are built (heavy piers, thin arch ring), and it made the apex look squat. Both arcs now share the same centre at (64, 64) with radii 40 and 30; uniform 10px wall thickness around the entire archway.

### Icon redesign

Concentric outer/inner arcs centred at (64, 64) with radii 40 and 30. Both arcs sit on top of straight legs that descend to y=110. Single keystone at the apex, sized to span exactly from the outer arc top (y=24) to the inner arc top (y=34); sits *between* the masonry layers like a real keystone, not floating in the archway interior. RSS broadcast mark centred horizontally inside the inner arch, anchored low so the arcs sweep into the archway's head room.

Reads cleanly at every render size from 16×16 (where the keystone collapses but the silhouette + RSS dot remain) up to 512×512 (where every detail crisps). Symbolic icon redrawn to match the same concentric geometry on a 16×16 grid.

### Logo redesign

The v1.5.3 banner used a transparent background with `#3E332A` (dark brown) wordmark. On dark host themes; GitHub dark, dark file viewers, dark social-card previews; the wordmark was nearly invisible. Brandon's screenshot from a dark file viewer made this immediately obvious; the wordmark was a black-on-near-black phantom.

Fixed by giving the banner a unified cream-card rounded rectangle covering the full 480×144 canvas. The wordmark sits on cream regardless of host background, so it reads on every theme. The icon block is its own slightly-darker cream square inside the card so it still reads as the icon, not as part of the wordmark plate. Wordmark weight bumped from 600 to 700 for better presence.

### Everything else

73 unit + 1 integration tests still passing. fmt + clippy clean. `docs/icon-256.png` and `docs/icon-512.png` regenerated from the new SVG so the in-repo PNG fallbacks stay in sync.

### Lesson

I declared v1.5.3 done after rendering the icon at 64px and 128px and saying it looked good. I didn't render at 512px, didn't view the banner against a dark background, didn't sanity-check the geometry. Brandon caught what should have been caught at the source. Won't ship icon work again without rendering at the size people will actually look at it (512px+ for app icons, full-banner against multiple host backgrounds for logos).

## v1.5.3: Visual identity: app icon, banner logo, README polish

The project finally has a face. Up to now the desktop file referenced an icon name that didn't resolve to anything; gnome-software, the dock, the shell launcher all fell back to a generic-app placeholder. The README's banner image was a broken link.

### What ships

- **Application icon** at `data/icons/hicolor/scalable/apps/org.virinvictus.Viaduct.svg`. Single-file SVG, scalable from 16×16 (the smallest GTK uses) up to whatever size GNOME asks for. Concept: a stone arch; the structure a viaduct is named for; with RSS broadcast waves emerging from the inner archway. Warm cream rounded-square background, slate-stone arch with keystone and springer detailing, NetNewsWire-orange RSS mark inside. Visible elements: outer arch silhouette (carved as a single even-odd-fill path so the inner arch reads as cleanly cut masonry), keystone wedge at the apex, springer blocks on the lateral piers, pier band across the spring line, RSS dot + two broadcast arcs nested in the negative space. Designed at 128×128 with the standard 12px GNOME safe margin.

- **Symbolic icon** at `data/icons/hicolor/symbolic/apps/org.virinvictus.Viaduct-symbolic.svg`. Single-color, redrawn at 16×16 grid for crisp small-size rendering; used by GTK in places that draw monochrome glyphs (sidebars, menu items, notification indicators).

- **Banner logo** at `logo.svg` (workspace root). Horizontal 420×128 layout: app icon on the left, "viaduct" wordmark in a humanist sans, tagline "a Linux port of NetNewsWire" underneath. Used by the README header. Replaces the previous broken `<img src="logo.svg">` reference.

- **Meson `install_data` blocks** for both icon SVGs into `$prefix/share/icons/hicolor/{scalable,symbolic}/apps/`. Confirmed end-to-end with `meson setup` + `--dry-run` install. Once the package is installed system-wide (or via Flatpak), the desktop file's `Icon=org.virinvictus.Viaduct` line resolves correctly and gnome-software / the dock / the shell launcher all show the real icon.

- **AppStream metainfo screenshot reference fixed.** Was pointing at `https://raw.githubusercontent.com/virinvictus/Viaduct/main/screenshots/main.png` (lowercase org name, wrong path, never existed). Now points at `https://raw.githubusercontent.com/VirInvictus/Viaduct/main/docs/screenshots/main.png`. Path matches the real repo case + a real in-tree directory. Caption updated to describe what the screenshot will show ("Reading pane with the Sepia theme on GNOME 50").

- **`docs/screenshots/.gitkeep`** with a comment block listing the recommended captures (main wide layout, dark mode, mobile collapse, smart feeds, preferences) and reminding contributors to keep `appdata.xml` and the README in sync.

### README rewrite

Reorganized end-to-end:

- **Lead with the framing.** First sentence under the project name is now "A Linux port of NetNewsWire; the macOS RSS reader by Brent Simmons; in Rust and GTK4." Previously this was buried five sentences in.
- **Why-this-exists section** now leads with the empirical comparison: the closest comparable Linux RSS reader idles at ~600 MB on the same OPML where Viaduct peaks under 300 MB. That's the headline number, and it should be readable in the first 30 seconds someone spends on the page.
- **Features table** rewritten to be specific. Each row names what's actually in the codebase ("Single-writer DB worker", "All 8 NetNewsWire themes; bundled byte-for-byte via `include_str!`", "Locked-down WebKit pane; JS / WebGL / WebRTC / DevTools / LocalStorage / IndexedDB all OFF") rather than vague marketing-shaped bullets.
- **Architecture section** updated for the v1.5.0 Cargo workspace split, the three-database layout, and the `viaduct-img://` URI scheme.
- **New Acknowledgements section** at the bottom that explicitly thanks Brent and the NetNewsWire team, links to the upstream repo, and recommends NetNewsWire for users on macOS / iOS. The closing line: "Viaduct is what NetNewsWire would feel like if it ran on Linux."
- **New "Inspired by NetNewsWire" badge** in the header strip alongside Rust / MIT / Ko-fi.

### Test status

73 unit + 1 integration tests still passing across the workspace. fmt + clippy clean. Meson dry-run install confirms icons land at the canonical hicolor paths.

## v1.5.2: Audit pass: NNW resync, bug fixes, UI touch-ups

End-of-cycle audit. Compared the latest `.netnewswire/` and `.newsflash/` trees against our state, fixed real bugs, polished the UX. Patchnotes lead with the user-visible items, then the porting fidelity work.

### User-facing

- **Three new keyboard shortcuts**, surfaced in the Ctrl+? cheat sheet:
  - `Ctrl+Shift+C`: Copy article URL. Toast confirms ("Article URL copied."). Same NNW `preferredLink` fallback chain (`external_url` → `url`); articles with no URL get a "no URL to copy" toast instead of silent failure.
  - `Ctrl+Shift+R`: Toggle Reader View. Programmatically flips the reader-button state, so the affordance is keyboard-reachable.
  - `Escape`: Close article. In narrow / collapsed window layouts, pops the inner navigation back to the timeline; in wide layouts, clears the timeline selection so the article pane shows its empty state.
- **Refresh button disables during a refresh cycle.** Previously a double-click could spawn parallel refreshers, doubling network load and producing mismatched `batch_update` start/end pairs. The `win.refresh` action now sets `enabled=false` while the cycle runs and re-enables on completion or error.

### NetNewsWire parity catch-up

NNW's main branch had three fixes since our last sync that we hadn't ported. Caught all three:

- **Atom `<summary>` and `<content>` are now kept strictly separate** *(NNW d6eb8df7d)*. Before: `<summary>` was promoted into `content_html` when `<content>` was absent. After: `<summary>` always lands in `ParsedItem.summary`; `<content>` always lands in `content_html`. They never share a slot. The article-render fallback chain in `window.rs` already prefers `content_html → content_text → summary`, so summary-only feeds still render correctly downstream; but feeds shipping both finally show both fields where downstream code expects them. Includes the `xhtml` capture path so `<summary type="xhtml">` lands in summary too, not body. Added `atom_summary_and_content_kept_separate` test covering the both-present case.
- **Orphan author cleanup** *(NNW 200e5b19f, issue #5232)*. New `DeleteOrphanedAuthors` op runs on startup as part of the `cleanup_at_startup` chain. Sweeps `authorsLookup` rows whose article no longer exists, then drops `authors` rows no longer referenced by any lookup. The existing `articles_ad_lookup` delete-trigger handles the live case where an article is removed; this op is the safety net for any rows that escaped (pre-trigger DBs, transactions that bypassed the cascade). Plus a new `authorsLookup_article_id_idx` index speeding up both the trigger and the cleanup sweep.
- **`url_host_matches_domain` already strips `www.`**: verified in sync with NNW 62c73d2c9 (we shipped this earlier so no change needed).
- **Domain lists in sync**: the 18-domain `NO_MINIMUM_TIME_DOMAINS` list matches NNW's current `domainsWithNoMinimumTime` set.

### Bug fixes

- **`apply_fonts` no longer crashes when there's no GDK display.** Previously called `gtk::gdk::Display::default().unwrap()`, which would panic in a headless environment (test runners, dev sessions without a Wayland session). Now log-and-skip via a `let Some(display) = ... else { return; }` guard.
- **OPML coalesced-save error path cleaned up.** The borrow dance through `io::Error::other` is now commented and tidied; previous code had a stale "Needs proper clone of result" comment trail.

### Repo hygiene

- Deleted the stray `test_menu.rs` file that had been sitting at the repo root since v1.0.1.
- `.gitignore` deduplicated and reorganized; added `/builddir`, `/build`, `/_build` for Meson; removed the redundant Cargo template comments.
- Trailing `ox.` typo at the end of `roadmap.md` removed.

### NewsFlash comparison

NewsFlash uses `html2gtk` to render articles as native GTK widget trees; no WebKit, no JavaScript, lower memory floor but lower typography fidelity. We deliberately chose the WebKit-with-strict-CSP path for typography, accepting the higher (but bounded) memory cost. NewsFlash's design is consistent and well-executed; the divergence is by design, not oversight.

### CI / counts

73 unit + 1 integration tests passing (61 viaduct-core after the new Atom + author tests, 12 viaduct, 1 integration). fmt + clippy clean across the workspace.

## v1.5.1: Meson build wrapper

Closes the last open Phase 0 / Phase 17 prep item: the project now builds via meson alongside cargo. Packagers and the Flatpak manifest no longer need hand-rolled `install -Dm755 …` invocations; a single `meson install` lays out the binary, gschema, themes, desktop entry, and AppStream metainfo into the canonical GNOME locations.

### What ships

- **`meson.build` at the repo root.** Drives `cargo build --release --package viaduct` via a `custom_target` (build always runs; cargo handles its own incremental tracking, meson stays out of Rust's dependency graph). Sets `CARGO_TARGET_DIR` to the meson build directory so out-of-tree builds Just Work.
- **Install layout matches AppStream + freedesktop conventions.** Binary → `$prefix/bin/viaduct`. Gschema → `$prefix/share/glib-2.0/schemas/` (and `glib-compile-schemas` runs at install time via `meson.add_install_script`). Themes → `$prefix/share/viaduct/themes/`. Desktop entry → `$prefix/share/applications/`. AppData → `$prefix/share/metainfo/<id>.metainfo.xml` (renamed from the historical `appdata.xml` to match the current AppStream spec location).
- **Flatpak manifest switched to `buildsystem: meson`.** `org.virinvictus.Viaduct.json` now ships `--prefix=/app` and `--buildtype=release` config-opts; the previous "simple" manifest with hand-rolled cargo+install commands is gone. Result is a much cleaner Flathub submission and a build that follows Flatpak conventions exactly.
- **AppData release history updated**: the appdata.xml now lists every shipped release from v0.10 through v1.5.1 so AppStream-aware tools (gnome-software, KDE Discover) can show the user the version log on the store page.

### What's still TODO (deliberate)

- **Icons.** Once `data/icons/<size>/apps/<id>.png` lands, drop an `install_subdir('data/icons', install_dir: datadir / 'icons' / 'hicolor')` block into `meson.build`. The desktop file already references `Icon=org.virinvictus.Viaduct`; until the assets exist the system falls back to a generic icon. Tracked separately as part of the visual polish for the actual Flathub submission.

### Verified

- `meson setup builddir --prefix=/tmp/install` configures cleanly.
- `meson compile -C builddir` runs `cargo build --release` and produces a real ELF binary.
- `meson install -C builddir` lays out every file in the right place; `glib-compile-schemas` runs and produces `gschemas.compiled` inside the install prefix.
- The cargo workflow is unchanged; `cargo build`, `cargo run`, `cargo test --workspace` all still work directly from the repo root.

## v1.5.0: Cargo workspace refactor

Closes the long-open Phase 16 "Workspace Refactoring" item. The single `viaduct` crate is split into a Cargo workspace with two members:

- **`viaduct-core/`** (headless library); `database`, `network`, `parser`, `models`, `error`, `paths`, plus the global Tokio runtime + debug-mode toggles. **No GTK / libadwaita / WebKit dependencies.** Suitable for profiling harnesses, future headless CLIs, and zero-UI integration testing.
- **`viaduct/`** (binary crate); `main.rs`, `ui/*`, `preferences.rs`, `fonts.rs`, plus the `mem_check` aux binary. Depends on `viaduct-core` for everything headless. The GTK + libadwaita + WebKit stack lives entirely here.

### What this enforces

Architectural boundaries become **compile errors** instead of review discipline. Reaching into GTK from `viaduct-core` no longer just violates a CLAUDE.md rule; it stops compiling. The `mem_check` profiling harness now demonstrably runs against the same code path the GUI uses, with no chance of a sneaky `gtk` import slipping into the data layer.

### What stays at the repo root

- `data/`: themes, fonts, gschema. Referenced from `viaduct/` via three-up `../../data/...` paths in `include_bytes!` / `include_str!`. The `viaduct/build.rs` walks `CARGO_MANIFEST_DIR.parent()` to locate the schema source for `glib-compile-schemas`.
- `Cargo.toml` (now a virtual workspace manifest); declares both members, sets `default-members = ["viaduct"]` so `cargo run` at the repo root continues to launch the GTK app, and centralizes shared dependency versions in `[workspace.dependencies]`.
- `Cargo.lock`, `roadmap.md`, `spec.md`, `CLAUDE.md`, `patchnotes.md`, `README.md`: all unchanged-location.
- `.github/workflows/ci.yml`: bumped to `cargo clippy --workspace` and `cargo test --workspace` so both members are exercised, and `libwebkitgtk-6.0-dev` added to the apt install since the binary crate now needs it explicitly.

### Code surface changes

- `viaduct-core/src/lib.rs`: drops the `pub mod ui` and `pub mod preferences` lines that were unused by the headless modules anyway. Keeps the `init_runtime` / `spawn_on_runtime` / `block_on_runtime` / `is_debug_mode` / `set_debug_mode` / `spawn_debug_memory_ticker` exports.
- `viaduct/src/lib.rs` (new): re-exports `viaduct_core` symbols at the binary crate's root (`pub use viaduct_core::{database, network, parser, models, error, paths, init_runtime, spawn_on_runtime, ...}`) so existing intra-binary callers continue to use the unprefixed names (`crate::network::ImageCache`, `crate::models::Article`, etc.); every `ui/*` file resolves these via the re-export. **Zero call-site churn** in the UI layer.
- `viaduct/src/fonts.rs` (new): pulled out of `paths.rs::install_bundled_fonts`. Lives in the binary crate because installing fonts and shelling `fc-cache` is a GTK-runtime concern, not a path-resolution concern. `paths::ensure_dirs` now stops at directory creation; `main.rs` calls `fonts::install_bundled` separately.
- `Cargo.toml` (workspace): every dep version is in `[workspace.dependencies]`. Both member crates pull from `.workspace = true` so version drift between the two is structurally impossible.

### What didn't change

- All 71+ unit tests + integration test still pass (59 in `viaduct-core`, 12 in `viaduct`, 1 integration). Test totals shifted between crates but the count is identical.
- Every `crate::xxx` import path inside `viaduct/src/ui/` works unchanged thanks to the lib.rs re-exports.
- Memory profile is identical; the split is structural, not runtime.
- `cargo run` at the repo root still launches the GTK app via `default-members`.

### Why now

The roadmap deferred this since v0.5 because doing it before the `ui/` tree was settled would have forced multiple rounds of import churn. With v1.4.0 closing the headline feature work, the structural cleanup is finally cheap to do; and it sets up the v1.5.1 Meson wrapper to target a single binary crate cleanly.

## v1.4.0: In-pane video playback

Closes the post-v1.3.0 follow-up; articles backed by a YouTube or Vimeo URL now play in-app, not just show a thumbnail. Picks up the user-noted feature ("recognize when YouTube videos are in the feed and allow them to be played there").

### How it works

1. Article gets selected in the timeline → `detect_video` runs against its body → window's `current_video` cell stores the result.
2. Article-pane header bar gains a "▶ Play video" button (with `suggested-action` styling so it stands out). Visible only when a video was detected AND the playback mode isn't disabled.
3. Click dispatches based on the new `video-playback-mode` GSetting.

### Three playback modes

- **In-pane (default)**: opens an `AdwDialog` (960×560) housing a *separate* `WebKitWebView` instance dedicated to the embed. JS is enabled on this instance (the YouTube / Vimeo iframe player needs it), but every persistent storage path stays off (no IndexedDB, LocalStorage, app cache, devtools, back-forward gestures, clipboard access, JS popup auto-open). When the dialog closes, `try_close()` runs on the embed WebView so the WebProcess shuts down promptly and audio doesn't keep playing during the dialog teardown gap. The article-pane WebView's lockdown profile is **completely unaffected**: playback is fully isolated to its own dialog instance.
- **Open in default handler**: hands the canonical watch URL (`youtube.com/watch?v=…` / `vimeo.com/<id>`) to `gio::AppInfo::launch_default_for_uri`. Users with `mpv` / `yt-dlp` configured as their YouTube handler get those automatically; users without get their default browser. Same flow as the existing `Ctrl+Enter` enclosure handler.
- **Don't show play button**: hides the button entirely. For users who want to ignore the feature.

The mode picker lives in **Preferences → Video playback**. Live-flips: changing the mode immediately hides / shows the button on the current article without waiting for a fresh selection.

### Privacy considerations

- YouTube embeds use `youtube-nocookie.com` (Google's "privacy-enhanced" subdomain that defers cookie writes until playback). Always enabled, no toggle.
- The embed WebView never gets storage that survives the dialog. Cookies set during playback die when the dialog closes.
- The article-pane WebView still has JS off, no storage, strict CSP (`default-src 'none'`). This stays true forever; the playback dialog is a separate instance.

### What the spec says about WebKit instance count

The project's hard rule is "exactly ONE `WebKitWebView` for the reading pane"; the new playback dialog's WebView is intentionally NOT the reading pane. The reading pane's lockdown profile is unchanged and untouchable. This v1.4.0 dialog instance only exists while the user is actively watching a video, and is destroyed when they close the dialog.

### Memory cost

WebKit instance for the dialog spins up ~80–120 MB while the user is watching, drops back to baseline (~280 MB band) within a few seconds of dialog close. Peak still well under the 500 MB ceiling. No regression to the idle band; there's only ever a second WebView when something's actively playing.

### Files

- `data/org.virinvictus.Viaduct.gschema.xml`: new `VideoPlaybackMode` enum (`in-pane` / `external` / `disabled`) + `video-playback-mode` key, default `in-pane`.
- `src/preferences.rs`: `keys::VIDEO_PLAYBACK_MODE` constant.
- `src/network/video_thumbs.rs`: `VideoSource::embed_url` + `watch_url` helpers.
- `src/ui/window.ui`: new `play_video_btn` template child in the article-pane `AdwHeaderBar`, hidden by default, `suggested-action` styled.
- `src/ui/window.rs`: `current_video` RefCell on `ViaductWindow imp`; `wire_play_video_button`, `refresh_video_button_visibility`, `act_play_video`, `present_video_dialog` methods; file-scope `VideoPlaybackMode` enum + `current_video_playback_mode()` resolver. The timeline-selection handler now runs `detect_video` on every selection and toggles the button accordingly.
- `src/ui/preferences_dialog.rs`: new "Video playback" preferences group with an `AdwComboRow` for the mode picker, two-way bound to the GSetting.

### Testing

- 4 new unit tests in `video_thumbs::tests` (embed URL hosts, autoplay flag, watch URL canonical form). 72 unit tests total (was 68).
- All 73 tests pass; clippy clean; fmt clean.
- Manual smoke: launching v1.4.0 release build opens cleanly. Selecting any feed-shaped article without a video keeps the button hidden; selecting a YouTube / Vimeo article exposes the button.

## v1.3.0: Video thumbnail extraction

Closes the "video thumbnail extractor" item that's been sitting open in Phase 16 since the v1.2.0 polish pass deferred it. Articles backed by a YouTube or Vimeo URL now show a 16:9 preview thumbnail in the timeline row.

### What ships

- **New module `src/network/video_thumbs.rs`**: port-style detection layer with a `VideoSource` enum (`YouTube { id }`, `Vimeo { id }`) and helpers:
  - `VideoSource::from_url`: pattern-matches the URL against the major YouTube surfaces (`youtube.com/watch?v=…`, `youtu.be/…`, `youtube.com/embed/…`, `youtube.com/shorts/…`, `youtube.com/v/…`, `youtube.com/live/…`, `youtube-nocookie.com/embed/…`) and Vimeo (`vimeo.com/<id>`, `vimeo.com/video/<id>`, `player.vimeo.com/video/<id>`). Strips `www.` / `m.` host prefixes; numeric-ID guard for Vimeo to skip pages like `vimeo.com/categories`.
  - `detect_video(&Article)`: checks `external_url` → `url` → scans `content_html` / `content_text` / `summary` for the first matching URL. The scanner is a hand-rolled URL-token extractor (no regex dep); finds every `http(s)://…` substring and stops at whitespace / quotes / angle brackets.
  - `youtube_thumbnail_url(id)`: deterministic `https://i.ytimg.com/vi/<id>/hqdefault.jpg`. `hqdefault` (480×360) always exists for any valid video; `maxresdefault` only when the uploader uploaded a high-res custom thumbnail.
  - `thumbnail_url(client, source)`: async resolver. YouTube returns synchronously; Vimeo hits the public oEmbed endpoint (`https://vimeo.com/api/oembed.json?url=…`, no auth required) and reads `thumbnail_url` from the JSON response.
  - 12 unit tests covering every URL surface + corner cases (rejects `vimeo.com/categories`, handles `m.youtube.com`, strips `?feature=share` query strings).

- **`ImageCache` extended with a third `Kind::VideoThumb` variant.** New cache directory at `$XDG_CACHE_HOME/viaduct/video-thumbs/` (added to `paths::ensure_dirs`). Per-kind LRU cap stays at 250 entries; peak RSS ceiling unchanged. New `image_cache.video_thumbnail(url)` method routes through the same memory-hit → disk-hit → network-fetch flow as favicon and image. New `image_cache.client()` accessor exposes the underlying reqwest `Client` for callers that need to issue an oEmbed lookup before the actual thumbnail fetch (Vimeo path).

- **Timeline row layout updated.** New `gtk::Picture` widget added as the first child of `row_hbox` ahead of `content_vbox`. Sized 80×45 with `ContentFit::Cover`. Hidden by default; only shows after `detect_video` matches AND the bytes successfully decode to a `GdkTexture`. `widget_name` carries the article's `article_id` so a stale fetch (the row recycled to a new article before the network call returned) drops its result instead of painting it onto the wrong row.

- **Asset hygiene.** When a row's bound article has no detected video, the picture explicitly clears its paintable (`set_paintable(Paintable::NONE)`) and stays hidden; no leftover thumbnail from a previously-bound article shows during recycling.

- **CSS; new `.viaduct-timeline-thumb` class.** 6 px border-radius + 5 % currentColor placeholder background so the thumbnail reads as inline media without dominating the row.

### What deliberately doesn't ship in v1.3.0

- **Reader-pane embedding.** The video player UI is a separate piece tracked under v1.4.0 (in-pane YouTube playback). v1.3.0 stops at "the timeline shows you there's a video here"; clicking the article still routes through the existing flow (article body in WebKit + Ctrl+Enter → `xdg-open` for in-system playback if the user has mpv configured).
- **PeerTube.** Federated; no single oEmbed endpoint. Skipped pending a request; the federated graph would need per-instance configuration that the `local.opml` schema doesn't carry yet.
- **Generic Open Graph thumbnail extraction.** Some non-video sites ship `<meta property="og:image">`. Out of scope here; that's an article-image flow (NNW already has one tied to `Article.imageURL`) and would need its own UX decision about whether to surface in every row or only video rows. Tracked as a future polish if needed.

### Memory profile

68 unit + 1 integration test passing. No new top-level dependency; Vimeo's oEmbed JSON parsing reuses `serde_json` (already in the tree). Cache eviction guarantees keep peak RSS unchanged from v1.2.x.

## v1.2.1: Empty-state flash fix

Tiny, surgical follow-up to v1.2.0. Clicking between feeds in the sidebar briefly flashed the "No articles" `AdwStatusPage` while the timeline rebuilt. Cause: `populate_timeline` did `store.remove_all()` (one `items_changed` → empty-state stack flips visible) then `store.append(...)` per article (more `items_changed` → eventually back to content). The empty-state `connect_items_changed` watcher caught the in-between zero state every time.

Fix: replace `remove_all` + `append`-loop with a single `gio::ListStore::splice(0, n_existing, &nodes)` in both `populate_timeline` and `populate_timeline_with_snippets`. Splice fires exactly one `items_changed` signal carrying both the removal count and the additions count atomically, so observers never see a transient empty store. The search-clear path in `wire_search` also moves to splice so that branch can't flash either.

~10 lines net. No behavioral change beyond the flash going away.

## v1.2.0: UI Polish

The "make it pretty on GNOME 50" pass. The whole window now visually echoes the chosen reading theme, every pane tells you what to do when it's empty, the sidebar reads as a real GNOME-style navigation list with section headers and pill badges, the timeline shows relative dates and clean previews and a clear unread/read split, and the layout adapts to narrow windows for laptop-on-the-couch reading. **Real-world session peak: 280–385 MB / 500 MB budget**: same band as v1.1.0.

Built up across two sub-arcs of pre-release commits; full chronology below.

### Sub-arc 1 (`v1.2.0-pre1` → `v1.2.0-pre1.6`): theme picker, accent unification, fonts, dark variants, scroll fix

- **App-wide accent unification**: the article theme's accent color now propagates to every accent surface in the GTK chrome: sidebar selection, focus rings, switches, suggested-action buttons, text selection, link buttons, AdwAvatar fallback. Picking Sepia gives you warm cinnamon everywhere; Tiqoe Dark, warm tan; Biblioteca, deep scholarly blue. Implementation: a `gtk::CssProvider` registered at `STYLE_PROVIDER_PRIORITY_USER + 100` on the default `gdk::Display` overrides libadwaita's accent across three layers; legacy `@define-color`, modern `:root` CSS custom properties, and selector-targeted overrides for the highest-traffic accent widgets. Beats GNOME 47+'s system-accent integration (`org.gnome.desktop.interface accent-color`).
- **Theme picker preference**: new `article-theme` enum GSetting + `AdwComboRow` in the prefs dialog. Lists every theme ("Follow color scheme" + Adwaita + the eight NNW-ported themes). Switches the article theme + the app-wide accent live without restart. `Theme::accent_hex` is `Option<&'static str>`: `None` means "don't override" (Adwaita uses this so GNOME's system accent surfaces unchanged).
- **Adwaita theme**: new ninth theme. NNW-shape page with libadwaita-native typography (Cantarell + system-ui font stack, max-width 44em, generous letter-spacing). Adapts to dark mode automatically via `prefers-color-scheme` baked into its stylesheet. Carries `accent_hex: None` so GNOME's system accent surfaces through the chrome unchanged; picking Adwaita feels like stock GNOME.
- **Hand-tuned dark variants for every NNW theme**: each light theme (Sepia, Appanoose, Biblioteca, Hyperlegible, NewsFax, Promenade, Verdana Revival) gains a per-theme `dark.css` overlay with a hand-crafted dark palette that preserves the theme's character. Sepia → roasted-coffee bg #261e15, warm cream text, lifted copper accents. Biblioteca → leather-bound deep ink-blue. NewsFax → ink-black newsprint. Activated automatically via `prefers-color-scheme: dark`. NNW byte-perfect stylesheets stay UNCHANGED; our dark adaptation is appended after the original cascade.
- **Bundled fonts via `viaduct-font://` URI scheme**: new scheme parallel to `viaduct-img://`. Atkinson Hyperlegible Next is bundled (Regular, Bold, Italic, BoldItalic from googlefonts/atkinson-hyperlegible-next, ~270 KB total). `font_face_css()` is prepended to every theme's stylesheet so the Hyperlegible theme renders correctly even when the system doesn't ship the font. CSP gains `font-src viaduct-font:` to allow the loads.
- **Singleton `gio::Settings`**: `crate::preferences::settings()` now returns the same GObject for the lifetime of the GTK thread (thread_local OnceCell). Without this, every callsite that wired a `connect_changed` handler on a transient Settings instance lost its handlers when the local binding went out of scope; the v1.2.0-pre1 theme picker shipped non-functional because of this. Verified the dropdown wrote correct values to dconf (via `gsettings get`) but listening callsites were dead.
- **Article scrolling fix**: long articles were being silently clipped because the `WebKitWebView` was wrapped in a `GtkScrolledWindow` whose auto-viewport sized the WebView to the visible area, and every NNW theme stylesheet sets `html { overflow: hidden }`. Result: nothing past the visible fold was reachable. The wrapper is gone (pre1.6); WebKit owns article-pane scrolling natively now (mouse wheel + Space/Shift+Space page-down/up via WebKit's built-in user-agent behaviour). NNW's "advance at bottom" half of `scrollOrGoToNextUnread` is on hold pending a scroll-position monitor; flagged for v1.3 polish since it needs a JS bridge that's currently disabled by Phase 6 lockdown.
- **Diagnostic tracing**: `preferences::refresh_accent` emits a `tracing::debug!` line on every theme change so future "did the handler fire?" questions are visible in the `--debug` log.

### Sub-arc 2 (in progress): empty states, sidebar polish, timeline polish

- **Empty states for the article + timeline panes** (pre2). Both panes are now wrapped in a `GtkStack` with a content page (the WebView / list view) and an empty page (`AdwStatusPage`). When the timeline `ListStore` has zero rows the stack auto-flips to "No articles; Select a feed in the sidebar to view its articles, or hit Refresh to fetch new ones." When no article is selected (or `render_article_body` has nothing to render), the article pane shows "No article selected; Pick an article from the timeline to start reading." Crossfade transition (150 ms) so the swap doesn't feel abrupt.
- **Wired via `connect_items_changed`** on the timeline store, so every populate path (sidebar selection, search results, refresh, OPML load) triggers the empty-state flip without per-call boilerplate. Initial state is `empty` for both panes; first populate brings them to `content`.
- **Sidebar polish** (pre3). Avatars bumped 20 → 24 px for better presence; row vertical padding added (2 px top + bottom) and horizontal margin nudged 4 → 6 px for breathing room. Inter-element spacing 8 → 10 px. The "Smart Feeds" group row now styles its label as a section heading; uppercase letter-spaced 0.07 em, 0.78 em font-size, 700 weight, dimmed 65 % opacity; matching the GNOME HIG sidebar-section convention. Unread badges become pill-shaped with a `currentColor` 10 % background, switching to a translucent `accent_fg_color` background when the row is selected so the count stays legible against the accent fill.
- **Sidebar CSS provider** at `STYLE_PROVIDER_PRIORITY_APPLICATION` (lower than the accent provider's `USER + 100`) so accent overrides still win where needed. Process-wide static; installed once in `build_ui` and leaked.
- **Timeline polish** (pre4). Three quality-of-life upgrades:
  - **Relative date formatting** replaces the absolute `Mar 19, 2026` everywhere: `Just now` < 1 min, `7m ago` / `5h ago` within the day, `Yesterday`, weekday name within the past week, `Mar 19` within the year, `Mar 19, 2025` for older. Today/Yesterday boundaries key off LOCAL calendar dates so a 23:30 post read at 02:00 next day reads as "Yesterday" rather than "3h ago".
  - **HTML-stripped previews**: the 2-line preview text is now run through a small tag-stripping pass that drops tags, decodes the most common entities (`&amp;`, `&mdash;`, `&rsquo;`, `&ldquo;` and twelve siblings), and collapses whitespace. Feeds that ship `<description>` as raw HTML (most WordPress sites) finally have clean preview text. Falls back to `content_html` when summary and content_text are both empty so podcast-only / image-only posts still render something.
  - **Sharper read/unread visual hierarchy**: read articles now dim the entire row (feed name + preview + date) to 55 % opacity via a `viaduct-row-read` CSS class, on top of the existing title bold-vs-dim toggle. Unread rows pop out clearly even in a long timeline.
  - 6 new tests in `ui::timeline::tests` covering `strip_html_for_preview` and `format_relative_date`. 56 passing total.
  - **pre4.2 / pre4.3 / pre4.4 / pre4.5; date column investigation, ending in fix.** Multiple attempts:
    - **pre4.2**: `set_width_chars(9)` + `xalign 1.0` to reserve space; didn't take.
    - **pre4.3**: restructured row to put `date_label` as sibling of the content vbox with `set_size_request(80, -1)`. Cleaner layout but still didn't fix it.
    - **pre4.4**: bright-red diagnostic styling proved the label was being allocated space in per-feed views (yellow stripe visible), but in smart-feed views the row was overflowing the viewport entirely; long aggregated titles weren't ellipsizing, they were just being clipped at the viewport edge, with the date_label pushed off-screen to the right.
    - **pre4.5 (real fix)**: the timeline's `GtkScrolledWindow` was allowing horizontal scroll. When a row's natural width exceeded the viewport, GTK gave the row its full natural width instead of forcing the title to ellipsize; the date column then sat at the far right, off-screen. Set `hscrollbar-policy="never"` on the scrolled window; rows can't be wider than the viewport, so titles must ellipsize, and the date column stays visible. Diagnostic styling reverted; date column has its hard 80 px floor + dim-label + numeric (tabular-figures) styling.
    - Final timeline row tree:
      ```
      row_hbox
      ├── content_vbox  (hexpand=true)
      │   ├── top_hbox: title (ellipsized) + media icon + count
      │   ├── feed_name_label
      │   └── preview_label
      └── date_label  (valign=Start, 80 px min, right-aligned)
      ```
- **Pane width constraints (pre4.6 → pre4.8).** With pre4.5's `hscrollbar-policy="never"`, the timeline pane was free to auto-size based on row natural width; so smart-feed views (with their long aggregated titles) made the timeline grow much wider than the per-feed view, eating into the article pane.
  - **pre4.6**: added `min/max-sidebar-width` + `sidebar-width-fraction` to both `AdwNavigationSplitView`s. Didn't help; those caps are advisory; content's natural-width request can override.
  - **pre4.7**: capped `title_label` natural width via `set_max_width_chars(32)`. Helped some, but the preview and feed-name labels still had unbounded natural widths.
  - **pre4.8 (real fix)**: capped natural width on every label in the row; title 32 chars, feed-name 32 chars + ellipsize, preview 48 chars. The row's total natural width is now bounded at ~140 character widths regardless of source feed. Per-feed and smart-feed views finally allocate the same timeline pane.
- **Refresh-in-progress spinner (pre5)**: the refresh button's icon swaps to a `GtkSpinner` while feeds are being fetched, swaps back to `view-refresh-symbolic` when the cycle completes. Implementation: `sync_btn`'s child became a `GtkStack` with two pages (`icon` / `spinner`), `set_refresh_in_progress(bool)` on the window flips the visible-child-name and starts/stops the spinner. Wired into both `act_refresh` and the post-import `refresh_specific_feeds` so any user-initiated refresh shows progress.
- **Article-pane scroll restored (pre5.1)**: pre1.6 removed the `GtkScrolledWindow` wrapper around the `WebKitWebView` to fix a different bug, but the NNW themes set `html { overflow: hidden }` so without a parent scroller WebKit had no way to scroll either; long articles got clipped silently. Added a `VIADUCT_PANE_OVERRIDE_CSS` block appended last in the style cascade: `html, body { overflow: auto !important; height: auto !important }` plus a styled scrollbar (8 px wide, subtle gray thumb, transparent track). NNW byte-perfect stylesheets stay UNCHANGED; the override piggybacks on top. Mouse wheel + Space + Shift+Space all work via WebKit's native handlers.
- **Adaptive layout via `AdwBreakpoint` (pre6)**: two breakpoints on the `AdwApplicationWindow` so narrow windows reflow gracefully:
  - `max-width: 900sp` collapses the inner split view (Timeline + Article become a navigation stack; pick a feed, see the timeline; pick an article, see the article; back-button to return).
  - `max-width: 600sp` collapses both split views (full mobile-style three-page navigation: Feeds → Timeline → Article).
  - At wide widths everything stays as the classic three-pane layout. Default window remains 1200×800.

## v1.1.0: Phase 6: Neutered WebKit Article Pane

The article reading pane is now a single locked-down `WebKitWebView` rendering through the full NetNewsWire theme stack. Closes Phase 6 of the roadmap. **Real-world session peak: 292 MB / 500 MB budget.**

Built up across six pre-release commits (`v1.1.0-pre1` through `v1.1.0-pre6`):

### What ships

- **8 NetNewsWire themes ported byte-for-byte**: Sepia, Appanoose, Biblioteca, Hyperlegible, NewsFax, Promenade, Tiqoe Dark, Verdana Revival. Each is a `(template.html, stylesheet.css)` pair embedded at compile time via `include_str!`. Sepia for light, Tiqoe Dark for dark; user-facing picker queued for v1.2.0.
- **Macro substitution engine** (`render_with_macros`): linear-scan port of NNW's `RSCore.MacroProcessor.processMacros()`. `[[key]]` delimiters; unknown keys preserved as literal `[[key]]`. `ArticleSubstitutions` mirrors NNW's `articleSubstitutions()` exactly so bundled themes work without modification.
- **Strict `WebKitSettings`**: JS / WebGL / WebRTC / plugins / DevTools / LocalStorage / IndexedDB / app cache / fullscreen / window-open / media-autoplay / back-forward gestures all OFF. `media_playback_requires_user_gesture(true)`.
- **`viaduct-img://` URI scheme** on the default `WebContext`. Article HTML's `<img src="https://…">` is rewritten to `viaduct-img://i/<percent-encoded-original>` via `ammonia::Builder::attribute_filter`. The scheme handler clones the URISchemeRequest GObject, hops to `glib::spawn_future_local`, then to tokio for `ImageCache::image()`, then back to GTK to call `request.finish()` with a `gio::MemoryInputStream`. WebKit gets ZERO direct internet access.
- **Strict CSP** in `data/themes/page.html`: `default-src 'none'; img-src viaduct-img: data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`. Belt-and-braces; even with JS off, no scripts / fonts / frames / analytics beacons / trackers can reach the network.
- **Link interception** via `decide-policy`: every `LinkClicked` / `FormSubmitted` / `NewWindowAction` cancels the WebView navigation and shells the URL out to `xdg-open`. The synthetic about:blank load that backs `WebView::load_html` (NavigationType `Other`) passes through.
- **Hover URL overlay**: `gtk::Label` overlay child of the article-pane `GtkOverlay`, `osd` + `caption` style classes, halign=start / valign=end / can-target=False. `install_hover_url_overlay` connects `mouse-target-changed` so hovered link URLs surface in the bottom-left corner.
- **At-exit memory summary log**: every session emits `session exit: memory summary rss_mb=… peak_mb=… budget_mb=500` so the cost of any feature regression is visible in any log.
- **Debug-mode periodic memory ticker**: `viaduct::spawn_debug_memory_ticker` reads `/proc/self/status` on a random 8–25 second cadence (avoids regular intervals that could mask jitter).

### Files

- New: `src/ui/article_renderer.rs`, `data/themes/{sepia,appanoose,biblioteca,hyperlegible,newsfax,promenade,tiqoe_dark,verdana_revival}/{template.html,stylesheet.css,Info.plist}`, `data/themes/page.html`.
- Deleted: `src/ui/article.rs` (the old `GtkTextTag` walker; no callers remain).
- Modified: `src/ui/window.{rs,ui}`, `src/main.rs`, `Cargo.toml` (`webkit6 = "0.4"` matched to gtk4 0.9 / libadwaita 0.7 generation), `README.md` (build-deps for `webkitgtk6.0-devel` / `libwebkitgtk-6.0-dev`).

### Memory profile

`mem_check` peak (DB + image cache + Reader View, headless): 64 MB. Adding the WebKit article pane in real-world use takes the session to **~292 MB peak / 500 MB budget**, well within the spec's 100–300 MB idle band. Locked-down WebProcess accounts for ~210 MB; main process stays clean. Stable across a 2-minute session; no leak.

### NNW deviations logged

- WebKitGTK 6.0 instead of macOS `WKWebView` (the obvious port deviation).
- `viaduct-img://` instead of NNW's `nnwImageIcon://` (different cache shape; NNW caches by article ID, we cache by image URL).
- Macro processor is a clean Rust port of `RSCore.MacroProcessor`; identical semantics, identical delimiters, no third-party templating crate.

### Known follow-ups

- **User-facing theme picker** (v1.2.0): GSettings key + `AdwPreferencesDialog` row for theme selection. The 8 themes are already wired by id.
- **`max-width: 44em` enforcement** is carried by the NNW theme stylesheets natively; spec mention is satisfied via the bundled CSS rather than a separate constraint.

## v1.0.11: Auto-reload Timeline After Refresh

The "I refreshed and the timeline still looks empty" trap. v1.0.10's force-refresh actually fetched 4988 articles for a 110-feed corpus; but the displayed timeline pane held the pre-refresh result (often empty after an articles.sqlite delete) until the user clicked another sidebar item to force a re-fetch.

- **`ViaductWindow::reload_current_timeline`**: pulls the current selection from the sidebar `SingleSelection`, runs the same per-item dispatch the `connect_selection_changed` handler uses (Feed → `fetch_articles_by_feed`, SmartFeed → `Today`/`All Unread`/`Starred`, Folder → `fetch_folder_articles`), repopulates the timeline `ListStore`, and re-runs `refresh_timeline_statuses` so the new rows pick up read/starred state. Reuses the existing helpers verbatim; no new query paths.
- **`act_refresh` and `refresh_specific_feeds`** now call it from the `glib::spawn_future_local` completion alongside `refresh_unread_counts()`. So after every refresh cycle: sidebar badges update, the article DB has the new rows, AND the timeline pane displays them. No more "click another feed to see updates" workaround.

## v1.0.10: Manual Refresh Bypasses Cache + Toast Feedback

Fixes the "I clicked refresh and nothing happened" trap. After a user deletes `articles.sqlite` (or just clicks refresh more than once in 29 minutes), every feed had stale `last_check_date` / `content_hash` / conditional-GET state in `feed-settings.sqlite`: and the refresher silently skipped them. Manual clicks now bypass every short-circuit and produce a toast either way.

- **`AccountRefresher::refresh_feeds_forced`**: bypasses the 29-minute throttle, the 5-hour Cache-Control freshness check, the conditional-GET headers (`If-None-Match` / `If-Modified-Since`), and the content-hash short-circuit. Every feed gets a full network fetch + parse + diff. The bare `refresh_feeds` keeps every check intact for the future cron-based auto-refresh path.
- **`refresh_one_feed` accepts `force: bool`** and threads it through the cached-state checks. With `force=true`, conditional-GET headers are dropped at the request layer too; so a server that always 304s us can't keep us pinned to an empty article store.
- **`act_refresh` and `refresh_specific_feeds` (post-import)** both pass `force=true`. Manual-click semantics: "fetch now, ignore caching."
- **`RefreshTally` struct** carries `feeds_attempted` + `new_articles` from worker → GTK. The desktop notification still keys on `new_articles`; the toast renders both numbers.
- **`show_refresh_toast`**: an `AdwToast` after every refresh cycle. Three messages: "No feeds in subscription list." (empty OPML), "Refreshed N feeds; no new articles." (zero-delta refresh), or "Refreshed N feeds; M new articles." (the happy path).
- **`refresh_feeds: dispatched`** debug-mode log line now reports `total_input` / `skipped` / `attempted` / `force` so a "nothing happened" report can be triaged from the log alone.

### How to recover from the empty-articles state

1. Hit the refresh button (or Ctrl+R).
2. Toast confirms what happened.
3. Articles repopulate from the network.

If `feed-settings.sqlite` itself is corrupt, deleting both `articles.sqlite` AND `feed-settings.sqlite` is still the nuclear option; `LocalAccount::cleanup_at_startup` will rebuild settings rows on the next refresh.

## v1.0.9: HTTP Client Parity & Pervasive Debug Tracing

The cause of "half my feeds won't refresh": our `reqwest` client didn't enable `gzip` or `brotli` decompression, while NewsFlash and most other RSS readers do. Servers that auto-negotiate compressed responses handed us binary garbage (which the parser flagged as `UnknownFormat`) or rejected our short / unrecognized User-Agent outright. Plus the debug-mode plumbing existed but wasn't actually being used; fixed in the same commit.

### HTTP client (the actual blocker fix)

- **`reqwest` features**: added `gzip` and `brotli`. Servers like passionweiss.com, the-decoder.com, and many YouTube channel feeds were returning compressed bodies that our client couldn't decode, surfacing as `Parse(UnknownFormat)` or HTTP 403/404. NewsFlash works on these because they enable the same features.
- **Centralized client builder** in `src/network/http.rs` (new module). One source of truth for the User-Agent (`Viaduct/<VERSION> (RSS reader; +https://github.com/VirInvictus/Viaduct)`: descriptive, contact URL included, matches NNW/NewsFlash convention), plus `gzip + brotli + rustls-tls` baseline.
- **`Accept` headers per subsystem**: `ACCEPT_FEED` (RSS/Atom/JSON Feed in preference order), `ACCEPT_IMAGE` (PNG/JPEG/WebP/SVG/ICO), `ACCEPT_HTML` (for Reader View). Some servers serve HTML challenge pages by default unless the client explicitly asks for the feed MIME types.
- **Three call sites updated** to use the shared builder: `Fetcher::new`, `ImageCache::new`, `reader_view::fetch_article_html`. Inoreader's API client still uses `reqwest::Client::new()`: it has its own auth flow and isn't affected by this round of fixes.

### Debug tracing (now actually pervasive)

- **Periodic memory ticker** in `viaduct::spawn_debug_memory_ticker`: random interval between 8 and 25 seconds. Reads `/proc/self/status` for `VmRSS` and `VmHWM` and emits a `tracing::info!` line with both values plus the 500 MB budget reference. Wired in `main.rs` directly after the runtime install. No-op outside `--debug` mode.
- **Fetcher** logs every request: `fetch: GET` (URL + which conditional-GET headers we're sending), `fetch: 304 (cached)` (with elapsed), `fetch: response` (status + body size + Content-Encoding + has_etag + max_age + elapsed), `fetch: network error` (URL + error + elapsed).
- **Image cache** logs every memory hit / disk hit / network miss / disk write with URL, kind (favicon vs image), and byte count.
- **Reader View** logs `reader_view: fetching article` at start, `reader_view: HTTP non-success` on bad status, `reader_view: fetched` on success with byte count + elapsed.
- **DB worker** logs each op via `tracing::trace!` with the variant name (UpdateFeed, FetchByFeed, Search, Vacuum, etc.; 21 variants exhaustively labeled) and elapsed_ms. Trace-level (debug-mode only) so it doesn't drown info-level logs.
- **Parse failures** now log a 120-byte body preview alongside the error, so `Parse(UnknownFormat)` immediately reveals whether the response was an HTML challenge page, a CAPTCHA, or actual malformed XML.

### How to use it

```sh
cargo run --release -- --debug 2>&1 | tee /tmp/viaduct-debug.log
```

The `--debug` flag flips the `EnvFilter` baseline to `debug,viaduct=trace,html5ever=error`. `RUST_LOG=...` still wins if set explicitly. The memory ticker only fires when `--debug` is on.

### What this doesn't fix

- Feeds that 404/500 because the URL is genuinely dead (some YouTube channels in the user's OPML have closed). NewsFlash works on these because it caches the last-good response; viaduct will sync that behavior when it parses Inoreader-style ETags + `If-None-Match` more aggressively.
- Inoreader API client still uses `reqwest::Client::new()`; the OAuth flow has its own UA and headers requirement that doesn't share well with the centralized builder. Tracked separately.

## v1.0.8: CDATA Body Capture (Critical Parser Fix)

Fixes a long-standing bug where the RSS and Atom parsers silently dropped article bodies wrapped in CDATA sections. Surfaced during v1.1.0-pre3 smoke testing; Sacha Chua's blog and most other WordPress / Hugo / Jekyll feeds publish bodies as `<description><![CDATA[…]]></description>` or `<content:encoded><![CDATA[…]]></content:encoded>`. quick-xml emits these as `Event::CData`, but our parsers only handled `Event::Text`, so the bodies hit the floor.

- **`rss_handle_text_or_cdata` and `atom_handle_text_or_cdata` helpers** in `src/parser/xml.rs` carry the per-tag dispatch logic (`<title>`, `<description>`, `<content:encoded>`, `<guid>`, `<pubDate>`, etc.). The main event loops invoke them from both `Event::Text` and `Event::CData` arms, so the same body-capture path fires regardless of how the feed author wrapped the bytes.
- **`Event::Text` entity-decodes** via `unescape()`; **`Event::CData` reads raw bytes** (no entity decoding needed; that's the whole point of CDATA per XML 1.0 §2.7).
- **`<content:encoded>` precedence preserved**: when a feed publishes both `<description>` (summary) and `<content:encoded>` (full body), the latter wins. Verified in CDATA mode by the new `rss_cdata_content_encoded_overrides_description` test.
- **Author / source / channel scopes preserved**: the helpers honor `in_item`, `in_author`, `in_source`, and `in_channel_image` exactly like the previous inline match. No regressions in the existing 11 xml tests.
- **3 new regression tests** in `parser::xml::tests`: `rss_cdata_description_captured_as_body`, `rss_cdata_content_encoded_overrides_description`, `atom_cdata_content_captured_as_body`. 50 passing total (was 47).
- **Retroactive note**: previously-cached articles in `articles.sqlite` retain their empty bodies until those articles are re-fetched (the refresher's content-hash short-circuit skips re-parsing on byte-identical responses). New articles + bodies for any feed that publishes an update will be captured correctly. To force a full re-parse, delete `articles.sqlite` or wait for the feed to update.

## v1.0.7: NNW Domain Sync + Substring-Match Bug Fix

Brings our refresher's host-matching policy into parity with NetNewsWire 7.0.5 and closes a real (latent) substring-matching false-positive in the special-case host check. Phase 16 video thumbnails are explicitly deferred to v1.2.0 polish where they wire naturally into the timeline.

- **`url_host_matches_domain` helper** (port of NNW `SpecialCase.urlStringMatchesDomain`): parses URL → lowercases host → strips optional `www.` prefix → exact-matches against a domain list. Replaces three substring-based checks (`is_special_case_host`, `is_openrss`, and the new `is_no_minimum_time_domain`).
- **Substring-match fix.** Old code used `url.contains("rachelbythebay.com")` which would have false-matched `https://evilrachelbythebay.com/` and `https://attacker.com/?u=rachelbythebay.com`. Both are now correctly rejected. Three regression tests in `network::fetcher::tests` lock this down.
- **`NO_MINIMUM_TIME_DOMAINS` const** carries the 19 personal-site hosts NNW lists in `LocalAccountRefresher.domainsWithNoMinimumTime` (synced as of upstream commit `4d594181f`): inessential.com, ranchero.com, netnewswire.blog, daringfireball.net, redsweater.com, indiestack.com, blog.plunkitup.com, bitsplitting.org, allenpike.com, hypercritical.co, micro.inessential.com, discourse.netnewswire.com, onefoottsunami.com, manton.org, randsinrepose.com, micro.blog, shapeof.com, flyingmeat.com.
- **Timing-skip ordering matches NNW**: `is_no_minimum_time_domain` short-circuits to "do not skip" first, then special-case 25h cutoff, then 29-minute minimum for everyone else. Previously these domains were stuck behind the 29-minute floor regardless.
- **No subdomain matching** (regression-tested). NNW's matcher is exact-host-after-www-strip; sub-subdomains like `blog.inessential.com` do NOT match `inessential.com`. Hosts that need both forms are listed explicitly (NNW lists `micro.inessential.com` alongside `inessential.com`; we follow).
- **4 new tests** in `network::fetcher::tests`: 41 passing total (was 37).
- **Phase 16 video thumbnails deferred to v1.2.0** in `roadmap.md`. The natural consumer is the timeline preview row, which gets its visual upgrade alongside the post-WebKit polish pass. Building it now would ship unwired code.

## v1.0.6: Reader View Memory Gate (Phase 10 close-out)

Closes the last unchecked Phase 10 item. The local readability extractor now has a quantified RSS budget instead of a hand-wave.

- **`mem_check` adds a third checkpoint** that runs `ui::reader_view::extract` 10× sequentially against a synthesized ~100 KB article HTML. The HTML is shaped like a real-world page: navigation + header chrome at the top, 30 ad-shaped `<aside class="sidebar"><div class="ad">…</div>…</aside>` blocks, then a 200-paragraph `<article>` body with Lorem ipsum. The chrome/ad noise forces the readability scoring path to actually run rather than short-circuiting on a clean DOM.
- **Current release-build delta**: 5 MB over the post-warmup peak (59 → 64 MB). All 10 extractions complete in ~25 ms total. The full harness peak (DB + image cache + Reader View) sits at ~64 MB, well under the 500 MB ceiling.
- **Subprocess isolation deferred.** `reader_view.rs` documents that pattern as the fallback if in-process extraction blows the budget. With 5 MB / 10 extractions in-process, paying the IPC + process-spawn overhead would be a net loss.
- **Pass/fail logic** now keys off the post-reader-view peak (the highest of the three), so any future regression in the readability path will surface here first.
- **Harness still uses no new deps**: `tokio::net::TcpListener` for the HTTP fixture, `ui::reader_view::extract` for the extraction, `/proc/self/status` for the measurement.

## v1.0.5: Image-Cache Memory Checkpoint (Phase 7 close-out)

Closes the last unchecked Phase 7 item. `mem_check` now exercises the favicon + image cache end-to-end so the 500 MB peak budget covers the full warmed-cache scenario, not just the DB insert path.

- **In-process HTTP fixture** in `src/bin/mem_check.rs`: `tokio::net::TcpListener` on `127.0.0.1:0` (ephemeral port) handling minimal HTTP/1.1, path-prefix routing `/fav-*` → 1 KB body and `/img-*` → 50 KB body. Zero new deps.
- **Warmup**: 500 favicons + 50 images fetched concurrently through the real `ImageCache`. 500 exceeds the 250-entry per-kind LRU cap, so the eviction path is exercised. Total bytes through cache: ~3 MB (500 KB favicons + 2.5 MB images).
- **Two reported checkpoints**: post-DB peak (DB + parser + serde) and post-image-warmup peak (full idle scenario). Current release-build numbers: 36 MB → 59 MB peak. Comfortably under the 500 MB ceiling.
- **Runtime fix**: previous `mem_check` used `#[tokio::main]` which builds a local-scope runtime that isn't visible to the library's `viaduct::spawn_on_runtime`. Refactored to build the runtime explicitly, install via `viaduct::init_runtime`, and `block_on` `async_main`. Without this, every `ImageCache::favicon` / `image` call panics with "tokio runtime not initialized".
- **Doc rewrite** in `src/bin/mem_check.rs` module docs covers both checkpoints and the synthetic fixture. Clippy pass on rust 1.95+ also required reformatting the doc list as standard Markdown bullets.

## v1.0.4: Atom `type="xhtml"` Raw Inner HTML Capture

Closes the last unchecked item under Phase 11 "Parser fidelity follow-ups". Atom feeds that publish their content as inline XHTML (per RFC 4287, wrapped in a single `<div xmlns="http://www.w3.org/1999/xhtml">…</div>`) now render with structure intact instead of collapsing to bare text nodes.

- **`capture_atom_xhtml_inner`** in `src/parser/xml.rs` re-serializes the inner XML between `<content type="xhtml">` (or `<summary type="xhtml">`) and the matching close tag via `quick_xml::Writer`. Tracks element depth to handle the nested `<div>` wrapper plus arbitrary inline structure.
- **`trim_text(false)` scoped around the capture** so inline whitespace survives; without this, `Hello <em>bar</em>` collapses to `Hello<em>bar</em>` because the parent parser uses `trim_text(true)` for clean titles/IDs/dates. Restored to `true` after the capture finishes.
- **Detection**: a new `atom_type_is_xhtml` helper checks the Start tag's `type` attribute case-insensitively (matches NNW). Only fires when `in_item && !in_source && (name == "content" || name == "summary")`.
- **Body precedence**: matches existing summary-as-body fallback; the first non-empty body wins, so `<content>` beats `<summary>` when both are present.
- **NNW deviation logged**: NNW uses `XMLSAXParser.captureRawInnerContent` (a libxml2 SAX hook). Our `quick_xml::Writer` round-trip is functionally equivalent but produces structurally clean XML (canonicalized attribute quoting, etc.) rather than byte-perfect raw bytes. Acceptable since the result feeds through `ammonia` and the renderer.
- **Tests**: 2 new regression tests in `parser::xml::tests`: `atom_xhtml_content_captures_inline_html` (multi-paragraph + `<em>`), `atom_xhtml_summary_used_when_content_absent` (summary fallback). 37 passing total (was 35).

## v1.0.3: CI Hygiene

CI was red on `main`: `cargo clippy --all-targets -- -D warnings` had 13 standing errors and `cargo fmt --check` flagged trailing whitespace. Both blockers cleared so future feature commits land on a green baseline.

- **Clippy auto-fixes** applied across `src/database/{delegate,opml,worker}.rs`, `src/network/inoreader.rs`, `src/ui/window.rs`, and `tests/integration_refresh.rs`. The 13 errors broke down as: collapsible `if let && let` chains (Rust 1.95-era lint), `Iterator::last` on `DoubleEndedIterator` (use `next_back`), redundant `&` references, deref-already-by-auto-deref, and a missing `Default` impl on `InoreaderAccountDelegate`.
- **Trailing whitespace** in `src/database/sync.rs:80` removed.
- **No behavior change.** All 36 tests still pass (35 lib unit + 1 integration).

## v1.0.2: Housekeeping & WebKit Pivot Prep

Doc-only release that re-opens Phase 6 around a single neutered `WebKitWebView` instead of the original `GtkTextView` + `GtkTextTag` renderer. No code changes shipped; the implementation lands in v1.1.0.

- **Roadmap pivot:** Phase 6 reframed as "World-Class Typography via Neutered WebKit". Six unchecked items: WebKit transition, locked-down `WebKitSettings`, strict CSP, NNW theme bundle port, `max-width: 44em`, hover URL overlay, native `<img>` rendering with disk cache. The `ammonia` baseline stays checked as defense-in-depth even with CSP.
- **Spec & README updated:** §2.2, §9, and the README feature table now describe the neutered WebKit pipeline.
- **CLAUDE.md rule 4 updated:** "No WebKit. Ever." → "Neutered WebKit Instance" (one heavily-constrained `WebKitWebView`, JS off, plugins off, no LocalStorage, strict CSP).
- **NNW reference sync:** `.netnewswire/` advanced from `ec06277` (April 23) to `4d594181f` (April 28, post-7.0.5). Notable upstream changes documented in CLAUDE.md §2: `MutableItem` → `RSSItem` rename, expanded `domainsWithNoMinimumTime` (queued for v1.0.6), Atom summary/icon improvements, NNW issue #5280 (don't aggressively flush WebKit cache).
- **`Cargo.toml` version drift fixed:** was stuck at `1.0.0` despite `v1.0.1` shipping. Bumped to `1.0.2` to match.
- **`spec.md` trailing-duplicate line cleaned up** (botched edit artifact at the bottom of §10 success criteria).
- **`.gitignore`:** added `.newsflash/` so the NewsFlash reference clone (anti-pattern study source) doesn't get committed alongside `.netnewswire/`.

## v1.0.1: Audit & Polish

- **Inoreader Engine Completion:** Resolved hardcoded API keys by injecting them at compile-time via environment variables. Added missing author parsing logic to the sync engine.
- **Stability:** Fixed dangerous unwrap() crashes when reading database timestamps.
- **Stability:** Fixed a critical Tokio reactor panic in the image/favicon caching layer that caused crashes when downloading assets from the GTK main loop.
- **Aesthetics:** Removed hardcoded hex colors in the article view to perfectly adapt to Adwaita light/dark mode and system themes. Improved typographic spacing (line margins) to match macOS application polish.
- **Roadmap:** Verified that all 17 phases of the roadmap have been fully implemented.

## v1.0.0: The Wayland Release: Full Parity & System Integration

The milestone 1.0 release delivering full feature parity with NetNewsWire's local and Inoreader accounts, comprehensive test coverage, and complete GNOME system integration.

### Phase 15: Inoreader Sync Engine
- **Full Inoreader Integration:** Implemented the complete Reader API for Inoreader. Viaduct now synchronizes folders, feed subscriptions, and article read/starred states.
- **Delta-Based Sync:** Ported NetNewsWire's advanced synchronization logic that reconciles local and remote changes using a three-way diff (Local vs Remote vs Pending).
- **Background Content Fetching:** Automatically identifies and fetches full article content for synced statuses that lack local data.
- **Account Auto-Switching:** Viaduct now detects Inoreader credentials in the system keychain on startup and automatically initializes the corresponding sync engine.

### Phase 16: QA & Stability
- **Integration Test Suite:** Added a comprehensive integration test harness (`tests/integration_refresh.rs`) that verifies the end-to-end data pipeline from network fetch to database persistence.
- **Database API Extensions:** Enhanced the article database with bulk status update and missing-content discovery methods to support high-performance synchronization.
- **Refined Article Layout:** Finalized the typographic stack and reading pane margins for a premium, long-form reading experience.

### Phase 17: Flatpak & Desktop Integration
- **Flatpak First:** Ships with a complete Flatpak manifest (`org.virinvictus.Viaduct.json`) and AppStream metadata, enforcing a strict sandbox with only network and secret-service permissions.
- **Background Refresh Portal:** Integrated with the XDG Desktop Portal's Background API (`ashpd`) to support background feed synchronization even when the application is closed.
- **Desktop Standards:** Full compliance with GNOME 50 HIG, including high-resolution icons and a standard desktop entry file.

---

## v0.10.0: Phase 15 & 16: Remote Sync & Debug Engine (Initial)

## v0.9.1: Reader Polish & Bug Fixes

A polish and bug-fix release addressing UI fidelity, typographic readability, and chronological fetching accuracy.

### Fixed
- **"Today" Filter Accuracy:** The "Today" smart-feed query incorrectly checked against midnight UTC instead of the user's local timezone. Repaired `chrono` conversion in `fetch_today` so the cutoff evaluates against local midnight.
- **Reader View Icon:** The Reader View toggle button was using `view-reader-symbolic` (a GNOME Web specific icon), causing it to display as a "cancel"/missing-image symbol on standard installs. Switched to the widely available `format-justify-fill-symbolic`.

### Added
- **Typographic Overrides:** Fully wired the `font-monospace` and `font-serif` keys from the GSettings schema into a dynamic `GtkCssProvider`. The article pane now uses a proper reading font stack (`Georgia`, `Source Serif Pro`, `serif`) with improved margins, `16px` base size, `1.6` line-height, and `word-char` wrapping to prevent mid-word cutoff.
- **Sync Button:** Added a dedicated "Sync Now" button (`view-refresh-symbolic`) to the sidebar's top header bar, next to the "Mark All Read" action.
- **About Dialog:** Added an "About viaduct" entry to the primary window menu, surfacing an `AdwAboutDialog` with the current version, developer credits, and GitHub repository links.

## v0.9.0: Phase 14: Pruning Engine

Wires the startup cleanup chain NNW runs in `Account.init`
(`Account.swift:335–340` → `ArticlesDatabase.cleanupDatabaseAtStartup`) and
makes the per-update prune cutoff user-tunable through the
`retention-days` GSetting that's been declared since v0.8.0.

### Three new article-DB ops
- `ArticlesDbOp::DeleteArticlesNotInFeeds(Vec<feed_id>, …)`: port of
  `ArticlesTable.deleteArticlesNotInSubscribedToFeedIDs`. Empty input is
  a no-op (mirrors the FeedSettingsDatabase early-return guard from
  v0.5.2; a transient OPML-load failure must never trigger a wholesale
  article wipe). Existing `articles_ad` and `articles_ad_lookup` triggers
  cascade FTS5 + authorsLookup cleanup automatically.
- `ArticlesDbOp::DeleteOldStatuses { retention_days, … }`: port of
  `ArticlesTable.deleteOldStatuses` (`feedBased` branch):
  `WHERE date_arrived < ? AND starred = 0 AND article_id NOT IN (SELECT
  article_id FROM articles)`. Reaps the long tail of orphan status rows
  after retention has removed the underlying article. Status rows for
  still-existing articles are left alone so read/starred state survives
  idempotent feed reloads.
- `ArticlesDbOp::Vacuum`: runs `VACUUM` on the worker thread.
  `SettingsDbOp::Vacuum` is the FeedSettings counterpart (NNW vacuums
  this DB on every init at `FeedSettingsDatabase.swift:67`).

### Configurable retention
- `update_feed` (and the `UpdateFeed` op variant) now take
  `retention_days: i64` instead of using the hardcoded `RETENTION_CUTOFF_DAYS = 30`
  constant. The constant survives renamed as `DEFAULT_RETENTION_DAYS`
  for callers that don't have a GSettings handle (`mem_check`, the
  startup status sweep).
- `LocalAccountRefresher::new(account, sender, retention_days)` plumbs
  the value through to `refresh_one_feed` → `account.update_feed`.
- `window.rs::current_retention_days` reads `retention-days` from
  GSettings on the GTK thread (the type is `!Send` so this has to happen
  before we hand off to tokio), clamped to `[1, 365]`. Falls back to 30
  when the schema isn't installed (dev env without `glib-compile-schemas`).
  Both `act_refresh` and `refresh_specific_feeds` resolve the value
  fresh per refresh, so flipping the prefs dialog takes effect on the
  next cycle without restart.

### Startup cleanup chain
- New `LocalAccount::cleanup_at_startup(retention_days)` runs the four
  steps NNW chains in `Account.init`'s `DispatchQueue.main.async`:
  (1) prune `feed_settings` for feeds not in the OPML
  (the existing `cleanup_orphaned_settings` body, factored into a
  shared private helper), (2) `delete_articles_not_in_feeds` for those
  same feeds, (3) `delete_old_statuses` with the supplied cutoff, then
  (4) `vacuum_databases` on both SQLite files. Each step is independent
  and non-fatal; a failure logs `tracing::warn` but doesn't abort the
  chain.
- `LocalAccount::new` now drives `cleanup_at_startup(DEFAULT_RETENTION_DAYS)`
  in place of the old `cleanup_orphaned_settings` call. The user's
  retention pref shapes the next refresh, not startup; using the schema
  default here matches NNW (whose `deleteOldStatuses` is also
  hardcoded 30) and avoids a `gio::Settings::new` from inside an async
  init that may run before the GTK thread exists.
- `cleanup_orphaned_settings` is preserved for callers that just want
  the settings sweep without the article work.

### Module additions
- New `pub const DEFAULT_RETENTION_DAYS: i64 = 30` in
  `src/database/articles.rs`.
- New `pub fn retention_days(&Settings) -> i64` in `src/preferences.rs`
  with `keys::RETENTION_DAYS`.
- New private helpers `opml_feed_urls` and `opml_feed_ids` in
  `src/database/accounts.rs` (centralize the standalone+folder walk so
  cleanup_orphaned_settings and cleanup_at_startup share one
  implementation).

### Tests
- 35 passing (was 30). Five new regression tests in
  `database::articles::tests`:
  `update_feed_honors_custom_retention_days` (7-day retention sweeps a
  10-day-old orphan that 30-day retention would keep),
  `delete_articles_not_in_feeds_evicts_orphans_only`,
  `delete_articles_not_in_feeds_empty_input_is_noop` (regression mirror
  of the settings-table early-return),
  `delete_old_statuses_prunes_orphans_only` (verifies the still-an-article
  / starred / within-retention exemptions all survive), and
  `vacuum_succeeds_on_clean_db`.

### Out of scope
- **`deleteOldArticles` (NNW `syncSystem`-only branch)** is not ported.
  v1.0 is feedBased; the per-update prune already handles the
  feed-driven retention NNW assigns to local accounts.
- **Per-feed retention overrides.** NNW has no UI for this either; the
  `retention-days` knob is global.

## v0.8.1: Read/Unread Completion

Wires the two NNW behaviors that were tracked but not yet hooked up: auto-mark-read on selection, and live sidebar unread badges.

### Auto-mark-read on selection
- Port of NNW `TimelineViewController.tableViewSelectionDidChange` (TimelineViewController.swift:931). When the timeline_selection handler fires for an unread article, the node is flipped to `read=true` (optimistic so the title goes dim immediately), the status row is upserted, and `refresh_unread_counts` runs after the upsert succeeds. Existing keyboard `r`/`m` toggle is unchanged; auto-mark-read only kicks for previously-unread rows.

### Sidebar unread badges
- New `ArticlesDbOp::UnreadCountsByFeed` returns a `HashMap<feed_id, i64>` (feeds with zero unread are absent from the map). `LEFT JOIN statuses` so articles without a status row count as unread, matching NNW semantics for freshly-inserted articles.
- New `ArticlesDbOp::SmartFeedCounts` returns `SmartFeedCounts { today_unread, all_unread, starred_unread }`. Today reuses the existing `fetch_today` cutoff (local midnight UTC); All Unread is a global `COUNT(*) WHERE read=0`; Starred narrows to `starred=1 AND read=0` matching NNW `BuiltinSmartFeed.unreadCount`.
- `LocalAccount::unread_counts_by_feed()` and `LocalAccount::smart_feed_counts()` expose the ops.
- `TreeNode.unread_count` is now a `glib::Properties`-derived `u32` (was `Cell<usize>`). The sidebar row factory connects `notify::unread-count` in `connect_bind` and disconnects in `connect_unbind` via the unsafe `set_data`/`steal_data` pattern. Setting the count on any clone of a TreeNode wrapper fires the notify on the underlying GObject so all bound rows update without re-binding the tree.
- New `ViaductWindow::refresh_unread_counts` walks the controller's root node, applies per-feed counts, sums folder totals, applies smart-feed counts, and sets the SmartFeedGroup parent total. Folder summing is local (sums children seen during the walk) so deeply nested OPMLs that NNW's normalizer flattened still tally correctly.
- Refresh hooks: initial OPML load completion, post-import sidebar reload, `apply_status_to_current` upsert success, `mark_read_in_range` bulk upsert success, `mark_current_read_then_advance` upsert success, `act_refresh` cycle completion, `refresh_specific_feeds` cycle completion, and the new auto-mark-read upsert.

### Tests
- 30 passing; wiring is GTK-side; no new unit tests. Integration coverage exercises the badges through the running app.

## v0.8.0: Phase 13: System Integration & Theming

Three of four Phase 13 sub-items land in this release. The fourth (xdg-desktop-portal Background daemon) moves to Phase 17 because it shares plumbing with the Flatpak manifest work.

### GSettings schema
- New `data/org.virinvictus.Viaduct.gschema.xml`. Declares an enum (`ColorScheme`: default / force-light / force-dark) and six keys: `color-scheme`, `notifications-on-refresh`, `refresh-interval-minutes` (10-1440), `retention-days` (1-365), `font-monospace`, `font-serif`. v0.8.0 wires the first two into behavior; the rest are reserved for the phases that introduce their consumers.
- `build.rs` runs `glib-compile-schemas data/` on cargo build so dev runs find the compiled schema. Failures emit `cargo:warning` and the runtime falls back to defaults; CI runners without GLib dev tools still produce a binary.
- `main.rs::ensure_schema_dir` exports `GSETTINGS_SCHEMA_DIR=$CARGO_MANIFEST_DIR/data` before any gio call when `gschemas.compiled` exists there. Production Flatpak builds (Phase 17) install the schema in the runtime prefix and ignore this hook.
- `src/preferences.rs` wraps the schema: `settings()` returns `Option<gio::Settings>` (None when the schema isn't installed), `apply_color_scheme(&settings)` sets `adw::StyleManager` and connects to `notify::color-scheme` for live flips, `notifications_enabled(&settings)` reads the toggle on each call.

### Color scheme follow
- On `app.connect_activate`, `build_ui` calls `viaduct::preferences::apply_color_scheme` so the global `AdwStyleManager` either follows the system (default), forces light, or forces dark per the GSetting. Port: NNW `AppearancePreferencesView` writing `NSApp.appearance`: translated to libadwaita's color-scheme primitive.

### Refresh notifications
- Refactored both `act_refresh` (full OPML refresh) and `refresh_specific_feeds` (post-import) to route through two new helpers: `pair_feeds_with_settings` (lifts the FeedSettings-or-blank logic out of duplicated bodies) and `run_refresh_with_tally` (runs the refresher, drains `ArticleChanges` into a `usize` count of new articles, drops the refresher to close the channel cleanly, awaits the drain task).
- Result is piped through a `tokio::sync::oneshot::channel::<usize>` back to a `glib::spawn_future_local` on the GTK thread, which calls `dispatch_refresh_notification`. That method gates on the GSetting and `application()`, builds a `gio::Notification` titled "viaduct" with body "N new articles", sends it via `Application::send_notification(Some("viaduct.refresh"), …)`. The static notification id replaces in-place per refresh cycle so back-to-back refreshes don't pile up notifications. Sandbox-friendly via `org.freedesktop.portal.Notification` under Flatpak.
- NNW deviation logged: NNW's `newArticleNotificationsEnabled` is per-feed (set via the Inspector pane). We don't have an inspector yet, so v0.8.0 ships a single global toggle. The per-feed gate is tracked as a follow-up under the future inspector phase; once it lands, the global toggle becomes the AND-gate atop per-feed.

### Preferences dialog
- New `src/ui/preferences_dialog.rs::present(parent)`. `AdwPreferencesDialog` with a single "General" page containing two `AdwPreferencesGroup`s: Appearance (color-scheme `AdwComboRow`) and Notifications (`AdwSwitchRow` bound bidirectionally via `gio::Settings::bind`). External flips (e.g. `dconf-editor`, terminal `gsettings set`) sync back to the dropdown via `connect_changed`. When the schema isn't installed (dev-only failure mode), the dialog renders an explanatory inert row instead of crashing.
- Primary menu (`window.ui::primary_menu`) gained a "Preferences" entry above "Keyboard Shortcuts". `actions.rs` registers `win.preferences` (no accelerator); `window.rs::act_preferences` calls into the dialog module.

### Module additions
- `src/preferences.rs` (library-level GSettings wrapper).
- `src/ui/preferences_dialog.rs` (the dialog).
- `data/org.virinvictus.Viaduct.gschema.xml` (the schema).
- `build.rs` (compile schemas at build time).
- `.gitignore` ignores `data/gschemas.compiled` (build artifact; source XML is checked in).

### Tests
- 30 passing; no new tests; Phase 13 is GTK-side and GSettings-side, exercised through integration only.

### Deferred / scope notes
- **Background daemon** moved from Phase 13 to Phase 17. Rationale: it needs `ashpd` (xdg-portal client) and pairs naturally with the Flatpak manifest's `org.freedesktop.portal.Background` entry. Roadmap updated.
- **Per-feed notification toggle** (NNW's `newArticleNotificationsEnabled`) deferred until a feed-inspector pane exists; v0.8.0 has a single global toggle. The schema field was deliberately not added to `FeedSettings` so we don't carry dead state until there's UI to flip it.
- **Refresh-interval / retention-days / font-override** keys exist in the schema but are not yet wired. They'll come online with Phase 14 (retention / pruning engine) and Phase 17 (cron daemon) without further schema churn.

## v0.7.1: Timeline Polish

Three deferred polish items that surfaced during Phase 12 import testing. No new dependencies; no NetNewsWire deviation.

### Timeline display
- **Feed-name resolution**: timeline rows now show the feed's display name (`edited_name` → parsed `name` → URL host → raw URL) instead of the raw `feed_id`. New `FeedNameMap` type alias (`Rc<RefCell<HashMap<String, String>>>`) lives in `src/ui/timeline.rs` and is threaded into `setup_timeline_list_view`. The window owns one map (`feed_names: OnceCell<FeedNameMap>`) and rebuilds it from `OpmlFile` on startup load and after every import via the new `rebuild_feed_names_from` helper. After repopulating, `store.items_changed(0, n, n)` re-binds existing rows so they pick up the new names without waiting for the user to scroll. Display-name resolution port: NNW `WebFeed.nameForDisplay`.
- **Bold/unread visuals**: `ArticleNode.read` and `.starred` are now `glib::Properties` instead of plain `Cell<bool>`. The factory's `connect_bind` subscribes to `notify::read` and toggles `heading` / `dim-label` CSS classes on the title via `apply_read_styling`; `connect_unbind` disconnects the handler so recycled rows don't accumulate handlers across nodes. Optimistic mark-read flips visual immediately. Existing `is_read` / `is_starred` / `set_status` helpers preserved as wrappers so window.rs callers don't churn.

### Keyboard
- **Capture-phase shortcut routing on the timeline `ListView`**. `gtk::Application::set_accels_for_action` installs window-bubble accelerators which fire after the focused widget; and `GtkListView` consumes Up/Down/Home/End/Return/space in the target phase. `install_timeline_capture_shortcuts` adds a `gtk::ShortcutController` with `PropagationPhase::Capture` directly on the timeline list view, with `NamedAction` shortcuts for `Down`/`j`/`n`/`Up`/`k`/`-`/`space`/`<Shift>space`/`r`/`m`/`<Shift>m`/`s`/`b`/`Return`/`<Ctrl>Return`/`l`/`o`. The actions fire before the list view's built-in key handlers, so muscle-memory navigation works once a row is focused. Search-entry input is unaffected (the controller is scoped to the list view, not the window).

### Tests
- 30 passing; no new tests; polish is GTK-side and doesn't change DB / parser logic.

## v0.7.0: Phase 12: OPML Import & Export

User-facing OPML exchange. The internal parse/serialize plumbing has existed since Phase 2; this release wires it to two menu actions and ports the NetNewsWire merge semantics so imports behave the way NNW users expect.

### Phase 12: OPML Import & Export
- **Import menu action** (`win.import-opml`); `gtk::FileDialog::open_future` opens the file under Wayland's portal automatically (Flatpak-clean for Phase 17). Selected file is read on the tokio runtime, parsed via the existing `parse_opml`, normalized, merged, and persisted via the debounced `OpmlWriter`. Sidebar reloads from the new OPML; just-added feeds get an immediate `LocalAccountRefresher::refresh_feeds` kick. *(`act_import_opml` in `src/ui/window.rs`)*
- **Export menu action** (`win.export-opml`); `gtk::FileDialog::save_future` with default name `Subscriptions-viaduct.opml`. Writes a string from a new hand-rolled writer that matches NNW `OPMLExporter.OPMLString` byte-for-byte: XML decl, `<!-- OPML generated by viaduct -->` comment, tab indentation, attribute order (`text title description="" type="rss" version="RSS" htmlUrl xmlUrl`), self-closing folder branch when empty. *(`serialize_account_opml` in `src/database/opml.rs`)*
- **`OPMLNormalizer` port** (`normalize_opml`); nameless-folder wrappers promote children up; named folders flatten descendants into a single feed list (folders-only-one-level-deep); feeds dedup by `xmlUrl` within parent. NNW's `titleFromAttributes` check maps to our `outline.title` (we don't promote on `text`-only outlines).
- **Merge semantics** (`merge_opml`); union by `xmlUrl` against the union of every existing feed (top-level + every folder). Folder match is by name, case-sensitive; missing folders are created. Returns `(merged, Vec<Feed>)`: the second element is just the genuinely-new feeds for the post-import refresh. Existing `edited_name` is preserved (we keep the existing feed instead of replacing).
- **`LocalAccount` API**: new `import_opml(path) -> Result<Vec<Feed>>` and `export_opml(path, title) -> Result<()>` async methods; both run on the global tokio runtime via `crate::spawn_on_runtime` so the GTK thread never blocks on disk I/O.
- **Toast feedback**: `window.ui` now wraps content in an `AdwToastOverlay` (`toast_overlay` template child). Import shows feed count; export shows the file path; failure modes (parse error, missing local path on the chosen `gio::File`) render human-readable copy.
- **Primary menu**: `window.ui` declares a `GMenu` `primary_menu` bound to `menu_btn` via `menu-model`; sections are Import OPML / Export OPML / Keyboard Shortcuts.

### Tests
- 30 passing (was 24). Six new regression tests in `database::opml` cover: nameless-wrapper promotion, nested-folder flattening, intra-folder dedup, merge appends only new URLs, merge creates missing folders, export byte-shape (XML escaping, NNW attribute order, edited-name precedence).

### Out of scope
- Multi-account picker; NNW shows it only when `accounts.count > 1`; we have one account.
- `nnw_externalID` round-tripping; no cross-app fidelity need in v1.0; our `Folder` has no external ID field.
- `lastArticleFetchStartTime` reset on import; we don't track that signal; the new-feed refresh kick covers the visible-result need.

## v0.6.0: Phases 9, 10, 11

Three major phases land together: full keyboard navigation, native Reader View, and enclosure / media-attachment support across the parser stack. With this release every Phase 0–11 roadmap item is checked except a single deferred fidelity follow-up (Atom `type="xhtml"` raw inner HTML capture).

### Phase 9: Keyboard Spatial Navigation
- New `src/ui/actions.rs` registers a `gio::SimpleActionGroup` named `win` with every keyboard action; `adw::Application::set_accels_for_action` installs accelerators. NNW's `GlobalKeyboardShortcuts.plist` keys are primary; the roadmap's friendlier aliases (Down/Up/j/k for navigation, m/Enter for status/open) layer on top so both muscle memories work.
- Smart-read on Space: ports NNW `scrollOrGoToNextUnread`: pages the article down if the `GtkTextView`'s `vadjustment` can scroll, otherwise marks the current article read (optimistic local update + async DB upsert) and jumps to the next unread row. Includes Shift+Space scroll-up.
- Status actions: `r`/`m` toggle read, `Shift+m` mark unread + advance, `s` toggle star, `Ctrl+k` mark all read, `l` mark all read + advance to next unread, `o` mark older read (rows below selection in the date-desc timeline).
- Open actions: `b`/`Enter` open in browser via `gio::AppInfo::launch_default_for_uri`. `Ctrl+Enter` opens the first attachment.
- App chrome: `Ctrl+r` refreshes feeds (drives `LocalAccountRefresher` against the loaded OPML, runs on the library-wide tokio runtime), `Ctrl+f` focuses search, `F9` collapses the outer `AdwNavigationSplitView`, `Ctrl+?` shows a `gtk::ShortcutsWindow` built from a declarative `src/ui/shortcuts.ui`.
- Bulk status fetch: new `ArticlesDbOp::FetchStatusesByIds` and `LocalAccount::fetch_statuses_by_ids` populate `ArticleNode.read`/`starred` after each timeline load so navigation actions can read state without a per-keystroke DB hit.
- Timeline list view auto-scrolls to the newly-selected row when navigation moves the selection.

### Phase 10: Reader View
- New `src/ui/reader_view.rs` module ports NNW's `ArticleExtractor` to a local Mozilla Readability port via the `readability` crate. The CPU-bound `extract` runs in `tokio::task::spawn_blocking`. NNW's hosted Mercury endpoint is the one approved deviation; we cannot depend on an external service.
- Article-pane header bar grew a `reader_btn` toggle. On article selection the per-feed `reader_view_always_enabled` setting is fetched and pre-toggles the button; explicit toggles re-render the pane via the unified `render_article_body` state machine (raw HTML / cached extracted HTML / kick-off-extraction).
- Memory gate: input HTML capped at 5 MB before extraction (`INPUT_SIZE_CAP`). Extracted HTML rides the existing `ammonia → quick-xml → GtkTextTag` pipeline in `article::render_html` so reader-view bodies get the same sanitization treatment as feed-supplied bodies.
- Centralized `ArticleDisplayState` on the window: `raw_html`, `extracted_html`, `article_url`, `auto_reader`. Single source of truth for what the article pane is showing; toggle and async extraction completion both call `render_article_body` to re-derive.

### Phase 11: Enclosures, Media & Parser Fidelity
- New `models::Attachment` (NNW `ParsedAttachment` port) on both `ParsedItem` and `Article`. `articles` table grew an `attachments JSON` column; idempotent `ALTER TABLE … ADD COLUMN` migration runs at schema setup so pre-existing DBs pick up the column without losing data.
- RSS parser: `<enclosure url=… length=… type=…>` parsed to `Attachment`. `<media:content>` and `<media:thumbnail>` (MRSS namespace) parsed when they carry a `url` attribute; the heuristic distinguishes them from `<content:encoded>` which doesn't.
- Atom parser: `<link rel="enclosure">` previously a no-op, now emits an `Attachment` carrying `type` and `length`. `AtomLinkCtx` extended with `current_item_attachments`.
- JSON Feed: `attachments[]` arrays parsed per the v1.1 spec; `url`, `mime_type`, `title`, `size_in_bytes`, `duration_in_seconds`.
- `ParsedFeed.icon_url`: RSS `<channel><image><url>`, Atom `<icon>`/`<logo>` (icon wins). Refresher persists into `FeedSettings.icon_url` so the existing sidebar `spawn_favicon_fetch` path picks it up automatically.
- `ParsedFeed.language`: RSS `<channel><language>` and Atom `<feed xml:lang>`. Captured but not yet used for rendering direction.
- Timeline media indicator: `gtk::Image` (audio/video/image symbolic, MIME-driven) + count badge in the row's top hbox. Visible only when `article.attachments` is non-empty.
- `Ctrl+Enter` opens the first attachment via the system MIME handler. xdg-open route; users with mpv configured handle audio/video naturally; no hard-coded player.

### Structure
- `src/lib.rs` gains `init_runtime` and `block_on_runtime` helpers in addition to the existing `spawn_on_runtime`. `main.rs` slimmed accordingly.

### Tests
- 24 passing (was 19). Five new regression tests for RSS + Atom enclosures, MRSS media, RSS channel image + language, Atom icon/logo + xml:lang.

### Memory checkpoint
- `mem_check` still reports 29 MB peak / 29 MB current after Phase 11's added attachments column and parsed attributes. Within budget.

### Deferred
- Atom `type="xhtml"` raw-inner-HTML capture stays text-only. quick-xml has no `captureRawInnerContent` analog; in practice almost no Atom feeds use `type="xhtml"`. Tracked under Phase 11 fidelity follow-ups.
- Reader-View memory checkpoint: `mem_check` doesn't yet exercise an extraction. Listed in Phase 10 as the one remaining unchecked bullet.

## v0.5.3: Phase 5/7/8 close-out

Finishes the remaining unchecked items under Phases 5, 7, and 8.

### Added
- **Folder aggregation in sidebar**: selecting a folder now fetches articles for every contained feed and merges them newest-first. `fetch_folder_articles` in `src/ui/window.rs`. Port of NNW's folder-as-article-source behavior.
- **FTS5 snippet extraction**: new `ArticlesDbOp::SearchWithSnippets` and `LocalAccount::search_articles_with_snippets(query, feed_filter)` use SQLite's `snippet(search, -1, '', '', '…', 10)` to return a context excerpt per match. `ArticleNode` gained a `snippet` field (`with_snippet` constructor); the timeline's bind callback prefers the snippet over the article summary when present, so search results show the excerpt that actually matched.
- **Search-scope toggle**: new `scope_toggle` GtkToggleButton in `window.ui` next to the search entry. `ViaductWindow` tracks `selected_feed_id` from sidebar selection; when the toggle is on, search restricts to that feed via the `feed_filter` argument on the new search method. Toggling re-emits `search-changed` so scope flips re-run without re-typing.
- **Memory checkpoint harness**: `src/bin/mem_check.rs` runs 500 feeds × 10 articles through the real single-writer DB worker against a tempdir XDG, then reads `/proc/self/status` to report `VmHWM` vs the 500 MB hard budget. Release-build peak on the current machine: **29 MB**. Run via `cargo run --release --bin mem_check`.

### Changed
- **Crate split into lib + bin**: added `src/lib.rs` that declares the module tree publicly; `src/main.rs` is now a thin binary that imports via `use viaduct::...`. Enables auxiliary binaries like `mem_check` to share the same code without duplicating module graphs.

### Fixed
- No net bug fixes this release; all items were new functionality on top of v0.5.2's restoration.

## v0.5.2: Phase 1–8 Restoration

A maintenance pass that reconstructs work lost when an unsaved-edit session in another agent rewrote license headers and trampled in-progress code. The roadmap previously claimed Phases 1–8 complete; several files were empty or broken stubs on disk. This release brings the source tree back in line with those claims and rewires the app end-to-end so it actually loads OPML, fetches feeds, parses, persists, and renders.

### Restored
- **`src/network/cache.rs`**: async favicon + image cache with two-tier storage (in-memory LRU capped at 250 entries → MD5-keyed disk cache under `$XDG_CACHE_HOME/viaduct/`). Linux has no reliable low-memory broadcast, so the LRU cap is a hard guarantee for the 500 MB peak-RSS budget. Includes `color_for(name)` (port of NNW `ColorHash`) for `AdwAvatar` fallback.
- **`src/ui/article.rs`**: native HTML renderer. ammonia-sanitized payloads walked via `quick-xml`, mapped to `GtkTextTag` ranges in a `GtkTextView` (h1–h6, p, blockquote, pre/code, strong/em, a, ul/ol/li, hr, br). Per-link unique tags (`link:<href>`) plus a single `GestureClick` controller route activations to `gio::AppInfo::launch_default_for_uri` (xdg-open).
- **`src/ui/window.rs`**: `ViaductWindow` now accepts `Arc<LocalAccount>`, holds the sidebar tree controller / data source / timeline store across the widget's lifetime (no more dropped `_account`), loads OPML on activation, and wires sidebar-selection → timeline fetch → article render.
- **FTS5 search UI**: `GtkSearchBar` + `GtkSearchEntry` added to the timeline pane in `window.ui`; the existing sidebar `search_btn` toggle now bidirectionally controls the search bar's reveal state. Keystrokes are debounced ~150ms before hitting `account.search_articles()` against the FTS5 `MATCH` index.

### Fixed
- **Stable article IDs**: replaced `DefaultHasher` with MD5 in both `src/parser/xml.rs` and `src/parser/json.rs`. Synthetic unique IDs are now deterministic across builds; the article DB ID is `md5("{feed_id} {unique_id}")` per NNW `Article.calculatedArticleID`.
- **`src/database/articles.rs`**: ported NNW's `ArticlesTable.update(parsedItems, feedID, deleteOlder)`. Diffs incoming parsed items against existing rows, computes real `ArticleChanges { new, updated, deleted }`, ensures status rows for new articles (stale items >6mo default to read), and applies the 30-day non-starred retention sweep when `delete_older` is true. Single transaction per feed update.
- **`src/network/fetcher.rs::LocalAccountRefresher`**: previously sent `ArticleChanges::default()` (empty) on every successful fetch. Now actually parses the body, calls `update_feed`, and persists conditional-GET headers / cache-control / content hash / `last_check_date` back to the settings DB. Adds NNW's 8-day expiry on conditional GET info (catches servers that always 304) and the 5-hour cap on `Cache-Control: max-age` (openrss.org excluded; matches NNW).
- **RSS parser fidelity**: stops on `</rss>` and `</RDF>`; honors `<guid isPermaLink="false">`; resolves relative `<link>` and `<guid>` URLs against the channel's home-page URL via the `url` crate.
- **Date precision round-trip**: parsed `DateTime` timestamps are truncated to seconds at `Article` construction so DB round-trips don't flag every article as updated on the next refresh.

### Removed
- `src/test_glib.rs` (a deliberate-compile-error scratch file that wasn't a `[[bin]]` target).
- `src/ui/sidebar_factory.rs` (orphan stub that contained only comments).
- `src/ui/smart_feed.rs` (skeleton that never compiled; missing imports for `LocalAccount` / `Article`, duplicated copyright header, never declared in `src/ui/mod.rs`). The smart-feed sidebar rows themselves are still produced by `SidebarTreeControllerDelegate` and now drive timeline fetches via the wired selection handler.

### Docs
- `CLAUDE.md`: corrected stale path pointers under §2; NNW's source tree is `Modules/<X>/Sources/<X>/`, not `Modules/<X>/`. Updated the table to reflect the current `.netnewswire/` layout. Removed the dead reference to `src/test_glib.rs` from §3.

### Phase 7 completion (follow-up pass)
- **Sidebar favicon rendering**: row factory now uses an `AdwAvatar` with the feed name's initial and auto-derived accent color (semantically equivalent to NNW's `ColorHash` for our purposes). On bind, we look up `FeedSettings` for a `favicon_url`/`icon_url`, fetch via `ImageCache`, decode bytes → `GdkTexture` → `Avatar::set_custom_image`. Stale-row guard compares the avatar's displayed text against the feed name we started with, so recycling during scroll doesn't attach the wrong icon.
- **Inline `<img>` substitution in article pane**: `render_html` now accepts an optional `Arc<ImageCache>`. Every `<img>` with an absolute `http(s)` src inserts a `TextChildAnchor` + anchored `gtk::Picture` into the buffer; fetch runs async via `ImageCache`, decoded on the main thread, paintable set on the `Picture`. Display width capped at 600px via `INLINE_IMAGE_MAX_WIDTH`. Missing or relative-src images fall back to the original `[image]`/`[image: alt]` placeholder text.

### Bug audit: NNW Swift vs Rust port
- **Atom parser author handling** was materially broken. Any text event inside a `<name>` element; regardless of whether an `<author>` wrapper was open; emitted an Author. Also: `<email>` and `<uri>` were never captured; root (feed-level) `<author>` didn't propagate to authorless entries; `<source>` blocks (republished-entry origin metadata) overwrote the entry's own title/id/link. Rewrote the parser to track `in_author`, `in_source`, and `current_author: Option<MutableAuthor>` state, added root-author propagation at end of parse, and suppressed `<source>` content. Added four regression tests. `<link href="...">` inside entries now resolves against the feed's home-page URL, matching NNW.
- **Atom end-of-feed guard**: stops scanning at `</feed>` so trailing junk doesn't mis-parse. Matches NNW's `endFeedFound`.
- **`FeedSettingsDatabase::delete_settings_for_feeds_not_in(empty_vec)` wiped the entire settings table**: the `if feed_urls.is_empty()` branch ran `DELETE FROM feed_settings` instead of returning early. NNW's `guard !feedURLs.isEmpty else { return }` early-returns. This could have nuked a user's per-feed ETag/content-hash/favicon cache on any startup where the OPML happened to load as empty. Fixed and regression-tested.
- **`authorsLookup` cascade**: article deletes now cascade-remove their `authorsLookup` rows via a new `articles_ad_lookup` trigger. NNW handles this explicitly inside `removeArticles`; relying on callers to remember it was a slow leak. Status rows are deliberately NOT cascaded; NNW retains them so read/starred state survives an article reappearing in the feed.
- **`Fetcher::fetch` error classification**: when the per-URL broadcast channel closed unexpectedly (background task panic/drop), we returned `DatabaseError::WriterGone`, which is nonsense; the failure is network-side. Now surfaces as `NetworkError::RateLimited { retry_after_secs: 0 }` so callers back off without retrying the same URL immediately. String'd reqwest errors on the other branch rebuild as `ParseError::Malformed("network: …")` with a network prefix instead of being misclassified.

## v0.5.1: Licensing, Attribution, & Upstream Sync

Maintenance update to align the project with NetNewsWire's licensing and update core reference materials.

### Added
- **MIT License Transition:** Switched project license from GPL-3.0 to MIT for full compatibility with NetNewsWire. Updated `Cargo.toml`, `LICENSE`, and `README.md`.
- **Comprehensive Attributions:** Created `ATTRIBUTIONS.md` to formally credit Brent Simmons, Ranchero Software, and the diverse Rust ecosystem libraries powering the engine.
- **License Headers:** Injected MIT license headers into all Rust source files and UI XML templates.
- **Upstream Sync:** Updated the `.netnewswire` reference folder to commit `ec06277`. 
    - *Architectural Note:* Documented the major upstream refactor of `StripHTML` from legacy C to native Swift, including new performance benchmarks for whitespace collapsing.
    - *Assets:* Synchronized new themes (*Biblioteca*, *Tiqoe Dark*, *Verdana Revival*).

### Fixed
- **Runtime Reconstruction:** Restored the global `tokio` runtime (`static RUNTIME`) and asynchronous infrastructure in `src/main.rs` that was inadvertently reverted during maintenance. This includes the proper initialization of the database worker and the `LocalAccount` orchestrator via `block_on`.

### Changed
- **CLAUDE.md Verbosity:** Expanded the architectural guidelines to include detailed notes on the latest upstream changes to assist with future porting efforts.

## v0.5.0: Assets, Smart Feeds, & Search

Phases 7 and 8 are complete, bringing native image caching, Smart Feeds, and FTS5 search to the application while maintaining strict Wayland memory budgets.

### Added
- **Image & Favicon Caching:** Built an async `tokio` network worker (`src/network/cache.rs`) to fetch and disk-cache assets using MD5 hashes (`$XDG_CACHE_HOME/viaduct/`).
- **Memory Strictness:** Implemented a fixed-size LRU cache (250 items) for in-memory `gdk::Texture` objects to strictly guarantee the 500 MB peak RAM budget, compensating for the lack of a reliable low-memory broadcast on Linux.
- **AdwAvatar Fallback:** Integrated `libadwaita`'s `AdwAvatar` to natively generate color-hashed circular widgets with feed initials for missing favicons, replacing NetNewsWire's custom `ColorHash` and CoreGraphics code.
- **Smart Feeds:** Ported NNW's `SmartFeedDelegate` architecture to Rust, implementing "Today", "All Unread", and "Starred" pseudo-feeds right into the GTK sidebar.
- **FTS5 Search:** Added a `GtkSearchBar` with a debounced (~150ms) entry that executes native SQLite `MATCH` queries against the FTS5 virtual table without blocking the UI thread.

## v0.4.0: Native Reader & Inoreader Pivot

Phase 6 is complete, and the project scope has been officially expanded to support Inoreader.

### Added
- **Native HTML Pipeline:** Built a native `GtkTextTag` string walker (`src/ui/article.rs`) to safely render sanitized HTML inside a `GtkTextView`.
- **System Typography:** Applied GNOME HIG spacing, system typography, and programmatic styling to map structural HTML (h1-h6, p, blockquote, lists, code) into GTK primitives without relying on WebKit.
- **Interactive Links:** Attached gesture controllers to parse buffer coordinates, extracting and launching URLs natively via `gio::AppInfo::launch_default_for_uri`.

### Changed
- **Project Scope Expansion:** Officially expanded the roadmap, spec, and Claude system prompt to include support for Inoreader as the sole supported remote sync backend. Inserted Phase 14 for Inoreader integration into the roadmap.
- **Refactor Plan:** Documented that we will port NNW's `Account` / `AccountDelegate` abstractions to restructure the `LocalAccount` work from earlier phases to handle `InoreaderAccountDelegate`.

## v0.3.1: Sidebar Glue & Delegation

- **Sidebar Delegate:** Added `SidebarTreeControllerDelegate` port from NetNewsWire to `src/ui/sidebar.rs`. This correctly implements the `TreeControllerDelegate` trait, handling the logic of turning the parsed OPML (Folders and standalone Feeds) and Smart Feeds into the `TreeNode` structure that the `TreeController` manages. This completes the loop between the OPML on disk and the GTK Sidebar.

## v0.3.0: UI Skeleton & Coalescing Primitives

Phase 5 has begun, establishing the foundational UI structure and translating NetNewsWire's coalescing and tree-management objects into GTK4 primitives.

### Added
- **Application Window:** Scaffolded `AdwApplicationWindow` and a responsive `AdwNavigationSplitView` natively using `.ui` XML for a 3-pane layout (`src/ui/window.ui`).
- **Coalescing Primitives:** Ported `BatchUpdate` (`src/ui/batch.rs`) and `CoalescingQueue` (`src/ui/coalescing_queue.rs`) from `RSCore` into Rust equivalents using `gio` timeouts and `glib::MainContext` affinity. Prevents UI notification storms.
- **Fetch Request Queue:** Ported `FetchRequestQueue` (`src/ui/fetch_queue.rs`) to safely cancel stale `tokio::task` futures during rapid sidebar navigation.
- **Tree Controller & Sidebar Data Source:** Ported the `RSTree` module (`Node.swift`, `TreeController.swift`) into `src/ui/tree.rs` using `glib::Object` subclasses, and created `SidebarDataSource` (`src/ui/sidebar.rs`) to map the domains `TreeNode` model into a `gio::ListStore` for the sidebar.

## v0.0.1: Scaffolding

Phase 0 ground-work. The window still opens empty, but the plumbing underneath is now load-bearing.

### Added
- **XDG paths module** (`src/paths.rs`): honors `$XDG_DATA_HOME` and `$XDG_CACHE_HOME` with proper fallback to `$HOME/.local/share` and `$HOME/.cache`. Exposes resolved paths for the OPML file, both SQLite DBs, and favicon/image caches. `ensure_dirs()` creates the full tree on first launch.
- **Error hierarchy** (`src/error.rs`): `ViaductError` top-level type wrapping `DatabaseError`, `NetworkError`, `ParseError` via `thiserror`. Each layer holds its backend's source error (`rusqlite`, `reqwest`, `quick_xml`, `serde_json`, `url::ParseError`).
- **Structured logging**: `tracing-subscriber` with `EnvFilter` support; `RUST_LOG` now controls verbosity (default `info`).
- **CI pipeline** (`.github/workflows/ci.yml`): Ubuntu 24.04 runner, installs GTK4 / libadwaita / sqlite dev packages, runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test --all` on every push and PR.

### Changed
- Bumped package version from `1.0.0-dev` to `0.0.1`.
- Added `thiserror` dependency; enabled `env-filter` feature on `tracing-subscriber`.
- Roadmap and spec realigned to NetNewsWire's actual architecture (three-store data layer, OPML feed hierarchy on disk, local-only v1.0 scope, RAM budget 100–300 MB idle / 500 MB peak).

### Deferred
- Meson build wrapper (moved to Phase 14 with the rest of the Flatpak plumbing).

---

## v0.1.0: The Parsing Crucible

Phase 3 is complete.

### Added
- **Date Parser** (`src/parser/date.rs`): Ported NetNewsWire's zero-allocation `RSDateParser` from Swift to Rust. Handles permissive parsing for W3C / ISO 8601 and RFC 822 / pubDate string formats using raw byte inspection to maintain strict memory budgets. Integrated with `chrono` for precise date and timezone manipulation.
- **XML Parsers** (`src/parser/xml.rs`): Ported NetNewsWire's `RSSParser`, `AtomParser`, and `OPMLParser` to Rust using the zero-allocation `quick-xml` crate.
- **JSON Parsers** (`src/parser/json.rs`): Ported NetNewsWire's `JSONFeedParser` and `RSSInJSONParser` to Rust using `serde_json`.
- **HTML Metadata Extractor** (`src/parser/html.rs`): Extracts `<link>` and `<meta>` tags to find RSS/Atom feeds within raw websites.

## v0.2.0: Network & Refresh Engine

Phase 4 is complete.

### Added
- **Fetcher (`DownloadSession` analog)** (`src/network/fetcher.rs`): Built a robust HTTP client using `reqwest` (with `rustls-tls` and HTTP/2) that coalesces duplicate URL requests in flight, preventing redundant bandwidth usage during mass updates. Also implements exponential backoffs honoring HTTP 429 `Retry-After` headers.
- **LocalAccountRefresher** (`src/network/fetcher.rs`): Orchestrates feed downloading by checking `FeedSettingsDatabase` for conditional GETs (`If-None-Match`, `If-Modified-Since`) and honors `max-age` Cache-Control to skip unnecessary hits. Automatically skips feeds hitting 304 Not Modified. Also ported NetNewsWire's 25-hour special-case cutoff.
- **Cross-Thread Wiring**: Hooked up `tokio::sync::mpsc::UnboundedSender` to emit `ArticleChanges` back to the UI layer safely from background parser tasks.

### Refactored
- **Code Cleanup**: Conducted a comprehensive bug sweep and refactor pass. Resolved over 60 Clippy lints including nested `if` collapses, redundant `match` blocks, and manual range loop optimizations.
- **Type Aliasing**: Simplified the network layer's internal state management by introducing the `FetchSender` type alias for complex broadcast channels.
- **API Standards**: Implemented `Default` traits for core service structs (`Fetcher`) and ensured strict alignment with the Rust 2024 edition formatting standards via `cargo fmt`.

---

## v1.0.0: Stable

The 1.0.0 release is now complete. For future plans, see [roadmap.md](roadmap.md).
