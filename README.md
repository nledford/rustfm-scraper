rustfm-scraper
=============

[![Latest Version](https://img.shields.io/crates/v/rustfm-scraper.svg)](https://crates.io/crates/rustfm-scraper)
[![Rust](https://github.com/nledford/rustfm-scraper/actions/workflows/rust.yml/badge.svg?branch=main)](https://github.com/nledford/rustfm-scraper/actions)

*rustfm-scraper* is a command-line application that downloads your listening history from Last.fm and stores it locally on your computer.

## Install

Install via `cargo`:

```sh
cargo install rustfm-scraper
```

## Usage

The first run prompts for a Last.fm API key, default username, and storage format (CSV, JSON, or SQLite). Configuration is saved to your platform config directory.

```sh
rustfm-scraper config print
rustfm-scraper fetch [USERNAME]
rustfm-scraper stats [USERNAME]
rustfm-scraper config update
```

Scrobbles are saved as `<username>.csv`, `<username>.json`, or `<username>.db` in the current directory.

## Development

The project uses `just` for local commands and follows a hexagonal architecture with pure domain, application use cases, and infrastructure adapters. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/GLOSSARY.md](docs/GLOSSARY.md), and [docs/INVARIANTS.md](docs/INVARIANTS.md).

```sh
just check
just test
just test-bdd
just check-boundaries
just verify
```
