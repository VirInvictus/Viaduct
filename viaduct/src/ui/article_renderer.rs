// Copyright (c) 2002-2026 Brent Simmons, Ranchero Software
// Copyright (c) 2026 Brandon LaRocque
// Licensed under the MIT License. See LICENSE in the project root for details.

//! Neutered WebKit article renderer (Phase 6).
//!
//! Single `WebKitWebView` instance drives all article rendering. The settings
//! lockdown below is the core of the reader pane's security/memory posture,
//! but not the whole story: the CSP + `viaduct-img://` network sandbox
//! (below), the ammonia body sanitization on every render, and the
//! escaping/validation of every interpolated template field are each
//! load-bearing too (see `safe_article_url` for the URL fields).
//!
//! - JavaScript: off (both runtime and HTML5 inline `<script>` markup).
//! - WebGL / WebRTC / plugins / DevTools: off.
//! - HTML5 LocalStorage / IndexedDB / app cache: off.
//! - Media playback: requires user gesture, no autoplay.
//! - Window-open from JS: off (belt-and-braces, since JS is already off).
//!
//! Themes are NetNewsWire `.nnwtheme` bundles ported byte-for-byte from
//! `.netnewswire/Shared/Resources/`. Each theme is a (`template.html`,
//! `stylesheet.css`) pair embedded at compile time via `include_str!`. The
//! outer page wrapper (`page.html`) inlines the theme CSS into a `<style>`
//! tag so WebKit doesn't need disk access for rendering.
//!
//! ### Network sandbox: `viaduct-img://` + CSP
//!
//! WebKit gets ZERO direct internet access. The page wrapper carries a
//! strict Content-Security-Policy (`default-src 'none'`) that whitelists
//! only inline styles and images from a custom URI scheme — `viaduct-img:`.
//! Every `<img src="https://…">` in incoming feed HTML is rewritten to
//! `viaduct-img://i/<percent-encoded-original>`; the registered scheme
//! handler routes the lookup through our `ImageCache` (memory LRU → disk
//! cache → network). End result: WebKit can render images, but every byte
//! travels through our cache, and no other origin (script, font, frame,
//! analytics beacon) can load anything.
//!
//! NNW deviation: NNW uses native `WKWebView` (macOS/iOS) with a similar
//! lockdown profile in `WebViewController.applyConfiguration` and registers
//! `nnwImageIcon://` for article-icon URLs. We translate the same intent
//! to WebKitGTK 6.0 via `webkit6::Settings` + `WebContext::register_uri_scheme`.

use crate::network::ImageCache;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;
use webkit6::prelude::*;

/// Outer wrapper template — port of `.netnewswire/Mac/MainWindow/Detail/page.html`.
/// Substitutions: `[[title]]`, `[[style]]`, `[[baseURL]]`, `[[body]]`.
const PAGE_HTML: &str = include_str!("../../../data/themes/page.html");

/// CSS appended after every theme stylesheet so the WebKitWebView in the
/// article pane behaves correctly inside the GtkOverlay container that
/// hosts it. Each NNW `.nnwtheme` ships `html { overflow: hidden;
/// ::-webkit-scrollbar { display: none; }` because NNW's `WKWebView` is
/// wrapped in a parent `NSScrollView` that owns scrolling. We removed
/// the equivalent `GtkScrolledWindow` in v1.1.0-pre1.6 (it was
/// silently clipping long articles), so WebKit needs to scroll itself.
/// This override re-enables overflow + restores the scrollbar so long
/// articles are reachable. Last in the cascade, so theme stylesheets
/// can't unset it accidentally.
const VIADUCT_PANE_OVERRIDE_CSS: &str = "\
html, body {\n\
  overflow: auto !important;\n\
  height: auto !important;\n\
}\n\
/* v3.7.5 (NNW `808403b00`): reserve the scrollbar gutter on `html` so\n\
 * the article's leading edge stays put when the scrollbar appears or\n\
 * disappears between a long article and a short one, instead of\n\
 * reflowing every line. On a WebKit build without the property the\n\
 * declaration simply drops out. */\n\
html {\n\
  scrollbar-gutter: stable;\n\
}\n\
/* NNW `8ce9a7251` (#4398): render tabs as four spaces inside pre/code\n\
 * so aligned ASCII art, tables, and code blocks don't force horizontal\n\
 * scrolling at the default tab width of 8. */\n\
pre, code {\n\
  tab-size: 4;\n\
}\n\
/* NNW `22162140b`: `text-autospace: normal` inserts the customary hair\n\
 * space between CJK and Latin characters. Upstream ships it in core.css,\n\
 * which we don't bundle, so the rule rides the pane override. On WebKit\n\
 * builds without the property the declaration drops out. */\n\
.articleTitle, .articleDateline, .articleDatelineTitle, .articleBody {\n\
  text-autospace: normal;\n\
}\n\
/* NNW `bcd8717bd`: no gap for an empty title — untitled articles, and\n\
 * feeds whose content includes the title (reactormag,\n\
 * `content_includes_title`), where the substitution is blanked and the\n\
 * theme's title anchor renders empty. */\n\
.articleTitle:has(a:empty) {\n\
  display: none;\n\
}\n\
/* v2.0.0-pre6: thinner scrollbar driven by `currentColor` so the\n\
 * thumb adopts the page's text color (which respects\n\
 * `prefers-color-scheme` already) — closer to libadwaita's overlay\n\
 * scrollbar feel than the v1.x hard-coded gray. The `width` jumps\n\
 * from 6 px to 10 px on hover so the target stays grabbable. */\n\
::-webkit-scrollbar {\n\
  display: initial !important;\n\
  width: 6px;\n\
  height: 6px;\n\
  transition: width 120ms ease, height 120ms ease;\n\
}\n\
::-webkit-scrollbar:hover {\n\
  width: 10px;\n\
  height: 10px;\n\
}\n\
::-webkit-scrollbar-thumb {\n\
  background-color: color-mix(in srgb, currentColor 30%, transparent);\n\
  border-radius: 999px;\n\
  transition: background-color 120ms ease;\n\
}\n\
::-webkit-scrollbar-thumb:hover {\n\
  background-color: color-mix(in srgb, currentColor 55%, transparent);\n\
}\n\
::-webkit-scrollbar-track {\n\
  background: transparent;\n\
}\n\
/* v2.0.0-pre6: 150 ms article-to-article fade-in. Matches the\n\
 * outer `article_stack` content/empty crossfade so within-content\n\
 * swaps no longer feel like an instant jump-cut. The animation\n\
 * runs on every `WebKitWebView::load_html` since each load is a\n\
 * fresh page render. */\n\
@keyframes viaduct-fade-in {\n\
  from { opacity: 0; }\n\
  to   { opacity: 1; }\n\
}\n\
body {\n\
  animation: viaduct-fade-in 150ms ease-out;\n\
}\n\
/* v2.3.0: user-controlled font scale + line height. The font\n\
 * scale ratio is multiplied against the body's base font-size so\n\
 * theme rules expressed in em/rem scale proportionally. The\n\
 * line-height variable is unitless and used directly — the\n\
 * GSettings default of 1.5 matches most NNW themes' native\n\
 * value, and `inherit` covers descendants automatically. */\n\
body {\n\
  font-size: calc(1em * var(--article-font-scale, 1));\n\
  line-height: var(--article-line-height, 1.5);\n\
}\n\
";

/// One bundled NetNewsWire theme. `template.html` is the inner article
/// shell (header / byline / body / footer); `stylesheet.css` is its CSS.
/// Both embed at compile time so production builds don't need disk access
/// to render an article.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    /// Stable identifier used in GSettings and code. Lowercase, ASCII,
    /// underscores only — matches the `data/themes/<name>/` directory.
    pub id: &'static str,
    /// Display name shown to the user (matches NNW's Info.plist `Name`).
    pub display_name: &'static str,
    /// Inner template — the body that sits inside the page wrapper's
    /// `<body>[[body]]</body>`.
    pub template: &'static str,
    /// CSS to inline into the wrapper's `<style>[[style]]</style>`.
    pub stylesheet: &'static str,
    /// True for themes designed for dark backgrounds. `select_for_dark_mode`
    /// uses this to honor `theme::is_dark()`.
    pub dark: bool,
    /// Hex color (`#rrggbb`) injected into the article page as the
    /// `--accent-color` CSS custom property (`render_themed`), pulled from
    /// each NNW stylesheet's most distinctive accent. `None` (the Adwaita
    /// theme) injects nothing, so the theme's own stylesheet colours apply.
    /// Phase 20d: this drives the WebKit article pane only — the GTK chrome
    /// is Kanagawa via the owned sheet and no longer echoes the article
    /// theme.
    pub accent_hex: Option<&'static str>,
    /// Hand-tuned `@media (prefers-color-scheme: dark)` overlay that
    /// sits AFTER `stylesheet` in the cascade — the original NNW
    /// stylesheet stays byte-perfect, our dark adaptation adds on top.
    /// `None` for themes that handle dark mode internally (Adwaita
    /// has prefers-color-scheme baked in) or are already dark-only
    /// (Tiqoe Dark).
    pub dark_overlay: Option<&'static str>,
}

/// All eight NNW themes ported in v1.1.0. Name and identifier match NNW's
/// `Info.plist` `Name` field; the bundle on disk lives at
/// `data/themes/<id>/`.
pub const THEMES: &[Theme] = &[
    Theme {
        id: "adwaita",
        display_name: "Adwaita",
        template: include_str!("../../../data/themes/adwaita/template.html"),
        stylesheet: include_str!("../../../data/themes/adwaita/stylesheet.css"),
        dark: false,
        accent_hex: None,
        dark_overlay: None, // Adwaita stylesheet has prefers-color-scheme baked in
    },
    Theme {
        id: "sepia",
        display_name: "Sepia",
        template: include_str!("../../../data/themes/sepia/template.html"),
        stylesheet: include_str!("../../../data/themes/sepia/stylesheet.css"),
        dark: false,
        accent_hex: Some("#7a4d1f"),
        dark_overlay: Some(include_str!("../../../data/themes/sepia/dark.css")),
    },
    Theme {
        id: "appanoose",
        display_name: "Appanoose",
        template: include_str!("../../../data/themes/appanoose/template.html"),
        stylesheet: include_str!("../../../data/themes/appanoose/stylesheet.css"),
        dark: false,
        accent_hex: Some("#086aee"),
        dark_overlay: Some(include_str!("../../../data/themes/appanoose/dark.css")),
    },
    Theme {
        id: "biblioteca",
        display_name: "Biblioteca",
        template: include_str!("../../../data/themes/biblioteca/template.html"),
        stylesheet: include_str!("../../../data/themes/biblioteca/stylesheet.css"),
        dark: false,
        accent_hex: Some("#1145a5"),
        dark_overlay: Some(include_str!("../../../data/themes/biblioteca/dark.css")),
    },
    Theme {
        id: "hyperlegible",
        display_name: "Hyperlegible",
        template: include_str!("../../../data/themes/hyperlegible/template.html"),
        stylesheet: include_str!("../../../data/themes/hyperlegible/stylesheet.css"),
        dark: false,
        accent_hex: Some("#086aee"),
        dark_overlay: Some(include_str!("../../../data/themes/hyperlegible/dark.css")),
    },
    Theme {
        id: "newsfax",
        display_name: "NewsFax",
        template: include_str!("../../../data/themes/newsfax/template.html"),
        stylesheet: include_str!("../../../data/themes/newsfax/stylesheet.css"),
        dark: false,
        accent_hex: Some("#3a3a3a"),
        dark_overlay: Some(include_str!("../../../data/themes/newsfax/dark.css")),
    },
    Theme {
        id: "promenade",
        display_name: "Promenade",
        template: include_str!("../../../data/themes/promenade/template.html"),
        stylesheet: include_str!("../../../data/themes/promenade/stylesheet.css"),
        dark: false,
        accent_hex: Some("#086aee"),
        dark_overlay: Some(include_str!("../../../data/themes/promenade/dark.css")),
    },
    Theme {
        id: "tiqoe_dark",
        display_name: "Tiqoe Dark",
        template: include_str!("../../../data/themes/tiqoe_dark/template.html"),
        stylesheet: include_str!("../../../data/themes/tiqoe_dark/stylesheet.css"),
        dark: true,
        accent_hex: Some("#b08660"),
        dark_overlay: None, // already dark
    },
    Theme {
        id: "verdana_revival",
        display_name: "Verdana Revival",
        template: include_str!("../../../data/themes/verdana_revival/template.html"),
        stylesheet: include_str!("../../../data/themes/verdana_revival/stylesheet.css"),
        dark: false,
        accent_hex: Some("#2670c4"),
        dark_overlay: Some(include_str!(
            "../../../data/themes/verdana_revival/dark.css"
        )),
    },
];

// Phase 20d: `apply_app_accent` is removed. It painted the article theme's
// accent across the GTK chrome (v1.2.0), which fought the owned Kanagawa
// stylesheet (theme.rs). The chrome is Kanagawa; the article pane uses its
// theme accent directly in `render_themed`.

// Phase 20d: `pick_accent_fg` + `relative_luminance` removed with
// `apply_app_accent` (their only caller). WCAG accent-fg picking was for
// the chrome-accent propagation; the owned Kanagawa sheet fixes its own
// on-accent colour.

/// Look up a theme by id; falls back to Sepia when the id isn't recognized.
pub fn theme_by_id(id: &str) -> Theme {
    THEMES
        .iter()
        .find(|t| t.id == id)
        .copied()
        .unwrap_or(THEMES[0])
}

/// Choose a theme appropriate for the current color scheme (`theme::is_dark()`).
/// Sepia for light; Tiqoe Dark for dark. Phase 6 ships this hardcoded
/// pairing; v1.2.0 will expose a per-user theme picker via GSettings.
pub fn select_for_dark_mode(is_dark: bool) -> Theme {
    if is_dark {
        theme_by_id("tiqoe_dark")
    } else {
        theme_by_id("sepia")
    }
}

/// Article fields needed to render the NNW-shape inner template. Text
/// fields are HTML-escaped by the caller before insertion; the URL fields
/// (`preferred_link`, `feed_link`, `external_link`) go through
/// `safe_article_url`, which scheme-validates and attribute-escapes. Only
/// `body` is inserted as already-rendered HTML.
#[derive(Default, Debug, Clone)]
pub struct ArticleSubstitutions {
    pub title: String,
    pub body: String,
    pub preferred_link: String,
    pub feed_link: String,
    pub feed_link_title: String,
    pub byline: String,
    pub datetime_long: String,
    pub datetime_medium: String,
    pub datetime_short: String,
    pub date_long: String,
    pub date_medium: String,
    pub date_short: String,
    pub time_long: String,
    pub time_medium: String,
    pub time_short: String,
    /// `nnwImageIcon://<articleID>` in NNW, whose handler serves the
    /// feed's icon; viaduct wires the same slot through
    /// `viaduct-img://i/<encoded favicon url>` once the per-feed settings
    /// resolve, and falls back to [`TRANSPARENT_AVATAR_SRC`] before that
    /// (or when the feed has no icon) so the theme's avatar cell never
    /// renders a broken-image glyph.
    pub avatar_src: String,
    pub external_link: String,
    pub external_link_label: String,
    pub external_link_stripped: String,
}

impl ArticleSubstitutions {
    /// Build the dictionary the macro processor expects. The keys match
    /// NNW's `articleSubstitutions()` exactly so the bundled themes work
    /// without modification.
    fn into_map(self) -> HashMap<&'static str, String> {
        let dateline_style = if self.title.is_empty() {
            "articleDatelineTitle"
        } else {
            "articleDateline"
        };
        let mut m = HashMap::with_capacity(20);
        m.insert("title", self.title);
        m.insert("body", self.body);
        m.insert("preferred_link", self.preferred_link);
        m.insert("feed_link", self.feed_link);
        m.insert("feed_link_title", self.feed_link_title);
        m.insert("byline", self.byline);
        m.insert("datetime_long", self.datetime_long);
        m.insert("datetime_medium", self.datetime_medium);
        m.insert("datetime_short", self.datetime_short);
        m.insert("date_long", self.date_long);
        m.insert("date_medium", self.date_medium);
        m.insert("date_short", self.date_short);
        m.insert("time_long", self.time_long);
        m.insert("time_medium", self.time_medium);
        m.insert("time_short", self.time_short);
        m.insert("avatar_src", self.avatar_src);
        m.insert("external_link", self.external_link);
        m.insert("external_link_label", self.external_link_label);
        m.insert("external_link_stripped", self.external_link_stripped);
        m.insert("dateline_style", dateline_style.to_string());
        // macOS-only in NNW; kept here as an empty class so the inner
        // template's `class="articleBody [[text_size_class]]"` doesn't
        // produce a literal `[[text_size_class]]` in the output.
        m.insert("text_size_class", String::new());
        m
    }
}

/// Linear `[[key]]` macro processor — port of NNW
/// `RSCore.MacroProcessor.processMacros()`. Unknown keys are left as
/// literal `[[key]]` per NNW behavior; the substitution map produced by
/// `ArticleSubstitutions::into_map` covers every key the bundled themes
/// reference, so unknowns only appear if a future theme introduces a new
/// macro that we haven't wired.
pub fn render_with_macros(template: &str, subs: &HashMap<&'static str, String>) -> String {
    let mut out = String::with_capacity(template.len() + 256);
    let bytes = template.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if i + 2 <= bytes.len() && &bytes[i..i + 2] == b"[[" {
            // Find matching ]] from i+2
            let rest = &bytes[i + 2..];
            if let Some(end_rel) = find_double_bracket_close(rest) {
                let key_bytes = &rest[..end_rel];
                if let Ok(key) = std::str::from_utf8(key_bytes)
                    && let Some(val) = subs.get(key)
                {
                    out.push_str(val);
                    i = i + 2 + end_rel + 2;
                    continue;
                }
                // Unknown key: emit literal `[[key]]` and skip past it.
                out.push_str("[[");
                out.push_str(std::str::from_utf8(key_bytes).unwrap_or(""));
                out.push_str("]]");
                i = i + 2 + end_rel + 2;
                continue;
            }
            // No closing `]]` — flush the rest verbatim and stop scanning.
            out.push_str(std::str::from_utf8(&bytes[i..]).unwrap_or(""));
            break;
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

fn find_double_bracket_close(buf: &[u8]) -> Option<usize> {
    let mut j = 0;
    while j + 1 < buf.len() {
        if &buf[j..j + 2] == b"]]" {
            return Some(j);
        }
        j += 1;
    }
    None
}

/// HTML-escape a string for use in macro substitution values. Used for
/// the text fields; `body` is already-rendered HTML and the URL fields
/// go through `safe_article_url`.
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Prepare a feed-controlled URL field for substitution into a quoted
/// HTML attribute (`href="[[preferred_link]]"`, `<base
/// href="[[baseURL]]">`). Two gates: the URL must parse with an
/// http/https scheme (the web subset of `is_openable_url`'s allowlist),
/// and the survivor is HTML-escaped so a crafted URL can't break out of
/// the attribute. Anything else renders as an empty value. `&` in a
/// query string escaping to `&amp;` is correct attribute HTML; it
/// decodes back to `&`.
pub(crate) fn safe_article_url(url: &str) -> String {
    let trimmed = url.trim();
    match url::Url::parse(trimmed) {
        Ok(parsed) if matches!(parsed.scheme(), "http" | "https") => escape_html(trimmed),
        _ => String::new(),
    }
}

/// A 1x1 transparent GIF substituted for `[[avatar_src]]` until (or
/// unless) the feed's favicon resolves: the bundled themes render that
/// slot as an `<img>`, and an empty or broken source draws WebKit's
/// missing-image glyph above the article title. CSP allows `data:`.
pub const TRANSPARENT_AVATAR_SRC: &str =
    "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

/// Scheme allowlist for handing a URL to the OS handler (NNW
/// `0eacfe05c`, `preparedForOpeningInBrowser`): only http, https, and
/// mailto leave the app. `file://` and arbitrary custom-scheme links in
/// feed HTML have no business reaching xdg-open's handler table.
pub(crate) fn is_openable_url(uri: &str) -> bool {
    let Some((scheme, _)) = uri.split_once(':') else {
        return false;
    };
    // magnet: rides along on the desktop (NNW `1307ca04e` is Mac-only
    // upstream; viaduct is the desktop analog — a torrent client
    // registers a handler, and with none xdg-open just fails and logs).
    // file:// and every other custom scheme stay blocked.
    matches!(
        scheme.to_ascii_lowercase().as_str(),
        "http" | "https" | "mailto" | "magnet"
    )
}

/// Wires the navigation-policy interceptor: every link click in the
/// article body routes to `xdg-open` instead of navigating the WebView
/// away from our rendered HTML. Without this hook the user can click the
/// feed link in the article header, lose the rendered article, and have
/// no way to return — there's no back/forward chrome on the pane.
///
/// Blocks `LinkClicked` and `FormSubmitted` navigations; allows `Other`
/// (the synthetic about:blank that backs `load_html`) and `Reload` /
/// `BackForward` (no-ops in our case since we never push history).
/// `NewWindowAction` and `NavigationAction` are handled the same way:
/// extract URL → `gio::AppInfo::launch_default_for_uri`.
///
/// Idempotent; safe to call once during window construction.
pub fn install_link_interceptor(view: &webkit6::WebView) {
    use webkit6::{NavigationType, PolicyDecisionType};

    view.connect_decide_policy(|_view, decision, decision_type| {
        // We only care about navigations and new-window requests. Response
        // policies (MIME-type display) hit our CSP; let those pass through.
        if !matches!(
            decision_type,
            PolicyDecisionType::NavigationAction | PolicyDecisionType::NewWindowAction
        ) {
            return false;
        }
        let Some(nav) = decision.downcast_ref::<webkit6::NavigationPolicyDecision>() else {
            return false;
        };
        let Some(action) = nav.navigation_action() else {
            return false;
        };
        let nav_type = action.navigation_type();

        // Allow the synthetic about:blank load that backs load_html().
        if matches!(
            nav_type,
            NavigationType::Other | NavigationType::Reload | NavigationType::BackForward
        ) {
            return false;
        }

        // Link clicks, form submits, NewWindow → system browser.
        if let Some(req) = action.request()
            && let Some(uri) = req.uri()
        {
            let uri_str = uri.to_string();
            // about:blank is what about:blank looks like to us — never
            // a real link, never worth shelling out for.
            if !uri_str.starts_with("about:") && is_openable_url(&uri_str) {
                let _ = gtk::gio::AppInfo::launch_default_for_uri(
                    &uri_str,
                    gtk::gio::AppLaunchContext::NONE,
                );
            }
        }
        webkit6::prelude::PolicyDecisionExt::ignore(decision);
        true
    });
}

/// Wires `mouse-target-changed` so the hovered link's URL surfaces in the
/// supplied label widget. Hide the label when the cursor isn't over a
/// link. Idempotent; safe to call once per WebView. Port of the same
/// behavior that NewsFlash's `UrlOverlay` provides — implemented from
/// scratch with a `gtk::Label` overlay child rather than reusing their
/// custom widget.
pub fn install_hover_url_overlay(view: &webkit6::WebView, overlay_label: &gtk::Label) {
    let label = overlay_label.clone();
    view.connect_mouse_target_changed(move |_view, hit_test, _modifiers| {
        if hit_test.context_is_link()
            && let Some(uri) = hit_test.link_uri()
        {
            label.set_text(uri.as_str());
            label.set_visible(true);
        } else {
            label.set_visible(false);
        }
    });
}

/// Applies the locked-down `WebKitSettings` profile to the supplied view.
/// Idempotent; safe to call repeatedly. Should be called once during window
/// construction before the first `render`.
pub fn apply_locked_down_settings(view: &webkit6::WebView) {
    // Disambiguate: GtkWidget also exposes a `settings()` (returns gtk::Settings).
    let Some(s) = webkit6::prelude::WebViewExt::settings(view) else {
        // WebKitGTK ships a default Settings on every WebView; this branch
        // is unreachable in practice. Bail rather than crashing.
        tracing::warn!("article_renderer: WebView has no Settings — leaving defaults");
        return;
    };
    s.set_enable_javascript(false);
    s.set_enable_javascript_markup(false);
    s.set_enable_webgl(false);
    s.set_enable_webrtc(false);
    s.set_enable_html5_local_storage(false);
    s.set_enable_html5_database(false);
    s.set_enable_offline_web_application_cache(false);
    s.set_enable_developer_extras(false);
    s.set_enable_back_forward_navigation_gestures(false);
    s.set_javascript_can_open_windows_automatically(false);
    s.set_media_playback_requires_user_gesture(true);
    s.set_enable_fullscreen(false);
    s.set_auto_load_images(true);
}

/// Custom URI scheme served by our `ImageCache`. Article HTML's
/// `<img src="https://…">` attributes are rewritten to
/// `viaduct-img://i/<percent-encoded-original>` before WebKit sees them;
/// the scheme handler decodes and routes through cache → disk → network.
pub const VIADUCT_IMG_SCHEME: &str = "viaduct-img";
const VIADUCT_IMG_PREFIX: &str = "viaduct-img://i/";

/// Custom URI scheme served by the bundled font registry below. Each
/// `@font-face` rule in the article CSS references a `viaduct-font://`
/// URL; the scheme handler returns the embedded TTF bytes.
pub const VIADUCT_FONT_SCHEME: &str = "viaduct-font";

/// Hardcoded registry of fonts bundled into the binary via `include_bytes!`.
/// Keyed by `(family, variant)` where variant is one of `regular` / `bold` /
/// `italic` / `bolditalic`. Adding a new font: drop the TTF in
/// `data/fonts/<family>/`, add four `include_bytes!` lines below, and
/// declare the four `@font-face` rules in `font_face_css()`.
struct FontEntry {
    family: &'static str,
    variant: &'static str,
    bytes: &'static [u8],
}

const BUNDLED_FONTS: &[FontEntry] = &[
    FontEntry {
        family: "atkinson",
        variant: "regular",
        bytes: include_bytes!("../../../data/fonts/atkinson/AtkinsonHyperlegibleNext-Regular.ttf"),
    },
    FontEntry {
        family: "atkinson",
        variant: "bold",
        bytes: include_bytes!("../../../data/fonts/atkinson/AtkinsonHyperlegibleNext-Bold.ttf"),
    },
    FontEntry {
        family: "atkinson",
        variant: "italic",
        bytes: include_bytes!("../../../data/fonts/atkinson/AtkinsonHyperlegibleNext-Italic.ttf"),
    },
    FontEntry {
        family: "atkinson",
        variant: "bolditalic",
        bytes: include_bytes!(
            "../../../data/fonts/atkinson/AtkinsonHyperlegibleNext-BoldItalic.ttf"
        ),
    },
];

/// `@font-face` declarations prepended to every theme stylesheet so
/// `font-family: 'Atkinson Hyperlegible'` and friends resolve through
/// our bundled TTFs even when the system doesn't have them installed.
/// Themes that don't reference these family names simply ignore the
/// declarations — `@font-face` only loads on demand.
fn font_face_css() -> &'static str {
    "\
@font-face {\n\
  font-family: 'Atkinson Hyperlegible';\n\
  src: url('viaduct-font://atkinson/regular') format('truetype');\n\
  font-weight: normal;\n\
  font-style: normal;\n\
  font-display: swap;\n\
}\n\
@font-face {\n\
  font-family: 'Atkinson Hyperlegible';\n\
  src: url('viaduct-font://atkinson/bold') format('truetype');\n\
  font-weight: bold;\n\
  font-style: normal;\n\
  font-display: swap;\n\
}\n\
@font-face {\n\
  font-family: 'Atkinson Hyperlegible';\n\
  src: url('viaduct-font://atkinson/italic') format('truetype');\n\
  font-weight: normal;\n\
  font-style: italic;\n\
  font-display: swap;\n\
}\n\
@font-face {\n\
  font-family: 'Atkinson Hyperlegible';\n\
  src: url('viaduct-font://atkinson/bolditalic') format('truetype');\n\
  font-weight: bold;\n\
  font-style: italic;\n\
  font-display: swap;\n\
}\n\
"
}

fn lookup_bundled_font(uri: &str) -> Option<&'static [u8]> {
    let rest = uri.strip_prefix("viaduct-font://")?;
    // rest looks like "atkinson/regular"
    let (family, variant) = rest.split_once('/')?;
    BUNDLED_FONTS
        .iter()
        .find(|f| f.family == family && f.variant == variant)
        .map(|f| f.bytes)
}

/// Percent-encode every byte that isn't an unreserved RFC 3986 character.
/// Used for stuffing arbitrary URLs into our scheme's path component.
pub(crate) fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 3);
    for &b in input.as_bytes() {
        let safe = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if safe {
            out.push(b as char);
        } else {
            out.push('%');
            let high = b >> 4;
            let low = b & 0x0F;
            out.push(hex_digit(high));
            out.push(hex_digit(low));
        }
    }
    out
}

fn hex_digit(nibble: u8) -> char {
    match nibble {
        0..=9 => (b'0' + nibble) as char,
        10..=15 => (b'A' + (nibble - 10)) as char,
        _ => '0',
    }
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let high = decode_hex(bytes[i + 1])?;
            let low = decode_hex(bytes[i + 2])?;
            out.push((high << 4) | low);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn decode_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn encode_image_url(original: &str) -> String {
    format!("{VIADUCT_IMG_PREFIX}{}", percent_encode(original))
}

pub fn decode_image_url(viaduct_url: &str) -> Option<String> {
    viaduct_url
        .strip_prefix(VIADUCT_IMG_PREFIX)
        .and_then(percent_decode)
}

/// Sniff a content-type from the first few bytes of an image. Sufficient
/// for the formats WebKit cares about; falls back to
/// `application/octet-stream` so WebKit's own MIME detection takes over.
fn sniff_image_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return "image/png";
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return "image/jpeg";
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return "image/gif";
    }
    if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return "image/webp";
    }
    if bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") {
        return "image/svg+xml";
    }
    "application/octet-stream"
}

/// Run sanitization + img-src rewrite on a raw article body. Built every
/// call (cheap) instead of lazily so the closure capturing
/// `image_cache` stays scoped to the active window. The ammonia builder
/// adds `viaduct-img` to the URL allowlist so our rewritten attribute
/// survives the second-pass URL validation.
pub fn sanitize_and_rewrite_image_srcs(html: &str) -> String {
    let mut builder = ammonia::Builder::default();
    builder.add_url_schemes(&[VIADUCT_IMG_SCHEME]);
    builder.attribute_filter(|element, attribute, value| {
        if element.eq_ignore_ascii_case("img")
            && attribute.eq_ignore_ascii_case("src")
            && (value.starts_with("http://") || value.starts_with("https://"))
        {
            return Some(Cow::Owned(encode_image_url(value)));
        }
        Some(Cow::Borrowed(value))
    });
    builder.clean(html).to_string()
}

/// Register the `viaduct-img://` URI scheme on the default `WebContext`
/// so every WebView in the process resolves image URLs through our
/// `ImageCache` instead of the network. Idempotent within a process; the
/// last registration wins on a re-call. Must be invoked on the GTK main
/// thread.
/// Register `viaduct-font://` so the `@font-face` rules in
/// `font_face_css()` resolve through our bundled TTFs. Sync handler
/// (font bytes are baked into the binary via `include_bytes!` so no
/// async work is needed). Idempotent.
/// Register the `viaduct-font://` scheme on the supplied `WebContext`.
/// v2.0.0-pre4: was previously hard-wired to `WebContext::default()`;
/// the new `ArticleRenderer` GObject creates its own per-renderer context
/// so the scheme can't leak between hypothetical future windows.
pub fn install_font_uri_scheme(ctx: &webkit6::WebContext) {
    ctx.register_uri_scheme(VIADUCT_FONT_SCHEME, |request| {
        let uri = request.uri().map(|s| s.to_string()).unwrap_or_default();
        match lookup_bundled_font(&uri) {
            Some(bytes) => {
                let len = bytes.len() as i64;
                // Bytes::from_static — no allocation, the static slice
                // lives forever.
                let g_bytes = glib::Bytes::from_static(bytes);
                let stream = gio::MemoryInputStream::from_bytes(&g_bytes);
                request.finish(&stream, len, Some("font/ttf"));
            }
            None => {
                tracing::warn!(%uri, "viaduct-font: not in bundled registry");
                let mut err = glib::Error::new(gio::IOErrorEnum::NotFound, "font not bundled");
                request.finish_error(&mut err);
            }
        }
    });
}

/// Register the `viaduct-img://` scheme on the supplied `WebContext`.
/// Same per-renderer rationale as `install_font_uri_scheme`.
pub fn install_image_uri_scheme(ctx: &webkit6::WebContext, image_cache: Arc<ImageCache>) {
    ctx.register_uri_scheme(VIADUCT_IMG_SCHEME, move |request| {
        // The URISchemeRequest is a !Send GObject; clone the Rc-style
        // reference so we can keep it alive across the async fetch and
        // call finish() on the GTK main thread when bytes arrive.
        let request = request.clone();
        let cache = image_cache.clone();
        let uri = request.uri().map(|s| s.to_string()).unwrap_or_default();
        tracing::debug!(%uri, "viaduct-img: scheme request");

        glib::spawn_future_local(async move {
            let Some(original_url) = decode_image_url(&uri) else {
                tracing::warn!(%uri, "viaduct-img: malformed scheme URI");
                let mut err = glib::Error::new(
                    gio::IOErrorEnum::InvalidArgument,
                    "malformed viaduct-img URI",
                );
                request.finish_error(&mut err);
                return;
            };

            // Hop to tokio for the cache lookup (memory → disk → network).
            // Image cache traffic must NOT block the GTK main loop.
            let (tx, rx) = tokio::sync::oneshot::channel::<Option<Vec<u8>>>();
            let cache_for_task = cache.clone();
            let url_for_task = original_url.clone();
            crate::spawn_on_runtime(async move {
                let bytes = cache_for_task.image(&url_for_task).await;
                let _ = tx.send(bytes);
            });

            match rx.await {
                Ok(Some(bytes)) => {
                    let mime = sniff_image_mime(&bytes);
                    let len = bytes.len() as i64;
                    let g_bytes = glib::Bytes::from_owned(bytes);
                    let stream = gio::MemoryInputStream::from_bytes(&g_bytes);
                    request.finish(&stream, len, Some(mime));
                }
                _ => {
                    tracing::debug!(%original_url, "viaduct-img: cache miss");
                    let mut err =
                        glib::Error::new(gio::IOErrorEnum::NotFound, "image not in viaduct cache");
                    request.finish_error(&mut err);
                }
            }
        });
    });
}

/// Case-insensitive search for a real tag-open `tag` (e.g. `"<body"`)
/// at or after byte offset `from`. Returns the byte range of the tag
/// name. The character after the name must be `>`, `/`, whitespace, or
/// end-of-string, so `<head` never matches `<header`.
fn find_tag(html: &str, tag: &str, from: usize) -> Option<(usize, usize)> {
    let bytes = html.as_bytes();
    let tag_bytes = tag.as_bytes();
    let mut i = from;
    'outer: while i + tag_bytes.len() <= bytes.len() {
        for (k, tb) in tag_bytes.iter().enumerate() {
            if !bytes[i + k].eq_ignore_ascii_case(tb) {
                i += 1;
                continue 'outer;
            }
        }
        let boundary_ok = match bytes.get(i + tag_bytes.len()) {
            None => true,
            Some(&b) => b == b'>' || b == b'/' || b.is_ascii_whitespace(),
        };
        if boundary_ok {
            return Some((i, i + tag_bytes.len()));
        }
        i += 1;
    }
    None
}

/// Byte offset just past the next `>` at or after `from`.
fn find_tag_close(html: &str, from: usize) -> Option<usize> {
    html.as_bytes()[from..]
        .iter()
        .position(|&b| b == b'>')
        .map(|p| from + p + 1)
}

/// Some feeds embed an entire HTML document as item content. Rendered
/// inside the article template, the stray `<html>`/`<body>` attributes
/// get merged onto the page's real elements, clobbering the theme, and
/// head content (title text, meta) leaks into the pane. Render only the
/// body fragment. Port of NNW `ArticleRenderingSpecialCases`
/// `.extractBodyFragmentIfNeeded` (`85e527b0a`, #3008).
pub fn extract_body_fragment(html: &str) -> String {
    if find_tag(html, "<body", 0).is_none()
        && find_tag(html, "<html", 0).is_none()
        && find_tag(html, "<!doctype", 0).is_none()
    {
        return html.to_string();
    }

    if let Some(fragment) = body_fragment(html) {
        return fragment.to_string();
    }
    removing_document_wrapper(html)
}

/// The content between a real `<body …>` tag and `</body>` (or the end
/// of the string). `None` when there's no body tag, or when content
/// comes before it — NASA's feeds embed whole documents partway through
/// an article, and the article is everything around them (NNW
/// `2569b5a41`, #5640).
fn body_fragment(html: &str) -> Option<&str> {
    let (body_open, after_tag) = find_tag(html, "<body", 0)?;
    // Real content before the body tag means it opens an embedded
    // document, not the article wrapper: keep the whole thing.
    if !removing_document_wrapper(&html[..body_open])
        .chars()
        .all(char::is_whitespace)
    {
        return None;
    }
    let content_start = find_tag_close(html, after_tag)?;
    let content_end = find_tag(html, "</body", content_start)
        .map(|(s, _)| s)
        .unwrap_or(html.len());
    Some(&html[content_start..content_end])
}

/// Remove every doctype, head block, and html and body tag, keep the
/// rest. Loops, because an article can embed more than one document,
/// and the body tags are wrapper markup too (NNW `2569b5a41`).
fn removing_document_wrapper(html: &str) -> String {
    let mut s = html.to_string();

    while let Some((doctype_start, _)) = find_tag(&s, "<!doctype", 0)
        && let Some(close) = find_tag_close(&s, doctype_start)
    {
        s.replace_range(doctype_start..close, "");
    }

    while let Some((head_open, head_open_end)) = find_tag(&s, "<head", 0)
        && let Some((head_close, _)) = find_tag(&s, "</head", head_open_end)
        && let Some(close) = find_tag_close(&s, head_close)
    {
        s.replace_range(head_open..close, "");
    }

    for tag in ["<html", "</html", "<body", "</body"] {
        while let Some((tag_start, tag_end)) = find_tag(&s, tag, 0)
            && let Some(close) = find_tag_close(&s, tag_end)
        {
            s.replace_range(tag_start..close, "");
        }
    }

    s
}

/// NNW `06ff4cbb6` (#5460): Slashdot puts whole articles in a single
/// paragraph with blank lines separating the real ones, so they render
/// as one giant paragraph. For feeds whose domain is on this list, runs
/// of two or more line ends become `<p>` tags. Applied to raw
/// (non-extracted) article bodies only — Reader View output already has
/// real paragraphs.
const FEED_DOMAINS_WITH_PARAGRAPHS_SEPARATED_BY_RETURNS: &[&str] = &["slashdot.org"];

/// See [`FEED_DOMAINS_WITH_PARAGRAPHS_SEPARATED_BY_RETURNS`]. Port of
/// NNW `ArticleRenderingSpecialCases.insertParagraphTagsIfNeeded`.
/// NNW `a44cfe13c`: the home page is matched too, so a feed subscribed
/// through a proxy such as FeedBurner (feed URL on the proxy's domain)
/// still gets its special cases.
/// NNW `0937d656b`: these feeds' content starts with the article's own
/// styled title, so the article view blanks the `[[title]]`
/// substitution rather than rendering the title twice. Exact URL match
/// (upstream keys the same list on the exact feed URL). The empty-title
/// hide (NNW `bcd8717bd`, in [`VIADUCT_PANE_OVERRIDE_CSS`]) removes the
/// leftover gap.
const FEED_URLS_WITH_TITLE_IN_CONTENT: &[&str] = &["https://reactormag.com/feed/"];

/// See [`FEED_URLS_WITH_TITLE_IN_CONTENT`]. Port of NNW
/// `ArticleRenderingSpecialCases.contentIncludesTitle(feedURL:)`.
pub fn content_includes_title(feed_url: Option<&str>) -> bool {
    feed_url.is_some_and(|url| FEED_URLS_WITH_TITLE_IN_CONTENT.contains(&url))
}

pub fn insert_paragraph_tags_if_needed(
    html: &str,
    feed_url: Option<&str>,
    home_page_url: Option<&str>,
) -> String {
    let matches_domain = |url: Option<&str>| {
        url.is_some_and(|u| {
            crate::network::fetcher::url_host_matches_domain(
                u,
                FEED_DOMAINS_WITH_PARAGRAPHS_SEPARATED_BY_RETURNS,
            )
        })
    };
    if !matches_domain(feed_url) && !matches_domain(home_page_url) {
        return html.to_string();
    }
    if !html.contains('\n') {
        return html.to_string();
    }
    insert_paragraph_tags(html)
}

/// NNW `9e21f5c09` (#5498): MacRumors puts a `<br/>` after every line of
/// its feed HTML, including inside lists and tables. In lists each one
/// renders as a blank line; in tables the HTML parser moves them to just
/// before the table, leaving a huge gap above it. For feeds whose domain
/// is on this list, remove `<br>`s that sit where a `<br>` can't legally
/// appear: right after a list/table structural open tag (`<ul>`, `<ol>`,
/// `<table>`, `<thead>`, `<tbody>`, `<tfoot>`) or structural close tag
/// (`</li>`, `</tr>`, `</td>`, `</th>`, `</thead>`, `</tbody>`,
/// `</tfoot>`). A `<br>` right after an *opening* `<li>`/`<td>`/`<th>` is
/// content and stays. Raw bodies only, like the paragraph separation.
const FEED_DOMAINS_WITH_STRAY_LINE_BREAKS: &[&str] = &["macrumors.com"];

/// See [`FEED_DOMAINS_WITH_STRAY_LINE_BREAKS`]. Port of
/// NNW `ArticleRenderingSpecialCases.removeStrayLineBreaksIfNeeded`
/// (whose upstream shape is the case-insensitive regex
/// `(<(?:ul|ol|table|thead|tbody|tfoot)\b[^>]*>|</(?:li|tr|td|th|thead|tbody|tfoot)>)(?:\s*<br\s*/?>)+`
/// replaced with the kept tag); hand-rolled scanner, same discipline as
/// [`insert_paragraph_tags_if_needed`].
pub fn remove_stray_line_breaks_if_needed(
    html: &str,
    feed_url: Option<&str>,
    home_page_url: Option<&str>,
) -> String {
    let matches_domain = |url: Option<&str>| {
        url.is_some_and(|u| {
            crate::network::fetcher::url_host_matches_domain(u, FEED_DOMAINS_WITH_STRAY_LINE_BREAKS)
        })
    };
    if !matches_domain(feed_url) && !matches_domain(home_page_url) {
        return html.to_string();
    }
    // Cheap reject: no `<br` in any case anywhere.
    let has_br = html
        .as_bytes()
        .windows(3)
        .any(|w| w[0] == b'<' && (w[1] == b'b' || w[1] == b'B') && (w[2] == b'r' || w[2] == b'R'));
    if !has_br {
        return html.to_string();
    }
    remove_stray_line_breaks(html)
}

fn remove_stray_line_breaks(html: &str) -> String {
    fn eq_ignore_ascii(a: &[u8], b: &[u8]) -> bool {
        a.len() == b.len() && a.eq_ignore_ascii_case(b)
    }

    /// Length of a structural boundary tag at `i`, if any. Openings:
    /// `<` + (ul|ol|table|thead|tbody|tfoot) + non-word next char + attrs
    /// to `>` (upstream's `\b[^>]*`). Closings: `</` + (li|tr|td|th|
    /// thead|tbody|tfoot) + `>` exactly. Unterminated tags never match.
    fn boundary_tag_len(bytes: &[u8], i: usize) -> Option<usize> {
        if bytes[i] != b'<' {
            return None;
        }
        let (closing, name_start) = if bytes.get(i + 1) == Some(&b'/') {
            (true, i + 2)
        } else {
            (false, i + 1)
        };
        let mut j = name_start;
        while j < bytes.len() && bytes[j].is_ascii_alphabetic() {
            j += 1;
        }
        if j == name_start {
            return None;
        }
        let name = &bytes[name_start..j];
        let matched = if closing {
            let names: &[&[u8]] = &[b"li", b"tr", b"td", b"th", b"thead", b"tbody", b"tfoot"];
            names.iter().any(|n| eq_ignore_ascii(name, n))
        } else {
            // Upstream's `\b`: the char after the name must not be a word
            // char, so `<ultra>` can't match `ul`.
            let names: &[&[u8]] = &[b"ul", b"ol", b"table", b"thead", b"tbody", b"tfoot"];
            names.iter().any(|n| eq_ignore_ascii(name, n))
                && j < bytes.len()
                && !(bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_')
        };
        if !matched {
            return None;
        }
        while j < bytes.len() && bytes[j] != b'>' {
            j += 1;
        }
        if j >= bytes.len() {
            return None;
        }
        Some(j + 1 - i)
    }

    /// Length of one `<br>` token at `i` (any case, optional whitespace
    /// and slash before `>`). `<brown>` is not a `<br`.
    fn br_len(bytes: &[u8], i: usize) -> Option<usize> {
        if bytes.get(i) != Some(&b'<') || !eq_ignore_ascii(bytes.get(i + 1..i + 3)?, b"br") {
            return None;
        }
        let mut j = i + 3;
        while j < bytes.len() && (bytes[j] as char).is_ascii_whitespace() {
            j += 1;
        }
        if bytes.get(j) == Some(&b'/') {
            j += 1;
        }
        while j < bytes.len() && (bytes[j] as char).is_ascii_whitespace() {
            j += 1;
        }
        if bytes.get(j) == Some(&b'>') {
            Some(j + 1 - i)
        } else {
            None
        }
    }

    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(tag_len) = boundary_tag_len(bytes, i) {
            // Keep the boundary tag itself, then swallow the whole run of
            // whitespace-separated `<br>`s that follows it.
            out.push_str(&html[i..i + tag_len]);
            i += tag_len;
            loop {
                let mut j = i;
                while j < bytes.len() && (bytes[j] as char).is_ascii_whitespace() {
                    j += 1;
                }
                match br_len(bytes, j) {
                    Some(br) => i = j + br,
                    None => break,
                }
            }
        } else {
            // Bulk-copy up to the next `<` (endpoints are ASCII, so the
            // slices stay char-boundary safe).
            let next = bytes[i..]
                .iter()
                .position(|&b| b == b'<')
                .map(|p| i + p)
                .unwrap_or(bytes.len());
            let next = if next == i { i + 1 } else { next };
            out.push_str(&html[i..next]);
            i = next;
        }
    }
    out
}

/// Replace every run of two or more `(\r?\n[ \t]*)` with `<p>`, the
/// hand-rolled equivalent of NNW's `consecutiveReturnsRegex` (no regex
/// dependency, same discipline as the module's other scanners).
fn insert_paragraph_tags(html: &str) -> String {
    fn line_run_at(bytes: &[u8], i: usize) -> Option<usize> {
        let start = i;
        let mut i = i;
        if bytes[i] == b'\r' && i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
            i += 2;
        } else if bytes[i] == b'\n' {
            i += 1;
        } else {
            return None;
        }
        while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
        Some(i - start)
    }

    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len() + 16);
    let mut seg_start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(first) = line_run_at(bytes, i) else {
            i += 1;
            continue;
        };
        let mut end = i + first;
        let mut runs = 1usize;
        while let Some(len) = line_run_at(bytes, end) {
            end += len;
            runs += 1;
        }
        if runs >= 2 {
            out.push_str(&html[seg_start..i]);
            out.push_str("<p>");
            seg_start = end;
        }
        i = end;
    }
    out.push_str(&html[seg_start..]);
    out
}

/// NNW `d55c93376` (#3501): some feeds carry elements marked
/// `class="instapaper_ignore"` — navigational chrome the Instapaper
/// read-later service also strips. Upstream removes them from the
/// rendered DOM in main.js (`removeInstapaperIgnoreElements`), which
/// never runs here (the pane is JS-off behind the CSP) and whose class
/// attribute ammonia strips during sanitize anyway, so the intent
/// ports as a pre-render transform on the raw body, applied in
/// `render_themed` next to `extract_body_fragment`.
///
/// Matching follows upstream's `querySelectorAll(".instapaper_ignore")`:
/// a `class` attribute whose whitespace-separated tokens include
/// exactly `instapaper_ignore` (case-sensitively, like the CSS
/// selector; only the element's first class attribute counts, matching
/// HTML5's duplicate-attribute drop). Removal takes the whole subtree:
/// same-name nesting is depth-tracked to the matching close tag, void
/// elements end at the tag itself, an explicit `/>` ends the element
/// (a deliberate divergence from HTML5, which ignores the solidus on
/// non-void elements: honoring the author's self-closure can only
/// under-remove, never drag following siblings into the removal), and
/// the bodies of `script`/`style`/`textarea`/`title` are raw text — a
/// `</div>` inside a script string doesn't end a wrapping div.
///
/// Malformed markup is left untouched: an ignorable element with no
/// findable close (including an unclosed `<p>`/`<li>` relying on
/// implied end tags), a tag that never terminates, or an unterminated
/// quoted attribute stays in the output rather than dragging the rest
/// of the article with it.
pub fn remove_instapaper_ignore_elements(html: &str) -> String {
    if !html.contains(INSTAPAPER_IGNORE_CLASS) {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len());
    let mut seg_start = 0usize;
    let mut scanner = TagScanner::new(html);
    while let Some(tag) = scanner.next_tag() {
        let ParsedTag::Start(start) = tag else {
            continue;
        };
        if !start.has_ignore_class {
            continue;
        }
        let Some(end) = find_element_end(html, &start) else {
            // No findable close: leave the whole element untouched.
            continue;
        };
        out.push_str(&html[seg_start..start.lt]);
        seg_start = end;
        // Resume after the removed element. This also drops the raw-text
        // skip the removed tag may have scheduled: its body is behind us.
        scanner.seek(end);
    }
    out.push_str(&html[seg_start..]);
    out
}

/// The class token upstream queries with (`.instapaper_ignore`).
const INSTAPAPER_IGNORE_CLASS: &str = "instapaper_ignore";

/// A parsed start tag: where it begins (`lt`), its name span, the byte
/// just past its `>`, whether it self-closes with `/>`, and whether its
/// class attribute (HTML5: the first one wins) carries the
/// `instapaper_ignore` token.
struct StartTag {
    lt: usize,
    name_start: usize,
    name_end: usize,
    end: usize,
    self_closing: bool,
    has_ignore_class: bool,
}

/// A tag the scanner recognized: a fully attribute-parsed start tag or
/// a close tag (name span + byte just past its `>`).
enum ParsedTag {
    Start(StartTag),
    Close { name: (usize, usize), end: usize },
}

impl ParsedTag {
    fn end(&self) -> usize {
        match self {
            ParsedTag::Start(start) => start.end,
            ParsedTag::Close { end, .. } => *end,
        }
    }
}

/// Byte offset just past the ignorable element's matching close tag, or
/// `None` when the element never closes. Void elements and explicit
/// self-closing tags end at the tag itself; raw-text elements
/// (script/style/textarea/title) end at their close pattern with no
/// nesting; the rest depth-track same-name start/close pairs through a
/// fresh [`TagScanner`] so comments and raw-text bodies don't confuse
/// the count.
fn find_element_end(html: &str, start: &StartTag) -> Option<usize> {
    let name = &html[start.name_start..start.name_end];
    if start.self_closing || is_void_name(name) {
        return Some(start.end);
    }
    if let Some(close_pattern) = raw_text_close_pattern(name) {
        // Raw text: the first matching close pattern ends the element;
        // the body never nests.
        let (_, name_end) = find_tag(html, close_pattern, start.end)?;
        return find_tag_close(html, name_end);
    }
    let mut depth = 1usize;
    let mut scanner = TagScanner::new_at(html, start.end);
    while let Some(tag) = scanner.next_tag() {
        match tag {
            ParsedTag::Close { name: (s, e), end } => {
                if html[s..e].eq_ignore_ascii_case(name) {
                    depth -= 1;
                    if depth == 0 {
                        return Some(end);
                    }
                }
            }
            ParsedTag::Start(inner) => {
                let inner_name = &html[inner.name_start..inner.name_end];
                if inner_name.eq_ignore_ascii_case(name)
                    && !inner.self_closing
                    && !is_void_name(inner_name)
                {
                    depth += 1;
                }
            }
        }
    }
    None
}

/// Parse the start tag beginning at `lt` (guaranteed: `bytes[lt] ==
/// b'<'` followed by an ASCII letter). Walks the attribute region
/// quote-aware — a `>` inside a quoted value does not close the tag —
/// recording the real end, the `/>` flag, and the class-attribute
/// verdict. `None` when the tag never terminates (EOF inside the tag
/// or a quoted value): the DOM drops such a token along with the rest
/// of the input, so the caller treats the remainder as exhausted.
fn parse_start_tag(html: &str, lt: usize) -> Option<StartTag> {
    let bytes = html.as_bytes();
    let mut j = lt + 1;
    let name_start = j;
    while j < bytes.len() && is_name_byte(bytes[j]) {
        j += 1;
    }
    let name_end = j;
    let mut self_closing = false;
    let mut class_seen = false;
    let mut has_ignore_class = false;
    while j < bytes.len() {
        match bytes[j] {
            b'>' => {
                return Some(StartTag {
                    lt,
                    name_start,
                    name_end,
                    end: j + 1,
                    self_closing,
                    has_ignore_class,
                });
            }
            b'/' => {
                // `/>` closes the tag; a stray `/` followed by anything
                // else is HTML5's parse-error recovery: dropped, the
                // self-closing flag lost.
                if bytes.get(j + 1) == Some(&b'>') {
                    self_closing = true;
                }
                j += 1;
            }
            b if b.is_ascii_whitespace() => j += 1,
            _ => {
                // Attribute name, then an optional `= value`.
                let attr_start = j;
                while j < bytes.len()
                    && !bytes[j].is_ascii_whitespace()
                    && bytes[j] != b'='
                    && bytes[j] != b'>'
                    && bytes[j] != b'/'
                {
                    j += 1;
                }
                let attr = &html[attr_start..j];
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= bytes.len() || bytes[j] != b'=' {
                    if attr.eq_ignore_ascii_case("class") && !class_seen {
                        class_seen = true;
                    }
                    continue;
                }
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let value = match bytes.get(j) {
                    Some(&q @ (b'"' | b'\'')) => {
                        let vstart = j + 1;
                        let Some(rel) = html[vstart..].find(q as char) else {
                            return None; // EOF inside the quoted value.
                        };
                        let vend = vstart + rel;
                        j = vend + 1;
                        &html[vstart..vend]
                    }
                    _ => {
                        let vstart = j;
                        while j < bytes.len() && !bytes[j].is_ascii_whitespace() && bytes[j] != b'>'
                        {
                            j += 1;
                        }
                        &html[vstart..j]
                    }
                };
                if attr.eq_ignore_ascii_case("class") && !class_seen {
                    class_seen = true;
                    has_ignore_class = class_tokens_contain(value, INSTAPAPER_IGNORE_CLASS);
                }
            }
        }
    }
    None // EOF inside the tag: the DOM drops the token and the rest.
}

/// What begins at `lt` (`bytes[lt] == b'<'`): a real tag, markup to
/// skip (comment, doctype, bogus comment), or plain text.
enum ScanStep {
    Tag(ParsedTag),
    Skip(usize),
    Exhausted,
}

/// Classify and consume the construct at `lt`, mirroring the HTML5
/// tokenizer for the constructs that matter here: comments run to
/// `-->`; doctypes and bogus comments (`<!`, `<?`, `</` with no name)
/// run to the first `>`; a real start tag is fully parsed for its
/// class attribute. Anything that runs off the end of the input
/// mid-construct consumes the rest (the DOM drops it all).
fn scan_step(html: &str, lt: usize) -> ScanStep {
    let bytes = html.as_bytes();
    let Some(&b1) = bytes.get(lt + 1) else {
        return ScanStep::Skip(lt + 1);
    };
    if b1 == b'!' {
        if html[lt + 2..].starts_with("--") {
            // Comment: content is not markup, and `<!--` inside a
            // comment doesn't nest.
            return match html[lt + 4..].find("-->") {
                Some(rel) => ScanStep::Skip(lt + 4 + rel + 3),
                None => ScanStep::Exhausted,
            };
        }
        // Doctype, CDATA, other bang constructs: bogus comment to `>`.
        return match find_tag_close(html, lt + 1) {
            Some(end) => ScanStep::Skip(end),
            None => ScanStep::Exhausted,
        };
    }
    if b1 == b'?' {
        return match find_tag_close(html, lt + 1) {
            Some(end) => ScanStep::Skip(end),
            None => ScanStep::Exhausted,
        };
    }
    if b1 == b'/' {
        let nstart = lt + 2;
        let mut j = nstart;
        while j < bytes.len() && is_name_byte(bytes[j]) {
            j += 1;
        }
        if j == nstart {
            // `</` with no name: bogus comment to `>`.
            return match find_tag_close(html, nstart) {
                Some(end) => ScanStep::Skip(end),
                None => ScanStep::Exhausted,
            };
        }
        // Attributes on a close tag are a parse error the tokenizer
        // still consumes, quote-aware.
        return match close_tag_end(html, j) {
            Some(end) => ScanStep::Tag(ParsedTag::Close {
                name: (nstart, j),
                end,
            }),
            None => ScanStep::Exhausted,
        };
    }
    if b1.is_ascii_alphabetic() {
        return match parse_start_tag(html, lt) {
            Some(start) => ScanStep::Tag(ParsedTag::Start(start)),
            None => ScanStep::Exhausted,
        };
    }
    ScanStep::Skip(lt + 1)
}

/// Byte offset just past the `>` closing a close tag whose attribute
/// region starts at `from`, honoring quoted values. `None` at EOF.
fn close_tag_end(html: &str, from: usize) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut j = from;
    while j < bytes.len() {
        match bytes[j] {
            q @ (b'"' | b'\'') => {
                let rel = html[j + 1..].find(q as char)?;
                j += rel + 2;
            }
            b'>' => return Some(j + 1),
            _ => j += 1,
        }
    }
    None
}

/// Sequential tag walker: yields real tags from an HTML string,
/// skipping comments, doctypes/bogus comments, and the raw-text bodies
/// of script/style/textarea/title (their contents are text, not
/// markup, so a `</div>` inside a script string must not end a
/// wrapping element). This is the piece that keeps element-end
/// searches DOM-faithful without a full parser.
struct TagScanner<'a> {
    html: &'a str,
    pos: usize,
    /// Close pattern (`</script`) whose body the next
    /// [`TagScanner::next_tag`] must skip before scanning for real tags.
    raw_until: Option<&'static str>,
}

impl<'a> TagScanner<'a> {
    fn new(html: &'a str) -> Self {
        Self::new_at(html, 0)
    }

    fn new_at(html: &'a str, pos: usize) -> Self {
        Self {
            html,
            pos,
            raw_until: None,
        }
    }

    /// Jump to `pos`. Used after removing an element: the element's
    /// body (raw text included) is behind the caller now, so any
    /// pending raw-text skip is dropped with it.
    fn seek(&mut self, pos: usize) {
        self.pos = pos;
        self.raw_until = None;
    }

    fn next_tag(&mut self) -> Option<ParsedTag> {
        let html = self.html;
        if let Some(pattern) = self.raw_until.take() {
            self.pos = skip_raw_text(html, self.pos, pattern);
        }
        while let Some(rel) = html.as_bytes()[self.pos..].iter().position(|&b| b == b'<') {
            let lt = self.pos + rel;
            match scan_step(html, lt) {
                ScanStep::Tag(tag) => {
                    self.pos = tag.end();
                    if let ParsedTag::Start(start) = &tag {
                        let name = &html[start.name_start..start.name_end];
                        // Raw-text bodies are skipped from the next call
                        // on, `/>` or not: HTML5 ignores the solidus here
                        // too, and the body is text either way.
                        if let Some(pattern) = raw_text_close_pattern(name) {
                            self.raw_until = Some(pattern);
                        }
                    }
                    return Some(tag);
                }
                ScanStep::Skip(to) => self.pos = to,
                ScanStep::Exhausted => {
                    self.pos = html.len();
                    return None;
                }
            }
        }
        None
    }
}

/// Byte offset where a raw-text body ends: just past its close tag, or
/// end-of-input when it never closes (the DOM consumes the rest).
fn skip_raw_text(html: &str, from: usize, pattern: &str) -> usize {
    match find_tag(html, pattern, from) {
        Some((_, name_end)) => find_tag_close(html, name_end).unwrap_or(html.len()),
        None => html.len(),
    }
}

/// The `</name` search pattern for a raw-text element (whose body is
/// text, not markup), or `None` for any other name.
fn raw_text_close_pattern(name: &str) -> Option<&'static str> {
    if name.eq_ignore_ascii_case("script") {
        Some("</script")
    } else if name.eq_ignore_ascii_case("style") {
        Some("</style")
    } else if name.eq_ignore_ascii_case("textarea") {
        Some("</textarea")
    } else if name.eq_ignore_ascii_case("title") {
        Some("</title")
    } else {
        None
    }
}

/// HTML void elements: no close tag exists, the element ends at the
/// start tag itself.
fn is_void_name(name: &str) -> bool {
    [
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
        "source", "track", "wbr",
    ]
    .iter()
    .any(|v| name.eq_ignore_ascii_case(v))
}

/// A tag-name byte: ASCII alphanumeric plus the `-`/`:`/`_` of custom
/// and namespaced element names (`<gpt-ad>`, `<o:p>`).
fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b':' || b == b'_'
}

/// CSS class-list semantics, as upstream's `.instapaper_ignore`
/// selector applies them: the value split on ASCII whitespace must
/// contain exactly `token`, case-sensitively.
fn class_tokens_contain(value: &str, token: &str) -> bool {
    value.split_ascii_whitespace().any(|t| t == token)
}

/// Resolve relative `src`/`href`/`srcset`/`poster` values (`/a.png`,
/// `//host/a.png`, `img/a.png`) against the article's address, as NNW does
/// with its base URL. Without this only absolute images loaded: the
/// `viaduct-img://` rewrite skips anything not starting with `http`, and
/// the pane's CSP blocks the relative fetch WebKit would make instead.
fn resolve_against_article(html: &str, base_uri: Option<&str>) -> String {
    match base_uri.and_then(|b| url::Url::parse(b).ok()) {
        Some(base) if matches!(base.scheme(), "http" | "https") => {
            crate::parser::html_url_resolver::resolving_relative_urls(html, &base)
        }
        _ => html.to_string(),
    }
}

/// Render an article with the NNW page-wrapper + theme. Two-pass macro
/// substitution (matches NNW): inner pass fills the article fields into
/// the theme template; outer pass fills the result, the theme stylesheet,
/// and the article's title and base URL into `page.html`. The body is
/// run through `extract_body_fragment` (some feeds embed a whole HTML
/// document as item content), `remove_instapaper_ignore_elements`
/// (NNW `d55c93376` #3501: nav chrome marked `instapaper_ignore` goes;
/// upstream's main.js is dead under our CSP), and
/// `sanitize_and_rewrite_image_srcs` so external `img` URLs become
/// `viaduct-img://` references and CSP can lock the pane down to our
/// scheme alone. The instapaper pass must precede sanitize: ammonia
/// strips the `class` attribute the scanner keys on.
pub fn render_themed(
    view: &webkit6::WebView,
    theme: Theme,
    mut subs: ArticleSubstitutions,
    base_uri: Option<&str>,
) {
    subs.body = sanitize_and_rewrite_image_srcs(&resolve_against_article(
        &remove_instapaper_ignore_elements(&extract_body_fragment(&subs.body)),
        base_uri,
    ));
    let title_for_outer = escape_html(&subs.title);
    let inner_subs = subs.into_map();
    let inner_html = render_with_macros(theme.template, &inner_subs);

    let mut outer_subs: HashMap<&'static str, String> = HashMap::with_capacity(4);
    outer_subs.insert("title", title_for_outer);

    // v2.0.0-pre6: effective accent — themes with a hard-coded
    // `accent_hex` (Sepia / Biblioteca / etc.) keep theirs; themes
    // with `accent_hex: None` (Adwaita) pick up the libadwaita
    // system accent (GNOME 47+ gnome-control-center setting).
    //
    // v2.3.0: also inject the user's article-font-scale and
    // article-line-height multipliers (read from GSettings, clamped
    // to schema range, expressed as fractions). The override stylesheet
    // applies them via `font-size: calc(1em * var(--article-font-scale))`
    // and `line-height: var(--article-line-height)` so theme rules
    // expressed in `em` / `rem` scale proportionally.
    // Phase 20c: no libadwaita system accent to fall back on. A theme with
    // `accent_hex: None` (Adwaita) now contributes no accent override; the
    // theme's own stylesheet colours apply. The Adwaita-theme accent is a
    // 20d decision (spec.md §12.3).
    let effective_accent = theme.accent_hex.map(|s| s.to_string());
    let (font_scale, line_height, reading_font, mono_font) = match crate::preferences::settings() {
        Some(s) => (
            crate::preferences::article_font_scale(&s),
            crate::preferences::article_line_height(&s),
            crate::preferences::font_serif(&s),
            crate::preferences::font_monospace(&s),
        ),
        None => (1.0, 1.0, String::new(), String::new()),
    };
    let mut root_decls = String::new();
    if let Some(hex) = effective_accent {
        root_decls.push_str(&format!("--accent-color: {};", hex));
    }
    root_decls.push_str(&format!(" --article-font-scale: {:.3};", font_scale));
    root_decls.push_str(&format!(" --article-line-height: {:.3};", line_height));
    let accent_root_css = format!(":root {{{} }}\n", root_decls);

    // v2.6.21 user font overrides for the reading pane. Built per-
    // render so a Preferences flip takes effect on the next theme
    // refresh. Layered after `VIADUCT_PANE_OVERRIDE_CSS` so the
    // user's choice wins over both theme styles and our scrollbar /
    // accent overrides. `!important` is necessary because byte-
    // perfect NNW theme stylesheets specify `body { font-family: … }`
    // with high specificity; without `!important` our later rule
    // doesn't override the theme's pinned family. Each rule is
    // emitted only when the corresponding GSetting is non-empty —
    // empty means "let the theme decide", which is the default.
    let mut user_font_css = String::new();
    if !reading_font.is_empty() {
        user_font_css.push_str(&format!(
            "body {{ font-family: \"{}\", inherit !important; }}\n",
            crate::preferences::css_escape(&reading_font)
        ));
    }
    if !mono_font.is_empty() {
        user_font_css.push_str(&format!(
            "code, pre, kbd, samp, tt {{ font-family: \"{}\", monospace !important; }}\n",
            crate::preferences::css_escape(&mono_font)
        ));
    }

    // Style cascade: accent custom property → bundled @font-face
    // rules (so themes can reference 'Atkinson Hyperlegible' etc.) →
    // byte-perfect NNW theme stylesheet → optional dark-mode
    // adaptation overlay (per-theme, hand-tuned prefers-color-scheme
    // block that activates when the system color scheme is dark) →
    // viaduct GTK-pane override → v2.6.21 user font overrides (last
    // so they win). Themes that adapt to dark mode internally
    // (Adwaita) or are dark-only (Tiqoe Dark) carry None for the
    // overlay slot.
    let style = match theme.dark_overlay {
        Some(overlay) => format!(
            "{}{}\n{}\n{}\n{}\n{}",
            accent_root_css,
            font_face_css(),
            theme.stylesheet,
            overlay,
            VIADUCT_PANE_OVERRIDE_CSS,
            user_font_css,
        ),
        None => format!(
            "{}{}\n{}\n{}\n{}",
            accent_root_css,
            font_face_css(),
            theme.stylesheet,
            VIADUCT_PANE_OVERRIDE_CSS,
            user_font_css,
        ),
    };
    outer_subs.insert("style", style);
    outer_subs.insert("baseURL", safe_article_url(base_uri.unwrap_or_default()));
    outer_subs.insert("body", inner_html);
    let final_html = render_with_macros(PAGE_HTML, &outer_subs);

    view.load_html(&final_html, base_uri);
}

/// Render plain HTML without a theme — used for the loading / no-selection
/// placeholder. Kept around in case future state needs a chrome-free pane.
#[allow(dead_code)]
pub fn render(view: &webkit6::WebView, html: &str, base_uri: Option<&str>) {
    view.load_html(html, base_uri);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Relative and protocol-relative images resolve against the article's
    /// address and then go through the image proxy like absolute ones.
    #[test]
    fn relative_images_resolve_against_the_article() {
        let html =
            r#"<p><img src="/a.png"><img src="//cdn.example.net/b.png"><img src="c.png"></p>"#;
        let out = sanitize_and_rewrite_image_srcs(&resolve_against_article(
            html,
            Some("https://blog.example.com/posts/1"),
        ));
        for absolute in [
            "https://blog.example.com/a.png",
            "https://cdn.example.net/b.png",
            "https://blog.example.com/posts/c.png",
        ] {
            assert!(
                out.contains(&encode_image_url(absolute)),
                "{absolute}: {out}"
            );
        }
        // No usable base: left as it was.
        assert_eq!(resolve_against_article(html, None), html);
        assert_eq!(resolve_against_article(html, Some("file:///tmp/x")), html);
    }

    #[test]
    fn openable_urls_allow_http_https_mailto_magnet() {
        assert!(is_openable_url("https://example.com/post"));
        assert!(is_openable_url("http://example.com/post"));
        assert!(is_openable_url(
            "mailto:someone@example.com?subject=Hi%20there"
        ));
        assert!(is_openable_url("HTTPS://EXAMPLE.COM/UPPER"));
        // magnet: joins the desktop allowlist (NNW `1307ca04e`).
        assert!(is_openable_url(
            "magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a&dn=example"
        ));
        assert!(is_openable_url(
            "MAGNET:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a"
        ));

        assert!(!is_openable_url("file:///home/bdkl/.zshrc"));
        assert!(!is_openable_url("javascript:alert(1)"));
        assert!(!is_openable_url("ftp://example.com/pub"));
        assert!(!is_openable_url("viaduct-img://i/https%3A%2F%2Fx"));
        assert!(!is_openable_url("unknown-scheme:thing"));
        assert!(!is_openable_url("/relative/path"));
    }

    // --- safe_article_url: feed-controlled URL fields into attributes ---

    #[test]
    fn safe_article_url_allows_web_urls_and_escapes_attribute_breakout() {
        // Web URLs pass through, with `&` correctly escaped for an
        // attribute context (decodes back to `&`).
        assert_eq!(
            safe_article_url("https://example.com/post?a=1&b=2"),
            "https://example.com/post?a=1&amp;b=2"
        );
        assert_eq!(
            safe_article_url("http://example.com/"),
            "http://example.com/"
        );

        // The breakout case: a crafted article URL on a web scheme can't
        // close the attribute and inject markup into the head; the
        // escaper neutralizes the quotes and angle brackets.
        let breakout = safe_article_url("https://x.com/a\"><script src=…>");
        assert!(!breakout.contains('"'));
        assert!(!breakout.contains('<'));
        assert!(!breakout.contains('>'));

        // Non-web schemes and garbage render as empty (empty is safe in
        // both href and <base href> contexts).
        assert_eq!(safe_article_url("javascript:alert(1)"), "");
        assert_eq!(safe_article_url("file:///etc/passwd"), "");
        assert_eq!(safe_article_url("mailto:x@y.z"), "");
        assert_eq!(safe_article_url("not a url"), "");
        assert_eq!(safe_article_url(""), "");
        assert_eq!(
            safe_article_url("   https://example.com/spaced  "),
            "https://example.com/spaced"
        );
    }

    // --- scrollbar-gutter: stable (NNW `808403b00`) ---

    #[test]
    fn pane_override_css_reserves_the_scrollbar_gutter() {
        // The rule rides on `html`, the scroll container, exactly as
        // upstream's core.css has it. Note: the `\`-continuations in the
        // const strip each line's source indentation, so the runtime
        // bytes carry none.
        assert!(VIADUCT_PANE_OVERRIDE_CSS.contains("html {\nscrollbar-gutter: stable;\n}"));
        // The gutter reservation must not come with losing the overflow
        // override: `hidden` here would clip long articles again (the
        // v1.1.0-pre1.6 bug that motivated this sheet).
        assert!(VIADUCT_PANE_OVERRIDE_CSS.contains("overflow: auto !important;"));
    }

    // --- content_includes_title (NNW `0937d656b`) ---
    #[test]
    fn content_includes_title_exact_match_only() {
        assert!(content_includes_title(Some("https://reactormag.com/feed/")));
        assert!(!content_includes_title(Some("https://reactormag.com/feed")));
        assert!(!content_includes_title(Some("https://example.com/feed/")));
        assert!(!content_includes_title(None));
    }

    // --- insert_paragraph_tags_if_needed (NNW `06ff4cbb6`, #5460) ---

    #[test]
    fn slashdot_paragraph_separation_inserts_p_tags() {
        let body = "<p>first para\n\nsecond para\n\nthird";
        let out =
            insert_paragraph_tags_if_needed(body, Some("https://slashdot.org/index.rss"), None);
        assert_eq!(out, "<p>first para<p>second para<p>third");
    }

    #[test]
    fn paragraph_separation_ignores_other_domains_and_missing_feed() {
        let body = "a\n\nb";
        assert_eq!(insert_paragraph_tags_if_needed(body, None, None), body);
        assert_eq!(
            insert_paragraph_tags_if_needed(body, Some("https://example.com/feed.rss"), None),
            body
        );
    }

    #[test]
    fn paragraph_separation_matches_subdomains_of_listed_hosts() {
        let out = insert_paragraph_tags_if_needed(
            "a\n\nb",
            Some("https://science.slashdot.org/rss"),
            None,
        );
        assert_eq!(out, "a<p>b");
    }

    #[test]
    fn paragraph_separation_matches_the_home_page_too() {
        // NNW `a44cfe13c`: a Slashdot feed subscribed through a proxy
        // (FeedBurner et al.) carries the proxy's feed URL; the home
        // page URL still identifies the site.
        let body = "a\n\nb";
        assert_eq!(
            insert_paragraph_tags_if_needed(
                body,
                Some("https://feedburner.example/slashdot"),
                None
            ),
            body
        );
        assert_eq!(
            insert_paragraph_tags_if_needed(
                body,
                Some("https://feedburner.example/slashdot"),
                Some("https://slashdot.org/")
            ),
            "a<p>b"
        );
    }

    // --- remove_stray_line_breaks_if_needed (NNW `9e21f5c09`, #5498) ---

    #[test]
    fn stray_line_breaks_removed_after_structural_tags() {
        // The MacRumors shape: `<br>` after every line, including where
        // a `<br>` can't legally sit (after `</li>`, after `</td>`). The
        // close-tag set deliberately excludes `</ul>`/`</ol>`/`</table>`:
        // a `<br>` right after those closes a whole block, a legal
        // between-blocks position, so upstream keeps it.
        let body = "<ul>\n<li>One</li><br>\n<li>Two</li>\n</ul>\n<br>\n<table>\n<tr><td>A</td><br></tr>\n</table>";
        let out = remove_stray_line_breaks_if_needed(body, Some("https://macrumors.com/rss"), None);
        assert_eq!(
            out,
            "<ul>\n<li>One</li>\n<li>Two</li>\n</ul>\n<br>\n<table>\n<tr><td>A</td></tr>\n</table>"
        );
    }

    #[test]
    fn stray_line_breaks_kept_where_content() {
        // After an *opening* <li>/<td>/<th> a <br> is content; so is a
        // <br> after ordinary tags (<p>) or bare text.
        let body = "<ul><li><br>lead</li></ul><p>para</p><br>text";
        let out = remove_stray_line_breaks_if_needed(body, Some("https://macrumors.com/"), None);
        assert_eq!(out, body);
    }

    #[test]
    fn stray_line_breaks_other_domains_untouched() {
        let body = "<ul><li>One</li><br></ul>";
        assert_eq!(
            remove_stray_line_breaks_if_needed(body, Some("https://example.com/feed"), None),
            body
        );
        assert_eq!(remove_stray_line_breaks_if_needed(body, None, None), body);
    }

    #[test]
    fn stray_line_breaks_case_insensitive_and_via_home_page() {
        // `<BR/>` matches; the home page URL triggers the special case
        // for proxied feeds too (`a44cfe13c`).
        let body = "<ol><li>a</li><BR/><li>b</li></ol>";
        let out = remove_stray_line_breaks_if_needed(
            body,
            Some("https://feedburner.example/macrumors"),
            Some("https://www.macrumors.com/"),
        );
        assert_eq!(out, "<ol><li>a</li><li>b</li></ol>");
    }

    #[test]
    fn stray_line_breaks_word_boundary_and_partial_tags_safe() {
        // `<ultra>` must not match `ul`; `<brown>` must not match `br`;
        // an unterminated structural tag leaves everything untouched.
        let body = "<ultra><li>x</li></ultra><brown>text";
        assert_eq!(
            remove_stray_line_breaks_if_needed(body, Some("https://macrumors.com/"), None),
            body
        );
        let unterminated = "<table <br>rows";
        assert_eq!(
            remove_stray_line_breaks_if_needed(unterminated, Some("https://macrumors.com/"), None),
            unterminated
        );
    }

    #[test]
    fn paragraph_separation_requires_two_returns() {
        let body = "only\none\nnewline";
        assert_eq!(
            insert_paragraph_tags_if_needed(body, Some("https://slashdot.org/rss"), None),
            body
        );
    }

    #[test]
    fn paragraph_separation_handles_crlf_and_trailing_whitespace() {
        // The run consumes \r\n plus trailing spaces/tabs, mirroring the
        // regex `(\r?\n[ \t]*){2,}`; a lone \r is not a line end.
        let body = "one\r\n  \r\n\ttwo";
        let out = insert_paragraph_tags_if_needed(body, Some("https://slashdot.org/rss"), None);
        assert_eq!(out, "one<p>two");
        let lone_cr = "one\rtwo";
        assert_eq!(
            insert_paragraph_tags_if_needed(lone_cr, Some("https://slashdot.org/rss"), None),
            lone_cr
        );
    }

    // --- extract_body_fragment (NNW `85e527b0a`, #3008) ---

    #[test]
    fn full_document_yields_body_fragment_only() {
        let html = "<!doctype html>\n\
                    <html xmlns=\"http://www.w3.org/1999/xhtml\">\n\
                    <head><style>body {{ background: #FAFAFA; }}</style></head>\n\
                    <body style=\"background-color: #FAFAFA;margin: 0;\"><p>Newsletter content</p></body>\n\
                    </html>";
        assert_eq!(extract_body_fragment(html), "<p>Newsletter content</p>");
    }

    #[test]
    fn uppercase_body_tag() {
        let html = r#"<HTML><BODY BGCOLOR="white"><p>x</p></BODY></HTML>"#;
        assert_eq!(extract_body_fragment(html), "<p>x</p>");
    }

    #[test]
    fn unclosed_body_runs_to_end() {
        let html = r#"<html><body class="c"><p>one</p><p>two</p>"#;
        assert_eq!(extract_body_fragment(html), "<p>one</p><p>two</p>");
    }

    #[test]
    fn document_without_body_tag_loses_wrapper() {
        let html =
            r#"<!DOCTYPE html><html lang="en"><head><title>t</title></head><p>content</p></html>"#;
        assert_eq!(extract_body_fragment(html), "<p>content</p>");
    }

    #[test]
    fn doctype_only_prefix_is_removed() {
        let html = "<!doctype html><p>content</p>";
        assert_eq!(extract_body_fragment(html), "<p>content</p>");
    }

    #[test]
    fn embedded_document_keeps_surrounding_content() {
        // NASA's feeds embed whole documents partway through an article;
        // the body tag belongs to the embedded document, so the article
        // is everything around it (NNW `2569b5a41`, #5640).
        let html = concat!(
            r#"<img src="hero.jpg"><p>Article text.</p>"#,
            r#"<!DOCTYPE html PUBLIC "-//W3C//DTD HTML 4.0 Transitional//EN" "http://www.w3.org/TR/REC-html40/loose.dtd">"#,
            r#"<html><body><h2>Details</h2></body></html>"#,
            r#"<p>Related Terms</p>"#,
        );
        assert_eq!(
            extract_body_fragment(html),
            r#"<img src="hero.jpg"><p>Article text.</p><h2>Details</h2><p>Related Terms</p>"#
        );
    }

    #[test]
    fn plain_fragment_is_unchanged() {
        let html = "<p>Just a normal article <b>fragment</b>.</p>";
        assert_eq!(extract_body_fragment(html), html);
    }

    #[test]
    fn header_element_is_not_mistaken_for_head() {
        // `<header` must not satisfy the `<head` tag search: its content
        // must survive wrapper removal.
        let html = "<html><header><h1>Site</h1></header><p>content</p></html>";
        assert_eq!(
            extract_body_fragment(html),
            "<header><h1>Site</h1></header><p>content</p>"
        );
    }

    // --- remove_instapaper_ignore_elements (NNW `d55c93376`, #3501) ---

    #[test]
    fn instapaper_ignore_element_is_removed_whole() {
        let html =
            r#"<div class="instapaper_ignore"><p>nav</p><a href="/">menu</a></div><p>body</p>"#;
        assert_eq!(remove_instapaper_ignore_elements(html), "<p>body</p>");
    }

    #[test]
    fn instapaper_ignore_token_among_others_is_removed() {
        // The coco.html pullquote shape upstream fixed for (#3501).
        let html = r#"<aside class="pullquote instapaper_ignore">quote</aside><p>text</p>"#;
        assert_eq!(remove_instapaper_ignore_elements(html), "<p>text</p>");
        let html = r#"<aside class='instapaper_ignore pullquote'>quote</aside><p>text</p>"#;
        assert_eq!(remove_instapaper_ignore_elements(html), "<p>text</p>");
    }

    #[test]
    fn instapaper_ignore_match_is_exact_token_case_sensitive() {
        // The CSS class selector upstream queries with matches whole
        // tokens, case-sensitively: prefixes, suffixes, and case
        // variants are different classes.
        for html in [
            r#"<div class="instapaper_ignore-x">a</div>b"#,
            r#"<div class="xinstapaper_ignore">a</div>b"#,
            r#"<div class="Instapaper_Ignore">a</div>b"#,
        ] {
            assert_eq!(remove_instapaper_ignore_elements(html), html);
        }
    }

    #[test]
    fn multiple_ignore_elements_are_removed() {
        let html = "<p>a</p><nav class=\"instapaper_ignore\">n1</nav><p>b</p>\
                    <div class=\"instapaper_ignore\">n2</div><p>c</p>";
        assert_eq!(
            remove_instapaper_ignore_elements(html),
            "<p>a</p><p>b</p><p>c</p>"
        );
    }

    #[test]
    fn nested_ignore_elements_are_removed_once() {
        let html =
            r#"<div class="instapaper_ignore"><div class="instapaper_ignore">x</div>y</div>keep"#;
        assert_eq!(remove_instapaper_ignore_elements(html), "keep");
    }

    #[test]
    fn same_name_nesting_needs_the_matching_close() {
        // The inner same-name div must not end the outer element early:
        // "tail" is inside the ignored subtree, "keep" is not.
        let html = r#"<div class="instapaper_ignore"><div>x</div>tail</div>keep"#;
        assert_eq!(remove_instapaper_ignore_elements(html), "keep");
    }

    #[test]
    fn close_tag_inside_script_text_does_not_end_the_element() {
        let html =
            r#"<div class="instapaper_ignore"><script>var s = "</div>";</script></div><p>keep</p>"#;
        assert_eq!(remove_instapaper_ignore_elements(html), "<p>keep</p>");
    }

    #[test]
    fn class_inside_comment_is_not_matched() {
        let html = r#"<!-- <div class="instapaper_ignore">x</div> --><p>keep</p>"#;
        assert_eq!(remove_instapaper_ignore_elements(html), html);
    }

    #[test]
    fn void_and_self_closing_ignore_elements_end_at_the_tag() {
        let html = r#"<img class="instapaper_ignore" src="https://x/i.png">keep"#;
        assert_eq!(remove_instapaper_ignore_elements(html), "keep");
        let html = r#"<hr class="instapaper_ignore"/>keep"#;
        assert_eq!(remove_instapaper_ignore_elements(html), "keep");
    }

    #[test]
    fn tag_and_attribute_names_are_case_insensitive() {
        let html = r#"<DIV CLASS="instapaper_ignore">x</DIV>keep"#;
        assert_eq!(remove_instapaper_ignore_elements(html), "keep");
    }

    #[test]
    fn unquoted_class_value_is_matched() {
        let html = r#"<div class=instapaper_ignore>x</div>keep"#;
        assert_eq!(remove_instapaper_ignore_elements(html), "keep");
    }

    #[test]
    fn unterminated_ignore_element_is_left_untouched() {
        let html = r#"<div class="instapaper_ignore"><p>cruft and more cruft"#;
        assert_eq!(remove_instapaper_ignore_elements(html), html);
    }

    #[test]
    fn unterminated_class_quote_is_left_untouched() {
        let html = r#"<p>a</p><div class="instapaper_ignore>text"#;
        assert_eq!(remove_instapaper_ignore_elements(html), html);
    }

    #[test]
    fn well_formed_sibling_survives_a_malformed_neighbor() {
        // The unterminated element stays (leaving untouched beats
        // guessing); a later well-formed one is still removed.
        let html =
            r#"<div class="instapaper_ignore">unclosed <aside class="instapaper_ignore">x</aside>"#;
        assert_eq!(
            remove_instapaper_ignore_elements(html),
            r#"<div class="instapaper_ignore">unclosed "#
        );
    }

    #[test]
    fn body_without_the_token_is_returned_verbatim() {
        let html = r#"<p>plain <b>article</b> &amp; nothing else</p>"#;
        assert_eq!(remove_instapaper_ignore_elements(html), html);
    }

    #[test]
    fn macro_substitutes_known_keys() {
        let mut m = HashMap::new();
        m.insert("name", "Brandon".to_string());
        m.insert("place", "Toronto".to_string());
        let out = render_with_macros("Hello [[name]] from [[place]]!", &m);
        assert_eq!(out, "Hello Brandon from Toronto!");
    }

    #[test]
    fn macro_leaves_unknown_keys_as_literal() {
        let m = HashMap::new();
        let out = render_with_macros("Hello [[name]]!", &m);
        assert_eq!(out, "Hello [[name]]!");
    }

    #[test]
    fn macro_handles_unmatched_open() {
        let m = HashMap::new();
        let out = render_with_macros("Hello [[ no close", &m);
        assert_eq!(out, "Hello [[ no close");
    }

    #[test]
    fn macro_substitutes_adjacent_keys() {
        let mut m = HashMap::new();
        m.insert("a", "X".to_string());
        m.insert("b", "Y".to_string());
        assert_eq!(render_with_macros("[[a]][[b]]", &m), "XY");
    }

    #[test]
    fn html_escape_covers_amp_lt_gt_quotes() {
        assert_eq!(
            escape_html("a & b < c > d \"e\" 'f'"),
            "a &amp; b &lt; c &gt; d &quot;e&quot; &#39;f&#39;"
        );
    }

    #[test]
    fn all_themes_load() {
        // Compile-time check — if any include_str! fails the build breaks.
        // This just asserts the registry shape didn't drift.
        assert_eq!(THEMES.len(), 9, "Adwaita + 8 NNW themes");
        for t in THEMES {
            assert!(!t.template.is_empty(), "{}: template empty", t.id);
            assert!(!t.stylesheet.is_empty(), "{}: stylesheet empty", t.id);
        }
        assert_eq!(theme_by_id("sepia").id, "sepia");
        assert_eq!(theme_by_id("adwaita").id, "adwaita");
        // Adwaita opts out of accent override.
        assert!(theme_by_id("adwaita").accent_hex.is_none());
        // Sepia carries an accent.
        assert!(theme_by_id("sepia").accent_hex.is_some());
        // Unknown id falls back to first registered theme (Adwaita).
        assert_eq!(theme_by_id("nope").id, "adwaita");
    }
}
