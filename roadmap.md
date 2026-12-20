# viaduct: Roadmap

What's done, what's next, what's deferred. Sequenced for maximum performance, full NetNewsWire **local-account and Inoreader** feature parity, and a strictly defined 1.0 Wayland/Linux release. Updated as of v4.6.0.

> Pruned 2026-11-30 to the plan shape (house convention: the roadmap is a plan, not an archive). Completed phases, audit records, and the fifteen upstream-sync windows collapsed to one-line shipped records at the bottom; every still-open item lives in **Open** with its upstream hashes. The per-window porting narrative (what moved upstream, what skipped, why) lives in `AGENTS.md` §2; the shipped detail lives in `patchnotes.md` and git history. New sync windows land their candidates directly in Open instead of opening dated sections.

---

## Memory Budget (binding envelope; spec.md §10/§11 is the authority)

*   **Idle**: 400–500 MB after a warm refresh + image-cache warm.
*   **Peak**: < 600 MB under realistic load (the 15–30 min cadence, mostly conditional-GET 304s); continuous force-refresh stress (every 5 min, force=true) plateaus at ~540 MB.
*   **Regression bar**: peak past 600 MB on the realistic 30-min-cadence test is a regression (spec §11). Every refresh logs anon/file/shmem deltas on the `diag: refresh cycle` lines, so the next leak surfaces fast.

The original "idle 100–300 MB, peak < 500 MB" targets were retired in v2.6.20 when they proved unreachable under the GTK4 + WebKit + GLib baseline; spec §11 is the post-mortem and the binding text. Features that blow the envelope get gated, deferred, or cut. The "Single Neutered WebKit Instance" rule stands unchanged: exactly one article `WebKitWebView`, no JavaScript, no WebProcess bloat (the transient video-dialog WebView is the sanctioned exception).

---

## Open

### The next feature build: images & media arc (merged candidate)

- [ ] **Images & media arc, merged** *(Brandon calls the build; runs in-house per the standing roadmap directive)*. One feature spanning three windows: (1) the October 25 media/attachments arc (`df20c6cc1`, `4a842f8ef`, `9ac622102`, `81088cb21`, `641c2818a`, `b22294f1a`, `3838725d0`, `473a94bb0`, `876e0a006`, `17b9a5b54`, `77075a188`, `18380e800` and kin): richer Media RSS metadata (width/height/medium, `media:group`, merged duplicate attachments, `itunes:image` as article image, `media:description` as last-resort body); our `attachments` JSON column already exists, so the schema work is widening, not a new column. (2) The November 8 `Modules/Images` rewrite (`6831d31fc` DownloadedImageCache, `ebfa6ed0e` disk size cap, `4f6ff7d50`/`edd83c59d`/`ec803f9f7` ThumbnailTaskQueue + per-host Retry-After, `e3e7bf324` icon precedence chain, `f2ac871b9` ArticleThumbnailFinder, `1f418a17c` HTMLImageParser, `f05a9f110` original-size storage, `92059c4c1` HTMLImageAttributeInserter, `7c89314ea` ArticleImageSchemeHandler): persistent image DB + bounded disk cache, thumbnail finding/download, timeline thumbnail rows, local-copy image scheme (our `viaduct-img://` pattern extended to full article images). (3) The November 23 primary-media addenda (`1d8ae6abe`, `2631c157a`, `9aea5204a`, `898c44f96`, `f28c08c45`, `409c55b39`, `5fc54daa6`, `9c787187b`, `632e4a68e`: the `[[primary_media]]` renderer + rewritten enclosures + per-site image-identity special cases; RSParser attachment-metadata trio `39cd96839` Guardian widest-rendition merge, `9e0c28fcc` Gravatar as author avatar, `d8417db7d` feed-image enclosure skip). Also folded in: the `template7.3.html` theme mechanism plus the Gray and Plum bundles (`6ba1b38e1`, `32e88baac`, `9e71cec4b`, `518ef1cf5`; our macro processor prints unknown `[[key]]` tags literally, so the templates land with the renderer), the grayscale-feed-icons feature (`cfb4c32a5`, `f02250d38`, `7f6aca32b`, `b528ad3d5`, `1875a0f9e`, `fcfd7d207`, `cdaaef1dc`; gdk-pixbuf desaturation on the GTK thread, no new deps), and the small-thumbnail row alignment trio (`77e2c298d` Mac + `37e54f40b` iOS layout, `f3a0102c3` default flip: with small thumbnails and feed-name-and-date-above-title both on, the date line spans the thumbnail column and the thumbnail top-aligns with the title). No new deps (gdk-pixbuf decode on the GTK thread, as tray.rs already does); schema work is viaduct-core side-tables, additive. In-pane YouTube playback stays declined under §7.4 (the video dialog covers it). Countervailing skips recorded in the window notes: images tuning (`a509c7d01`, `d0b79171d`, `d404cf18a`, `7908c801b`), the default-theme rework (`798c6fc58`, files we do not bundle), and `html_url_resolver` staying script/style-only unless upstream grows resolver-side handling.

### Deferred candidates (awaiting a call or a window)

- [ ] **In-article find** (NNW `abb71358b`, `84e653a23`, `63edb5cbc`, `68d3f0ae4`, `ea3ee6d0a`): upstream's platform halves are WKWebView/UIFindInteraction plumbing, but WebKitGTK ships a find controller, so the feature itself is portable. Small, self-contained UI work; no upstream logic to port.
- [ ] **Independent status-send timer** (candidate 416; NNW's `ArticleStatusSyncTimer`, Jun 20 window): statuses currently ride the refresh cadence since v3.6.0; this timer decouples them and backs off when idle, so stars land server-side within minutes of the click.
- [ ] **Persistent favicon failure caching + SVG filtering** (NNW `1af39fe86` lineage, Jun 20 window): transient-vs-permanent favicon failure classification with backoff, plus dropping SVG favicons unsuitable for a 24 px avatar. Our `favicon_discovery.rs` re-probes on every miss; cold-start win on dead-favicon hosts. Bring `feedURLSubstringsToIgnoreFeedIconURL` along if feed-declared icons ever land.
- [ ] **HTMLMetadata SQLite cache** (Jun 20 window): persistent discovery-metadata cache (upstream: transient 5 h / permanent 11 days / success 149 h TTLs) to cut repeat home-page GETs on slow or metered networks.
- [ ] **Single-query aggregate counts + per-feed last-update dates** (NNW `ArticleCounts`, `fetchLastUpdateDates`, Jun 20 window): one-query totals and per-feed `MAX(coalesce(published, modified, arrived))`; useful only if a "last updated" sidebar affordance is wanted.
- [ ] **Feed-declared icon URLs + ignore list** (NNW `1af39fe86`, `24b294a87`, Jul 17 window): inapplicable until `favicon_discovery` ever reads feed-declared icons; bring the list and its substring semantics together, plus the shared-icon-URL fix.
- [ ] **Icon-background luminance** (NNW `5aa0dd386`, Jul 17 window): port the fixed version if ever implemented (skip transparent pixels, un-premultiply, divide by pixels processed).
- [ ] **Activity-log instrumentation parity** (Jun 20 window): didReceiveResponse / redirect chains / detailed skip reasons in the ring buffer; ours records terminal states only. Observability polish, not correctness.
- [ ] **System suspend/resume timer pause** (Jun 20 window): logind D-Bus `PrepareForSleep` hook around the periodic-refresh timer. Minor on desktop; matters for mobile GTK form factors.
- [ ] **Feed-health persistence** (09-12 blitz residue): persist DNS/TLS-dead feed state so dead feeds stop looking healthy in the UI.
- [x] **FIXED (decimal item ids, unverified live): Inoreader status sends silently skip every article** (found 2026-12-17 during the Miniflux build). The delegate keys articles by hash (`article_id_for(stream_id, unique_id)`, `database/delegate.rs:575`), but the status-send path parses article ids as decimal integers (`item_id_parameter`, `network/inoreader.rs:199`) and drops every id that fails the parse, which is all of them. Local read/star changes therefore almost certainly never land server-side, and the next remote-to-local reconcile sees them as unsynced deltas. Never noticed because it is unverifiable live (no Inoreader Pro app registration; the v3.4.0 item-ID conversions fixed the API-side encoding, not this local-identity mismatch). Fix shape: Inoreader article identity becomes the canonical decimal id (the Miniflux pattern, upstream's `syncServiceID` contract), which needs a migration decision for existing hashed-id rows and statuses, and stays unverifiable until a Pro registration exists. Miniflux is unaffected (entry ids by construction).
- [ ] **Accessibility name/role pass** (09-12 blitz residue): a11y labels across the sidebar, timeline rows, and dialogs.
- [ ] **Mastodon share entry** (parked by decision): needs a `mastodon-instance` GSetting picker first; the v2.6.25 share surface is complete without it.
- [ ] **Smart-feed rule editing** (parked by decision): AND-only v1; edit-existing stays deferred, delete-and-recreate is the accepted answer.
- [ ] **Timeline mark-read-on-scroll + timeline-end next-unread feed** (Dec 17 window; NNW iOS `420427303`, Mac `2f9fdd08b`/`0187681bb`, with `f687139b1`'s revert showing mark-when-shown is the stable variant; next-feed: `7db35f3f1`, `98570340d`, `e2ce85cfc`, `fa5a116cf`, `f4f46282a`): neither platform half ports, but both behaviors are GTK-implementable. viaduct marks read on selection today; changing that is a product decision (Brandon's call).
- [ ] **Watch:** NewsFlash moved its sidebar/tag lists from `GtkListView` back to `GtkListBox` keeping the `TreeListModel` (#731), a mature peer finding ListView painful for a tree sidebar; revisit only if our sidebar ListView ever fights us. Lower-priority NewsFlash ideas: swipe-between-articles (#173), category-wide settings (#910), don't-restore-collapsed-sidebar (#918).

### Blocked on Brandon

- [ ] **Flathub submission**: onboarding credentials, not code; target the current tag series (decision 64 superseded: the io.github.* rename shipped in v4.0.0, not v3.8.0). In-sandbox article-pane exercise (image scheme, font scheme, link interception) rides the submission session.
- [ ] **Live end-to-end Inoreader verification**: the developer API needs an app registration and inoreader.dev's program needs a Pro plan; every mechanism between login and the API call is test-covered until one exists.
- [ ] **The 20f hands-on pass** (keyboard in hand, Hyprland + a GNOME session; the pilot's lesson is that exactly this class of check catches what scripts miss):
  - Tab-order / focus traversal across the three panes with no mouse; F9 and Ctrl+F reachability when the outer paned is collapsed (`viaduct/src/ui/actions.rs:55,152`).
  - Three-pane `GtkPaned` geometry at Hyprland tile widths (halves/thirds/quarters of 1920/2560/3440): sidebar default 260 px, timeline 340 px (`window.ui:52,61`), 600 px auto-hide boundary behavior (`window.rs:155-167,172,1923`); decide whether the deferred inner collapse is worth building or becomes a wont-do.
  - Dialog sizing at narrow workareas: the seven fixed-size dialogs (activity 640x560, smart feed 560x520, add feed 440w, welcome 520x640, preferences 600x700, video 960x560 at `article_pane_view.rs:698-699`); drop widths or wrap if any overflows a quarter tile.
  - GNOME-independence: which `org.freedesktop.impl.portal.Settings` backend actually answers on Hyprland (`theme.rs` shim + `preferences.rs:71`); `select_for_dark_mode` (`article_renderer.rs:264`) and the Adwaita theme's media query under portal flips; the Adwaita theme's Cantarell fallback chain from-source on a bare box (`data/themes/adwaita/stylesheet.css:55-56,102-103`).
  - Wayland/Hyprland: notification click actually raises the window through swaync (xdg-activation, `window.rs` re-summon path); link/enclosure opening resolves the real default browser/player with no gvfs running (`article_renderer.rs:435,412`); WebKit hardware compositing under wlroots (`article_renderer.rs` lockdown profile); fractional-scale (1.5x) article-pane rendering crispness.
  - CSD posture: `gtk-decoration-layout=""` leaves every pane control reachable and closing possible by keyboard or WM bind.

---

## Shipped (one-line records)

**Founding plan (pre-1.0).** The Architecture Strategy section this file once carried shipped long ago in evolved form: the plan guessed Adwaita navigation splits and unwritten theme names; reality is the nested `GtkPaned` shell (v3.0.0), the byte-perfect NNW theme bundles (v1.1.0), and the v1.5.0 workspace split. Full record: spec.md and AGENTS.md §3.

**Phases 0–18 (v0.0.1 – v2.0.0).** Scaffolding, data models, the parsing crucible, network/refresh, UI skeleton (Phases 0–5); neutered WebKit theming, asset/memory, smart feeds + FTS5 search, keyboard nav, Reader View, enclosures, OPML import/export, system integration, the pruning engine, the Inoreader engine, QA/debug (Phases 6–16, v1.0–v1.6); v1.7.x–v1.10.0 polish (Add Feed dialog, context menus, sync-on-open, perf instrumentation, the Phase 17 background daemon); Phase 18's three-pane decomposition (v2.0.0; window.rs 2900 → 2043).

**The v2.x decade (v2.1 – v2.9).** Sidebar editing, print, appearance popover, custom smart feeds, share surface, activity log, welcome dialog, sort options, font overrides, drag-and-drop, per-feed notifications, the tray (v2.4–v2.7); the v2.6.3–v2.6.20 memory arc (mimalloc, WAL containment, bounded refresh concurrency, conditional-GET periodic refresh; the budget envelope rewritten, spec §11); Phase 19 keyboard-first (v2.9.0); v2.8.0–v2.8.3 upstream ports (namespaced-subtree skip, timing rules, the sync-abort fix).

**De-adwaita (Phase 20, v3.0.0, 2026-07).** Portal dark/light (vir-gtk shim since 2026-09-06), owned widgets, the flat Kanagawa sheet, the atomic shell cut; Flatpak build-verified v3.7.5 (cargo-sources, offline build, DBusActivatable service file).

**Audit record (2026-09-04 – 09-15).** AUDIT_THREE, the blitz record repairs, the six-lens audit, and THE FINAL AUDIT executed across v3.8.0–v4.1.0: docs truth sweep, the sync write-half + star-preserving mark-read (v3.9.0), the Flatpak offline build + io.github.* app-id migration + GitHub metadata (v4.0.0), the visual harvest (v4.3.0). Declined subsets recorded in the audit entries; still-open residue lives in Open above.

**v4.4.0 roadmap harvest (2026-10-24).** Unread-count display modes, the Update Inoreader Credentials dialog, the `feed:`/`feeds:` subscription handler, the status bar absorbing the progress strip.

**Issue-driven: #1, the Inoreader first-login journey (v4.4.3, 2026-11-13).** Keyring + token verification off the GLib main loop, empty-OPML now drives the sync, per-request AppId/AppKey resolution with an actionable toast.

**v4.5.0: Miniflux accounts (2026-12-17).** The third account type, ported from NNW PR #5405 (the roadmap candidate, built in-house on Brandon's call): native REST `/v1` caller with API-token or Basic auth, server-side article fetch through `changed_after` windows (per-feed HTTP refresher skipped for Miniflux accounts; entry-id identity), the server-deletion flow (404 backfill drops statuses), folder = category reconcile keyed by server id, version detection with pre-2.3.2 fallbacks, Add Miniflux Account dialog, spec §4.2 amendment. Riding the same release, the December sync window's four ports: the DateParser month-first/meridiem/attached-offset/nil-fallback arc (NNW `46aa0e351` #5469 + `ec7ea1713` + `f07651132`), the Tiqoe Dark byte-sync (aggregate to `7eb61fc88`, PR #5589), reactormag title-in-content blanking (`0937d656b`), and the empty-title hide (`bcd8717bd`).

**v4.6.0: contributed review sweep (2026-12-20).** First external contribution: 46 commits across PRs #19/#20/#21 by @user236404, one commit per fix, verified by three independent reviews plus per-branch and combined local batteries and a GUI smoke pass before merge. Fixes 32 bugs across data/sync (search corruption on article rewrite, read/star overwrite races, OPML edit races and per-account OPML files, non-UTF-8 feeds, Inoreader decimal ids + read-history, the Miniflux retry/notification/credential batch, secret redaction + same-host redirects) and reading/UI (Mark All cap, refresh selection retention, sidebar selection, keyboard scheme checks, relative images, local-time dates, smart-feed badges, search words + cap, Next Unread continuation, `feed:` cold start). Adds Quit from the main window (Ctrl+Q), drops the Pocket share entry, builds without OpenSSL (reqwest 0.11 and the 41-package TLS tree leave the lockfile), and indexes `articles.feed_id`. Ride-along: the id-cleanup status sweep scoped to the rows the feed-scoped sweep deletes. Follow-up candidates recorded as issues from the review: upgrade-cycle new-article count suppression, an Inoreader missing-backfill per-cycle cap, the search stale-generation guard, and the folder-only OPML import discard.

**Upstream sync windows (weekly, charter runs it; narrative in AGENTS.md §2).**
- 2026-05-27 `8c02fb3ba`: namespaced-subtree skip (v2.8.0); timing rules + logical-date sort (v2.8.1).
- 2026-06-20 `4c85c907f`: subdomain matching, `last_response_code`, VACUUM throttle (v2.8.2); six open items moved to Open.
- 2026-07-17 `08d10f501`: five sync/stripper ports (v2.8.3); sanitizedTitle (v3.2.0); Reddit throttle (v3.6.0, superseded v4.4.4); scrollbar-gutter (v3.7.5); two icon items open.
- 2026-09-03 `d794eeafb`: eight ports (v3.4.0: reconcile merge, item-ID conversions, conditional-GET commit gating, key-scoped deletes, OPML control chars, link allowlist, web-process recovery, body extraction); rate-limit machinery (v3.5.0); browser UA + openrss throttle + the sync driver (v3.6.0); xml:base (v3.7.0); unquoted-attribute scanner (v3.7.3).
- 2026-09-15 `dc74019c2`: nothing ports.
- 2026-10-02 `eb398b9ab`: five ports (v4.0.4: textinput skip, Slashdot paragraphs, redirect identity, tab-size, Tiqoe sync); Today index seeks (v4.0.5), instapaper_ignore strip (v4.0.6), HTTP excerpts (v4.0.7); sort-by-title + ingest body text + unread single-flight (v4.1.0); Add-Feed UX (v4.2.0).
- 2026-10-04 `8c322c287`: nothing ports.
- 2026-10-09 `7cd2e4f31`: CJK autospace + Tiqoe sync (v4.2.1); unread-display modes (v4.4.0).
- 2026-10-11 `a3e61ddc5`: proxied-Slashdot + numeric titles (v4.3.1); credentials updater + badge a11y (v4.4.0).
- 2026-10-22 `63aa234df`: MacRumors stray-`<br>` + magnet links (v4.3.2); status bar (v4.4.0).
- 2026-10-24 `d9ec7df6f`: nothing ports; `feed:` handler (v4.4.0).
- 2026-10-25 `70c5dce65`: plain-text rendering (v4.4.1); the media arc joins the merged candidate.
- 2026-11-08 `65b51f262` + `f3a0102c3`: scanner raw-text set (v4.4.2); the images arc joins the merged candidate; the thumbnail-layout trio rides it.
- 2026-11-23 `cea2aeccf`: Reddit wholesale skip + Tiqoe/Verdana byte-syncs + Atom CDATA title test (v4.4.4); the primary-media addenda join the merged candidate; in-article find recorded.
- 2026-11-30 `43964754d`: nothing ports; the Miniflux arc recorded as a Deferred candidate (later shipped in v4.5.0).
- 2026-12-17 `7eb61fc88` (+193, the mac-7.4 / iOS-7.4 line): four ports shipped in v4.5.0 (listed above); mark-read-on-scroll and the timeline-end next-unread feed recorded as inspiration candidates; the image-identity cluster rides the merged arc.

**Post-release housekeeping (2026-11-23 – 11-24).** viaduct-core's unused ammonia declaration dropped (`4e60afb`); GitHub Release titles normalized to the patchnotes heading line (v4.4.3 + v4.4.4).
