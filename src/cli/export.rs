use std::path::PathBuf;

use clap::{Args, Subcommand};

/// Export saved SQLite listening history to external destinations
#[derive(Args)]
pub struct Export {
    #[command(subcommand)]
    pub destination: ExportDestination,
    /// Beginning timestamp of the export range, in UNIX seconds
    #[arg(long, global = true)]
    pub from: Option<i64>,
    /// End timestamp of the export range, in UNIX seconds
    #[arg(long, global = true)]
    pub to: Option<i64>,
    /// Plan the export without writing to the destination or ledger
    #[arg(long, global = true)]
    pub dry_run: bool,
    /// Ignore completed-items state for this destination and export everything again
    #[arg(long, global = true)]
    pub fresh: bool,
    /// Confirm public destination writes without an interactive prompt
    #[arg(long, global = true)]
    pub yes: bool,
}

#[derive(Subcommand)]
pub enum ExportDestination {
    /// Write Koito v1 import JSON files, or use its ListenBrainz-compatible API
    Koito(KoitoExport),
    /// Publish `fm.teal.feed.play` records to an ATProto PDS
    Teal(TealExport),
}

#[derive(Args)]
pub struct KoitoExport {
    /// Directory for Koito import JSON files (defaults to `<data-dir>/exports/koito`)
    #[arg(long, conflicts_with = "api_url")]
    pub output_dir: Option<PathBuf>,
    /// Koito server base URL; when set, use the ListenBrainz-compatible import API
    #[arg(long, conflicts_with = "output_dir")]
    pub api_url: Option<String>,
}

#[derive(Args)]
pub struct TealExport {
    /// ATProto DID; defaults to `RUSTFM_TEAL_DID`
    #[arg(long)]
    pub did: Option<String>,
    /// PDS base URL; defaults to `RUSTFM_TEAL_PDS`
    #[arg(long)]
    pub pds_url: Option<String>,
    /// Log out and remove the stored teal.fm OAuth session
    #[arg(long)]
    pub logout: bool,
}

#[cfg(test)]
mod tests {
    use clap::{CommandFactory, Parser, error::ErrorKind};

    use crate::cli::Opts;

    #[test]
    fn koito_rejects_api_url_and_output_dir_together() {
        let err = Opts::try_parse_from([
            "rustfm-scraper",
            "export",
            "koito",
            "--api-url",
            "https://koito.example",
            "--output-dir",
            "./koito-out",
        ])
        .err()
        .expect("conflicting Koito flags must be rejected");
        assert_eq!(err.kind(), ErrorKind::ArgumentConflict);
    }

    #[test]
    fn export_help_describes_command_and_default_koito_output_dir() {
        let mut cmd = Opts::command();
        let root_help = cmd.render_help().to_string();
        assert!(
            !root_help.contains("Options shared by all outbound history export destinations"),
            "root help should describe the export subcommand, not its Options struct:\n{root_help}"
        );

        let koito_cmd = cmd
            .find_subcommand_mut("export")
            .unwrap()
            .find_subcommand_mut("koito")
            .unwrap();
        let koito_help = koito_cmd.render_help().to_string();
        assert!(
            koito_help.contains("exports/koito"),
            "koito help should document the default exports/koito subdirectory:\n{koito_help}"
        );
    }
}
