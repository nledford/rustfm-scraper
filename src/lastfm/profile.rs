use anyhow::{Context, Result, anyhow};

use crate::domain::UserProfile;
use crate::models::ApiResponse;
use crate::models::user::UserResponse;

pub async fn fetch_profile(username: &str, api_key: &str) -> Result<UserProfile> {
    let url = format!(
        "https://ws.audioscrobbler.com/2.0/?method={method}&user={user}&api_key={api_key}&format=json",
        method = "user.getInfo",
        user = username,
        api_key = api_key
    );
    let user_response = reqwest::get(&url)
        .await?
        .json::<ApiResponse<UserResponse>>()
        .await?;

    let user = match user_response {
        ApiResponse::Success(user_response) => user_response.user,
        ApiResponse::Failure(error) => return Err(anyhow!("{}", error.message)),
    };

    let play_count = user
        .play_count
        .parse()
        .context("Last.fm returned an invalid play count")?;

    Ok(UserProfile {
        name: user.name,
        play_count,
    })
}
