use serde::Deserialize;

#[derive(Deserialize)]
pub struct UserResponse {
    pub user: User,
}

#[derive(Deserialize, Default)]
pub struct Registered {
    #[serde(default)]
    pub unixtime: String,
}

/// Response to a `user.getInfo` request.
#[derive(Deserialize, Default)]
pub struct User {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(rename = "playcount", default)]
    pub play_count: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub registered: Option<Registered>,
}
