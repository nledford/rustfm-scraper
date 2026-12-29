use crate::application::FetchRequest;
use crate::application::config::Config;
use crate::cli::Fetch;

/// Converts parsed CLI arguments and config into a fetch use-case request.
pub fn request(f: Fetch, config: &Config) -> FetchRequest {
    FetchRequest {
        username: f.username.unwrap_or(config.default_username.clone()),
        page: f.page,
        limit: f.limit,
        from: f.from,
        to: f.to,
        new_file: f.new_file,
        current_day: f.current_day,
    }
}
