#![doc(html_root_url = "https://docs.rs/rustfm-scraper/0.1.0")]
//! # rustfm-scraper
//!
//! Command line application that uses the Last.fm API (specifically the
//! [`user.getRecentTracks`](https://www.last.fm/api/show/user.getRecentTracks) endpoint)
//! to download the listening history for a given user and saves the data locally to a file.
//!
//! In order to run this application, you will need to generate your own [API Key](https://www.last.fm/api).
//!
//! # Example usage
//!
//! To download the configured account's listening history,
//! use the `fetch` command. This will call the `user.getRecentTracks` endpoint using the default values
//! for each parameter.
//!
//! ```shell
//! rustfm-scraper fetch
//! ```
//!

pub mod application;
pub mod cli;
pub mod domain;
pub mod infrastructure;
