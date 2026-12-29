/// A Last.fm user's profile facts used by the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserProfile {
    pub name: String,
    pub play_count: i32,
}
