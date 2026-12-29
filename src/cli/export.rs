use std::path::PathBuf;

use clap::{Args, Subcommand};

/// Options shared by all outbound history export destinations.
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
    /// Directory for Koito import JSON files (defaults to the app data directory)
    #[arg(long)]
    pub output_dir: Option<PathBuf>,
    /// Koito server base URL; when set, use the ListenBrainz-compatible import API
    #[arg(long)]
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
