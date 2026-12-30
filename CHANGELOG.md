# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [3.0.1](https://github.com/nledford/rustfm-scraper/compare/v3.0.0...v3.0.1) - 2026-12-30

### Fixed

- *(cli)* make Koito file ledger portable and align options and wording ([#139](https://github.com/nledford/rustfm-scraper/pull/139))

### Other

- *(rust)* document refactored modules and add rustdoc examples
- *(storage)* split sqlite adapter modules
- *(cli)* split binary command handlers from main

## [3.0.0](https://github.com/nledford/rustfm-scraper/compare/v2.0.2...v3.0.0) - 2026-12-29

### Added

- *(packaging)* add Homebrew tap formula automation
- *(cli)* add GitHub Releases self-update command ([#122](https://github.com/nledford/rustfm-scraper/pull/122))

## [2.0.2](https://github.com/nledford/rustfm-scraper/compare/v2.0.1...v2.0.2) - 2026-12-29

### Fixed

- *(security)* remove vulnerable rsa 0.9 from dependency graph

### Other

- *(release)* enforce single release-cutting path
- *(release)* build container natively with cargo-chef cache

## [2.0.1](https://github.com/nledford/rustfm-scraper/compare/v2.0.0...v2.0.1) - 2026-12-29

### Fixed

- *(ci)* provide required toolchain input to rust-toolchain action
- *(docker)* add OCI labels and pass release version

### Other

- update GitHub Actions and Docker Rust builder

## [2.0.0](https://github.com/nledford/rustfm-scraper/compare/v1.0.1...v2.0.0) - 2026-12-29

### Added

- *(teal)* add ATProto OAuth and OS keyring credential storage

### Fixed

- *(release)* repair container, Windows, and macOS ARM builds

### Other

- *(msrv)* track current stable Rust 1.101
- *(release-plz)* allow manual workflow dispatch
- *(release)* trigger artifact workflow after release-plz creates a tag

## [1.0.1](https://github.com/nledford/rustfm-scraper/compare/v1.0.0...v1.0.1) - 2026-12-29

### Other

- *(release-plz)* remove duplicate job-level concurrency group
