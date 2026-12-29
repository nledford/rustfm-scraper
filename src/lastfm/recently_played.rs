use std::time;

use anyhow::{Context, Result, anyhow};
use futures::stream::{self, StreamExt, TryStreamExt};
use indicatif::ProgressBar;

use crate::domain::UserProfile;
use crate::lastfm;
use crate::models::ApiResponse;
use crate::models::recent_tracks::{Attr, RecentTracksResponse, Track};

const MAX_RETRIES: usize = 5;

pub async fn fetch_tracks(
    user: &UserProfile,
    api_key: &str,
    page: i32,
    limit: i32,
    from: i64,
    to: i64,
) -> Result<Vec<Track>> {
    println!("\nFetching metadata...");
    let metadata = fetch_tracks_metadata(user, api_key, page, limit, from, to).await?;

    if metadata.single_page() && metadata.single_track() {
        println!("Fetching one new track...");
    } else if metadata.single_page() {
        println!(
            "Fetching {} tracks from one page...",
            metadata.total_tracks()
        );
    } else {
        println!(
            "Fetching {} tracks from {} pages...",
            metadata.total_tracks(),
            metadata.total_pages()
        );
    }

    let urls: Vec<String> = (1..=metadata.total_pages())
        .map(|p| lastfm::build_request_url(user, api_key, p, limit, from, to))
        .collect();

    let client = reqwest::Client::builder()
        .timeout(time::Duration::from_secs(60))
        .build()?;

    let bar = ProgressBar::new(metadata.total_pages() as u64);
    let mut tracks: Vec<Track> = stream::iter(urls)
        .map(|url| {
            let client = client.clone();
            let bar = bar.clone();
            async move {
                let tracks = fetch_page(&url, &client).await?;
                bar.inc(1);
                Ok::<_, anyhow::Error>(tracks)
            }
        })
        .buffer_unordered(lastfm::PARALLEL_REQUESTS)
        .try_collect::<Vec<Vec<Track>>>()
        .await?
        .into_iter()
        .flatten()
        .collect();

    bar.finish();

    println!("Removing `Now Playing` track, if one exists...");
    tracks.retain(|t| !t.now_playing());

    Ok(tracks)
}

pub async fn fetch_page(url: &str, client: &reqwest::Client) -> Result<Vec<Track>> {
    let mut last_error = None;

    for _ in 0..MAX_RETRIES {
        let result = async {
            let resp = client.get(url).send().await?;
            let recent_tracks = resp.json::<RecentTracksResponse>().await?;
            Ok::<_, anyhow::Error>(recent_tracks.recent_tracks.tracks)
        }
        .await;

        match result {
            Ok(tracks) => return Ok(tracks),
            Err(err) => last_error = Some(err),
        }
    }

    let err = last_error.unwrap_or_else(|| anyhow!("Failed to fetch page"));
    Err(err).with_context(|| format!("Failed to fetch tracks from `{url}`"))
}

pub async fn fetch_tracks_metadata(
    user: &UserProfile,
    api_key: &str,
    page: i32,
    limit: i32,
    from: i64,
    to: i64,
) -> Result<Attr> {
    let url = lastfm::build_request_url(user, api_key, page, limit, from, to);
    let response: ApiResponse<RecentTracksResponse> = reqwest::get(&url).await?.json().await?;
    let attr = match response {
        ApiResponse::Success(recent_tracks_response) => recent_tracks_response.recent_tracks.attr,
        ApiResponse::Failure(error) => return Err(anyhow!("{}", error.message)),
    };

    Ok(attr)
}
