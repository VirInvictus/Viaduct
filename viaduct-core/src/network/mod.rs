// Copyright (c) 2002-2026 Brent Simmons, Ranchero Software
// Copyright (c) 2026 Brandon LaRocque
// Licensed under the MIT License. See LICENSE in the project root for details.

// Network layer for fetching feeds and images
pub mod activity;
pub mod background;
pub mod cache;
pub mod cache_sweep;
pub mod credentials;
pub mod favicon_discovery;
pub mod feed_discovery;
pub mod fetcher;
pub mod http;
pub mod inoreader;
pub mod miniflux;
pub mod video_thumbs;

pub use cache::{ImageCache, color_for};
pub use fetcher::{AccountRefresher, Fetcher};
