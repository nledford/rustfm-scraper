rustfm-scraper
=============

[![Latest Version](https://img.shields.io/crates/v/rustfm-scraper.svg)](https://crates.io/crates/rustfm-scraper)
[![Rust](https://github.com/nledford/rustfm-scraper/actions/workflows/rust.yml/badge.svg?branch=main)](https://github.com/nledford/rustfm-scraper/actions)
[![MSRV](https://img.shields.io/badge/MSRV-1.101-blue)](https://github.com/nledford/rustfm-scraper/blob/main/Cargo.toml)
[![License](https://img.shields.io/crates/l/rustfm-scraper.svg)](https://github.com/nledford/rustfm-scraper#license)
[![Docs](https://img.shields.io/badge/docs-GitHub%20Pages-blue)](https://nledford.github.io/rustfm-scraper/)

*rustfm-scraper* is a command-line application that downloads your listening history from Last.fm and stores it locally on your computer.

## Install

Install via `cargo`:

```sh
cargo install rustfm-scraper
```

or Homebrew (macOS and x86_64 Linux):

```sh
brew tap nledford/rustfm-scraper
brew install rustfm-scraper
```

## Usage

The first run prompts for a Last.fm API key, default username, and storage format (CSV, JSON, or SQLite). Configuration is saved to your platform config directory. The database or export is saved under the platform data directory (`rustfm_scraper/`), not the current working directory; `RUSTFM_DATA_DIR` overrides that location for portable backups and tests.

```sh
rustfm-scraper config print
rustfm-scraper fetch
rustfm-scraper stats
rustfm-scraper config update
rustfm-scraper export koito
rustfm-scraper export teal --did did:plc:example --yes
rustfm-scraper update --check
rustfm-scraper update
```

The data directory contains `rustfm-scraper.db` (normalized single-account SQLite schema) or `rustfm-scraper.csv`/`rustfm-scraper.json` (versioned export schema 1). Outbound export to Koito and teal.fm uses the SQLite history and is documented in [docs/EXPORT.md](docs/EXPORT.md). teal.fm uses browser OAuth with OS keyring storage by default, with `RUSTFM_TEAL_ACCESS_TOKEN` preserved for automation. `RUSTFM_TIMEZONE` overrides the timezone used for statistics; local dates are derived from stored UTC instants.

## Data attribution

Listening history is retrieved from Last.fm. Data provided by [Last.fm](https://www.last.fm). Use of Last.fm data is subject to the [Last.fm API Terms of Service](https://www.last.fm/api/tos).

## License

The source code in this repository is dual-licensed under either of:

- [MIT License](LICENSE)
- [Apache License, Version 2.0](LICENSE-APACHE)

You may choose either license for your use. Contributions are accepted under the same dual-license terms unless explicitly stated otherwise.

The MIT and Apache-2.0 licenses cover this project's source code only. Last.fm data, API responses, listening history, and the Last.fm name or trademark are not covered by these licenses and remain subject to [Last.fm's terms](https://www.last.fm/api/tos).

## Updates

Installed binaries can check GitHub Releases and self-update in place:

```sh
rustfm-scraper update --check
rustfm-scraper update
```

The updater selects the release archive for the current target, verifies the GitHub asset digest and the release `SHA256SUMS`, and replaces the running binary. Use `--yes` for non-interactive updates. Container and package-manager installs should be updated through their normal channels.

## Releases

Release versions follow [SemVer 2.0.0](https://semver.org/) and are automated with [release-plz](https://release-plz.dev/). See [docs/RELEASING.md](docs/RELEASING.md) for versioning rules, release-plz setup, binary/package artifacts, GHCR container images, verification, and rollback/yank procedures.

## Development

The project uses `just` for local commands and follows a hexagonal architecture with pure domain, application use cases, and infrastructure adapters. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/SCHEMA.md](docs/SCHEMA.md), [docs/GLOSSARY.md](docs/GLOSSARY.md), and [docs/INVARIANTS.md](docs/INVARIANTS.md), and [docs/TESTING.md](docs/TESTING.md), and [docs/RELEASING.md](docs/RELEASING.md).

```sh
just check
just test
just test-bdd
just check-boundaries
just test-property
just mutants
just msrv
just verify
```
