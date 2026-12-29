#[cfg(test)]
mod tests {
    use assert_cmd::cargo::cargo_bin_cmd;

    #[test]
    fn test_no_args() {
        cargo_bin_cmd!("rustfm-scraper").assert().failure();
    }
}
