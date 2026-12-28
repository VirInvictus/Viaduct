# viaduct: AI Agent Architecture & Guidelines

This file is the definitive reference for AI agents and human contributors working on **viaduct**. Project-scoped rules here **override** anything in `~/.zcode/AGENTS.md` for work inside this repo.

Before you touch code, read `README.md`, `spec.md`, `roadmap.md`, and `patchnotes.md`. They carry invariants this file does not repeat.

## Section map (read on demand)

§1 What viaduct Is · §2 Source of Truth: `.netnewswire/` (the porting ledger) · §3 Codebase Map · §4 NetNewsWire Porting Philosophy · §5 Toolkit: plain GTK4 · §6 Data, Storage, and Thread Model (invariants) · §7 Agent Operational Constraints · §8 Quick Reference

---

## 1. What viaduct Is

**viaduct is a port of NetNewsWire to GTK4 and Rust. That is the entire project.**

NetNewsWire is open-source, battle-tested, and has already solved every hard problem in this domain: feed parsing, date parsing, conditional GETs, article deduplication, coalesced UI updates, memory discipline. We are translating that solution from Swift/AppKit to Rust/GTK4 so Linux users can have it. **We are not designing a new RSS reader.** We are not re-litigating its architectural choices. We port first, then we make it work on Linux.

If you catch yourself thinking "I have a better idea": you don't. Go read the corresponding Swift file in `.netnewswire/` and port *that*. The app is local-first (local, Inoreader, and self-hosted Miniflux accounts; no other remote per §7.3), renders articles through exactly one locked-down `WebKitWebView` (§7.4), and holds to a strict memory budget. Targets GTK4 4.16+ on Wayland (Hyprland or GNOME). **libadwaita was dropped in v3.0.0** (Phase 20); the app is plain GTK4 + WebKitGTK with a viaduct-owned design layer.

Current version: **v4.6.2**; the version-by-version prose in this file stops at the v2.0.0 milestone, so read `patchnotes.md` for the v3.x arc. Test-count baseline (2026-12-27, v4.6.2): **365 tests**, counted from the runner (`cargo test --workspace`), not by grepping attributes; here the grep count runs *behind* the runner (362 attributes vs 365 run). Historical per-release numbers were ad-hoc (v3.4.0's "142 total" undercounted; the roadmap's v3.0.0-era "162" was a point-in-time figure). v4.6.0 is the contributed review sweep: 46 commits across PRs #19/#20/#21 by @user236404 (one commit per fix), merged after three independent reviews, per-branch and combined local batteries, and a GUI smoke pass; the maintainer hardened the Inoreader id-cleanup's status sweep as a ride-along. The Inoreader sync engine is driven once per refresh cycle since v3.6.0 (`run_refresh_with_tally` calls `Account::sync_with_remote` after the feed refresh; local accounts no-op; there is no independent status-send timer yet, roadmap candidate 416). Tagged stable points: v1.6.0 (collects the v1.5.x stability arc: workspace split, Meson, NNW-parity audit, visual identity, theme-contrast picker, adaptive-layout fixes, working YouTube playback via iframe wrapper). The v1.7.x series filled in the obvious missing UI (Add Feed dialog, right-click context menus on sidebar + timeline). v1.8.0 added sync-on-open + periodic-refresh preferences. v1.9.x is the perf-instrumentation arc: `viaduct::perf` log target with structured timing on every sidebar click, cancel-stale-fetch generation counter, bulk folder-aggregation DB op, and the v1.9.1 caps on `strip_html_for_preview` (400 chars) and `scan_html_for_video` (8 KB) that cured the "Digital Antiquarian feels slow" report. **v1.10.0 landed the Phase 17 background daemon**: window-hide-on-close + `run-in-background` GSetting + portal request via `ashpd` + D-Bus re-summon + idle-memory drop on hide. Phase 17's only remaining bullet is the Flathub tag (blocked on user: onboarding credentials, not code). **v2.0.0 ships the Phase 18 architectural refinement**: the three-pane decomposition (`ArticlePaneView` / `TimelineView` / `SidebarView`: pre1/pre2/pre3) shrank `window.rs` from 2900 to 2043 lines (−30 %); pre4 promoted `article_renderer.rs` into a dedicated `ViaductArticleRenderer` GObject with a per-renderer `WebContext` so the `viaduct-img://` + `viaduct-font://` scheme handlers no longer leak onto `WebContext::default()` (and into the video-dialog WebView); pre5 moved unread-count aggregation into `TreeNode` (folder/group totals auto-derive from leaves via `notify::unread-count` cascade); pre6 polished the WebKit ↔ GTK CSS bridge with `currentColor`-driven scrollbars, a 150 ms article-to-article fade-in, and `--accent-color` propagation that picks up the libadwaita system accent for the Adwaita theme. See `roadmap.md` for the live phase plan, `patchnotes.md` for the shipped log, and `docs/debugging.md` for the perf-log workflow.

**License:** MIT. **Edition:** Rust 2024.

---

## 2. Source of Truth: `.netnewswire/`

A full clone of NetNewsWire lives at `.netnewswire/` in this repo. **It is already there: do not re-clone, re-download, or `git submodule add` it.** Treat it as read-only reference material.

> **Note on Latest Upstream Sync (December 27, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to
> `27ea384cf` (+75 commits over the prior `b29077014` sync; Dec 20 –
> Dec 27, the `mac-7.4.1` release plus the `mac-7.5b3`–`b5` beta
> line). The overwhelming bulk is a custom Mac toolbar rework (~30
> commits: `NSToolbar` replaced by a custom view, a customize-toolbar
> window, icon/text/text-only modes, overflow menu) and a Mac
> appearance arc (sidebar background choices, muted-accent and
> selection-color settings, hairlines): AppKit, out of scope.
> `RSParser`, `ArticlesDatabase` (the module), `RSDatabase`,
> `SyncDatabase`, and `FeedFinder` were untouched. **One port shipped
> in v4.6.2:**
> *   **NASA embedded-document fix** (`2569b5a41`, #5640): feeds that
>     embed an entire HTML document partway through an article lost
>     everything before the embedded `<body>` tag, because
>     `extract_body_fragment` read that tag as the article wrapper.
>     Both halves ported into `article_renderer.rs`: `body_fragment`
>     returns `None` when real content precedes the body tag (after
>     wrapper removal the prefix must be all whitespace), and
>     `removing_document_wrapper` loops, removing every doctype, head
>     block, and html/body tag occurrence (an article can embed more
>     than one document). Upstream's new test shape ported. The
>     commit's NASA CSS (`nasa.gov` domain map, class selectors) is
>     inert here (ammonia strips `class`; we never carried the per-feed
>     additional CSS mechanism, `191febbc2` on record, and the new
>     `feedSpecificCSSByFeedDomain` subdomain-map variant joins that
>     record). Its `svg` CSS additions are inert (ammonia strips
>     `<svg>`) and the `main.js` transform strip is dead under §7.4.
> *   **Skipped: the generated-favicon arc** (`25e939440` letter tile,
>     `1ccfb719c` typefaces, `f2f32e273` jewel tones): `ColorHash` is
>     deleted upstream, its role absorbed into `FaviconGenerator`
>     (letter + color + typeface hashed from the feed URL, AppKit/UIKit
>     drawing). Viaduct already ships the feature in its own idiom
>     (`avatar.rs` initials on a `color_for` hash), so our `color_for`
>     port stays valid. Roadmap candidate: align on URL-keyed jewel
>     tones, stabler than our name-hash (same-named feeds collide).
> *   **Skipped: the default-theme restructure** (`8cf1d0564`,
>     `e6f1991ee` Evergreen = the old default, `9732c13f9` migration,
>     `ba812ad76` the new Default, `220972718` creator rename): the
>     virtual in-tree default theme became two real `.nnwtheme`
>     bundles. We bundle neither (our default is the in-house Adwaita
>     theme); all 8 bundled copies byte-verified unchanged at the tip
>     (NewsFax/Promenade carry only their recorded newsfoot appends;
>     the Gray/Plum/Verdana Revival deltas this window are Info.plist
>     metadata we do not bundle). Roadmap candidate: bundle the
>     Evergreen/Default stylesheets as additional themes, the same
>     drop-in as the existing eight.
> *   **Skipped: hide-read settings rework** (`27ea384cf`): per-item
>     hide-read choices became four scope settings (Today, Starred,
>     folders, feeds) with a majority-vote migration. Our single global
>     show-read toggle is our shape; per-scope filtering is a product
>     decision, not a port.
> *   **Skipped / inert:** the SVG icon-sizing pair (`aab014d0b`) and
>     the `svg` max-width CSS (ammonia strips `<svg>` tags; the
>     `nnw-icon` CSS keys on a main.js class, dead under §7.4); the
>     core.css share-link selector additions (`twitter.com/intent/`,
>     `//x.com/intent/`, `facebook.com/sharer`, `.social-icons`)
>     extend a share-link hide block our pane never carried (the
>     href-attribute selectors would survive ammonia, recorded as a
>     candidate); the Mac timeline prefs pair (`3ec153ce3` medium
>     default text size, `862a64568` always-above-title plus setting
>     removal) is AppKit; version/appcast/status commits are packaging.
> *   **Roadmap candidates (recorded in `roadmap.md`):** URL-keyed
>     jewel-tone avatar colors; bundling the Evergreen/Default
>     stylesheets; the share-link hide block.
>
> **Companion clones:** `.newsflash` and `.liferea` were not reviewed
> (weekly-sync charter: NNW only).

> **Note on Latest Upstream Sync (December 20, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to
> `b29077014` (+28 commits over the prior `7eb61fc88` sync; Dec 17 –
> Dec 20, the `mac-7.4.1` / `iOS-7.4.1` release line). The bulk is a
> "keep the selected article when the list mutates under it" arc plus
> iOS navigation work and release plumbing. `RSParser`, `RSDatabase`,
> `RSWeb`, `RSCore`, `SyncDatabase`, `Articles`, `FeedFinder`, and
> `Themes/` were untouched (all eight bundled theme copies re-verified
> against upstream at the tip; NewsFax and Promenade carry only their
> recorded newsfoot appends). **Nothing ports; no release.**
> *   **Skipped / already our shape: the keep-selected-article arc**
>     (`d1d3ba21d` the Mac setting + Starred-feed change, `f061c8b4d`
>     unstar-in-Starred, `a6298330e` + `89f9f899c` Clean Up,
>     `90c4de2c6` mark-all-read, `b30314261` + `5fed4fa0d` the iOS
>     settings halves, `44d630a34` the ArticleArray identity lookup):
>     upstream timelines drop articles the moment they stop matching
>     the visible filter, so unstarring in the Starred feed, marking
>     read with hide-read on, or Clean Up could yank the article being
>     read. The fixes add a `timelineKeepSelectedArticles` preference
>     (default on), an `ArticleIdentityKey` row lookup replacing
>     derived-equality `firstIndex(of:)`, and a
>     `nextArticle(afterRemoved:in:)` selection-recovery helper with
>     tests. Viaduct never had the bug: status changes flip rows in
>     place with no refetch (`set_read_ids`, `act_toggle_star`), and
>     `reload_current_timeline` re-inserts the still-showing article at
>     its old position when the refetched list would drop it, then
>     reselects by `article_id`. Every row lookup we have is
>     identity-keyed or positional; no full-struct equality exists to
>     fix. Ours is the unconditional behavior upstream just made a
>     default-on preference.
> *   **Skipped: `isFromSyncService` churn** (`f3c8eb127` re-add,
>     `9eea00600` remove): a `StatusesDidChange` userInfo flag threaded
>     through `Account.updateStatusesAsync` and every delegate (the
>     Miniflux delegate's 10-line delta this window is purely that
>     signature change). We have no NotificationCenter statuses
>     notification (GTK handlers key off the status-write futures), and
>     the net upstream effect is zero: introduced Dec 19, gone Dec 20.
> *   **Skipped: iOS/Mac platform work** (`82581c28e` the iPad
>     sidebar-width auto-mark-read bug, `52299f5e4` swipe-gesture
>     conflict, `d9d42fa81` toolbar restore, `3d0ba11fd` nav-controller
>     removal, `ed44ac567` nav-bar crash guard, `649b865ef` +
>     `95accda27` the Spanish-localization removal, plus the
>     version/appcast/status commits): UIKit/AppKit machinery, strings,
>     and packaging. viaduct has no mark-read-on-scroll (roadmap
>     candidate) and no localization.
> *   **Roadmap addendum:** `c24454f2a` (mark scrolled-past articles
>     read at the start of a new drag, so scrolling back does not
>     cancel the auto-mark) and `82581c28e` recorded as data points on
>     the existing timeline mark-read-on-scroll candidate; no new
>     candidates.
>
> **Companion clones:** `.newsflash` and `.liferea` were not reviewed
> (weekly-sync charter: NNW only).

> **Note on Latest Upstream Sync (December 17, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to
> `7eb61fc88` (+193 commits over the prior `43964754d` sync; Nov 30 –
> Dec 17, the `mac-7.4` / `iOS-7.4` release line, tags `mac-7.4b2`
> through `mac-7.4` plus the `iOS-7.4-*` line). The bulk is the
> mark-read-on-scroll arc, timeline cleanup and undo edge cases,
> error-log detail work, status-bar and toolbar polish, and 7.4
> release plumbing; `RSWeb` logic, `RSDatabase`, `SyncDatabase`,
> `FeedFinder`, `RSCore`, and `Articles` were untouched (test files
> churned to Swift Testing). **Four ports shipped in v4.5.0:**
> *   **DateParser month-first and fallback fixes** (`46aa0e351`
>     #5469, `ec7ea1713`, `f07651132`; comment refresh `e255f8638`):
>     pubDates that put the month first ("Nov 25, 2026", "Fri, Nov 27
>     2026 02:07:36 PM") parsed to January 1970; dates missing the
>     month or year were guessed instead of falling back to arrival;
>     AM/PM was ignored; a numeric offset attached to the time
>     ("00:00:00-0800") went unread; "GMT-0800" read as plain GMT; and
>     a four-digit year after the month could be taken as the day
>     (`ec7ea1713`'s two-digit-day guard). Our `date.rs` was the
>     pre-fix shape line for line (day-first scan, `unwrap_or(1970)`,
>     GMT/UTC hardcoded to 0). The dispatcher now returns the sniffed
>     parser's result directly (nil included), so monthless or
>     yearless strings reach the arrival-date fallback instead of the
>     W3C misread; upstream's full test shapes ported.
> *   **Tiqoe Dark stylesheet sync** (aggregate to `7eb61fc88`; PR
>     #5589 merged as `235742960`): bundled copy fast-forwarded to
>     byte-identical (Daring Fireball / ProPublica / Ghost / Atavist
>     audio and video styles, xkcd and Cat-and-Girl image styles, the
>     font-sizing-to-CSS rework with `max-width` 44em to 35.2em, the
>     `dvh` switch, the site-specific rule wave). Recorded divergence
>     unchanged: `[[font-size]]` stays unsubstituted in our pipeline
>     (the GSettings font scale drives sizing); the 35.2em column is
>     em-based so it scales with the user's setting. `template7.3.html`
>     also changed but is not bundled (rides the images & media
>     candidate). Gray, Plum, and the other seven bundled themes
>     verified unchanged at the tip (NewsFax and Promenade carrying
>     only our recorded newsfoot appends).
> *   **reactormag title-in-content** (`0937d656b`): feeds whose
>     content starts with the article's own styled title get an empty
>     `[[title]]` substitution (exact feed URL match
>     `https://reactormag.com/feed/`, raw bodies only, mirroring
>     upstream's `extractedArticle == nil` gate) into the per-feed
>     special-case family in `article_renderer.rs`.
> *   **Empty-title hide** (`bcd8717bd`): `.articleTitle:has(a:empty) {
>     display: none; }` from upstream's core.css into
>     `VIADUCT_PANE_OVERRIDE_CSS` (we don't bundle core.css); covers
>     untitled articles and the blanked-title case above.
> *   **Skipped / inert:** the WordPress `sizes="auto"` strip
>     (`a80656c6c`) is main.js and cannot trigger here (ammonia's
>     default `img` attribute set keeps only align, alt, height, src,
>     width; our override forces `img { height: auto !important }`);
>     the per-feed additional CSS mechanism (`191febbc2`) keys on
>     class selectors ammonia strips, so its only current entry
>     (reactormag `.post-hero-*`) matches nothing here (the mechanism
>     is on record for any future non-class need); the image-identity
>     cluster (`63986f5c0`, `005ad5212`, `f17f639a5`, `69acad4d0`,
>     `1f88e20a9`, `f3eb190e7`) extends the primary-media renderer and
>     rides the merged images & media candidate; `b1f06f385` (feed
>     image in reader view) is moot because our `avatar_src` is a
>     transparent placeholder; the footnote modernisation PR #5547 is
>     newsfoot.js plus default-theme files we do not bundle; the
>     Reader View fixes are platform or already our shape (`70bc80419`
>     is exactly our extraction-failure behavior; `dd32f044a`
>     Base64URL exists only for Feedbin's hosted Mercury extractor);
>     the error-log cluster is Mac Error Log UI; the timeline cleanup
>     and undo arc is AppKit (the `ArticlesDatabase` `markAndFetchNew`
>     change exists to count real changes in that UI; the Miniflux
>     delegate flag threading in `ef482c9c4` rides the Miniflux
>     build); the obsolete migration removals delete legacy code we
>     never carried; the iCloud content-sync removal is §7.3; the
>     Swift Testing conversions and release churn are packaging.
> *   **Roadmap candidates (recorded in `roadmap.md`):** timeline
>     mark-read-on-scroll and the timeline-end next-unread feed
>     (inspiration-grade; viaduct marks read on selection today, and
>     changing that is a product decision); the image-identity cluster
>     folds into the merged images & media candidate.
>
> **Companion clones:** `.newsflash` and `.liferea` were not reviewed
> (weekly-sync charter: NNW only).

> **Note on Latest Upstream Sync (November 30, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to
> `43964754d` (+85 commits over the prior `cea2aeccf` sync; Nov 22 –
> Nov 29, the `mac-7.4b1` line). The bulk is upstream's **Miniflux
> account arc** (PR #5405 by Dave Marquard, base `ba63d5871` merged as
> `b4cb422d2` plus a month of hardening): a native self-hosted Miniflux
> account type with its own REST `/v1` caller (`MinifluxAPICaller`,
> Basic or API-token auth) and a full `MinifluxAccountDelegate`,
> incremental `changed_after` sync where read/starred statuses ride
> along with the entries, per-ID missing-article backfill where a 404
> means server-deleted (statuses removed per chunk), runtime
> server-version detection with pre-2.3.2 fallbacks, an
> overlapping-send guard, a 3-month OPML-import limit, endpoint
> normalization with duplicate-account detection, and Mac/iOS settings
> UI. It does not ride the Reader API protocol (no Google-Reader tag
> machinery) but does ride the shared `SyncStatus`/`SyncDatabase` queue
> and the `AccountDelegate` protocol. `RSParser`, `RSCore`,
> `RSDatabase`, `RSWeb`, `FeedFinder`, and `SyncDatabase` were
> untouched; `Themes/` and `Shared/Article Rendering` had zero commits
> (all eight bundled copies re-verified byte-identical at the tip,
> NewsFax and Promenade carrying only our recorded newsfoot appends).
> **Nothing ports; no release.**
> *   **Skipped / inert:** the status-cache eviction (`4ecb75035`: a
>     server-deleted article's status row left SQLite but lived on in
>     ArticlesDatabase's in-memory `StatusCache`) has no counterpart
>     here: our status reads are all SQL through the writer/read pool,
>     and Inoreader's Reader API never affirmatively reports article
>     deletions, so neither the cache nor the `Account.deleteStatuses`
>     call site (introduced by `ba63d5871` for the Miniflux 404
>     backfill) exists in our tree. The Miniflux hardening lessons are
>     shapes we already ship from the v2.8.3/v3.4.0 ports: a failed
>     status send never blocks the article fetch (`314aef594`), sends
>     after mark-articles run in the background (`f17ea72f3`), sync
>     statuses reset at cycle end (`b6b448e5c`). The
>     duplicate-endpoint/keychain-keying cluster (`05c8f3130`,
>     `9b7f582ac`, `a44a2c4a6`, `027a01e2f`) only matters for
>     multi-instance endpoint-keyed account types and rides the
>     Miniflux candidate. The CloudKit account-status fix (`9cd7662d0`,
>     #5468) is out of scope per §7.3; the unread-indicator color fix
>     (`43964754d`), the split-view scroll-position fix (`142fbab69`,
>     #5542), the Mark All as Read pre-fetch fix (`02324883c`, #5450),
>     and the sidebar/navbar/LinkButton polish commits are AppKit/UIKit
>     work; the rest is strings, appcasts, and release notes for the
>     7.4b1 line.
> *   **Roadmap candidate (recorded in `roadmap.md`, Brandon's call per
>     §7.3):** Miniflux account support as a second remote. Native
>     caller + delegate + models upstream (~1969 Swift lines,
>     comparable to our Inoreader surface in `network/inoreader.rs` +
>     `database/delegate.rs`), riding our existing `sync.rs` SyncStatus
>     queue and `oo7` credentials wrapper; needs Add-Account UI and
>     account-type plumbing. A spec-invariant change (the app is local
>     accounts plus Inoreader and no other remote per §7.3), so it is
>     recorded for a decision, not ported.
>
> **Companion clones:** `.newsflash` and `.liferea` were not reviewed
> (weekly-sync charter: NNW only).

> **Note on Latest Upstream Sync (November 23, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to `cea2aeccf`
> (+152 commits over the prior `f3a0102c3` sync; Nov 8 – Nov 22, the
> `mac-7.3` / `mac-7.3.1` / `iOS-7.3.1` release line plus the article-media,
> themes, and Reddit work). The bulk is upstream's **primary-media arc**: a
> `[[primary_media]]` template tag (video, else audio with image, else
> image) beside the existing `[[enclosures]]`, a rewritten
> `ArticleRenderer+Enclosures`, a chain of per-site image-identity special
> cases, a `template7.3.html` mechanism so themes can adopt the new tags
> without older versions printing them literally, two new themes (Gray,
> Plum), a grayscale-feed-icons preference, and RSParser attachment
> metadata widening (Guardian widest-rendition merge, Gravatar as author
> avatar, feed-image enclosure skip). `ArticlesDatabase`, `SyncDatabase`,
> `RSDatabase`, `Articles`, and `FeedFinder` were untouched. **Three ports
> shipped in v4.4.4:**
> *   **Reddit feeds skipped wholesale** (`519c5598e`, `b8f938f4b`,
>     `7f7a67583`): Reddit no longer offers RSS feeds, so upstream deleted
>     the one-feed-per-minute throttle we ported from `80a090c5b` (v3.6.0)
>     and now skips reddit.com unconditionally, first in the skip order.
>     Same change in `fetcher.rs` (`skip_reason`, the session-pick
>     plumbing, the throttle test); the openrss.org pick stays. The
>     activity log reads "Skipped · Reddit no longer offers RSS feeds".
>     Closes the July 2026 roadmap line "Reddit one-feed-per-minute
>     throttle" by supersession.
> *   **Tiqoe Dark + Verdana Revival stylesheet sync** (aggregate to
>     `cea2aeccf`; `774f9a187`, `04fe6788b`, `60e4da830`, `6ef43dd44`,
>     `96da879b8`, `359811417`, `9c787187b`): bundled copies fast-forwarded
>     to byte-identical. Tiqoe gains the TechCrunch affiliate-disclaimer
>     and Macworld newsletter hides plus the 7.3 primary-media/enclosure
>     styles (inert for us until the media arc lands); Verdana Revival
>     gains the enclosure-caption underline selector. NewsFax and
>     Promenade were untouched upstream and keep only their recorded
>     newsfoot divergence. (The window's themes work is a restructure of
>     the top-level `Themes/` tree that has existed since June 20; this
>     window deleted the stale duplicate copy under `Resources/Themes/`.)
> *   **Atom xhtml CDATA title test** (`81345183c`, #5484): regression pin
>     in `parser/xml.rs` tests; a `<title type="xhtml">` whose body is a
>     CDATA section yields the plain text (our Text/CData path already
>     behaves; tests-only upstream too).
> *   **Skipped / already our shape:** the rust-lang.org noscript unwrap
>     (`bdcca49c0`) is moot because ammonia strips `noscript` tags while
>     keeping their content and our JS is always off; the Optimole
>     `data-opt-src` fix (`d3a3aa16d`) is main.js, dead under the §7.4
>     lockdown; the icon-cache eviction change and `MemoryPressureMonitor`
>     deletion (`a509c7d01`) match our byte-bounded LRU (we never had an
>     NSCache or a memory monitor); the thumbnail logging pair and the
>     Low Data Mode exemption are platform/os.log work; the default-theme
>     rework (`798c6fc58` and the shared `stylesheet.css`/`core.css`/
>     `template.html` changes) lives in files we do not bundle; the
>     Find-in-Article, arrow-key, sidebar-identity, web-view-pool,
>     Duo/iPad, and iOS-settings-SwiftUI clusters are AppKit/UIKit/
>     WKWebView work; `c573795bd` (register defaults earlier) is AppKit
>     lifecycle with no GSettings counterpart.
> *   **Roadmap candidates (recorded in `roadmap.md`):** the primary-media
>     renderer arc, the RSParser attachment metadata trio, the
>     `template7.3.html` templates with the Gray/Plum themes, and the
>     grayscale-icons feature all fold into the merged images & media
>     candidate; one new small candidate: in-article find (WebKitGTK has
>     a find controller; upstream's platform halves `abb71358b` /
>     `84e653a23` do not port).
>
> **Companion clones:** `.newsflash` and `.liferea` were not reviewed
> (weekly-sync charter: NNW only).

> **Note on Latest Upstream Sync (November 8, 2026, later run):**
> The `.netnewswire` reference folder has been fast-forwarded to `f3a0102c3`
> (+3 commits over the prior `65b51f262` sync, same day; a Sunday-morning
> layout-polish follow-up to the images arc). **Nothing ports; no release.**
> *   **Skipped / rides the arc candidate:** the timeline-cell layout trio
>     (`77e2c298d` Mac, `37e54f40b` iOS, `f3a0102c3` default flip) refines
>     the small-thumbnail row: when small thumbnails and
>     feed-name-and-date-above-title are both on, the date line spans the
>     thumbnail column and the thumbnail top-aligns with the title, and the
>     setting now defaults on. It is AppKit/UIKit rect math layered on the
>     appearance settings from the earlier window's arc; our timeline rows
>     are GTK box-model widgets with no thumbnails setting and no
>     above-title appearance key yet (the only timeline thumbnails we have
>     are the video-source ones). The alignment and the default-on are
>     recorded inside the merged images & media roadmap candidate so the
>     in-house build folds them in.
>
> **Companion clones:** `.newsflash` and `.liferea` were not reviewed
> (weekly-sync charter: NNW only).

> **Note on Latest Upstream Sync (November 8, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to `65b51f262`
> (+352 commits over the prior `70c5dce65` sync; Oct 24 – Nov 8, the
> `mac-7.3` line plus a huge images/thumbnails push). The bulk is upstream's
> **images infrastructure arc**: a rewritten `Modules/Images` (persistent
> `Images.db`, `DownloadedImageCache` with disk size caps, per-host
> `ThumbnailTaskQueue` with Retry-After waits and backoff, an icon precedence
> chain in `IconImageCache`, `HomePageIconDownloader` /
> `IconImageDownloader`), timeline thumbnails on both platforms
> (`ArticleThumbnailFinder` + `HTMLImageParser` + `SignificantImageFilter` +
> `HTMLImageAttributeInserter` in RSParser, `ArticleImageSchemeHandler`
> serving local copies to the article view), and a wave of Appearance /
> Timeline settings panes (text size, feed icons, thumbnails, fade-read,
> separators, full titles). **One port shipped in v4.4.2:**
> *   **HTMLScanner raw-text set** (`617598c7a`): `textarea`, `title`,
>     `xmp`, and `noembed` join `script`/`style` as raw text in our
>     `html.rs` scanners (both the metadata extractor and the stripper).
>     Feed/favicon discovery on a page whose `<title>` contains
>     link-looking markup could forge `HtmlTag`s before; the bodies are
>     now skipped like script/style. Regression test pins the forged-feed-
>     tag case plus the stripper shapes.
> *   **Skipped / inert:** the CacheControlInfo `>=` to `>` change
>     (`7214b44dc`) is an Apple-beta crash workaround (our freshness
>     check compares `DateTime<Utc>`, not Swift `Date`); the MediaRSS
>     rename (`fcbc49118`) is a pure Swift API rename; the RSWeb
>     `Downloader`/`NetworkMonitor`/429 cluster (`edd83c59d`, `b13d2f9d5`,
>     `ec803f9f7`, `103cfd2a0`, and kin) is the image-retry machinery
>     (our fetcher already honors feed Retry-After; the image side rides
>     the arc candidate); the settings panes and timeline-cell layout
>     work are Mac/iOS UI features; `main.js`/`core.css`/`newsfoot.js`
>     changes are dead or inert under the §7.4 lockdown (the local-copy
>     article image scheme is conceptually our `viaduct-img://` pattern
>     and rides the arc).
> *   **Roadmap candidate (recorded in `roadmap.md`, merged):** the
>     images/thumbnails infrastructure is the same build as the October
>     25 media/attachments arc; the two merge into one feature candidate
>     (parse-side metadata widening + the persistent image cache +
>     timeline thumbnails + the local-copy image scheme), sized to our
>     lockdown.
>
> **Companion clones:** `.newsflash` and `.liferea` were not reviewed
> (weekly-sync charter: NNW only).

> **Note on Latest Upstream Sync (October 25, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to `70c5dce65`
> (+28 commits over the prior `d9ec7df6f` sync; Oct 22 – Oct 24). The bulk
> is upstream's **media/attachments arc** (Media RSS parsing in both RSS and
> Atom, a Codable Attachment type, an attachments DB column + feed-order
> display, thumbnails/article-image extraction for every account backend,
> enclosure rendering with a YouTube player, Gravatar avatars,
> `media:description` fallback, plain-text rendering). **One port shipped
> in v4.4.1:**
> *   **Plain-text rendering** (`d795983c9`): articles whose items carry
>     only `content_text` (no `content_html`) injected raw plain text into
>     the HTML pipeline: unescaped (a `<` or `&` corrupted the page), one
>     blob with no paragraphs, and dead URLs. The body path now runs
>     `text::plain_text_to_html` (escape + blank-line paragraphs + `<br>` +
>     linkified `http(s)://`/`mailto:` runs with sentence-safe trailing
>     punctuation). Recorded divergence: upstream linkifies via
>     NSDataDetector (finds bare `www.` hosts); we hand-scan scheme-prefixed
>     runs, the no-regex discipline. Four tests pin paragraphs, escaping,
>     linkify shapes, and multibyte safety.
> *   **Skipped / already our shape:** the attachments arc's rendering and
>     image-extraction halves (`18380e800` + the follow-up cluster,
>     `876e0a006`, `1e2058997`, `17b9a5b54`, `77075a188`, `473a94bb0` and
>     the per-backend entry parsers `7858ea8b6`/`d3d52a72e`/`c9d52b859`/
>     `8b6adbc8f`) are feature-scale (schema, renderer, per-account image
>     extraction; see the roadmap candidate below). The YouTube-player
>     enclosure (`1e2058997`) runs in-pane upstream, which our §7.4
>     lockdown forbids; the video-dialog path covers playback. The
>     attachments-JSON DB column (`b22294f1a`) we already have (added by
>     idempotent ALTER long ago). `73009b389` (OPML saved on feed rename)
>     is already our shape (`rename_feed` saves on change). The unclosed-
>     tag guard (`1a07f175d`) and the div-vs-figure switch (`badbb4703`)
>     shape their enclosure renderer, which we don't have.
> *   **Roadmap candidate (recorded in `roadmap.md`):** port the
>     media/attachments arc: richer Media RSS metadata (width/height/
>     medium, `media:group`, merged duplicate attachments, `itunes:image`,
>     `media:description` fallback), thumbnails/article-image extraction,
>     and enclosure rendering (images inline, podcast player affordances)
>     sized to our lockdown (no in-pane YouTube; the dialog handles it).
>
> **Companion clones:** `.newsflash` and `.liferea` were not reviewed
> (weekly-sync charter: NNW only).

> **Note on Latest Upstream Sync (October 24, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to `d9ec7df6f`
> (+38 commits over the prior `63aa234df` sync; Oct 21 – Oct 24, the
> `iOS-7.3` release line plus `mac-7.3b2` work). The bulk is an
> `AppDefaults` refactor (split into Shared/Mac/iOS extensions, enum
> instead of singleton, an iOS suite-to-standard UserDefaults migration)
> and iOS timeline/preview work; nothing in it ports. **Nothing shipped;
> no release.**
> *   **Skipped:** the FreshRSS inline-footnote fix cluster (`6432162e6`,
>     `fc7416e10`, `bdf638ba3`, `6dc14b331`, #5472) de-sanitizes
>     `data-sanitized-class`/`-id` attributes that FreshRSS renames
>     server-side; our ammonia pipeline strips those attributes wholesale
>     (zero `data-sanitized` in our tree) and inline footnotes are dead
>     under the §7.4 no-JS lockdown regardless. The magnet follow-up
>     (`8b261521f`) adds reader-interop subscription schemes
>     (`feed`/`feeds`/`netnewswire`/`x-netnewswire-feed`): opening those
>     is a subscription-import feature, not a fix (roadmap candidate).
>     `b17800e28` (status bar midnight crash) is AppKit code we don't
>     have; `bcfde26a2` ("Add …" ellipsis on menu commands) is already
>     our shape (every dialog-opening item has carried `…` since v1.7);
>     the posh-preview cluster (`2a457b4c8`, `59c0afe4a`, `c5b524b5e`)
>     and `CopyableLabel` (`b808eaad8` follow-ups) are iOS/WKWebView
>     work; `afb5d2d89` reverts the Mutex migration for CI Xcode
>     (upstream churn on churn); the AppDefaults refactor and the rest
>     are platform packaging.
> *   **Roadmap candidates (recorded in `roadmap.md`):** handle
>     `feed:`/`feeds:` subscription links (register as a handler and
>     route into Add Feed).
>
> **Companion clones:** `.newsflash` and `.liferea` were not reviewed
> (weekly-sync charter: NNW only).

> **Note on Latest Upstream Sync (October 22, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to `63aa234df`
> (+54 commits over the prior `a3e61ddc5` sync; Oct 11 – Oct 21, the
> `mac-7.2` / `7.2.1` releases plus `7.3b1` work). The bulk is a restored
> Mac status bar (last refresh time, in-window progress), a Swift
> lock-migration sweep (`OSAllocatedUnfairLock` to `Mutex` across every
> module), and Mac column-layout scroll fixes. **Two ports shipped in
> v4.3.2**:
> *   **MacRumors stray-`<br>` removal** (`9e21f5c09`, #5498): MacRumors
>     puts a `<br/>` after every line of its feed HTML, including inside
>     lists and tables, where each renders as a blank line (and in
>     tables the parser piles them above the table as a huge gap). New
>     per-feed special case `remove_stray_line_breaks_if_needed` (same
>     hand-rolled-scanner discipline as the paragraph separation; runs
>     after it on raw bodies, matching either the feed URL or the home
>     page): removes `<br>`s right after list/table structural tags
>     (`<ul>`/`<ol>`/`<table>`/`<thead>`/`<tbody>`/`<tfoot>` openings
>     with attributes, `</li>`/`</tr>`/`</td>`/`</th>`/`</thead>`/
>     `</tbody>`/`</tfoot>` closings). Deliberately NOT in the close set:
>     `</ul>`/`</ol>`/`</table>` — a `<br>` there is legal between-blocks
>     position. A `<br>` after an *opening* `<li>`/`<td>`/`<th>` is
>     content and stays. Five scanner tests pin the shapes.
> *   **magnet: links open** (`1307ca04e`): `is_openable_url` gains
>     `magnet` (upstream is Mac-only; viaduct is the desktop analog).
>     Case-insensitive like the other schemes; `file://` and all other
>     custom schemes stay blocked.
> *   **Skipped:** the Mac status-bar feature set (`2ce51a4d3` et al. +
>     the gear menu, last-refresh display, and progress indicator
>     follow-ups) is a Mac AppKit feature, a design decision, not a
>     port (roadmap inspiration candidate); the `OSAllocatedUnfairLock`
>     to `Mutex` sweep is Swift-concurrency churn; the DatabaseQueue
>     simplification (`4d99f1c91`) targets a queue architecture we don't
>     share; the column-layout scroll fixes (`0c2add865`, `ba42d7191`,
>     `2b604643d`, `65b895021`, `b18c59311`, `2cc5ae52b`) are AppKit
>     tableview plumbing; `c70a7ab4a` (iOS 18 floor) is packaging; the
>     rest is strings, assets, and cleanups.
> *   **Roadmap candidates (recorded in `roadmap.md`):** a viaduct status
>     bar affordance (inspired-by, not a port: last refresh time +
>     in-window progress, the function our refresh strip and toasts
>     cover today).
>
> **Companion clones:** `.newsflash` and `.liferea` were not reviewed
> (weekly-sync charter: NNW only).

> **Note on Latest Upstream Sync (October 11, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to `a3e61ddc5`
> (+33 commits over the prior `7cd2e4f31` sync; Oct 9 – Oct 11, the
> `mac-7.2b3` / `iOS-7.2` line). The bulk is Mac/iOS UI polish, the
> FetchAllUnreadCountsOperation deletion (its async replacement is the
> single-query + single-flight shape we already ship: `UnreadCountsByFeed`
> + `UnreadCountFlight`), accessibility strings, appcast churn, and code
> cleanups. **Two ports shipped in v4.3.1**:
> *   **Paragraph-separation home-page match** (`a44cfe13c`): a Slashdot
>     feed subscribed through a proxy such as FeedBurner carries the
>     proxy's feed URL, so the special case missed it; the home page URL
>     is matched too. `feed_urls` grew from a URL map to a
>     `(feed_url, home_page_url)` tuple map, and `feed_home_page_url`
>     rides `ArticleRenderContext`/`ArticleDisplayState` beside
>     `feed_url`.
> *   **Numeric title sort** (`2dcb8641f`, `localizedStandardCompare`):
>     "Chapter 2" sorts before "Chapter 10". The Rust twin
>     (`title_sort_key`, the `fetch_by_feeds` merge path) zero-pads digit
>     runs to ten places so byte comparison reproduces numeric order.
>     Recorded divergence: the SQL side stays `COLLATE NOCASE` (SQLite
>     has no locale-aware collation and no numeric fold), so a title view
>     sorted inside SQLite orders digit runs lexicographically while the
>     folder-merge path orders numerically; no realistic title carries
>     ten-digit runs, where the fold's fixed width saturates.
> *   **Skipped:** the FeedFinder hardening pair (`e2afa2ae2` uppercase
>     extensions and query/anchor-aware path matching; `c498f9a46`
>     x/twitter/facebook/instagram link skipping) both target NNW's
>     body-link keyword heuristic; our discovery follows typed
>     `rel=alternate` links only and never classifies body links, so
>     there is no heuristic to harden (same verdict as the Oct 9 window's
>     `383e46f28`). The iframe aspect-ratio keep (`cfa36a413`, #5479) and
>     the iPad fullscreen-embed fix (`e59a7eda8`) live in main.js /
>     WKWebView plumbing: JS never runs under the §7.4 CSP and we have no
>     in-pane embeds. `7cfe41a85` replaces FetchAllUnreadCountsOperation
>     with the shape we already have. The rest is Mac/iOS UI, strings,
>     and cleanups.
> *   **Roadmap candidates (recorded in `roadmap.md`):** update-credentials
>     for username/password accounts (`263ec2683`: our credentials UI is
>     Inoreader-initial only; an "update credentials" path is a small
>     feature); the UnreadCountDisplay accessibility strings (`f74e6e220`,
>     `813ae7b33`: "unread" as accessible text when counts render as dots,
>     relevant only if/when the dot display mode lands).
>
> **Companion clones:** `.newsflash` and `.liferea` were not reviewed
> (weekly-sync charter: NNW only).

> **Note on Latest Upstream Sync (October 9, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to `7cd2e4f31`
> (+231 commits over the prior `8c322c287` sync; Oct 4 – Oct 9, the
> `mac-7.2b` / `iOS-7.2` line plus 7.0.4 backports). The bulk is iOS/Mac UI
> work (an unread-count display feature, account setup sheets, widgets,
> strings) and build scripts; **none of RSParser, ArticlesDatabase, Account,
> RSWeb, or RSDatabase moved.** Two ports shipped in v4.2.1:
> *   **CJK text-autospace** (`22162140b`): `text-autospace: normal` on the
>     article title/dateline/body classes, from upstream's base article
>     stylesheet (`Shared/Article Rendering/stylesheet.css`, which we don't
>     bundle) into `VIADUCT_PANE_OVERRIDE_CSS`. Inert on WebKit builds
>     without the property.
> *   **Tiqoe Dark stylesheet sync** (`34e4d0683` typo, `558a7cac9` PBS
>     Newshour funding-invite hide, `1da8eb594` `overflow-x: auto` for
>     WordPress math blocks and SVG wrappers): bundled copy fast-forwarded
>     to byte-identical. All three fixes landed Tiqoe-scoped upstream this
>     window rather than in core.css or the other themes; watch for them
>     generalizing, at which point our other bundled copies follow.
> *   **Skipped:** the FeedFinder non-feed-extension filter (`383e46f28`,
>     #5471) exists to stop NNW's keyword-guess heuristic from downloading
>     .pdf/.mov/etc. candidate links; our discovery follows typed
>     `rel=alternate` links only and never downloads such candidates, so
>     there is no heuristic to filter. Substack-style footnote popovers
>     (`f28d204c1`, newsfoot.js) and the runaway-JavaScript fix
>     (`5b0957be4`, main.js) are dead under the §7.4 CSP (JS never runs).
>     WKWebView fullscreen (`302c0b84e`) is Apple platform plumbing; the
>     SyncStatusTable test removal (`8cff640ec`) is tests-only; the iOS 17
>     floor (`4a2c62cc6`) is packaging.
> *   **Roadmap candidate (recorded in `roadmap.md`):** the UnreadCountDisplay
>     preference (`c71be4919`, `6f7830904` + Mac/iOS views): show unread
>     count / show a dot / hide entirely, as a per-app setting.
>
> **Companion clones:** `.newsflash` and `.liferea` were not reviewed
> (weekly-sync charter: NNW only).

> **Note on Latest Upstream Sync (October 4, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to `8c322c287`
> (+5 commits over the prior `eb398b9ab` sync; Oct 2 – Oct 4, the first
> weekly-automation window). A quiet post-release weekend: **nothing ports.**
> *   **Skipped:** the YouTube base-URL special case (`24b2b1f56`, #4860:
>     renders youtube.com-linked articles with netnewswire.com as base URL so
>     embeds play) exists to make in-pane embeds work in a JS-enabled WebView;
>     our pane is JS-off with ammonia-stripped markup per §7.4 and plays video
>     through the dedicated dialog WebView, so there is no in-pane embed to
>     fix. The ellipsis loading-placeholder fix (`8c322c287`, #5451) targets
>     upstream's WebKit `loadingHTML`, which we have no counterpart for (our
>     loading/empty states are GTK status pages). The "ingest"/"syndication
>     feed" wording sweeps (`851437935`, `47b9f61da`) landed in iOS and Feedly
>     files. The remaining commits are an iOS view-controller rename and the
>     Feedly folder-reconciliation cluster (§7.3 remote, out of scope).
>
> **Companion clones:** `.newsflash` and `.liferea` were not reviewed
> (weekly-sync charter: NNW only).

> **Note on Latest Upstream Sync (October 2, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to `eb398b9ab`
> (+135 commits over the prior `dc74019c2` sync; Sep 15 – Oct 2, the
> `mac-7.1.4` / `iOS-7.1.4` release line). The bulk is Mac storyboard→xib
> conversion, a new Mac timeline column layout, and iOS SwiftUI conversion
> churn; none of it ports. **Five ports shipped in v4.0.4**:
> *   **RSS `<textinput>` skip** (`60bfa4e20`, #5459): channel-level
>     `<textinput>`/`<textInput>` subtrees are now swallowed whole in
>     `parse_rss` (an `in_text_input` flag mirroring upstream's
>     `parsingTextInput`), so the search-box element's `<title>` /
>     `<description>` can no longer clobber the channel's own metadata.
>     Slashdot's RDF still ships one, so every Slashdot refresh was
>     retitling the feed. Pinned in `parser/xml.rs` tests for both the
>     RSS 2.0 and RDF-sibling shapes.
> *   **Slashdot paragraph separation** (`06ff4cbb6`, #5460): runs of two
>     or more line ends become `<p>` tags for feeds on the slashdot.org
>     domain list, so Slashdot articles stop rendering as one giant
>     paragraph. Ported as `article_renderer::insert_paragraph_tags_if_needed`
>     (hand-rolled scanner with NNW's `consecutiveReturnsRegex` semantics),
>     applied to raw bodies only, never Reader View output. The feed's URL
>     now rides `ArticleRenderContext`/`ArticleDisplayState` (`feed_url`),
>     resolved via a `feed_urls` twin of the sidebar's `feed_names` map.
> *   **Redirected-to URL** (`7f004d968`): `feed_discovery` and
>     `favicon_discovery` key link resolution and feed identity on the
>     post-redirect final URL (`resp.url()`), not the entered one. Pinned
>     by `viaduct-core/tests/integration_discovery_redirect.rs` (feed,
>     HTML-relative-href, and favicon redirect cases).
> *   **`tab-size: 4` for `pre`/`code`** (`8ce9a7251`, #4398): added to
>     `VIADUCT_PANE_OVERRIDE_CSS` (we don't bundle core.css).
> *   **Tiqoe Dark stylesheet sync** (`8e9d7e961` font-sizing rework +
>     `85d83b758` `<sup>` orphans): bundled copy fast-forwarded to
>     byte-identical with upstream. The other seven themes verified
>     unchanged this window (newsfax/promenade keep only their recorded
>     newsfoot divergences).
> *   **Skipped / already-our-shape:** the 429 host-key tightening
>     (`24c17e782`) is moot for us (the `url` crate normalizes hosts at
>     parse, our cooldown keys are exact-match, and we have no in-flight
>     cancellation); the Slashdot JS-disable + per-navigation-JS commits
>     are moot under the §7.4 lockdown; the SyncDatabase error-propagation
>     cluster matches our Result-through-channel shape; the Feedbin
>     status-ordering fixes are delegate-specific (our Inoreader delegate
>     already sends statuses before body fetches and continues past
>     failures); the markdown-equality change has no markdown field to
>     compare; the hidden-iframe fix targets an iframe wrapper we never
>     had; the `.instapaper_ignore` removal lives in main.js upstream
>     (dead under our CSP) and is a roadmap candidate as a pre-render
>     transform.
> *   **Roadmap candidates (recorded in `roadmap.md`):** Today-query index
>     seeks (`19930aa3c`: we lack date/feed indexes entirely, a schema
>     change); `.instapaper_ignore` pre-render removal (#3501); HTTP error
>     body excerpts in diagnostics (`49dbebf67`); unread-count
>     single-flight coalescing (`04e1a054a`, `655883214`); the "Sort
>     Articles By" mode set (`2ccc95721` et al.); the Add Feed UX pair
>     (`b4361413f` #4221, `7ea15d7f7` #3758).
>
> **Companion clones:** `.newsflash` and `.liferea` were not re-reviewed this
> window (weekly-sync charter: NNW only).

> **Note on Latest Upstream Sync (September 15, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to `dc74019c2`
> (+8 commits over the prior `d794eeafb` sync; Sep 3 – Sep 15). A small,
> iOS-heavy window, and **nothing ports**: the four-commit `refreshAll`
> return-value + `NetworkMonitor` unknown-state arc (optimistic
> connectivity before the first path update) targets a connectivity gate
> we do not have — our refresh paths never pre-check reachability, feeds
> simply fail per-host into the activity log; the push-triggered sync pair
> (`86e69b589` await push syncs, `5d6d6d292` end the background task once)
> is BGTask/push machinery we have no counterpart for; the CacheCleaner
> refactor drops a connectivity gate around the 3-day cache flush that our
> `cache_sweep` also never had; and the one user-facing fix
> (`ac5f8dac6`, #5417 stale back-navigation deselects a just-selected
> article) lives in the collapsed-split-view push/pop lifecycle our
> always-visible three-pane `GtkPaned` shell does not implement — our
> closest mechanism, the v1.9.0 `selection_fetch_generation`
> cancel-stale-fetch counter, already covers the fetch side. `Themes/` was
> untouched (byte-check re-verified: all 8 bundled copies identical, minus
> the recorded NewsFax/Promenade newsfoot divergences). `RSParser`,
> `RSCore`, and `ArticlesDatabase` were untouched.
>
> **Companion clones:** `.newsflash` and `.liferea` were not re-reviewed
> this window.
>
> **Note on Latest Upstream Sync (September 3, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to `d794eeafb` (+326 commits over the prior `08d10f501` sync; the `mac-7.1.3` → `mac-7.1.4b1` line, Jul 8 – Sep 3). The bulk is out of scope: a Feedly-overhaul series (OAuth hardening, watermarked stream walks, per-feed backfill), CloudKit/iCloud error handling, iOS-27-beta workarounds, and Mac timeline manual-layout churn. `Themes/` was untouched (all 8 bundled copies verified byte-identical; NewsFax/Promenade differ only by our appended newsfoot CSS). `RSParser` changed in two places (below); `RSCore` in one; the Reader API/SyncDatabase cluster is the meat. Eight ports shipped in **v3.4.0**:
> *   **Reader API reconcile: merge with the local tree, don't rebuild** (`9412559ad`, `8e0007233`, `2b46ee65c`, `f50bcd4ff`). `sync_inoreader_account` ignored `_existing` entirely, so every sync wiped `edited_name` (the "feeds become Untitled" class), silently dropped a subscription whose category named a folder absent from the tag list, and deleted locally-created folders: the Reader API has no create-tag endpoint, so a new folder doesn't exist server-side until a feed is tagged into it. Now: the server stays authoritative for feed existence and grouping, names carry over (empty server titles don't blank a known name), unknown-folder feeds land at top level, local-only folders survive with their feeds until the server groups them, and unsubscribed feeds still go. Test-covered in `opml.rs`.
> *   **Reader API item-ID conversions, both directions** (`1df4cf7d3`, `0833627ee`). Our `unique_id()` parsed the hex form as `u64` and stored the huge unsigned decimal where the canonical form is the signed reinterpretation (`ffffffffffffcdef` → `-12817`, not `18446744073709538799`); `retrieve_entries` / `update_state_to_entries` `parse::<u64>` failed on negative decimals and fell back to sending the raw unpadded ID. Both directions now go through the canonical signed-decimal / zero-padded two's-complement-16-hex forms via a shared `item_id_parameter` (unparseable IDs are skipped, like NNW's `itemIDParameter`, rather than passed through raw). Migration cost: articles whose IDs had the high bit set re-insert once under corrected IDs; status rows are preserved by the deliberate non-cascade, old rows age out through retention.
> *   **Refresher: conditional-GET recorded only after successful ingest** (`5e33560da`, `491df567a` `storeConditionalGetIfNeeded`). We staged the new etag/last_modified and content_hash into `new_settings` *before* parsing, and the final `upsert_feed_settings` ran unconditionally: so a parse or DB failure armed a 304 (or hash short-circuit) against content we never stored, stalling the feed until the 8-day conditional-GET expiry. The markers now commit only after `update_feed` succeeds; keeping the *old* etag is what makes the retry work. The hash-unchanged short-circuit path still commits them (that body is already ingested). `max_age`, `icon_url`, `home_page_url`, and favicon-discovery results stay unconditional: they describe the site or the timing, not ingestion. Pinned by `viaduct-core/tests/integration_conditional_get.rs` (in-process HTTP fixture; parse-fail vs success).
> *   **syncStatus: key-scoped deletion** (`e5171cbb0`). Upstream now deletes/resets landed status rows per `(articleID, key)`, fixing the exact bug our v2.8.3 grain comment worked around ("deletes by `articleID` alone, so clear only articles whose every batch landed"). Ported: `DeleteSelectedForProcessing` takes `(articleID, key)` pairs, each landed batch clears itself in step 2, the failed-ids bookkeeping is gone, and `ResetAllSelectedForProcessing` stays as the end-of-cycle re-arm.
> *   **`escapingSpecialXMLCharacters`: drop illegal XML scalars** (`858b65931`). Ported into `opml.rs::escape_xml` *and*, because our on-disk save path is the serde writer (quick-xml escapes entities but passes control chars raw), a shared `is_legal_xml_character` filter on every string `serialize_opml` emits. One raw control character in `local.opml` made the whole file fail `quick_xml::de` on the next load; the round-trip test pins it.
> *   **Link opening: http/https/mailto only** (`0eacfe05c` `preparedForOpeningInBrowser`). `install_link_interceptor` handed any non-`about:` URI to `launch_default_for_uri`; `is_openable_url` now allowlists the three schemes, keeping `file://` and custom-scheme links away from xdg-open's handler table.
> *   **WebKit web-process termination** (`71194c02a`, `e99f23d07`, their #5310). `ViaductArticleRenderer::connect_web_process_terminated` forwards the WebKitGTK signal to `ArticlePaneView::refresh_render`: a crashed / OOM-killed web process re-renders the current article (WebKit respawns the process on the next load) instead of leaving a blank pane.
> *   **Full-HTML-page body extraction** (`85e527b0a`, #3008, `ArticleRenderingSpecialCases.extractBodyFragmentIfNeeded`). Ported as `article_renderer::extract_body_fragment`, including the `rangeOfTag` boundary check (`<head` must not match `<header>`) and the no-body-tag wrapper remover. Runs in `render_themed` before sanitize; upstream's `ExtractBodyFragmentTests` ported 1:1.
> *   **Skipped:** the Feedly series wholesale (out of scope per §7.3); iCloud account-status gating and status-row repair (`17eb62e85`, `16817b278`: CloudKit multi-account shape); `FetchAllUnreadCountsOperation` race (`2c3b56829`, an Operation path we don't have; our counts are single-query aggregates); `2f6d5053e` (Feedbin/HTTP-date locale parsing: we don't parse HTTP dates); `d8bdbe067` (FreshRSS fullwidth-char decoding: FreshRSS-specific, Inoreader-only per §7.3); the core.css/main.js rendering cluster (`f4be0f382`, `113208ead`, `7e5e630a4`, `fe7ee7d9e`, `eab6a596e`, `137aeaf90`, `921d26947`: main.js never runs under our CSP, ammonia strips `class`, and the `viaduct-img://` src rewrite defeats the `img[src*=…]` selectors, so only fragments could apply; evaluated and declined rather than half-ported).
> *   **Roadmap candidates (recorded in `roadmap.md`):** the Inoreader rate-limit machinery (`fe285e217`/`2cd0e1781`/`e69cb835a`/`ca5c22098`/`fafd5bd80`: pause on 429, Zone-1 quota skip, conditional-GET for sub/tag lists; we have none today, highest priority); Atom `xml:base` (`1d54877be`); browser UA for image downloads (`75755af70`); the openrss.org global 1-hour throttle (`5355d805a`); unquoted attribute values in `extract_metadata` (`d1eaf7676`: quick-xml can't parse them, so this needs a design decision, not a line port).
>
> **Companion clones:** `.newsflash` and `.liferea` were not re-reviewed this window.
>
> **Note on Prior Upstream Sync (July 17, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to `08d10f501` (+85 commits over the prior `4c85c907f` sync; the `mac-7.1bN` / `iOS-7.1` beta line). The bulk is out of scope: Mac timeline manual-layout and star-image perf work, appcasts, release notes, CloudKit error strings, SF Symbols. `DateParser`, `OPML`, and the JSON parsers are untouched. The changes that actually reach our derived logic, all ported in **v2.8.3**:
> *   **`ReaderAPIAccountDelegate`: a failed status send must not abort the refresh** (`08d10f501`, `try? await sendArticleStatus()`, fixing [no-feed-updates](https://discourse.netnewswire.com/t/no-feed-updates/336)). We had the same bug and worse: `delegate.rs` used `?` on all four `update_state_to_entries` calls, so one transient failure skipped the status pull *and* the article fetch, and the account silently stopped updating. Ported as a log-and-continue loop. Divergence worth knowing: our `syncStatus` deletes by `articleID` alone (see the grain comment in `sync.rs`), so we clear only articles whose every batch landed; a half-sent article would otherwise lose the row for its other key. (Superseded in v3.4.0: upstream fixed the root cause and our deletes are key-scoped; see the September 3 sync note.)
> *   **`ReaderAPICaller.withWriteToken`** (`08134a8fc`): refetch the edit token and retry once on 401/403. Ported as `with_write_token` in `inoreader.rs`, wrapping all seven token-bearing calls (the same seven NNW wraps, `retrieve_entries` included). Ours takes a synchronous builder closure rather than an async operation, because the token only shapes the request body.
> *   **`DownloadSession`: default `Retry-After` of 10 minutes** for 429s that omit the header (`c9bd65b1f`, Reddit). Ported as `DEFAULT_RETRY_AFTER_SECS` + `retry_after_secs` in `fetcher.rs`; our `&&`-chain previously short-circuited and recorded *no* cooldown. The same commit fixes an inverted host filter in `cancelAndRemoveTasksWithHost`; we have no in-flight cancel (cooldowns gate only future `fetch` calls), so nothing to port, but match the corrected semantics if that ever lands.
> *   **`RSCore.StripHTML`: track quoted attribute values** (`d44b3b921`, fixes #5339) so a `>` inside `<source media="(width >= 700px)">` is not read as the tag's end. Ported into `strip_html_for_preview` (`timeline.rs`); ours is char-based and has no script/style tracking, so the quote state is the whole port.
> *   **`XMLEntities`: decode `&zwj;` / `&zwnj;`** (`3a948b755`). We have no entity table (we delegate to `quick_xml`), so this landed as the `escape-html` feature on quick-xml. **That fixed a far worse bug of our own**: without it `unescape()` errors on every named HTML entity, and the parsers' `let Ok(text) = e.unescape() else { continue }` *dropped the text*, so an item titled `Tom &mdash; Jerry` parsed to no title at all. Regression-tested in `parser/xml.rs`.
> *   **Skipped:** `ArticlesTable` (`903e57cfc` de-indent; `5513a7d0e` fixes a `GROUP_CONCAT` authors query written against a schema we never had, since our FTS5 `search` indexes only `title, content_text`); `Author.swift` (comment); `UnreadFeed` (AppDelegate refactor); `WebViewConfiguration` (WKWebView UA); `main.js` `wrapFrames` (our CSP disables JS, so it is dead code for us); `removeLocationHrefRedirectScripts` (`ammonia` strips scripts wholesale).
> *   **Roadmap candidates (recorded in `roadmap.md`):** the Reddit one-feed-per-minute throttle; the `ArticleStringFormatter.sanitizedTitle` port; `core.css`'s `scrollbar-gutter: stable`; feed-declared icon URLs plus the ignore list; icon-background luminance.
>
> 
>
> **Note on Prior Upstream Sync (June 20, 2026):**
> The `.netnewswire` reference folder was fast-forwarded to `4c85c907f` (+267 commits over the prior `8c02fb3ba` sync; post-7.0.6, the `mac-7.1bN` beta line). The overwhelming bulk of those commits is a sweeping Swift-concurrency migration (completion-handler to `async`/`await` plus actors) across `Modules/`, alongside CloudKit / Feedbin / Feedly / NewsBlur / ReaderAPI churn (all out of scope per §4). Those mechanical async conversions do not port (we are already async in Rust). Structural-but-inert moves: the 8 `.nnwtheme` bundles relocated from `Shared/Resources/` to a top-level `Themes/` dir (pure rename, zero content change, our bundled copies stay current), and favicon / image / ColorHash code plus `HTMLMetadata` moved into new shared `Modules/Images/` + `Modules/HTMLMetadata/` modules (relocation, not logic change). The changes that actually touch our derived logic:
> *   **`RSParser`: zero changes** this window. Our `parser/` (xml/json/html/date) is fully in sync.
> *   **`ArticlesDatabase`**: no schema change; the article diff (new/updated/deleted), status-row preservation, 6-month-stale rule, and unread-count queries are unchanged in substance. New aggregate helpers (`ArticleCounts` single-query counts, `fetchLastUpdateDates`) are UI-feature-driven; roadmap candidates, not ports.
> *   **`SpecialCases.urlStringMatchesDomain` now matches subdomains** (`host == domain || host.hasSuffix("." + domain)`, plus an empty-domain skip). **Ported in v2.8.2**: `url_host_matches_domain` in `fetcher.rs` accepts exact OR `.`-suffix; the old `..._does_not_match_subdomains` test was inverted to `..._matches_subdomains`. Still safe against the substring attack (`evilrachelbythebay.com`, `rachelbythebay.com.evil.com` rejected).
> *   **`FeedSettings.lastResponseCode` (new `INTEGER` column)** stores the HTTP status of the last download. **Ported in v2.8.2** as `FeedSettings.last_response_code: Option<i64>` (schema column + idempotent ALTER in `settings.rs`; populated in `refresh_one_feed` from `result.status` so 304 / non-200 / success all persist it; the network-error branch leaves the prior value, matching NNW).
> *   **`FeedSettingsDatabase.vacuumIfNeeded(daysBetweenVacuums:)`** throttles VACUUM to once per N days via a new `RSDatabaseInfoTable` key/value table. NNW also switched its DBs to `journal_mode = DELETE` (single-connection rationale); **we keep WAL** (the v2.8.0 read pool needs it), so the journal-mode change is declined. The throttle is **ported in v2.8.2 as a non-regressing hybrid**: a `db_info` table on the articles DB stamps `last_vacuum_date`, and `cleanup_at_startup` now vacuums only when rows were pruned (our v2.8.0 gate) AND `>= VACUUM_INTERVAL_DAYS` (13) have passed. A literal port would have vacuumed every 13 days regardless of pruning, which is more often than our prune gate on a steady-state DB.
> *   **Skipped / roadmap (recorded in `roadmap.md`):** persistent favicon failure caching (transient vs permanent + backoff) and SVG-favicon filtering; the `HTMLMetadata` SQLite cache (slow-network perf); activity-log instrumentation parity (didReceiveResponse / redirect tracking / detailed skip reasons; `FindStrategy` in feed discovery); system suspend/resume timer pause (logind D-Bus); idle-backoff status-sync timer (relevant once Inoreader sync lands).
>
> **Companion `.newsflash` main is unchanged** (`4197c3b3`); active development moved to a `stable` branch plus a new `v.5.1.0` tag. **`.liferea` advanced to `fe797c3`** (comparison only, not a porting source). FeedFinder's logic was unchanged this window (only activity-log instrumentation), so our `feed_discovery.rs` stays current.

> **Note on Prior Upstream Sync (May 27, 2026):**
> The `.netnewswire` reference folder has been fast-forwarded to `8c02fb3ba` (post-7.0.6 App Store release; +99 commits over the prior `4d594181f` sync). The bulk of those commits are iOS/Mac crash fixes, AppleScript additions, appcast/entitlement plumbing, and a new SwiftLint-on-CI setup (they now treat warnings as errors on first-party targets, which we already match with `clippy -D warnings`). The changes that actually touch our `Modules/`-derived logic:
> *   **Parser: skip namespaced subtrees inside an item/entry (Fixes #4422, RSS + Atom).** When parsing is inside an `<item>`/`<entry>`, a namespaced child element (e.g. Shopify's `<s:variant>`) and its *entire subtree* are now skipped via a `namespaceElementDepth` counter, so a nested unprefixed `<title>` ("Default Title") can't be mistaken for the item's own title. **Our `xml.rs` is vulnerable to the same bug**: it tracks only `in_item`, not nested-namespace depth, so an unprefixed element inside a namespaced child is read as the item's. Portable, but note the exclusion set: NNW excludes only `dc:`/`content:`/`source:` from the skip, whereas we additionally consume `media:content`/`media:thumbnail`/`content:encoded`, so our depth-skip must keep those namespaces live. New test fixtures `shopify-namespace.rss` + `draw-down.atom` come with the commit. Roadmap candidate.
> *   **Refresher: minimum time between feed checks lowered 29 → 9 minutes** (`ad7f98d89`). **Ported in v2.8.1** as the named constant `MINIMUM_TIME_BETWEEN_CHECKS_MINUTES` in `fetcher.rs`.
> *   **Refresher: feeds that send `Cache-Control` are governed solely by Cache-Control** (`fd547da76`), exempt from the minimum-time clamp (the 5-hour `max-age` cap still applies). **Ported in v2.8.1**: an early `return None` when `settings.max_age.is_some()`, after the freshness check and before the minimum-time block. `domainsWithNoMinimumTime` is reframed upstream as a safety net for hosts that may *not* send Cache-Control (no change to our 19-host list).
> *   **`ArticleSorter` rewrite.** Now sorts on `logicalDatePublished` (`datePublished ?? dateModified ?? dateArrived`) with `articleID` as the tiebreaker; group-by-feed groups by `feedID` and orders groups by display name (feedID breaks ties). **Partially ported in v2.8.1**: our `SortOrder` now keys on `COALESCE(date_published, date_modified)` (the first two levels of the logical date), keeping the `rowid` tiebreaker (arrival order, more meaningful than a hash for a local store). Group-by-feed was deliberately not adopted (a new sort *mode* / feature, not a fix).
> *   **Author storage refactor** (new `AuthorCache` + `AuthorsSchemaMigration`, deleted `DatabaseObject`/`RelatedObjectsMap` machinery): a Swift DB-layer cleanup. Our `authorsLookup` cascade + orphan sweep already cover this. No port (same call as the #5232 cleanup last sync).
> *   **`DateParser` "change":** whitespace/alignment only (SwiftLint reflow of the timezone-offset table). No behavior change. No port.
> *   **WebKit re-entrancy crash fix** (`107665fa7`, Mac `DetailWebViewController`): guards against re-entering a load during a load callback. Our GTK lockdown profile + single WebView differ; informational only.
> *   **`core.css` / `newsfoot.js` footnote-popover tweaks:** footnote JS never runs under our CSP (`script-src` absent, JS disabled), so `newsfoot.js` is dead for us; the `core.css` `max-width: 44em` footnote-popover change is marginal. No port.
>
> **Companion reference `.newsflash` was also fast-forwarded (to `4197c3b3`).** It is **not** a porting source (we port from NNW per §4), but as the only other serious GTK4/Rust RSS reader it is worth watching. Notable recent moves: (a) **migrated the sidebar and tag lists from `GtkListView` back to `GtkListBox`** while keeping the `TreeListModel` (#731): a data point that a mature peer found `ListView` painful for a tree sidebar (we use `ListView`); (b) **notification gating**: don't notify when there are zero *unread* (not just zero new), and withdraw the system notification when the window is activated (maps to our `dispatch_refresh_notification` + Phase 17 re-summon); (c) an add-feed **"scrape full articles" toggle** (#905), i.e. reader-on-by-default per feed (we already store `reader_view_always_enabled`); (d) swipe-between-articles (#173) and category-wide settings (#910). These are inspiration, captured as roadmap candidates, not ports.
>
> **Note on Prior Upstream Sync (April 28, 2026):**
> The `.netnewswire` reference folder was updated to upstream `4d594181f` (post-7.0.5 release). Key changes since the previous sync at `ec06277`:
> *   **Parser refactor:** `MutableItem` renamed to `RSSItem` and shared between RSS and Atom parsers. A single `uniqueIDCalculator` is now shared across feed types. Atom now picks up `<icon>` favicons natively and parses `<summary>` correctly. Pure-rename refactors don't translate to our Rust code; keep porting from the new file names.
> *   **`domainsWithNoMinimumTime` expanded** from a small list to 19 domains in `LocalAccountRefresher.swift`. Our `is_no_minimum_domain` should sync to match: folded into v1.0.6 maintenance.
> *   **Macro template format:** NNW article templates use `[[key]]` (double-bracket), not `{{key}}`. Match exactly so themes drop in byte-perfect.
> *   **Issue #5280 / WebView cache:** NNW reverted a change that aggressively emptied the WebKit cache between renders because it triggered intermittent bugs. Lesson for our Phase 6: don't flush WebKit caches between articles. Our memory-only `WebKitNetworkSession` data store sidesteps this automatically.
> *   **Author/authorsLookup startup cleanup (Fixes #5232):** NNW added an explicit cleanup sweep on account init. Our `articles_ad_lookup` cascade trigger handles this differently: no port needed.
> *   **Date parser simplification & swiftString UTF-8 conversion:** Swift-specific micro-perf, not portable to our `chrono` + `quick-xml` stack.
> *   **CloudKit Storage Stats UI:** out of scope (we don't ship CloudKit).
> *   **Themes unchanged** since previous sync: Phase 6 plan to bundle all 8 (`Sepia`, `Appanoose`, `Biblioteca`, `Hyperlegible`, `NewsFax`, `Promenade`, `Tiqoe Dark`, `Verdana Revival`) is unaffected.

When you need to implement a feature, port from this local tree. Do not invent bespoke logic.

Key paths to consult:

| viaduct target | NetNewsWire source |
|---|---|
| `src/parser/xml.rs`, `src/parser/json.rs`, `src/parser/html.rs` | `.netnewswire/Modules/RSParser/Sources/RSParser/` (see `Feeds/XML/`, `Feeds/JSON/`, `HTML/`) |
| `src/parser/date.rs` (`DateParser` port) | `.netnewswire/Modules/RSParser/Sources/RSParser/Utilities/DateParser.swift` |
| `src/database/articles.rs` | `.netnewswire/Modules/ArticlesDatabase/Sources/ArticlesDatabase/` and `.netnewswire/Modules/Articles/Sources/Articles/` |
| `src/database/settings.rs`, `src/database/opml.rs`, `src/database/accounts.rs` | `.netnewswire/Modules/Account/Sources/Account/` (`FeedSettingsDatabase.swift`, `OPMLFile.swift`, `OPMLNormalizer.swift`, `LocalAccount/LocalAccountDelegate.swift`) |
| `src/network/fetcher.rs` | `.netnewswire/Modules/RSWeb/Sources/RSWeb/` plus `.netnewswire/Modules/Account/Sources/Account/LocalAccount/LocalAccountRefresher.swift` |
| Coalescing / BatchUpdate primitives | `.netnewswire/Modules/RSCore/Sources/RSCore/` (`CoalescingQueue.swift`, `BatchUpdate.swift`) and `.netnewswire/Modules/RSDatabase/Sources/RSDatabase/` (`DatabaseQueue.swift`) |
| Feed discovery from a website URL | `.netnewswire/Modules/FeedFinder/Sources/FeedFinder/` |

`.gitignore` may or may not exclude `.netnewswire/` depending on the branch; in either case, never commit changes inside it.

---

## 3. Codebase Map

### Top-level

* `Cargo.toml`: **virtual workspace manifest** (since v1.5.0). Members: `viaduct-core`, `viaduct`. `default-members = ["viaduct"]` so `cargo run` at the repo root launches the GTK app. All shared dependency versions live in `[workspace.dependencies]` so the two crates can never drift out of sync. Key deps: `gtk4` v4.16, `webkit6` v0.4, `tokio` (full features), `rusqlite` (bundled + FTS5), `reqwest` (rustls-tls + gzip + brotli), `quick-xml`, `serde_json`, `ammonia`, `crossbeam-channel`, `thiserror`, `chrono`, `md-5`, `tracing`. `anyhow` is reserved for binary glue + the existing `network::credentials` / `error` adapters.
* `data/`: non-source assets shared across both crates. Holds `io.github.virinvictus.Viaduct.gschema.xml` (GSettings schema), `io.github.virinvictus.Viaduct.desktop` (freedesktop entry), `io.github.virinvictus.Viaduct.appdata.xml` (AppStream metainfo, installed as `<id>.metainfo.xml`), `themes/` (9 article themes), `fonts/` (Inter + SourceSerif4 + JetBrainsMono + atkinson/), and the build-produced `gschemas.compiled` (gitignored). Stays at the repo root; `viaduct/build.rs` walks `CARGO_MANIFEST_DIR.parent()` to find it for `glib-compile-schemas`, and the `include_str!` / `include_bytes!` calls in `viaduct/src/ui/article_renderer.rs` and `viaduct/src/fonts.rs` use three-up `../../../data/...` paths.
* `meson.build` (v1.5.1): root-level meson wrapper. Drives `cargo build --release --package viaduct` via `custom_target`, installs the binary into `$prefix/bin/`, gschema into `$prefix/share/glib-2.0/schemas/` (with `glib-compile-schemas` run at install time), themes into `$prefix/share/viaduct/themes/`, desktop entry into `$prefix/share/applications/`, AppStream metainfo into `$prefix/share/metainfo/`, hicolor icon rasters (256x256 + 512x512 PNG) unconditionally, scalable + symbolic SVGs behind `-Dsvg-icons` (default true), and the D-Bus activation service file with Exec from `-Ddbus-service-exec` (empty: bindir/viaduct). Flatpak manifest (`io.github.virinvictus.Viaduct.json`) uses `buildsystem: meson` with `-Dsvg-icons=false` plus the flatpak-run service Exec (the GNOME 50 stacks have no SVG loader in the pixbuf/export path, and the export stage requires the service file for the DBusActivatable desktop entry) and `--share=network` build-args so cargo can fetch crates and the vir-gtk git dependency; build-verified end to end in v3.7.5.
* `README.md`, `spec.md`, `roadmap.md`, `patchnotes.md`: authoritative design docs.
* `.github/workflows/ci.yml`: **Fedora container** (`container: fedora:latest`): Ubuntu runners ship GTK 4.14, older than the 4.16 the app requires, and the workflow had never gone green there before the move (first green run: v3.2.1, 2026-08-08; the same container pattern is proven in Atrium and Colophon). Checks: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` under `xvfb-run` with `GDK_BACKEND=x11`. dnf deps include `gtk4-devel` + `webkitgtk6.0-devel` (installed with the fedora-cisco-openh264 repo disabled: WebKit pulls openh264, whose host is unreachable from GitHub runners, and only the runtime codec needs it, not the headers). All three checks must stay green.

### Crate split (v1.5.0)

The workspace has two members:

* **`viaduct-core/`**: **headless library**. No GTK / libadwaita / WebKit dependencies. Contains `database/`, `network/`, `parser/`, `models.rs`, `error.rs`, `paths.rs` plus the global Tokio runtime helpers (`init_runtime`, `spawn_on_runtime`, `block_on_runtime`) and debug-mode toggles. Its `Cargo.toml` deliberately omits `gtk`, `adw`, `webkit6`, and `tracing-subscriber` so reaching for them in this tree is a compile error. Contains the `tests/integration_refresh.rs` integration test.
* **`viaduct/`**: **binary crate**. Depends on `viaduct-core`. Contains `main.rs` (GTK entrypoint; **v2.6.12** declares `#[global_allocator] static GLOBAL: mimalloc::MiMalloc` at the top so the binary uses mimalloc instead of glibc malloc: flattens RSS drift across many refresh cycles by returning memory to the OS aggressively. `viaduct-core` stays allocator-agnostic. **v2.6.14** added `tune_mimalloc()` as the first call in `fn main`: sets `MIMALLOC_PURGE_DELAY=100` before any allocation so idle pages purge 10× faster than default. **v2.6.14** also added `crate::mimalloc_collect()` in `lib.rs`: direct FFI to `mi_collect(force=true)` so the refresh path can force a synchronous decommit at cycle end.), `ui/*` (every `!Send` GTK widget), `preferences.rs` (gio::Settings wrapper), `theme.rs` (vir-gtk portal shim + the app-owned override sheet), `fonts.rs` (bundled-font installer that runs `fc-cache`), `icons.rs` (v4.0.2: bundled sidebar symbolic icons, installed at startup into `$XDG_DATA_HOME/icons/hicolor/scalable/apps/`; `sidebar.rs` requests the `viaduct-*` names because system themes don't reliably ship them. **v4.2.2 adds the GResource backstop**: the ten stock symbolics the chrome requests (`checkbox-checked`, `view-sort-descending`, `edit-undo`, `view-paged`, `send-to`, `format-justify-fill`, plus the four `-x-generic` mimetypes) ride `data/icons/viaduct.gresource.xml`, compiled by `build.rs` via `glib-compile-resources` into the binary and registered in `main.rs` before the first widget; the Conservatory audit showed those names render as image-missing boxes under any environment that hides the theme's search path (throwaway-XDG launches, kora-less machines), and the bundle falls through only where the theme chain has nothing, so themed desktops are pixel-identical. Artwork: unmodified adwaita-icon-theme copies, LGPL-3.0, recorded in `ATTRIBUTIONS.md`; the manifest is pinned against the audited name list by a unit test in `icons.rs`), and `bin/mem_check.rs` (profiling harness). Its `lib.rs` re-exports `viaduct_core` symbols at the crate root (`pub use viaduct_core::{database, network, parser, models, error, paths, init_runtime, spawn_on_runtime, ...}`) so every existing `crate::xxx` import inside `ui/*` keeps working unchanged: no call-site churn.

### `viaduct-core/src/`

* `lib.rs`: headless library root. `pub mod database, error, models, network, parser, paths` + the global tokio runtime helpers (`init_runtime`, `spawn_on_runtime`, `block_on_runtime`) and debug-mode toggles (`is_debug_mode`, `set_debug_mode`, `spawn_debug_memory_ticker`). v2.6.3 promoted `read_memory_mb() -> (u64, u64)` from a private file-scope helper to `pub` so the binary crate can read VmRSS/VmHWM from the new `diag:` checkpoints (hide / re-show / refresh-cycle / hidden tick / tray Show+Quit) without duplicating the `/proc/self/status` parser.
* `paths.rs`: XDG resolution (post-v1.5.0: pure path resolution, no font side effects). Data → `$XDG_DATA_HOME/viaduct/` (fallback `~/.local/share/viaduct/`). Cache → `$XDG_CACHE_HOME/viaduct/` (fallback `~/.cache/viaduct/`). Resolves `local.opml`, `articles.sqlite`, `feed-settings.sqlite`, `sync.sqlite`, `favicons/`, `images/`, `video-thumbs/`, `fonts/viaduct/`. `ensure_dirs()` creates each of those directories and stops there. Bundled-font installation moved to `viaduct/src/fonts.rs`.
* `models.rs`: domain types: `Feed`, `Folder`, `Article`, `ArticleStatus`, `Author`, `FeedSettings`, `ParsedItem`, `ParsedFeed`, `ArticleChanges { new, updated, deleted }`.
* `error.rs`: `ViaductError` (top-level) → `DatabaseError`, `NetworkError`, `ParseError`. All via `thiserror`. Each variant preserves its source error (`rusqlite`, `reqwest`, `quick_xml`, `serde_json`, `url::ParseError`).
* `smart_feeds.rs` (v2.7.0): **user-defined saved searches** (Custom Smart Feeds). `SmartFeed { id, name, rules: SmartFeedRules, created_at }`; `SmartFeedRules { conditions }` are AND-combined. `Condition` enum (8 variants): `TitleContains` / `BodyContains` / `AuthorContains` / `FeedIs` / `Read` / `Starred` / `NewerThanDays` / `OlderThanDays`. JSON-persisted via `SmartFeedsFile` (version-tagged; `load(path)` returns empty when missing, `save(path)` is atomic temp+rename). SQL compiler: `condition_sql(&Condition) -> (String, Vec<Value>)` per-condition fragment; `build_where(&rules)` joins fragments with `AND` and renumbers `?N` placeholders so they can't collide; `like_pattern` escapes LIKE wildcards. Consumed by `Account::{list,add,delete}_smart_feed` and the sidebar's "My Smart Feeds" group; UI in `ui::smart_feed_dialog`.
* `tests/integration_refresh.rs`: end-to-end refresh pipeline integration test. Uses `viaduct_core::*` imports (the test crate sees the headless side, not the GTK side).

### `viaduct/src/`

* `lib.rs`: binary crate's library root. Re-exports every `viaduct_core` module + runtime helper at the crate root via `pub use viaduct_core::{database, error, models, network, parser, paths, init_runtime, spawn_on_runtime, block_on_runtime, is_debug_mode, set_debug_mode, spawn_debug_memory_ticker, read_memory_mb}`. Then declares `pub mod fonts; pub mod preferences; pub mod tray; pub mod ui;`. Net effect: every `crate::xxx` reference inside `ui/*` resolves correctly whether `xxx` lives in core or in this crate; `crate::read_memory_mb()` is the shorthand the v2.6.3 `diag:` log lines use.
* `main.rs`: GTK entrypoint. Initializes tracing (`EnvFilter`, `RUST_LOG` controls verbosity), calls `ensure_schema_dir` to point `GSETTINGS_SCHEMA_DIR` at the workspace root's `data/` for dev builds (walks `CARGO_MANIFEST_DIR.parent()` because the binary crate lives one level down), boots the global tokio runtime via `viaduct::init_runtime`, calls `paths::ensure_dirs()` then `fonts::install_bundled()`, constructs `Account`, launches the `gtk::Application` (**Phase 20c**; was `adw::Application`), and installs `theme::init` + `theme::install_stylesheet` (portal dark/light via `vir_gtk::portal`, plus the app sheet at USER+2 over vir-gtk's crate-tier base_css at USER+1). `build_ui` first scans `app.windows()` for an existing `ViaductWindow` (Phase 17 D-Bus re-summon path: if the user has run-in-background on, hidden the window, and clicked the dock icon, GApplication routes the activation here and we want to `present` the same instance instead of building a second one) and calls `reload_current_timeline` so the user lands back on their selected feed with any articles fetched while hidden; only when no window exists does it apply the color-scheme preference and construct a fresh `ViaductWindow`. Uses the library via `use viaduct::…` (where `viaduct::database` etc. resolve via the lib.rs re-exports).
* `fonts.rs`: bundled-font installer (extracted from `paths.rs` in v1.5.0). `install_bundled()` writes the five bundled TTFs (`Inter-{Regular,Bold}`, `SourceSerif4-{Regular,Bold}`, `JetBrainsMono-Regular`) to `~/.local/share/fonts/viaduct/` if missing, then runs `fc-cache -f` so the WebKit article pane can resolve them. Idempotent: each font is written only when the file isn't already present. `include_bytes!` paths use three-up `../../../data/fonts/<name>` to reach the workspace-root `data/`.
* `theme.rs` (v2.9.x, Phase 20b; **thin shim over `vir_gtk::portal` since the 2026-09-06 vir-gtk adoption**): dark/light resolution and the owned design layer, the `adw::StyleManager` replacement (spec.md §12.3). All portal machinery now lives in the shared crate: `init(Option<gio::Settings>)` delegates to `vir_gtk::portal::init(settings, Some("color-scheme"), false)` (the `false` is `default_dark`: the no-portal default is **light**, the recorded divergence from the Colophon pilot, which degrades to dark), and `system_is_dark()` / `is_dark()` / `connect_dark_changed(owner, f)` are one-line delegations. The semantics are unchanged from the v2.9.x in-file implementation and moved wholesale into vir-gtk: `is_dark()` is the system value *folded with the user's `color-scheme` preference* (a listener watching only the portal would miss the user picking Force dark), flips are deduplicated, and `connect_dark_changed` holds **weak** owners and prunes on each flip (closing the leak the Colophon pilot's migration exposed). The stylesheet half: `apply()` builds the **crate tier** (`vir_gtk::theme::base_css(&palette)` plus the palette's `:root --c-*` custom-properties block, installed via `vir_gtk::theme::install_stylesheet` at USER + 1, beating any system `gtk.css`), then installs **`APP_SHEET`** via `vir_gtk::theme::install_app_stylesheet` (USER + 2); `APP_SHEET` is Viaduct's own overrides and classes over those vars (transparent lists, the lifted selection (v4.3.0: raised surface + 2px accent edge, Conservatory's idiom, over the old solid-accent wash), treeexpander indent geometry (v4.3.0: owned 8px/4px so foreign themes can't double the indent), card-toned entries, painted destructive text, the `viaduct-*` classes). The palette is `vir_gtk::theme::Palette::dragon()` (dark) / `lotus()` (light), and both tiers re-apply on dark flips via `connect_dark_changed`. **The `adw::StyleManager` write side is gone (20c):** `preferences::apply_color_scheme` now drives `gtk::Settings::gtk-application-prefer-dark-theme` from `is_dark()` instead. Consumers: `article_pane_view::render_article_body` and `preferences::apply_color_scheme`.
* `preferences.rs`: `gio::Settings` wrapper over `data/io.github.virinvictus.Viaduct.gschema.xml`. `settings()` returns `Option<gio::Settings>` (None only when the schema resolves nowhere: after the default source misses, it falls back to an explicit `SettingsSchemaSource::from_directory` on the source tree's `data/gschemas.compiled` (v4.3.0; the `GSETTINGS_SCHEMA_DIR` env path failed silently under env overrides, which once husked out the Preferences dialog and disabled refresh-on-startup in test launches), and both failure paths `warn!`). **Process-singleton via `thread_local OnceCell` (v1.2.0)**: every call returns the same GObject so `connect_changed` handlers registered through any callsite stay alive past the caller's stack frame. Without this v1.2.0-pre1 shipped a non-functional theme picker: the dropdown wrote correct values to dconf but every listening Settings instance had been freed. `apply_color_scheme(&settings)` (**Phase 20c**) drives `gtk::Settings::gtk-application-prefer-dark-theme` from `theme::is_dark()` and re-applies on `theme::connect_dark_changed`: the `adw::StyleManager::set_color_scheme` write side is gone; `notifications_enabled(&settings)` reads `notifications-on-refresh` on demand; `retention_days(&settings)` reads `retention-days` clamped to `[1, 365]` and is consumed by `act_refresh`/`refresh_specific_feeds` on the GTK thread before handoff to tokio (`gio::Settings` is `!Send`). **`apply_article_theme_accent` / `refresh_accent` were removed in Phase 20d** (they propagated the article-theme accent into the GTK chrome, which fought the owned Kanagawa sheet; the chrome is Kanagawa-consistent now, the article pane keeps its per-theme accent via `render_themed`). Schema id: `io.github.virinvictus.Viaduct` (matches `Application::application_id`). Schema path: `/org/virinvictus/Viaduct/`.
* `tray.rs` (v2.5.0 + v2.6.6): `ksni`-backed StatusNotifierItem, lit up whenever the `run-in-background` GSetting is on. Owns `wire(app)` (called once from `main.rs build_ui`), `start_service` / `stop_service` (gated on the GSetting via `connect_changed`), and a `receive_loop` that turns `TrayAction` (Show / Quit) into `app.activate()` / `app.quit()` on the GTK thread. **v2.6.6 icon pipeline**: `Tray::icon_pixmap` returns ARGB32 pixmaps decoded once per process from `docs/icon-{256,512}.png` (embedded via `include_bytes!`, ~42 KB compressed). Decode runs on the GTK thread via `gtk::gdk_pixbuf::PixbufLoader` (already a transitive of gtk4: no new dep) and is cached in a `OnceLock<Vec<ksni::Icon>>`; the resulting `Icon` (plain `Vec<u8>` + `i32`s) crosses freely to the ksni tokio worker. RGBA → ARGB32 in network byte order via `pixel.rotate_right(1)` per the SNI spec. `icon_name` stays in place so themable hosts (KDE on a system with the SVG installed) can still pick it up. **v2.6.7 GNOME path**: `Tray::icon_theme_path` returns `$XDG_CACHE_HOME/viaduct/tray-icons/`, populated at startup with the same PNG bytes laid out as `hicolor/{256x256,512x512}/apps/io.github.virinvictus.Viaduct.png`. Required because the GNOME AppIndicator Shell extension mostly ignores `IconPixmap` and resolves through GTK's icon theme via `IconName` + `IconThemePath`. Install is idempotent (size-compare guard) and cached behind a second `OnceLock<Option<String>>`. **v2.6.8** also writes `<base>/hicolor/index.theme` declaring the size buckets: without it, `St.IconTheme.lookup_icon_for_scale` can't enumerate the subdirs and the lookup falls back to the placeholder despite the PNGs being on disk. v2.6.3 added `diag: tray Show` / `diag: tray Quit` `tracing::info` lines on each menu activation.
* `bin/mem_check.rs`: Phase 7 + Phase 10 + Phase 17 memory checkpoint harness. Synthesizes a 500-feed × 10-article corpus in a tempdir XDG, runs `LocalAccount::update_feed` through the real single-writer worker, warms the favicon and image cache against an in-process `tokio::net::TcpListener` HTTP/1.1 fixture (500 favicons × 1 KB + 50 images × 50 KB, path-prefix routed `/fav-*` vs `/img-*`; note since v2.8.0 the cache is byte-bounded, not count-capped, so 500 × 1 KB favicons stay resident under the 16 MB favicon ceiling rather than exercising eviction), then runs `ui::reader_view::extract` 10× over a synthesized ~100 KB article HTML laden with chrome/sidebar/ads so the readability scoring path actually fires, then exercises the Phase 17 background-cycle path by calling `ImageCache::clear_memory_now()` and reading the RSS delta. Reads `VmHWM` / `VmRSS` from `/proc/self/status` at four checkpoints (post-DB, post-warmup, post-reader-view, post-background-cycle) and pass/fails against the spec §10/§11 envelope (600 MB peak regression bar, 400–500 MB idle band). `cargo run --release --bin mem_check`. Current release-build numbers: post-DB peak ~36 MB, post-warmup peak ~56 MB, post-reader-view peak ~61 MB, post-clear delta ~−4 MB on the synthetic corpus. The full GUI-side hide cycle (WebView idle, ListStore compact) needs interactive QA: those widgets can't be constructed from a headless bin. The harness installs the global tokio runtime via `viaduct::init_runtime` so `ImageCache`'s `spawn_on_runtime` calls resolve correctly.

### `viaduct-core/src/database/`

Three stores, strict separation, single writer. Port of NNW's three-way split.

* `articles.rs`: `ArticlesDatabase`. Tables: `articles` (with `attachments JSON` column added by an idempotent ALTER for pre-existing DBs), `statuses`, `authors`, `authorsLookup` (with `authorsLookup_article_id_idx` index, v1.5.2: speeds up both the delete trigger and the orphan sweep), FTS5 virtual `search`, and `db_info` (v2.8.2 key/value table; port of NNW `4c85c907f` `RSDatabaseInfoTable`: holds `last_vacuum_date` for the VACUUM throttle, read/written by the `LastVacuumDate` op + `stamp_vacuum_date`). Triggers: FTS index maintenance on insert/update/delete, and `articles_ad_lookup` to cascade-clean `authorsLookup` when an article is removed (status rows are deliberately NOT cascaded: NNW keeps them for reappearing articles). WAL + `synchronous=NORMAL`, `temp_store=MEMORY`. **v2.6.11**: `mmap_size = 67108864` (64 MB; pre-v2.6.11 was 30 GB which let SQLite map the entire DB + WAL into RSS) and `journal_size_limit = 67108864` (64 MB; pre-v2.6.11 was uncapped, so a 130-feed force-refresh ballooned WAL to 149 MB and added ~60 MB to per-cycle RSS). Public helpers: `article_id_for(feed_id, unique_id)`: MD5 of `"{feed_id} {unique_id}"` per NNW `Article.calculatedArticleID` (local accounts only since v4.6.0: Inoreader articles key on the server's decimal entry id, with the one-time hashed-row cleanup scoped to that account's feeds and starred rows exempt; the cleanup's status sweep deletes only the ids the feed-scoped article sweep returned); `parsed_to_article` which truncates `DateTime` to second precision so DB round-trips don't flag every article as "updated"; `pub const DEFAULT_RETENTION_DAYS: i64 = 30` for callers without a GSettings handle. Schema carries `articles_feed_id_idx (feed_id)` since v4.6.0 (idempotent CREATE INDEX IF NOT EXISTS in `setup_schema`, so existing DBs get it; per-feed reads stop scanning the table; EQP pinned by a test). Rewrites go through an upsert (`ARTICLE_UPSERT_SQL`) since v4.6.0: the old blind INSERT over an indexed row left FTS5 disagreeing with the content table, and a one-time `search-index-rebuilt-v1` db_info stamp repairs indexes damaged before the fix. Main op is `ArticlesDbOp::UpdateFeed { feed_id, items, delete_older, retention_days, reply }` which produces a real `ArticleChanges` diff (new / updated / deleted + status rows for new articles; stale items >6 months default to `read=1`; orphans non-starred older than `retention_days` get deleted when `delete_older=true`). Phase 14 prune ops: `DeleteArticlesNotInFeeds(feed_ids)` (empty input is a no-op, matches NNW `deleteArticlesNotInSubscribedToFeedIDs`), `DeleteOldStatuses { retention_days }` (NNW `feedBased` branch: `WHERE date_arrived < ? AND starred = 0 AND article_id NOT IN (SELECT article_id FROM articles)`), `DeleteOrphanedAuthors` (v1.5.2; NNW 200e5b19f port: sweeps `authorsLookup` rows whose article no longer exists then drops `authors` rows no longer referenced by any lookup; the trigger handles live deletes, this op is the startup safety net), `Vacuum`, `LastVacuumDate` (reads `db_info.last_vacuum_date` for the v2.8.2 13-day VACUUM throttle). Other ops: `Search`, `SearchWithSnippets` (FTS5 `snippet()` + optional feed-scope filter), `FetchStatusesByIds` (bulk status lookup for keyboard navigation, chunked at 500 IDs to stay under SQLite's parameter limit), `UnreadCountsByFeed` (per-feed unread totals via `LEFT JOIN statuses` so missing-status rows count as unread per NNW), `SmartFeedCounts` (returns a `SmartFeedCounts { today_unread, all_unread, starred_unread }` struct used by the sidebar's three pinned rows).
* `settings.rs`: `FeedSettingsDatabase`. Per-feed cache: `feed_id` (PK, string: note NNW uses `feedURL` as PK, we diverge), `feed_url`, `home_page_url`, `icon_url`, `favicon_url`, `edited_name`, `content_hash`, conditional-GET (`etag`, `last_modified`, `date_created` = when those were received), cache-control (`max_age`), `authors_json`, `folder_relationship_json`, `last_check_date`, `reader_view_always_enabled`, `new_article_notifications_enabled`, and `last_response_code` (v2.8.2, NNW `4c85c907f` `lastResponseCode` port: the HTTP status of the last download attempt; added by an idempotent ALTER for pre-existing DBs and persisted by the refresher). `delete_settings_for_feeds_not_in` early-returns on empty input (regression-tested): do NOT "simplify" that branch back to a bare DELETE or you'll wipe every row.
* `opml.rs`: OPML on disk is the source of truth for the feed/folder hierarchy, per account kind since v4.6.0 (`local.opml` for Local, `inoreader.opml` for Inoreader; a synced setup migrates from a copy of the shared file; edits serialize behind a tokio Mutex, and the temp file is fsynced before the atomic rename, so a failed save drops its queued edit instead of resurrecting it). Coalesced save (~500ms debounce). `OpmlWriter::spawn` owns its own tokio task; `save(OpmlFile)` queues and awaits the next flush. Phase 12 user-import pipeline lives here too: `normalize_opml` (port of NNW `OPMLNormalizer`: drops nameless wrappers, flattens nested folders one-level-deep, dedups feeds by `xmlUrl`), `merge_opml(existing, incoming) -> (OpmlFile, Vec<Feed>)` (union by `xmlUrl`, never overwrites `edited_name`; feeds named inside an imported folder move into it keeping their stored rows, so a folder-only import reshapes the tree; returns just the newly-added feeds for refresh, and the tree compares equal when an import changes nothing, which is what the import gate keys on), and `serialize_account_opml(title, &OpmlFile)` (hand-rolled NNW-shape writer matching `OPMLExporter.OPMLString` byte-for-byte: tab indent, attribute order, `description=""`, `version="RSS"`, `<!-- OPML generated by viaduct -->` comment). The serde-driven `serialize_opml` continues to back the on-disk debounced save.
* `accounts.rs`: `LocalAccount` orchestrator owning the OPML file + both DBs. Public async API: `load_opml`, `save_opml`, `batch_insert_articles`, `upsert_statuses`, `fetch_articles_by_feed`, `fetch_unread_articles`, `fetch_starred_articles`, `fetch_today_articles`, `search_articles`, `search_articles_with_snippets`, `fetch_statuses_by_ids`, `unread_counts_by_feed` (sidebar badges), `smart_feed_counts` (Today/All Unread/Starred totals), `fetch_feed_settings`, `upsert_feed_settings`, `update_feed(feed_id, items, delete_older, retention_days)` (the diff path; `retention_days` flows through to the per-update prune), `cleanup_orphaned_settings`, `cleanup_at_startup(retention_days)` (Phase 14 chain + v1.5.2 + v2.6.5: settings prune → article prune → status sweep → orphan-author sweep → **disk-cache sweep** (v2.6.5: targeted favicons + age-based images/thumbs via `cache_sweep`) → **local-only `syncStatus` wipe** (v2.6.5: when `is_local_account()`) → vacuum on both DBs; v2.6.11 prepends `PRAGMA wal_checkpoint(TRUNCATE)` to vacuum so the existing oversized WAL gets reclaimed once on upgrade; **v2.8.2** gates the full VACUUM on prune activity AND `>= VACUUM_INTERVAL_DAYS` (13) since the last one via `last_vacuum_date()` + the articles `db_info.last_vacuum_date` stamp: a non-regressing hybrid of our v2.8.0 prune gate and NNW `4c85c907f`'s `vacuumIfNeeded` throttle), `vacuum_databases`, `last_vacuum_date`, `import_opml(path) -> Vec<Feed>` (parses → normalizes → merges → saves, returns newly-added feeds for refresh), `export_opml(path, title)` (writes the NNW-shaped string). `LocalAccount::new` runs `cleanup_at_startup` instead of just the settings sweep. Private helpers `opml_feed_urls` and `opml_feed_ids` walk standalone+folder feeds for the cleanup methods.
* `worker.rs`: **single writer + read-only pool**. The writer: `std::thread::spawn` pulls `DbOp`s off a tokio `mpsc::Receiver` via `blocking_recv` and dispatches to `articles::handle_op` or `settings::handle_op`. The GTK thread holds only a `Sender`; it never blocks on SQLite. **Panic supervisor**: both the writer and sync workers run their `recv` loop inside `std::panic::catch_unwind` and restart it (1 s backoff) on a panic, so one bad op can't take the DB layer down for the session. **Read pool (v2.8.0)**: `spawn_read_workers` spawns `READ_POOL_SIZE = 3` threads, each owning its own read-only (`OpenFlags::SQLITE_OPEN_READ_ONLY`, `busy_timeout = 5 s`, no mmap) articles connection, pulling `ArticlesDbOp`s off a shared `crossbeam_channel::Receiver`. WAL lets these readers run concurrently with the writer, so timeline fetches / searches / counts no longer queue behind a long write. `read_channel()` makes the pair; `Account` holds the `Sender` as `Option` (`None` → reads fall back to the writer, used by tests / `mem_check`). The reader threads share the same panic-supervisor pattern and **must** be spawned after `Account::new` returns so the writer has already created + WAL-configured the file. Account routes only articles **reads** to the pool; every write and all settings ops stay on the single writer.
* `delegate.rs`: **account-backend strategy** (the `AccountDelegate` trait: `refresh_all` / `sync_article_status` / `import_opml` / `is_local`). Three impls: `LocalAccountDelegate` (no-op sync, `is_local() = true`), `InoreaderAccountDelegate`, which drives the four-phase Inoreader sync: reconcile subscriptions + tags via OPML, push local read/starred deltas, pull remote status deltas back, then fetch missing article bodies in 100-item chunks capped at 250 bodies per cycle (the Miniflux `MISSING_ARTICLES_FETCH_LIMIT` shape; the missing set is recomputed each cycle, so the remainder carries forward, and the `inoreader-backfill-quiet-v1` marker — armed by the decimal-ids migration stamp and the fresh account's first download, disarmed once the backlog fully lands — keeps the backfill's counts out of the refresh tally while it runs) through `ReaderAPICaller::retrieve_entries`: pulling the token from the Secret Service via `credentials::fetch_credentials("inoreader")`. Instantiated per account in `Account::new` and invoked on the tokio runtime. **v2.8.3 (NNW `08d10f501`)**: the status-send step is log-and-continue, never `?`. A failed send used to abort `refresh_all`, so the status pull and article fetch never ran and the account silently stopped updating. Failed rows stay queued and step 3's `reset_all_sync_statuses_selected_for_processing` re-arms them for the next cycle. Only articles whose *every* batch landed are deleted, because `syncStatus` deletes by `articleID` alone and clearing a half-sent article would drop the row for its other key. NNW counterpart: the `AccountDelegate` protocol + `LocalAccountDelegate` / Reader-API / Miniflux delegates. **MinifluxAccountDelegate (v4.5.0)**: server-side fetch delegate: `refresh_all` reconciles categories+feeds into the OPML tree (`sync_miniflux_account`, matched by server external id so renames keep folders), sends queued statuses in (key, flag) quadrant chunks (delete landed key-scoped, reset failed key-scoped; an in-flight `sending_lock` guards overlapping sends), fetches articles through `changed_after` pages with a 5-minute clock-skew margin (the fetch-start stamp commits only after every page succeeded), reconciles the full unread/starred ID sets on the initial sync, and backfills missing-article bodies (newest first, at most 250 per refresh, chunked at 50) where a 404 drops the statuses (`Account::delete_statuses`, the first server-affirmed deletion). Identity: article ids ARE Miniflux entry ids and feed ids are Miniflux feed ids (upstream's `syncServiceID` contract), so every status send and backfill parses them back as integers. Credentials: keyring `miniflux` (API token) or `miniflux-basic`; endpoint in `db_info` (`miniflux-endpoint`); detected version in `db_info` (`miniflux-detected-version`). Add-Account UI: `ui::miniflux_account_dialog` (validate-before-store, the issue-#1 runtime pattern).
* `sync.rs`: **syncStatus queue** (Inoreader only; port of NNW `SyncDatabase`). `SyncStatus { article_id, key ("read"/"starred"), flag, selected }` tracks pending local→remote status deltas. `SyncDbOp`: `InsertStatuses`, `SelectForProcessing` (mark `selected=1`), `DeleteSelectedForProcessing` (**v3.4.0, NNW `e5171cbb0`: key-scoped**: takes `(articleID, key)` pairs so landing a read batch can't drop the same article's queued starred row; the v2.8.3 "only clear articles whose every batch landed" workaround is retired), `ResetAllSelectedForProcessing` (rollback an interrupted cycle), `WipeAll` (v2.6.5: clears ghost rows when an account switches back to local). `setup_schema` + transactional `handle_op`, run on the dedicated sync worker thread in `worker.rs` under the same panic supervisor as the article/settings writers.

### `viaduct-core/src/network/`

* `fetcher.rs`: `Fetcher` (reqwest, rustls-tls, HTTP/2 auto-negotiated, UA `Viaduct/{VIADUCT_VERSION} (RSS reader; +https://github.com/VirInvictus/Viaduct)`, `pub fn client(&self) -> Client` accessor since v2.6.4 so favicon / feed_discovery share the connection pool) + `DownloadSession` analog that coalesces duplicate in-flight URLs via `broadcast::channel` and tracks per-host cooldowns after 429. **v2.8.3 (NNW `c9bd65b1f`)**: the cooldown is now recorded on *every* 429 via the free fn `retry_after_secs`, falling back to `DEFAULT_RETRY_AFTER_SECS` (10 min) when `Retry-After` is missing, unparseable (an HTTP-date is legal and we don't parse it), or non-positive. The old `&&`-chain short-circuited on an absent header and recorded no cooldown at all, so hosts that 429 without the header (Reddit) got hit again next cycle. **v2.6.9**: `refresh_feeds_inner` gates per-feed pipelines on a `tokio::sync::Semaphore` capped at `REFRESH_PARALLELISM = 8` so a 130-feed cycle no longer holds 130 HTTP bodies + 130 parsed feeds + 130 favicon-discovery HTML pages in memory simultaneously (the v2.6.3 `diag: refresh cycle` log line caught `peak_delta_mb=124` pre-fix in a real user run; bounded version should be ~16× lower per cycle). **v2.6.10**: `AccountRefresher::with_completion_counter(Arc<AtomicUsize>)` accepts an opt-in counter; the per-feed task tail bumps it on every completion (success / 304 / fetch error / parse error all count) and the skip branch bumps it too, so the GTK-side progress bar in `window.rs` reaches 100 % cleanly regardless of how many feeds got throttled. `LocalAccountRefresher::new(account: Arc<LocalAccount>, changes_sender, retention_days: i64)`: `retention_days` is forwarded to `account.update_feed` so the per-feed orphan sweep honors the user's `retention-days` GSetting. The refresher pipeline actually does parse + diff + persist: conditional-GET headers from `FeedSettingsDatabase`, short-circuits on 304 (updates `last_check_date` only), content-hash short-circuits on byte-identical bodies, calls `parser::parse` → `account.update_feed` → emits real `ArticleChanges`, persists ETag/Last-Modified/`content_hash`/`last_check_date`/`max_age`/`last_response_code` (v2.8.2: `result.status` recorded for every HTTP response: 304, non-200, and success alike; **v3.4.0, NNW `5e33560da`/`491df567a`**: the ETag/Last-Modified/`date_created`/`content_hash` quartet commits only after parse + `update_feed` both succeeded, since they assert "this body is ingested"; persisting them after a failure armed a 304/hash-short-circuit against content never stored and could stall a feed until the 8-day expiry. `max_age`/`icon_url`/`home_page_url`/favicon stay unconditional. Pinned by `tests/integration_conditional_get.rs`) + (v2.6.4) `home_page_url` from `parsed.home_page_url` back to settings, and (v2.6.4) when `favicon_url` is currently None calls `favicon_discovery::discover_favicon(&fetcher.client, home)` and persists the result so the probe runs at most once per feed across the install lifetime. Implements NNW's **8-day conditional-GET expiry** (catches servers that always 304; openrss.org + rachelbythebay.com are exempt), **5-hour cap** on `Cache-Control: max-age` (openrss.org exempt), and **25-hour special-case cutoff** for high-frequency feeds. Skip rules: reddit.com unconditionally and first (**v4.4.4**, NNW `519c5598e`: Reddit no longer offers RSS feeds, so the v3.6.0 one-feed-per-session throttle is retired; `SkipReason::RedditNoRss`), twitter.com/x.com, cache-control freshness window, then (v2.8.1) a `settings.max_age.is_some()` exemption so Cache-Control feeds bypass the minimum-time clamp, else the 9-min minimum between checks (`MINIMUM_TIME_BETWEEN_CHECKS_MINUTES`, lowered from 29 in v2.8.1). **Domain matching** via `url_host_matches_domain(url, &[&str])`: port of NNW `SpecialCase.urlStringMatchesDomain`. Parses URL → lowercases host → strips optional `www.` → matches a domain on an exact equality OR a `.`-prefixed suffix (**v2.8.2, NNW `4c85c907f`**: `gruber.micro.blog` now matches `micro.blog`; empty domains are skipped). Plain substring matching (the original behavior) was a real bug: `evilrachelbythebay.com` and `rachelbythebay.com.evil.com` would have false-matched, but the suffix form rejects both. Three module-level constants drive the policy: `SPECIAL_CASE_DOMAINS` (rachelbythebay.com, openrss.org: get the 25-hour cutoff and conditional-GET exemption), `NO_MINIMUM_TIME_DOMAINS` (19 personal-site hosts that skip the 9-minute minimum entirely; synced from NNW `LocalAccountRefresher.domainsWithNoMinimumTime` as of `4d594181f`), and the `is_no_minimum_time_domain` short-circuit runs **first** in the timing skip check, mirroring NNW's order.
* `cache.rs`: `ImageCache` with two-tier storage: in-memory `ByteLru` per kind (favicons + images + video thumbs, each a separate **byte-bounded** LRU: v2.8.0, ceilings 16/64/16 MB; replaced the old 250-entry count cap so a run of large images can't pile up past the budget), disk at `$XDG_CACHE_HOME/viaduct/{favicons,images,video-thumbs}/<md5-of-url>`. **Per-download size caps** (v2.8.0): `download` streams the body with a running guard + Content-Length pre-check, dropping anything over 1 MB (favicon) / 20 MB (image) / 4 MB (thumb). Deliberately stores `Vec<u8>` (not `GdkTexture`) so the LRU stays `Send`; decode to texture happens on the GTK main thread at the call site. Public API: `favicon(url)`, `image(url)`, `video_thumbnail(url)` (v1.3.0), `client()` (returns the underlying reqwest `Client` so callers can issue oEmbed lookups before fetching the actual thumb), `color_for(s)` (port of NNW `ColorHash`, returns `#rrggbb` from MD5 of input), `clear_memory()` / `clear_memory_now()` (Phase 17: drop all three in-memory LRUs while leaving the disk cache intact, used by `ViaductWindow::hide_for_background` when the user closes the window in run-in-background mode; the `_now` variant is awaitable for the `mem_check` harness). `Kind` enum has three variants: `Favicon`, `Image`, `VideoThumb`.
* `activity.rs` (v2.6.24): in-memory activity ring buffer for the refresh pipeline. `ActivityLog` holds `Arc<RwLock<VecDeque<ActivityEvent>>>` capped at `RING_CAPACITY = 500`; pushes drop the oldest entry on overflow. `ActivityEvent { at, feed_id, feed_url, feed_name, kind }` carries terminal-state context. `ActivityKind` enum: `Success { new, updated, deleted }`, `NotModified`, `HttpError { status }`, `NetworkError { detail }`, `ParseError { detail }`, `DbError { detail }`, `Skipped(SkipReason)`. `SkipReason` is `DisallowedHost | CacheControl | Throttled`. `snapshot()` returns events newest-first (clones the ring under read lock). 3 unit tests covering ring eviction, snapshot ordering, and clear. Wired into `AccountRefresher` via `with_activity_log(log)` opt-in builder; `refresh_one_feed` pushes one event per terminal site; the pre-pipeline skip branch in `refresh_feeds_inner` pushes via the `skip_reason -> Option<SkipReason>` helper that replaced the prior bool-returning `feed_should_be_skipped`.
* `cache_sweep.rs` (v2.6.5): disk-cache garbage collection. Three free functions: `sweep_targeted(dir, live_filenames)` for favicons (caller supplies the live md5 set from `feed_settings`); `sweep_by_age(dir, max_age_days)` for images / video-thumbs (mtime-gated since `noatime`/`relatime` mounts make atime unreliable); `wipe_dir(dir)` for the `--debug` "Wipe Disk Caches" action. Plus `live_filenames_for(urls) -> HashSet<String>` that hashes through the same `cache::cache_filename` (now `pub(crate)`) the writer uses, so the live-set computation can never drift from the on-disk naming. Called from `Account::cleanup_at_startup` as a fifth step after the existing article/status/author sweeps. 8 unit tests covering targeted/age/wipe + missing-dir handling + live-set round-trip.
* `favicon_discovery.rs` (v2.6.4): port of NNW's `SingleFaviconDownloader` flow for sidebar favicons. `discover_favicon(client, home_page_url) -> Option<String>` two-pass resolver: GET the home page (256 KB cap), scan the head with `parser::extract_metadata`, pick the best `<link>` candidate (plain `rel="icon"` / `rel="shortcut icon"` first, `rel="apple-touch-icon"` as fallback), HEAD-verify with GET fallback (some Cloudflare-fronted hosts 405 HEAD), then fall back to `<origin>/favicon.ico` (since v4.0.4, NNW `7f004d968`: both the head-scan base and the fallback origin key on the post-redirect final URL). Refresher persists the resolved URL into `FeedSettings.favicon_url`; sidebar's `spawn_favicon_fetch` (`favicon_url.or(icon_url)`) renders it. 9 unit tests covering each rel variant + relative-href resolution + ignore-non-icon-links.
* `feed_discovery.rs` (v1.7.0): port of NNW's `FeedFinder` for the Add Feed dialog. `discover_feed(client, url) -> Result<DiscoveredFeed>` two-pass resolver: parse the URL's content directly as a feed first (RSS / RDF / Atom / JSON Feed dispatch through `parser::parse`); on parse failure, scan HTML head via `parser::extract_metadata` for `<link rel="alternate" type="application/{rss,atom}+xml | feed+json">` and recurse into the first match. Recursion depth capped at 2 to bound the loop. Since v4.0.4 (NNW `7f004d968`), link resolution and the returned feed identity key on the post-redirect final URL (`resp.url()`), pinned by `tests/integration_discovery_redirect.rs`. URL canonicalization adds `https://` for bare hostnames. 8 unit tests covering each branch. Returns `NetworkError::NoFeedFound` when both passes fail.
* `video_thumbs.rs` (v1.3.0 + v1.4.0 + v1.9.1 cap): video-source detection, thumbnail-URL resolution, embed/watch URL builders. `VideoSource` enum (`YouTube { id }` / `Vimeo { id }`); `VideoSource::from_url` matches `youtube.com/watch?v=`, `youtu.be/<id>`, `youtube.com/embed/<id>`, `youtube.com/shorts/<id>`, `youtube.com/v/<id>`, `youtube.com/live/<id>`, `youtube-nocookie.com/embed/<id>`, `vimeo.com/<numeric>`, `vimeo.com/video/<numeric>`, `player.vimeo.com/video/<numeric>` (host-prefix-stripped, numeric-ID guard for Vimeo). `detect_video(&Article)` walks `external_url` → `url` → `content_html` / `content_text` / `summary` for the first hit (URL-token extraction is a hand-rolled `extract_url_candidates` scanner: no regex dep). `youtube_thumbnail_url(id)` returns the deterministic `https://i.ytimg.com/vi/<id>/hqdefault.jpg` (480×360, always exists). `thumbnail_url(client, source)` is async: sync return for YouTube, oEmbed lookup for Vimeo via `https://vimeo.com/api/oembed.json?url=…` reading `thumbnail_url` from the JSON. **v1.4.0 helpers**: `VideoSource::embed_url()` returns the player-iframe URL (`youtube-nocookie.com/embed/<id>?autoplay=1&rel=0&modestbranding=1` or `player.vimeo.com/video/<id>?autoplay=1`) for the in-pane playback dialog. `VideoSource::watch_url()` returns the canonical public URL (`youtube.com/watch?v=…` / `vimeo.com/<id>`) for the external-handler path. Used by `ui::timeline::spawn_video_thumbnail_fetch` (timeline row's leading `gtk::Picture`) and by `ui::window::act_play_video` / `present_video_dialog`.
* `http.rs`: **shared reqwest client factory**, the canonical builder all network subsystems consume (`fetcher.rs`, `cache.rs`, and `ui::reader_view`). `build_default_client()` / `client_builder()` (the latter lets a caller layer a per-subsystem timeout before `.build()`). Centralizes the UA (`user_agent()` → `Viaduct/{VERSION} …`), TLS, gzip/brotli, the connection pool (`POOL_MAX_IDLE_PER_HOST = 4`, `POOL_IDLE_TIMEOUT = 30 s`, v2.6.11) and timeouts (`REQUEST_TIMEOUT = 30 s`, `CONNECT_TIMEOUT = 10 s`, v2.8.0), plus the `ACCEPT_FEED` / `ACCEPT_IMAGE` / `ACCEPT_HTML` Accept-header constants. (The `fetcher.rs` entry above predates this extraction; `Fetcher` now builds through `http.rs` rather than constructing its own client.)
* `credentials.rs`: **Secret Service wrapper** (Freedesktop D-Bus, via `oo7`; the Linux port of NNW `Secrets`). `Credentials { username, password }`; `store_credentials(account_id, &creds)` / `fetch_credentials(account_id) -> Option<Credentials>`, keyed on `account-id` + `application=viaduct` attributes. `InoreaderAccountDelegate` reads the auth token through it each refresh; the account-setup UI writes it.
* `background.rs`: **background-portal request** (Freedesktop `org.freedesktop.portal.Background` via `ashpd`). `request_background_permission() -> Result<bool>` asks the portal for autostart + background-run permission; called from the Preferences dialog when the user flips `run-in-background` on (Phase 17), and the returned grant/deny re-syncs the switch.
* `miniflux.rs` (**v4.5.0**): **Miniflux REST `/v1` client** (`MinifluxAPICaller`; port of NNW PR #5405's caller + Codable models). Stateless by design: every method takes the endpoint + credentials, because validation runs before an Account exists and the endpoint lives in the account's `db_info` (`miniflux-endpoint`). Covers `validate_credentials` (fills the username from `/v1/me`, checks the server-version floor 2.0.49), `detect_server_version`, category CRUD, feed CRUD (create parses the "already exists" error body (Miniflux has no error code for it)), paged entries (`changed_after`/`published_after`), per-entry GET (404 → `None`, the server-deletion signal), unread/starred ID sets (`/v1/entries/ids` on 2.3.2+ with the total-stability scan; keyset paging over `/v1/entries` on older servers), batch read/starred updates with the per-entry bookmark toggle fallback, and OPML import. The `429 → RateLimited` mapping mirrors the Reader API's so the shared `SyncRateLimiter` semantics apply.
* `inoreader.rs`: **Reader API client** (`ReaderAPICaller`, the Google-Reader-protocol HTTP layer behind the Inoreader delegate; port of NNW's ReaderAPI caller). `ReaderAPIVariant` tags host + headers (Inoreader only). Covers the full sync surface: `validate_credentials` / `request_authorization_token` (token cached in a `RwLock`), `retrieve_subscriptions` / `retrieve_tags`, `with_write_token` (**v2.8.3, NNW `08134a8fc`**: drops the cached edit token and retries once on 401/403; the tokens are short-lived and ours is cached for the life of the process, so an expiry mid-session used to break every write plus the article fetch until relaunch. It wraps all seven token-bearing calls, `retrieve_entries` included, matching NNW's set. It takes a *synchronous* builder closure returning a `RequestBuilder`, since the token only shapes the request; that sidesteps async-closure churn and is why the retry can rebuild the body cheaply), `create_subscription` / `delete_subscription` / `rename_subscription` / `move_subscription`, `create_tagging` / `delete_tagging` / `rename_tag` / `delete_tag`, `retrieve_item_ids` (paginated, scoped by `ItemIDType` Unread/Starred/AllForAccount/AllForFeed), `retrieve_entries` (article bodies), `update_state_to_entries` (mark read/starred), `import_opml`. The NNW `tag:google.com,2005:reader/item/{:016x}` ↔ decimal id conversions are preserved **v3.4.0, NNW `1df4cf7d3`/`0833627ee`**: both directions go through the canonical signed form: `unique_id()` reinterprets the hex bit pattern as `i64` (high-bit IDs are negative decimals, not huge positives), and a shared `item_id_parameter` encodes decimal → zero-padded two's-complement 16-hex, returning `None` (skipped) for unparseable IDs instead of passing them raw. **Per §7.3 this is the one supported remote; do not generalize it for other Reader-API hosts without asking.**

### `viaduct-core/src/parser/`

* `xml.rs`: RSS 2.0, Atom, OPML via `quick-xml`. **Entity decoding is delegated to `quick_xml`'s `unescape()` rather than a ported table (NNW's `RSParser/XML/XMLEntities.swift`), which makes the `escape-html` feature in the workspace `Cargo.toml` load-bearing, not cosmetic: without it `unescape()` resolves only the five predefined XML entities and returns `Err` on every named HTML one, and because both parsers spell the call `let Ok(text) = e.unescape() else { continue }`, the text was *dropped*: an item titled `Tom &mdash; Jerry` parsed to `title: None`. Fixed in v2.8.3, which is also how NNW `3a948b755` (`&zwj;` / `&zwnj;`) landed. Regression-tested by `html_named_entities_decode_rather_than_dropping_the_text` + `zero_width_entities_decode`; do not drop the feature.** RSS handles: RDF (`rdf:RDF`), channel `<textinput>`/`<textInput>` subtree skip (v4.0.4, NNW #5459), `<content:encoded>`, `<dc:creator>`/`<dc:date>` via unprefixed local-name match, `<guid isPermaLink="false">` attribute, relative-URL resolution against home-page URL, `</rss>`/`</RDF>` stop-sentinel, MD5 synthetic IDs, RSS `<enclosure>` and MRSS `<media:content>`/`<media:thumbnail>` → `Article.attachments`, channel `<image><url>` → `ParsedFeed.icon_url`, `<language>` → `ParsedFeed.language`. Atom handles: `in_author`/`in_source` state tracking (a `<source>` block inside an entry does NOT overwrite the entry's fields), `<author><name>`/`<email>`/`<uri>` capture into `MutableAuthor`, feed-level root author propagated to authorless entries at end of parse, `<link href>` resolution against home-page URL with `AtomLinkRel` (alternate/related/enclosure/other), `</feed>` stop-sentinel, `<icon>`/`<logo>` (icon wins) → `ParsedFeed.icon_url`, `<feed xml:lang>` → `ParsedFeed.language`, `<link rel="enclosure">` → `Article.attachments`, **`type="xhtml"` raw inner HTML capture for `<content>`/`<summary>`** via `capture_atom_xhtml_inner` (re-serializes inner XML through `quick_xml::Writer` with `trim_text(false)` scoped around the capture so inline whitespace survives: port of NNW `XMLSAXParser.captureRawInnerContent`). **CDATA bodies**: both parsers handle `Event::CData` alongside `Event::Text` via `rss_handle_text_or_cdata` / `atom_handle_text_or_cdata` helpers: Sacha Chua's blog and most WordPress / Hugo / Jekyll feeds wrap their `<description>` and `<content:encoded>` payloads in CDATA, and the parser dropped them silently before v1.0.8. **Atom xml:base (v3.7.0, NNW `1d54877be` / #5088):** `parse_atom` keeps a base-URL stack (pushed at every Start, popped at every End; the xhtml capture consumes the content element's End, so its entry pops inline) and resolves entry links, author `<uri>`, and feed icon/logo against it; html/text-html bodies and captured xhtml get their relative URLs rewritten by the byte-scanner in `parser/html_url_resolver.rs` (href/src/poster/srcset, script/style raw text skipped, fragment-only and schemed values untouched). Empty link hrefs are skipped rather than resolved to the home page. **Namespaced-section skip (v2.8.0, NNW #4422):** both parsers carry a `namespace_element_depth` counter so that inside an item/entry a prefixed child element and its whole subtree are swallowed, preventing a nested unprefixed `<title>` (e.g. Shopify's `<s:variant>`) from being read as the item's own. RSS keeps `dc:`/`content:`/`media:` live via `rss_prefix_is_consumed` (wider than NNW's dc/content/source because we parse MRSS); Atom skips every prefixed child (its own elements are all unprefixed).
* `json.rs`: JSON Feed + RSS-in-JSON via `serde_json`. MD5 synthetic IDs (not `DefaultHasher`: must stay stable across builds).
* `html.rs`: `HTMLMetadataExtractor` (finds `<link rel="alternate" type="application/rss+xml|atom+xml">` when a user pastes a bare website URL); returns an `HtmlMetadata { url_string, tags }` bag. **v3.7.3: the head scan is a hand-rolled HTML5-tokenizer-accurate byte scanner, not quick-xml**: quick-xml's attribute parser rejects unquoted values (`href=https://…`), which made ranchero.com-style pages yield zero tags and killed feed/favicon discovery on them (the viaduct twin of NNW `d1eaf7676`, whose HTMLScanner had the inverse bug). Unquoted values end at whitespace or `>` (`/` is part of the value); script/style bodies are raw text; a tag whose quoted value runs off the input is discarded as malformed. HTML sanitization for the reading pane lives in `src/ui/article_renderer.rs` via `ammonia::Builder` with the `viaduct-img://` URL scheme allowlisted.
* `date.rs`: `DateParser` port (NNW `RSDateParser`). Permissive: W3C / ISO 8601, RFC 822 / `pubDate`, and the long tail of malformed real-world dates. Byte-level inspection for zero-alloc parsing; `chrono` for the final conversion.

### `viaduct/src/ui/`

The plain-GTK4 native view layer (libadwaita dropped in v3.0.0; the owned replacements are `ui::rows`, `ui::alert`, `ui::avatar`, `ui::status_page`, `ui::window_title`). Phase 5+ work lives here. GTK types are `!Send`: see §6 gotchas.

* `window.rs`: `ViaductWindow` subclass of `gtk::ApplicationWindow` (**Phase 20c**; was `AdwApplicationWindow`). Built via `window.ui` GTK Builder XML. **v2.0.0-pre3 lifted the sidebar out**, completing the Phase 18 three-pane decomposition (`ArticlePaneView` in -pre1, `TimelineView` in -pre2, `SidebarView` in -pre3); `window.rs` is now 2043 lines, down from a 2900-line baseline (−857 / −30 %), and is squarely the cross-pane plumbing role NNW gives `MainWindowController`. Owns: `Arc<LocalAccount>`, `Arc<ImageCache>`, the three pane template children (`sidebar_view: TemplateChild<SidebarView>`, `timeline_view: TemplateChild<TimelineView>`, `article_pane: TemplateChild<ArticlePaneView>`), the `toast_overlay`, the timeline right-click `timeline_popover`, `right_clicked_article` (the timeline-row context-menu state), and the cross-cutting state: refresh tally counters, periodic-refresh `glib::SourceId`, `selection_fetch_generation`, `did_startup_refresh`. `wire_models()` calls `sidebar_view.bootstrap(account, image_cache)` first (which builds the tree + popovers internally), pulls the `gtk::SingleSelection` and `feed_names` map out via accessors, threads them into `timeline_view.bootstrap(account, image_cache, feed_names, &sidebar_view.search_btn())`, then wires sidebar-selection → fetcher (per-feed, smart-feed, or `fetch_folder_articles` for folders) → `timeline_view.populate(articles)` + `timeline_view.refresh_statuses(account)`, and timeline-selection → builds an `ArticleRenderContext` and calls `article_pane.set_article(ctx)`. Initial OPML load: `Account::load_opml().await` → `sidebar_view.apply_opml(opml)` (which rebuilds feed_names + delegate/controller/data_source). The article-theme GSetting and `adw::StyleManager::dark_notify` listeners call `article_pane.refresh_render()`. After timeline setup it calls `install_timeline_capture_shortcuts`, which builds a `NAV_BINDINGS` `gtk::ShortcutController` (`PropagationPhase::Capture`) via `build_nav_capture_controller` and adds one to `timeline_view.list_view()` **and one to the article `WebKitWebView`** (a controller can only have one widget, hence the builder). Bindings: Down/j (`select-next`, one row), Up/k (`select-prev`, one row), n (`next-unread`), minus (`prev-unread`), r/m, s, b/Return, Ctrl+Return, l, o, Shift+m. **v3.0.x**: Down/Up/j/k move the selection by one row (spec.md §5): they were previously wired to the unread-skip, so Up looked dead once the rows above were read; n/minus keep the unread-skip. On the list view they beat `GtkListView`'s built-in cursor handlers; on the WebView (**Phase 19, v2.9.0**) they beat WebKit, which would otherwise swallow Down/Up as scrolling and strand j/k/n, since app accels are bubble-phase and lose to the focused widget. **Space and Shift+Space are deliberately absent from the table** so they alone fall through to WebKit's native paging; `advance_unread` calls `act_focus_article` after a keyboard-selected row so that paging is reachable without a mouse click, and only from the keyboard-nav path (doing it in the selection-changed handler would steal focus out of the search entry on every search repopulate). NNW's at-bottom "advance" half of Smart Read stays unimplemented: it needs a JS bridge that the §7.4 lockdown disables (recorded in spec.md §5). Per-action bodies are `act_*` methods invoked by the `win.*` `gio::SimpleAction`s installed by `actions.rs`; `act_toggle_reader` / `act_close_article` / `hide_for_background` delegate to the panes; `act_*_clicked_feed` / `act_*_clicked_folder` read context via `sidebar_view.take_right_clicked_feed/folder()`; `refresh_unread_counts` and `set_refresh_in_progress` are thin delegates to `sidebar_view`; `list_folder_names_public` returns `sidebar_view.list_folder_names()`. Phase 13 hooks: `act_preferences` opens the prefs dialog; `act_refresh` and `refresh_specific_feeds` route through file-scope helpers `pair_feeds_with_settings` (lifts the FeedSettings-or-blank logic) and `run_refresh_with_tally` (counts `ArticleChanges.new_articles` across the cycle, drops the refresher to close the channel, awaits the drain task) and dispatch `dispatch_refresh_notification` on the GTK thread which fires `gio::Notification` via `Application::send_notification` when `notifications-on-refresh` is on. Read/unread plumbing: timeline_selection auto-marks unread → read on selection (port of NNW `TimelineViewController.tableViewSelectionDidChange`), and `refresh_unread_counts` is called from the window after every status mutation, every refresh-cycle completion, OPML load, and OPML import. **Phase 17 background mode**: `connect_close_request` consults the `run-in-background` GSetting and, when on, calls `hide_for_background` (drops the `ImageCache` LRU via `clear_memory`, calls `article_pane.idle_for_background()` + `timeline_view.clear()`, then `set_visible(false)`) and returns `Propagation::Stop` instead of running the popover-cleanup quit path (which now invokes `sidebar_view.unparent_popovers()` plus the still-window-owned `timeline_popover.unparent()`). `reload_current_timeline` (now `pub`, was `pub(crate)`) is invoked by `main.rs build_ui` after re-presenting the existing window: it fetches articles for the still-selected sidebar item via `sidebar_view.list_view().model()` so the user lands back where they were with any articles fetched while hidden. **v2.6.3 diagnostics**: `hide_for_background` now logs a `diag: hide_for_background post-clear` `tracing::info` line and arms `imp.hidden_state_ticker: RefCell<Option<glib::SourceId>>` (a 5-min `glib::timeout_add_seconds_local` that emits `diag: background tick` while hidden); the new `pub fn unhide_from_background` cancels the ticker and emits `diag: reload_current_timeline re-show`, called by `main.rs build_ui` immediately before `reload_current_timeline` so the re-show snapshot reflects "just re-presented", not "re-presented + repopulated". `run_refresh_with_tally` brackets every refresh cycle (manual + post-import + periodic) with `diag: refresh cycle pre`/`post` lines so the post-line carries `peak_delta_mb` directly. The five new log lines plus the tray's `diag: tray Show`/`Quit` exist to diagnose the user-reported ~450 MB peak after long background sessions; they're unconditional info-level so the default `viaduct=info` filter surfaces them without `--debug`. **v2.8.2 refactor**: the whole refresh subsystem (auto-refresh wiring + periodic timer, `act_refresh` / `start_refresh`, the progress strip, the completion toast + per-feed notifications, `refresh_specific_feeds`, and the `RefreshTally` / `RefreshProgress` / `pair_feeds_with_settings` / `run_refresh_with_tally` / `current_retention_days` free items) moved out to `refresh.rs` as a second `impl ViaductWindow` block (`mod imp` is `pub(crate)` to allow it). `wire_models` was split into `wire_sidebar_selection` + `wire_timeline_selection` helpers. `window.rs` is now ~2508 lines.
* `window.ui` (**Phase 20c/20d shell**): `GtkApplicationWindow` (was `AdwApplicationWindow`) with an **invisible `GtkHeaderBar` titlebar** so GTK draws no default titlebar; the window controls render on the sidebar pane's own `GtkHeaderBar` (the outermost bar, 20a decision). Child is a `GtkOverlay` (`toast_overlay`, was `AdwToastOverlay`) whose overlay child is the auto-hiding `GtkRevealer`+`toast_label` driven by `show_toast`, and whose main child is a vertical `GtkBox`: a **nested `GtkPaned` pair** (`outer_split_view` position 260 sidebar | inner; `inner_split_view` position 340 timeline | article; both `resize/shrink-start = false`) plus the `refresh_progress_revealer` (`refresh_progress_label` + `refresh_progress_bar`) below. The panes are custom widgets (`ViaductSidebarView` / `ViaductTimelineView` / `ViaductArticlePaneView`); each carries its own `GtkHeaderBar` in a `GtkBox` (was `AdwToolbarView`+`AdwHeaderBar`). The `AdwNavigationSplitView` pair and the two `AdwBreakpoint`s are **gone**: adaptive layout is now `ViaductWindow::size_allocate` hiding the sidebar below 600 px (`F9` toggles it and takes manual control thereafter). The medium-width inner collapse (a nav stack) has no `GtkPaned` analog and is deferred.
* `refresh.rs` (v2.8.2): the refresh subsystem, split out of `window.rs`. A second `impl ViaductWindow` block (so call sites + `actions.rs` are unchanged) holding the auto-refresh wiring + periodic timer (`wire_auto_refresh` / `arm_periodic_refresh`), the manual / forced / per-feed entry points (`act_refresh` / `act_refresh_periodic` / `start_refresh` / `refresh_specific_feeds`), the bottom progress strip (`show_refresh_progress` / `hide_refresh_progress`), the sync-button state (`set_refresh_in_progress`), the completion toast (`show_refresh_toast`), and the per-feed desktop notifications (`dispatch_refresh_notification`). Free items: `RefreshTally` (per-feed new-article counts + `total_new_articles()`), `RefreshProgress` (atomic completed/total counters), `pair_feeds_with_settings`, the `run_refresh_with_tally` engine (drives `AccountRefresher`, brackets the cycle with the `diag: refresh cycle pre/post` lines), and `current_retention_days`. Two unit tests cover the tally sum + progress-counter sharing. `mod imp` in `window.rs` is `pub(crate)` so this file can reach the template children + state.
* `article_pane_view.rs` + `article_pane_view.ui` (v2.0.0-pre1, refactored v2.0.0-pre4): `ViaductArticlePaneView` custom widget extending `gtk::Widget` with a `gtk::BinLayout` (**Phase 20c**; was `adw::Bin`, which unparented its child for us, so the subclass now unparents in `dispose` via `dispose_template()` or GTK warns at finalize). Owns the orchestration layer: `article_renderer: TemplateChild<ArticleRenderer>` (the new GObject that owns the actual WebView; v2.0.0-pre4 lifted the WebView and URL-overlay TemplateChildren out into it), `article_stack` (content / empty page), `reader_btn` (Reader View toggle), `play_video_btn` (suggested-action styled, hidden by default), the per-article `display: RefCell<ArticleDisplayState>` (raw_html / extracted_html / article_url / auto_reader / title / byline / feed_link / feed_link_title / date_published), and `current_video: RefCell<Option<VideoSource>>` (drives `play_video_btn` visibility). `bootstrap(image_cache)` calls `article_renderer.bootstrap(image_cache)` (which builds the per-renderer WebContext, registers the schemes, constructs the WebView, wires the link interceptor + hover overlay + lockdown profile), wires the reader-button toggle, the play-video click handler, and tracks the `video-playback-mode` GSetting so flipping it from Preferences hides/shows the button live. Public API: `set_article(ArticleRenderContext)` (resets state, refreshes button visibility, re-renders), `set_auto_reader(bool)` (called async by the window after `fetch_feed_settings` resolves; flips reader button on which kicks off readability extraction), `clear()`, `idle_for_background()` (Phase 17 hide path: `article_renderer.idle()` then `clear()`), `refresh_render()` (theme/dark-mode handlers), `toggle_reader()` (Ctrl+Shift+R), `play_video()` (button + future shortcut), `current_article_url()` (read-only access for window-side copy/open helpers), `reader_active()`. Private: `render_article_body()` (the macro substitution + theme selection + `article_renderer.render_themed(theme, subs, base_uri)` call + reader-extraction kick-off), `present_video_dialog(&VideoSource)` (Phase 20c: a plain modal `gtk::Window`, was `adw::Dialog`, housing a fresh JS-enabled `WebKitWebView` on the *default* WebContext: different from the article renderer's per-renderer context: `try_close()` on close so audio stops cleanly). File-scope helpers: `VideoPlaybackMode` enum, `current_video_playback_mode()` settings reader, and `embed_url_for_iframe()` HTML-attribute escaper (with three unit tests). NNW counterpart: `Mac/MainWindow/Detail/DetailViewController.swift`.
* `article_renderer_widget.rs` + `article_renderer_widget.ui` (v2.0.0-pre4): `ViaductArticleRenderer` custom widget extending `gtk::Widget` with a `gtk::BinLayout` (**Phase 20c**; was `adw::Bin`, which unparented its child for us, so the subclass now unparents in `dispose` via `dispose_template()` or GTK warns at finalize). The "encapsulated WebView" GObject promoted out of the free-function module in `article_renderer.rs`. Template root is a `GtkOverlay` with `url_overlay: gtk::Label` as the overlay child; the `WebKitWebView` is constructed in `bootstrap` (not via the template) so it can be built with `WebView::builder().web_context(&ctx).build()` against the per-renderer `WebContext`. `bootstrap(image_cache)` creates a fresh `WebContext`, **v2.6.14** disables WebKit's HTTP / disk cache (`set_cache_model(CacheModel::DocumentViewer)` + builds the WebView with `NetworkSession::new_ephemeral()` so cookies + DOM storage stay in-memory too: the locked-down article view forbids external loads anyway), registers `viaduct-img://` and `viaduct-font://` against the context via the now-context-parametric `article_renderer::install_image_uri_scheme` / `install_font_uri_scheme`, builds the WebView, applies the locked-down `WebKitSettings` profile (`apply_locked_down_settings`), installs the `decide-policy` link interceptor (`install_link_interceptor`), wires the hover URL overlay (`install_hover_url_overlay`), and parents the WebView as the overlay's main child via `imp.overlay.set_child(Some(&web_view))`. Public API: `bootstrap(image_cache)`, `render_themed(theme, substitutions, base_uri)` (delegates to the existing `article_renderer::render_themed` free function with the owned WebView), `idle()` (loads `about:blank` to free the active page state without closing the WebProcess), `web_view()` (read-only escape hatch for future preview / printing paths), `connect_web_process_terminated(f)` (**v3.4.0, NNW `71194c02a`/`e99f23d07`**: forwards WebKitGTK's `web-process-terminated` to the pane, which calls `refresh_render` so a crashed / OOM-killed web process re-renders instead of leaving a blank pane; WebKit respawns the process on the next load). NNW counterpart: the `ArticleRenderer` class plus the `WebViewController` it composes.
* `alert.rs`: **deleted in v3.8.0**: the owned `adw::AlertDialog` replacement (a modal `gtk::Window` with heading/body/extra-child/response buttons, deliberately narrower than the adw original: dismissal just closes) was absorbed into `vir_gtk::widgets::Alert`, which the historical `ui::close_on_escape` path re-exports alongside. Consumers unchanged: `act_delete_clicked_feed` (destructive), `act_rename_clicked_feed` (entry extra child), `act_new_folder` (entry), `act_move_clicked_feed` (dropdown), `act_feed_settings` (two switches).
* `actions.rs`: installs every keyboard `gio::SimpleAction` on the window's `win` action group, plus accelerators on the application. NNW's `GlobalKeyboardShortcuts.plist` keys are primary; the roadmap's friendlier aliases (Down/Up/j/k for nav, m/Enter for status/open) layer on top so both NNW and Feedly muscle memories work. v1.5.2 adds `copy-url` (Ctrl+Shift+C, copies preferred URL with toast confirm), `toggle-reader` (Ctrl+Shift+R, programmatic flip of the reader button), and `close-article` (Escape, pops the inner navigation back to the timeline in collapsed layouts and clears selection in wide layouts). v1.7.0 adds `add-feed` (Ctrl+N, opens the Add Feed dialog). v1.7.1 adds the right-click context-menu actions: `mark-feed-read` / `refresh-feed` / `copy-feed-url` / `delete-feed` (read from `right_clicked_feed`) and `mark-folder-read` (reads from `right_clicked_folder`). `import-opml`, `export-opml`, `preferences`, and the right-click actions register without accelerators (menu / context-menu only). Action bodies live as `act_*` methods on `ViaductWindow`; this file is wiring only.
* `shortcuts.ui`: declarative `gtk::ShortcutsWindow` for the `Ctrl+?` cheat sheet. Sections mirror `actions.rs` groups (Navigation / Status / Open / Application).
* `preferences_dialog.rs`: **Phase 20c: a plain modal `gtk::Window` over `ui::rows`** (was an `AdwPreferencesDialog` sheet). `present(parent)` builds five `rows::group`s. Every GSettings bind is unchanged, since `gtk::Entry`/`Switch`/`SpinButton` expose the same `text`/`active`/`value` properties the adw rows did; the `*_row` helpers now return a `gtk::ListBoxRow` and drive their control internally. Escape-to-close is explicit via `ui::close_on_escape`; `AdwPreferencesPage`'s implicit scrolling is now an explicit `GtkScrolledWindow`. Appearance group: color-scheme `rows::combo_row` (Follow system / Force light / Force dark) + **`article_theme_row` (v1.2.0)**: `rows::combo_row` listing "Follow color scheme" plus all 9 themes (Adwaita + 8 NNW). Schema dash-form ↔ `Theme::id` underscore-form translation handled by `theme_nick_to_index` / `theme_index_to_nick`. Sync group (v1.8.0 + Phase 17): `refresh_on_startup_row` (`rows::switch_row`, `refresh-on-startup` GSetting, fires one refresh ~1500 ms after window shown when on) + `refresh_interval_row` (`rows::combo_row` mapping discrete options Never / 15 min / 30 min / 1 hour / 2 hours / 6 hours / Daily to integer minute values stored in `refresh-interval-minutes`, 0 = disabled) + `run_in_background_row` (Phase 17: `rows::switch_row` bound to `run-in-background`; on flip-to-true a `connect_changed` listener fires `viaduct_core::network::background::request_background_permission` via `crate::spawn_on_runtime` and routes the result back to GTK through a `tokio::sync::oneshot` + `glib::spawn_future_local` pair: on portal denial the GSetting is set back to false (the bind syncs the switch off automatically) and the parent window's `show_toast_public` explains why). Notifications group: `notifications-on-refresh` `rows::switch_row` bound bidirectionally via `gio::Settings::bind`. Video playback group (v1.4.0): `video_playback_row`: `rows::combo_row` (Play in app / Open in default handler / Don't show play button) bound to the `video-playback-mode` GSetting via `Settings::set_string`. Color-scheme, article-theme, video-playback-mode, and refresh-interval writes go through `Settings::set_string` / `set_int`; external flips re-sync via `connect_changed`. When `crate::preferences::settings()` returns None (schema not installed in dev env) the dialog renders an inert "Settings unavailable" row instead of crashing.
* `add_feed_dialog.rs` (v1.7.0; **Phase 20c: plain `gtk::Window`** over `ui::rows`): Modal window with three rows: URL (feed or website: `feed_discovery::discover_feed` handles both), optional name override, optional folder picker (`rows::combo_row` populated from `ViaductWindow::list_folder_names_public`). On submit, the `Add` button fires the discovery → `Account::add_feed` chain on the tokio runtime, ferries the result back to GTK via `tokio::sync::oneshot`. Inline status row underneath shows "Looking up the feed…" / error messages without taking the user out of the dialog. `Ctrl+N` accelerator + Add Feed entry in the primary menu.
* `activity_dialog.rs` (v2.6.24; **Phase 20c: plain `gtk::Window`**, was `AdwDialog`): Activity Log window (640×560), the first `adw::Dialog` → `gtk::Window` conversion. `PreferencesGroup` → `rows::group`, `ActionRow` → `rows::row`, `AdwStatusPage` → a file-local `status_page` composite; Escape-to-close via `ui::close_on_escape`. Reads `parent.activity_log()` (the process-wide `Arc<ActivityLog>` owned by `ViaductWindow`) and renders the newest-first snapshot as `AdwActionRow`s in a `boxed-list` under an `AdwPreferencesGroup`. Each row shows the feed name (or URL fallback), an event subtitle (Updated · 3 new / Not modified (304) / HTTP 503 / Network error · … / Parse error · … / Database error · … / Skipped · disallowed host / Skipped · still fresh per Cache-Control / Skipped · refreshed within the last 9 minutes), and a `gtk::Label` suffix with a `format_when` relative-time stamp (`Just now` < 60 s, `N min ago` / `Nh ago` within the day, absolute `%b %-d, %H:%M` older). `gtk::Stack` flips between the populated list and an `AdwStatusPage` empty state. Header has a Clear button that calls `ActivityLog::clear()` and re-runs `populate`. NNW counterpart: the "Activity Log" window in `Mac/Activity/`.
* `welcome_dialog.rs` (v2.6.23; **Phase 20c: plain `gtk::Window`** over `ui::rows`): first-launch window shown when both startup OPML is empty AND the new `welcome-shown` GSetting is false. Intro paragraph + two pill action buttons ("Add a feed…" → opens `add_feed_dialog::present`; "Import OPML…" → calls `act_import_opml`) + a 5-row `boxed-list` of curated suggested feeds (Daring Fireball / NPR News / xkcd / Hacker News / Ars Technica). Each suggested-feed row's `+` button calls `Account::add_feed` via the standard `tokio::sync::oneshot` + `crate::spawn_on_runtime` + `glib::spawn_future_local` bridge, then `show_toast_public` + `reload_sidebar_after_opml_change` + `refresh_specific_feeds_public`. `dialog.connect_closed` calls `mark_welcome_shown()` so any dismissal path (button, escape, modal-blocker click) ends the prompt. dconf-editor flip-back to false is the supported "show me again" hatch. Public surface: `present(&ViaductWindow)` + `should_present()`. Trigger lives in `ViaductWindow::wire_models()` OPML-load callback.
* `smart_feed_dialog.rs` (v2.7.0; **Phase 20c: plain `gtk::Window`**): **New Smart Feed dialog**: a name entry plus a dynamic list of `RuleRow`s (each a field dropdown over the 8 `Condition` types + a value stack that swaps between text entry / feed dropdown / read-or-starred dropdown / day spinner), with Add-Condition + per-row remove. On Save it validates (non-empty name + at least one condition), builds a `SmartFeed` (id `sf-{nanos:032x}`), persists via `account.add_smart_feed` over the `tokio::sync::oneshot` + `crate::spawn_on_runtime` + `glib::spawn_future_local` bridge, then `show_toast_public` + `reload_custom_smart_feeds`. `present(&ViaductWindow)` is the entry point (primary menu). Backed by `viaduct_core::smart_feeds`.
* `rows`: **a re-export since v3.8.0**: the owned plain-GTK rows module that replaced the adw rows (`ActionRow` / `ComboRow` / `SwitchRow` / `EntryRow` / `SpinRow` / `PreferencesGroup`) was absorbed into the vir-gtk widget kit; `ui::rows` re-exports `vir_gtk::widgets` so every call site keeps resolving. The builders still return the row *and* its control, and the class names are still adwaita's (`boxed-list`, `heading`, `caption`, `dim-label`) so the owned stylesheet defines them without touching call sites.
* `avatar.rs` (Phase 20c): the **`adw::Avatar` replacement** (spec.md §12.5), net-new. A `gtk::Widget` subclass over a `gtk::Stack` of two pages: a Cairo `DrawingArea` painting the colour circle + initials, and a `gtk::Picture` for the favicon (a Picture rather than Cairo so no `gdk::Texture` download). Colour is `network::color_for` (NNW `ColorHash`); initials draw black or white by background luminance (a raw hash can land anywhere, so white isn't safe to assume). Text via Cairo's toy font API: no `pangocairo` dep. `new(size)`, `set_text(&str)` (initials + hashed colour, clears any favicon), `set_custom_image(Option<&gtk::gdk::Texture>)`. Consumed by the sidebar row factory (`sidebar.rs`).
* `status_page.rs` (Phase 20c): the **`adw::StatusPage` replacement** (spec.md §12.5), net-new. A `gtk::Widget` subclass (centred icon over title over dim description) with runtime setters (`set_icon_name` / `set_title` / `set_description`), because `timeline_view::set_empty_state` swaps the copy live (no-feed vs no-results). Used as the empty-state page in `timeline_view.ui` + `article_pane_view.ui`. (The `activity_dialog` empty state uses a static file-local composite instead, since it never changes.)
* `window_title.rs` (Phase 20c): the **`adw::WindowTitle` replacement** (spec.md §12.5), net-new. A `gtk::Widget` subclass: a centred ellipsizing title over an optional dim subtitle, so the article header bar's `title-widget` slot and the `article_pane_view` `set_title` / `set_subtitle` call sites port unchanged.
* `reader_view.rs`: local Reader View extractor. `extract(url, existing_html)` runs the `readability` crate inside `tokio::task::spawn_blocking`. NNW deviation: NNW calls hosted Mercury (`extract.feedbin.com/parser`); we don't depend on an external service. Input HTML capped at 5 MB (`INPUT_SIZE_CAP`) before extraction to keep readability's DOM allocations under the peak budget. Returns `Result<String, ReaderError>`; the extracted HTML rides the same `article::render_html` pipeline as the raw body.
* `sidebar_view.rs` + `sidebar_view.ui` (v2.0.0-pre3): `ViaductSidebarView` custom widget extending `gtk::Widget` with a `gtk::BinLayout` (**Phase 20c**; was `adw::Bin`, which unparented its child for us, so the subclass now unparents in `dispose` via `dispose_template()` or GTK warns at finalize). Owns the entire sidebar pane: `mark_all_read_btn`, `sync_btn` (with `sync_btn_stack` + `sync_btn_spinner` for refresh-in-progress feedback), `search_btn`, `menu_btn`, the file-scope `primary_menu` GMenu (Add Feed / Import OPML / Export OPML / Preferences / Keyboard Shortcuts), the `sidebar_list_view` and its scrolled wrapper, the `bottom_action_bar`, plus the OnceCell `delegate` (`Rc<RefCell<SidebarTreeControllerDelegate>>`), `controller` (`Rc<TreeController>`), `data_source` (`Rc<SidebarDataSource>`), `selection`, `feed_names` resolver, `feed_popover`, `folder_popover`, and the `right_clicked_feed/folder` cells the right-click context-menu actions read. `bootstrap(account, image_cache)` constructs the tree via `SidebarTreeControllerDelegate::new` → `TreeController::new_with_generic_root` → `SidebarDataSource::new`, calls `setup_sidebar_list_view`, builds the two right-click popover menus from `gio::Menu`s referencing `win.mark-feed-read` / `win.refresh-feed` / `win.copy-feed-url` / `win.delete-feed` / `win.mark-folder-read`, parents them to the list view, and attaches a `gtk::GestureClick` (BUTTON_SECONDARY) that does the `pick_sidebar_item_at` parent-walk to recover the clicked `SidebarItem` and stashes it in the right-clicked cells before showing the popover. Public API: `list_view()` / `selection()` / `search_btn()` / `mark_all_read_btn()` / `sync_btn()` / `primary_menu()` / `feed_names()` / `controller()` / `delegate()` / `data_source()` (read-only access for the window's wire_models, action bodies, OPML save flow), `take_right_clicked_feed/folder()` (read-and-clear so a stale value can't bleed into a later activation), `apply_opml(OpmlFile)` (consumes the file: `rebuild_feed_names_from(&opml)` → `delegate.set_opml_file(opml)` → `controller.rebuild()` → `data_source.refresh_root()`), `refresh_unread_counts(account)` (the 80-line tree walk applying per-feed counts + Today/All-Unread/Starred totals + folder/group sums), `set_refresh_in_progress(on)` (flips the sync button's stack between `icon` and `spinner`), `unparent_popovers()` (close-request cleanup), `list_folder_names()` (Add Feed dropdown). File-private `display_name_for_feed` + `pick_sidebar_item_at` helpers. NNW counterpart: `Mac/MainWindow/Sidebar/SidebarViewController.swift`.
* `sidebar.rs`: `SidebarDataSource`, `SidebarTreeControllerDelegate`, `setup_sidebar_list_view`. Row factory uses a `gtk::Stack` with two pages ("icon" = `gtk::Image`, "avatar" = **`ui::avatar::Avatar`**, the Phase 20c `adw::Avatar` replacement: a Cairo colour-circle + initials with a `gtk::Picture` favicon page); folders/smart-groups show a symbolic icon, feeds show the avatar. Smart Feeds pinned at the top (Today / All Unread / Starred). `spawn_favicon_fetch` async-loads favicons via `FeedSettings.favicon_url`/`icon_url` → `ImageCache` → `GdkTexture` → `set_custom_image`, with a stale-row guard comparing avatar text to the expected feed name. Unread badges drive off `notify::unread-count`: `connect_bind` subscribes (id stashed via unsafe `set_data("viaduct-unread-handler")`) and `connect_unbind` disconnects. `apply_unread_badge(label, count)` shows the count when `> 0` and hides otherwise. **v1.2.0 polish**: avatars 24 px (was 20), inter-element spacing 10 px, vertical row padding 2 px. The "Smart Feeds" group row gets a `viaduct-sidebar-heading` CSS class so its label renders as an uppercase letter-spaced section heading. Unread badges carry a `viaduct-unread-badge` class (pill-shaped, currentColor 10 % background, switches to translucent `accent_fg_color` on the selected row). Static CSS lives in `apply_sidebar_styling` in `main.rs`.
* `tree.rs`: `TreeController` and `TreeNode` primitives, port of NNW `RSTree`. `TreeNode` is a `glib::Object` subclass so it can live in `gio::ListModel`. `unread_count` is a `glib::Properties`-derived `u32`: setting it via `set_unread_count` fires `notify::unread-count`, which the sidebar row factory subscribes to for live badge updates without re-binding the tree. **v2.0.0-pre5**: `TreeNode::set_child_nodes` connects `notify::unread-count` on each new child and calls `recompute_aggregate_unread` whenever any child changes (storing handler IDs in `child_unread_handlers` for clean disconnection on rebuild). Parents auto-derive `unread_count = sum(children.unread_count)` and the cascade propagates up through their own emitted notify. Callers should only set `unread_count` directly on **leaf** nodes: `SidebarView::refresh_unread_counts` shrank from ~80 to ~50 lines as a result.
* `batch.rs`: `BatchUpdate` analog to suppress UI notification storms.
* ~~`coalescing_queue.rs` / `fetch_queue.rs`~~ **deleted in v3.9.0** (final audit): dead since the v1.5.0 split, zero consumers, and `fetch_queue` panicked if it had ever been used (GTK-thread assert then bare `tokio::spawn`). The real mechanisms are the `selection_fetch_generation` counter (cancel-stale-fetch) in `window.rs` and `BatchUpdate` in `timeline.rs`.
* `timeline_view.rs` + `timeline_view.ui` (v2.0.0-pre2): `ViaductTimelineView` custom widget extending `gtk::Widget` with a `gtk::BinLayout` (**Phase 20c**; was `adw::Bin`, which unparented its child for us, so the subclass now unparents in `dispose` via `dispose_template()` or GTK warns at finalize). Owns `search_bar`, `search_entry`, `scope_toggle`, `timeline_stack` (content / empty pages), `timeline_list_view`, `timeline_empty_status`, plus the OnceCell `store` (`gio::ListStore<ArticleNode>`) and `selection` (`gtk::SingleSelection`) populated during bootstrap, the `selected_feed_id: RefCell<Option<String>>` that scopes "this feed" searches, and the `search_timeout: RefCell<Option<glib::SourceId>>` cancel-stale handle. `bootstrap(account, image_cache, feed_names, search_btn)` builds the row factory via `crate::ui::timeline::setup_timeline_list_view`, hooks `connect_items_changed` so the timeline stack auto-flips between content and empty pages on every splice, then wires the search pipeline: bidirectional `search_btn` ↔ `search_bar` bind, scope-toggle re-trigger via `emit_by_name("search-changed")`, 150 ms debounce on `search_changed` → `account.search_articles_with_snippets(fts_query, feed_filter)` → `populate_with_snippets` + `refresh_statuses`, guarded by the `search_generation` counter (every search, the empty-query restore, closing the search, and a sidebar selection bump it; stale results are dropped instead of overwriting fresher content, the `selection_fetch_generation` pattern). Public API: `list_view()` / `store()` / `selection()` (read-only widget + model access for the window's selection-changed handlers and gesture controllers), `selected_feed_id()` / `set_selected_feed_id()` (driven by the sidebar handler), `current_article_node()`, `populate(Vec<Article>)` and `populate_with_snippets(Vec<(Article, String)>)` (atomic splices that fire one `items_changed`), `clear()` (used by Phase 17 hide-for-background and search-clear), `refresh_statuses(account)` (bulk status fetch + node update), `search_active()` and `focus_search_entry()` (Ctrl+F binding). File-private `escape_fts5` helper plus its unit test. NNW counterpart: `Mac/MainWindow/Timeline/TimelineViewController.swift`.
* `timeline.rs`: `ArticleNode` (glib wrapper around `Article`, plus optional `snippet` for search rows and `read`/`starred` exposed as **glib derived properties** so notify-signals drive in-place title restyling without waiting for a row recycle) + `setup_timeline_list_view(list_view, store, FeedNameMap, Arc<ImageCache>)` (the `ImageCache` parameter was added in v1.3.0 so the row factory can drive video-thumbnail fetches). `FeedNameMap` (= `Rc<RefCell<HashMap<feed_id, display_name>>>`) is the resolver passed in by the window; the bind closure reads through it on each row, falling back to the raw `feed_id` when the OPML hasn't loaded yet. `GtkListView` + `GtkSignalListItemFactory` with **strict widget recycling**. Rendering 10,000 articles must cost the same RAM as rendering 10. **v1.3.0 row layout**: each row is `row_hbox` containing: in order: `thumb_picture` (80×45 `gtk::Picture`, `ContentFit::Cover`, `viaduct-timeline-thumb` CSS class for rounded corners, hidden by default and shown only after a successful `detect_video` + thumbnail decode), `content_vbox` (hexpand=true: title + media indicator → feed-name → 2-line preview), and a separate top-aligned `date_label` (right column, 80 px hard `set_size_request` floor, right-aligned with `xalign=1.0`). `spawn_video_thumbnail_fetch(article, picture, cache)` is the bind-time helper that runs `detect_video`, hops to tokio for `ImageCache::video_thumbnail`, then back to the GTK thread to decode bytes → `GdkTexture` and assign via `set_paintable`. Stale-row guard: the picture's `widget_name` is set to the article's `article_id`; the async callback drops its result if the row recycled to a new article meanwhile. **v2.6.4**: decoded textures with `width() < 200` are dropped before `set_visible(true)`, so YouTube's 120×90 "no thumbnail" placeholder (returned for invalid / removed video IDs that we mis-extracted from article body text) doesn't reserve an 80×45 column on rows that have no real video thumb. Picture's paintable is explicitly cleared (`set_paintable(Paintable::NONE)`) every bind so a recycled row doesn't briefly show the previous article's thumb. All three labels carry `set_max_width_chars` caps (32 / 32 / 48) so the row's natural width stays bounded: without this, smart-feed views with long aggregated titles would inflate the timeline pane through the `GtkPaned` sidebar sizing. Title gets `EllipsizeMode::End`; preview wraps + ellipsizes. **Date formatter** is `format_relative_date`: `Just now` < 1 min, `5h ago` within the day, `Yesterday`, weekday name within the past week, `Mar 19` within the year, `Mar 19, 2025` older. **Preview cleaner** is `strip_html_for_preview`: drops tags, decodes common HTML entities via `decode_common_entities`, collapses whitespace. **v2.8.3 (NNW `d44b3b921`, #5339)**: it tracks `in_quote` / `quote_char` while inside a tag, so a `>` in a quoted attribute (`<source media="(width >= 700px)">`, ubiquitous in responsive-image markup) no longer ends the tag early and leaks the remaining attributes into the preview. `decode_common_entities` gained `&infin;` / `&zwj;` / `&zwnj;` (NNW `3a948b755`): the parser decodes entities for us now, but a CDATA body carries its own through literally, so preview text can still arrive holding them. Falls back to `content_html` when summary and content_text are both empty. **Read/unread visual**: `apply_read_styling` toggles `heading`/`dim-label` on the title; `apply_row_read_styling` adds `viaduct-row-read` (opacity 0.55) to feed-name + preview + date so the entire row dims when read. `connect_bind` connects a `notify::read` handler that re-runs both stylings; the handler-id is stashed via `unsafe item.set_data` and disconnected in `connect_unbind` so recycled rows don't accumulate handlers. Preview prefers `node.snippet()` (FTS5 excerpt) over `article.summary`/`content_text`. Returns `SingleSelection` so the window can drive article rendering and keyboard navigation from it.
* `article_renderer.rs`: reading pane (Phase 6 + v1.2.0 polish). Single neutered `WebKitWebView` instance drives all article rendering.
  - **Lockdown profile** via `apply_locked_down_settings`: JS / WebGL / WebRTC / plugins / DevTools / LocalStorage / IndexedDB / app cache / fullscreen / window-open / media-autoplay / back-forward gestures all OFF; `media_playback_requires_user_gesture(true)`.
  - **`install_link_interceptor`**: `decide-policy` cancels every `LinkClicked` / `FormSubmitted` / `NewWindowAction` and routes the URL to `gio::AppInfo::launch_default_for_uri` (xdg-open); **v3.4.0 (NNW `0eacfe05c`)** only http/https/mailto URIs are handed over (`is_openable_url`; `file://` and custom schemes are silently dropped). `Other` / `Reload` / `BackForward` allowed through for `load_html`.
  - **`install_hover_url_overlay`**: `mouse-target-changed` updates a `gtk::Label` overlay child (`osd` + `caption` classes) so hovered link URLs preview in the bottom-left.
  - **`install_image_uri_scheme`**: registers `viaduct-img://` on the default `WebContext`. Handler clones the URISchemeRequest, hops to tokio for `ImageCache::image()`, then back to GTK to call `request.finish()` with a `gio::MemoryInputStream`. Article HTML runs through `sanitize_and_rewrite_image_srcs` first: `ammonia::Builder` with `viaduct-img` allowlisted + an `attribute_filter` that rewrites every `img@src` http(s) URL to `viaduct-img://i/<percent-encoded-original>`. Inlined `percent_encode`/`percent_decode` helpers (no `percent-encoding` crate dep).
  - **`install_font_uri_scheme` (v1.2.0)**: registers `viaduct-font://` for bundled fonts. `BUNDLED_FONTS` const array carries `include_bytes!` slices for Atkinson Hyperlegible Next (Regular/Bold/Italic/BoldItalic). `font_face_css()` returns four `@font-face` declarations referencing `viaduct-font://atkinson/{regular,bold,italic,bolditalic}` and is prepended to every theme stylesheet so the Hyperlegible theme renders correctly even on systems that don't ship the font.
  - **Themes (v1.2.0)**: `THEMES` const array carries 9 entries: `Adwaita` (the v1.2.0 GNOME-native default with `prefers-color-scheme` baked in, `accent_hex: None` so GNOME's system accent surfaces unchanged) plus the 8 NNW-ported bundles (Sepia, Appanoose, Biblioteca, Hyperlegible, NewsFax, Promenade, Tiqoe Dark, Verdana Revival). Each `Theme` struct carries `template`, `stylesheet`, `accent_hex: Option<&'static str>` (None means "no override"), and `dark_overlay: Option<&'static str>` (per-theme hand-tuned `prefers-color-scheme: dark` CSS for the 7 light NNW themes). `select_for_dark_mode` pairs Sepia ↔ Tiqoe Dark for the "auto" GSetting. `theme_by_id` falls back to Adwaita on unknown id.
  - ~~`apply_app_accent(Option<&str>)`~~ **removed in Phase 20d**: the article-theme accent no longer propagates into the GTK chrome (it fought the owned Kanagawa sheet); the chrome is Kanagawa-consistent and the article pane keeps its per-theme accent via `render_themed`.
  - **Macro engine**: `render_with_macros` is a linear-scan port of NNW's `RSCore.MacroProcessor.processMacros()`: `[[key]]` delimiters, unknown keys preserved as literal `[[key]]`. `ArticleSubstitutions` mirrors NNW's `articleSubstitutions()` exactly so bundled themes work without modification.
  - **Body-fragment extraction (v3.4.0, NNW `85e527b0a`, #3008)**: `extract_body_fragment` runs in `render_themed` before sanitize: a feed that embeds a whole HTML document as item content contributes only its `<body>` inner HTML (or, with `<html>`/`<!doctype` but no `<body>` tag, the document minus its wrapper). `find_tag` carries NNW's `rangeOfTag` boundary check so `<head` never matches `<header>`; upstream's `ExtractBodyFragmentTests` are ported 1:1.
  - **Page wrapper** (`data/themes/page.html`, NNW-shape) carries the strict CSP meta tag: `default-src 'none'; img-src viaduct-img: data:; font-src viaduct-font:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`: so the WebProcess gets ZERO direct internet access.
  - **Style cascade in `render_themed`** (v1.2.0): `font_face_css()` → theme's stylesheet → optional `dark_overlay` → `VIADUCT_PANE_OVERRIDE_CSS`. The override re-enables `html, body { overflow: auto !important }` so WebKit can scroll itself (NNW themes set `overflow: hidden` assuming a parent NSScrollView; we removed our equivalent GtkScrolledWindow in v1.1.0-pre1.6) plus styles a subtle WebKit scrollbar (8 px, gray thumb, transparent track). **v3.7.5 (NNW `808403b00`)**: the sheet also sets `html { scrollbar-gutter: stable; }` so the article's leading edge stops shifting when the scrollbar appears/disappears between a long article and a short one; the `overflow: auto !important` invariant is pinned by `pane_override_css_reserves_the_scrollbar_gutter` (a `\`-continuation strips source indentation, so the pinned bytes carry none).
  - Two-pass substitution: inner = theme template + article subs; outer = page wrapper + (style, baseURL, title, inner). Final HTML rides `WebView::load_html(html, base_uri)`.

---

## 4. NetNewsWire Porting Philosophy

viaduct is a **translation**, not a reimagining. This is the most important section of this file.

### The Rule

Port. Don't invent.

When implementing anything: a parser, a queue, a refresher, a cache eviction policy, an error-handling branch: find the corresponding code in `.netnewswire/` and translate it to Rust. Match the structure. Match the names (adapted to Rust conventions). Match the edge cases, including the ones that look weird. NetNewsWire has been shipped and maintained since 2002: the weird-looking branches are almost always there because someone's feed broke without them.

**Do not:**
* Invent your own architecture because the Swift approach "isn't idiomatic Rust."
* Substitute a crate with different semantics because it's more popular.
* Skip porting a branch because you can't immediately think of when it fires.
* "Improve" anything on the first pass. Make it work *the NNW way*, then we discuss.
* Build a feature from scratch when NNW already has it. If you can't find it, ask: it's probably there and you missed it.

### Workflow

1. Identify the NetNewsWire file(s) that implement the feature. Read them.
2. Translate to Rust, preserving structure and behavior.
3. Adapt only where Swift/Apple primitives have no direct analog (see §4, "Unless It Has To").
4. Verify behavior matches. Then we ship.

Ambiguous user request → go read `.netnewswire/`. That is the default plan.

### What NOT to Port

**Only `.netnewswire/Modules/` and `.netnewswire/Shared/` matter for logic porting.** The rest of the NNW tree is platform-specific UI we're replacing with GTK: ignore it entirely:

* `.netnewswire/iOS/`, `.netnewswire/Mac/`, `.netnewswire/Widget/`: AppKit / UIKit views, view controllers, storyboards. We are building a native GTK4 UI from scratch. Don't port these.
* `.netnewswire/Intents/`, `.netnewswire/AppleScript/`: Siri Shortcuts and AppleScript bindings. No Linux analog; skip.
* `.netnewswire/AppStore/`, `.netnewswire/Appcasts/`: distribution plumbing for Apple platforms. Irrelevant; we ship Flatpak.
* `.netnewswire/buildscripts/`, `.netnewswire/xcconfig/`, `.netnewswire/NetNewsWire.xcodeproj/`: Xcode build system. Irrelevant.

**viaduct supports local accounts and Inoreader.** We are not porting other remote-account or sync code. This is a hard scope boundary, not a "we'll get to it later."

Explicitly skip the following directories/modules when porting:

* `.netnewswire/Modules/CloudKitSync/`: iCloud sync. Skip entirely.
* `.netnewswire/Modules/NewsBlur/`: NewsBlur API client. Skip.
* `.netnewswire/Modules/SyncDatabase/`: exists to support remote sync. Ported for Inoreader as `database/sync.rs` (the syncStatus queue).
* `.netnewswire/Modules/Secrets/`: holds credentials for remote services. Ported for Inoreader as `network/credentials.rs` (Secret Service via `oo7`).
* Anything inside `Modules/Account/` related to `FeedbinAccountDelegate`, `FeedlyAccountDelegate`, `FreshRSSAccountDelegate`, `NewsBlurAccountDelegate`, `BazQuxAccountDelegate`, `TheOldReaderAccountDelegate`. Port only `LocalAccountDelegate`, `InoreaderAccountDelegate`, and the shared account scaffolding they need.

When porting a file that mixes local-account/Inoreader logic with other remote-sync logic, take the local and Inoreader branches and drop the rest. Do not leave stubs, `todo!()` placeholders, or "future sync" interfaces: cut the other code out cleanly. If a generic abstraction exists solely to accommodate unsupported remote accounts, collapse it to the local and Inoreader shapes.

If you're unsure whether something is local-only/Inoreader or other remote-sync, ask. Don't port "just in case."

### Where to map

| Concept | NNW | viaduct |
|---|---|---|
| Parsing | `Modules/RSParser` | `src/parser/` |
| Dates | `RSDateParser` | `src/parser/date.rs` (`chrono`) |
| Articles store | `ArticlesDatabase` | `src/database/articles.rs` (`rusqlite`) |
| Settings store | `FeedMetadataFile` + per-feed metadata | `src/database/settings.rs` |
| Feed hierarchy | `OPMLFile` | `src/database/opml.rs` |
| Single-writer serialization | `DatabaseQueue` | `src/database/worker.rs` (tokio mpsc) |
| Coalescing UI updates | `CoalescingQueue`, `BatchUpdate` | tokio channels + debouncing |
| Refresh orchestration | `LocalAccountRefresher` | `src/network/fetcher.rs` |
| Download coalescing | `DownloadSession` | `src/network/fetcher.rs` |

### The "Unless It Has To" Rule

Deviate **only** when Swift/Apple primitives have no direct analog. Approved deviations:

* **Concurrency:** GCD / `@MainActor` → `tokio` multi-threaded runtime + `mpsc` for work, `glib::MainContext::channel` for hopping back to the GTK thread.
* **UI:** AppKit / UIKit view recycling → GTK4 `gio::ListModel` + `GtkListView` + `GtkSignalListItemFactory`.
* **Reader View:** NNW calls a remote Mercury service. We must run extraction locally (Phase 10), RAM-gated.
* **FTS:** NNW uses FTS4. We use FTS5.

That's the full list. If you think you need another deviation, stop and ask.

---

## 5. Toolkit: plain GTK4 (post-libadwaita, v3.0.0)

Target stack: **GTK4 ≥ 4.16**, WebKitGTK 6.0, Rust 2024 edition. Runs on Wayland under Hyprland or GNOME. **libadwaita was dropped in v3.0.0** (Phase 20, spec.md §12); the design layer is viaduct's own.

* GTK4 ≥ 4.16 is required (the owned `:root` CSS custom properties in the article-theme accent bridge and the application stylesheet need it). No polyfills, no conditional compilation for older GTK.
* **No libadwaita.** The widgets it provided are now owned: `gtk::ApplicationWindow` + nested `GtkPaned` shell, `ui::rows` (rows/groups), `ui::alert` (`AlertDialog`), `ui::avatar` (`Avatar`), `ui::status_page` (`StatusPage`), `ui::window_title` (`WindowTitle`), plain `GtkHeaderBar`s, and a `GtkOverlay`+`GtkRevealer` toast. Dark/light is `viaduct::theme` over `org.freedesktop.portal.Settings`, not `AdwStyleManager`. Do not re-introduce an `adw::` type; extend the owned module instead.
* UI is declarative `.ui` GTK Builder XML plus native construction. The owned application stylesheet (Phase 20d) **shipped in v3.0.0**; since the vir-gtk 1.1.0 adoption (2026-09-06) the base sheet is shared: `theme.rs::apply` installs vir-gtk's `base_css` plus the Kanagawa Dragon (dark) / Lotus (light) palette's `:root --c-*` custom-properties block at the crate tier (USER + 1, above any system `gtk.css`), and Viaduct's own `APP_SHEET` (overrides + owned classes) at USER + 2, both re-applied on dark flips. The tiers define the class names the `.ui`/`rows` rely on (`heading`, `dim-label`, `card`, `boxed-list`, `title-2`, `suggested-action`, `destructive-action`, `toast`).

---

## 6. Data, Storage, and Thread Model (invariants)

* **Storage root:** `$XDG_DATA_HOME/viaduct/` holds `local.opml`, `articles.sqlite`, `feed-settings.sqlite`, `sync.sqlite` (the Inoreader syncStatus queue), and `smart-feeds.json`. `$XDG_CACHE_HOME/viaduct/` holds `favicons/`, `images/`, and `video-thumbs/`.
* **OPML is the feed-hierarchy source of truth.** Not SQL. Do not add a `feeds` table with folder FK columns.
* **WAL mode** on the SQLite stores (articles, feed settings, sync), always. FTS5 on `articles`.
* **Single writer task.** All SQLite writes funnel through `src/database/worker.rs`. The GTK thread only ever sends commands or reads from in-memory models.
* **UI delivery:** background tasks emit `ArticleChanges { new, updated, deleted }` batches; these cross into the GTK main loop via `glib::MainContext::channel`. Bulk operations coalesce through a `BatchUpdate` primitive to avoid notification storms.
* **Article DB ID = `md5("{feed_id} {unique_id}")`.** Ported from NNW `Article.calculatedArticleID(feedID:uniqueID:)`. The `unique_id` is whatever the feed's `<guid>` / Atom `<id>` / JSON Feed `id` gave us, and the parser falls back to MD5 of a deterministic concatenation when that's missing. Under no circumstances use `DefaultHasher` for synthetic IDs: it's not stable across builds and will orphan status rows on every restart.
* **`parsed_to_article` truncates dates to whole seconds** before inserting, matching the integer column type. Don't remove this: without it, every refresh will flag every article as "updated" because the in-memory `DateTime<Utc>` has nanosecond precision that disagrees with the round-tripped seconds value.
* **`delete_settings_for_feeds_not_in(Vec::new())` must be a no-op.** NNW `guard !feedURLs.isEmpty else { return }`. We used to `DELETE FROM feed_settings` on empty input, which nuked the entire settings DB whenever startup OPML was empty. Regression-tested; don't "simplify" the early return away.
* **Status rows outlive articles.** The `articles_ad_lookup` trigger cascades `authorsLookup` deletes but `statuses` deletes are intentionally left out: if a feed re-adds an article after a retention sweep, NNW expects the old read/starred state to come back with it.

### gtk-rs Gotchas (Swift→Rust Pitfalls)

Swift's memory model is forgiving in ways Rust's isn't. Specifically, porting Swift code that freely captures `self` in closures will fight you here.

* **`GObject` is `!Send`.** GTK widgets cannot cross threads. Do not hold a `GtkWidget` inside a struct that will be passed to `tokio::spawn`. Move *data* across the boundary, not widgets. The pattern: background task sends `ArticleChanges` → GTK-thread handler receives it via `glib::MainContext::channel` → handler updates widgets on the main thread.
* **Use `glib::clone!` with weak refs.** A signal handler that captures `self` strongly creates a reference cycle (widget → handler closure → widget) that GTK will not clean up. Always prefer `glib::clone!(#[weak] self_ => async move { ... })` or `#[weak_allow_none]`. Strong captures (`#[strong]`) are acceptable only when you explicitly want the closure to extend the widget's lifetime and you've thought about it.
* **Tokio runtime lives outside the GTK loop.** Spawn background work with `tokio::spawn` against the runtime built in `main.rs`; spawn UI-touching work with `glib::spawn_future_local`. Never `.await` on a tokio future from a GTK signal handler: route through a channel instead.
* **Tokio I/O Requires a Reactor:** If you call Tokio network/filesystem APIs (`reqwest`, `tokio::fs`) from inside a `glib::spawn_future_local` block, they will panic with "there is no reactor running". GTK's async executor is not backed by Tokio. Always use `crate::spawn_on_runtime` to execute I/O work, then hand the result back to the GTK thread.
* **`glib::MainContext::channel` is one-way.** It delivers from a worker to the GTK loop. For GTK → worker, use the `mpsc::Sender` held by `src/database/worker.rs` (or equivalent). Don't try to make one channel work both directions.
* **Swift's `weak self` ≠ Rust's `Weak<T>`.** When porting a Swift closure that uses `[weak self]`, translate to `glib::clone!(#[weak] ...)` for GObject-rooted captures, or `Weak<RefCell<T>>` / `Arc::downgrade` for plain Rust types. Don't paper over it with `Arc` and hope.

---

## 7. Agent Operational Constraints

Non-negotiable unless the user overrides in conversation.

1. **Memory budget is supreme.** Idle: **400–500 MB** band after full sync + image cache warm; realistic peak: **< 600 MB** (spec §10; §11 records why the original 100–300 MB / 500 MB target was unreachable). Any feature proposal that plausibly busts this is rejected on sight (this includes embedded WebKit, in-process image decoding of uncapped size, eager full-text extraction, etc.). Every major phase ends with a `heaptrack`/`massif` checkpoint.
2. **Never block the GTK thread.** All I/O (network, disk, SQLite writes, XML parsing, HTML sanitization) runs in tokio tasks. The main thread renders and reads: nothing else.
3. **Local + Inoreader + Miniflux accounts only.** Through v1.0 this rule was local-OPML-only with no scaffolding of any remote interface. Post-1.0, Inoreader is the first supported remote (per §4), wired into `Account::new`. **v4.5.0 adds self-hosted Miniflux** (NNW PR #5405 port; its delegate rides the same `Account::new` sniff, and its feeds are server-fetched, so the per-feed HTTP refresher skips them (see `Account::is_miniflux_account`) for the identity-collision reason). Everything else stays rejected outright: Feedbin, FreshRSS, CloudKit, NewsBlur, Feedly, BazQux, TheOldReader. Do not scaffold interfaces for any of those "in case."
4. **Neutered WebKit Instance** (shipped v1.1.0). Exactly ONE `WebKitWebView` instance lives in the article pane. JS / WebGL / WebRTC / plugins / DevTools / LocalStorage / IndexedDB / app cache / fullscreen are all OFF. Strict CSP (`default-src 'none'; img-src viaduct-img: data:; font-src viaduct-font:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`) blocks every external load. The `viaduct-img://` URI scheme routes images through our `ImageCache` so WebKit gets ZERO direct internet access. Link clicks intercepted via `decide-policy` and handed to GIO's default-handler launch (`launch_default_for_uri`). Memory envelope: spec §10/§11 (idle 400–500 MB, realistic peak < 600 MB). Adding additional WebViews (e.g. for popovers, second windows) is forbidden: typography fidelity comes from this single locked-down instance only.
5. **Error types:** public / library-surface errors use `thiserror` variants under `ViaductError`. `anyhow` is tolerated only in binary glue (`main.rs`, scratch bins). Do not add `anyhow::Result` to module APIs.
6. **CI must stay green.** Before reporting a task complete: `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all`.
7. **Push discipline.** Verified work may be committed and pushed without asking (the standing push grant in `~/.zcode/AGENTS.md`); force-pushes still need explicit approval.

---

## 8. Quick Reference

| Thing | Where |
|---|---|
| Current phase status | `roadmap.md` |
| Shipped features | `patchnotes.md` |
| Architecture invariants | `spec.md` §2 |
| Keyboard shortcut table | `spec.md` §5 |
| Success criteria for 1.0 | `spec.md` §10, `roadmap.md` bottom |
| NetNewsWire source | `.netnewswire/` (do not re-clone) |
| Memory profiling target | idle 400–500 MB, peak < 600 MB (spec §10/§11) |

When in doubt: read the NNW source in `.netnewswire/`, then ask before deviating.

## Release flow

Commit and push verified work (the standing push grant in
`~/.zcode/AGENTS.md`; force-pushes still need approval), wait for CI
(§7.6) to go green, then tag: annotated `vX.Y.Z` at the release commit,
message = that release's patchnotes entry verbatim (`--cleanup=verbatim`;
the full tag procedure lives in `~/.zcode/AGENTS.md`). Version carrier:
the workspace `Cargo.toml` (there is no VERSION file); the Flatpak
manifest and metainfo ride the same release commit.
