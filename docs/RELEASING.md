# Releasing

`rustfm-scraper` uses **SemVer 2.0.0** with `Cargo.toml` as the single version source. A release has one version `X.Y.Z` represented by:

- `Cargo.toml` version `X.Y.Z`
- annotated Git tag `vX.Y.Z`
- crates.io version `X.Y.Z`
- GitHub Release tagged `vX.Y.Z`
- binary archives `rustfm-scraper-<version>-<target>.<ext>`
- container images `ghcr.io/nledford/rustfm-scraper:<tag>`

## Baseline and published history

The crates.io history currently ends at `0.2.23` (2021), with no Git tags or GitHub Releases. The repository baseline is set to **`1.0.0`** for the first stable release. This baseline is intentional: the current CLI, library, SQLite schema, export schema, and destination adapters are the 1.x compatibility starting point.

Do not reuse or republish a version. crates.io versions and Git tags are immutable; if a broken release must be withdrawn, yank it on crates.io and publish a new patch version. See [Yanking and rollback](#yanking-and-rollback).

## Compatibility contracts

| Contract | Stable at 1.x? | Versioning owner |
|---|---|---|
| Public Rust API (`src/lib.rs` and public modules) | Yes | Package `MAJOR.MINOR.PATCH` |
| CLI commands, flags, exit codes, config/env semantics | Yes | Package `MAJOR.MINOR.PATCH` |
| Human-readable prose output | Mostly; avoid scripting against it | Package patch/minor, with release notes |
| SQLite schema/migrations (`_sqlx_migrations`) | Yes | Migration number + package policy |
| CSV/JSON export format (`schema_version`) | Yes | Export schema version + package policy |
| Koito/teal.fm wire formats | External contracts | Pin fixtures; package policy + adapter version notes |

Public Rust API includes every supported `pub` item in the library. Narrow modules/items to `pub(crate)` when they are not intended as API. SQLite migration numbers and `EXPORT_SCHEMA_VERSION` are independent from the package version.

## Version bump rules

| Change | Bump |
|---|---|
| Remove/rename public Rust item, change signature, add required trait method, remove feature flag | **Major** |
| Remove/rename CLI command/flag, change exit-code semantics, change required config fields, rename env variables | **Major** |
| Incompatible CSV/JSON header or semantics, destructive SQLite migration, data-loss risk | **Major** (and bump schema/export version) |
| New command/flag/destination, optional config field, optional export field with backward-compatible readers, additive migration | **Minor** |
| Bug/security/performance fix, documentation, tests, internal refactor, dependency update preserving behavior | **Patch** |
| Raising MSRV (currently latest stable Rust 1.101) | **Minor**, with release-note notice |
| External schema/lexicon update preserving old behavior | **Minor**; **Major** if users must migrate |

- **Config:** new fields must be optional with serde defaults; removing/renaming fields is major. Add a config schema version when a migration is needed.
- **CSV/JSON:** strict headers mean adding a column can break old readers. Bump `EXPORT_SCHEMA_VERSION` and document compatibility; treating incompatible export changes as major is preferred.
- **SQLite:** never edit an existing migration. Add new migration files; automatic upgrades must preserve data. Destructive migrations require major and a backup/migration path.
- **Deprecations:** mark Rust APIs with `#[deprecated]` and keep CLI aliases/warnings for at least one minor release before removal.
- **MSRV:** 1.101 (current latest stable Rust) is the enforced minimum. The project tracks the latest stable Rust; raising it is a minor release with notice and must keep the MSRV CI job green.

## Pre-releases

Use SemVer pre-release identifiers:

```text
1.2.3-alpha.1
1.2.3-beta.1
1.2.3-rc.1
1.2.3
```

- crates.io pre-releases are not selected by default.
- GitHub Releases for pre-releases are marked `prerelease`.
- Container tags for pre-releases are exact (`X.Y.Z-rc.1`) plus `next`/`edge`; never `latest`, `X`, or `X.Y`.
- Run at least one `rc` cycle before a major release and exercise install/upgrade paths.

## Release-plz workflow

`.github/workflows/release-plz.yml` runs on pushes to `main`:

1. `release-plz-pr` opens/updates a release PR with the next version, `Cargo.toml`/`Cargo.lock`, and `CHANGELOG.md` generated from Conventional Commits.
2. `release-plz release` publishes only when a release PR is merged (`release_always = false`). It creates the matching `vX.Y.Z` tag and GitHub Release, then runs `cargo publish`.

Configuration lives in `release-plz.toml`. The workflow is fork-safe (`github.repository_owner == 'nledford'`), uses `fetch-depth: 0`, pins action SHAs, and gives the release job only the permissions needed for publishing.

**Release invariant:** there is exactly one release-cutting path. Merge a `release-plz` release PR on `main`; `release-plz` is the sole creator of version tags and GitHub Releases. Its release job then dispatches `.github/workflows/release.yml` to build artifacts and publish the container. `.github/workflows/release.yml` has no tag-push trigger, so manually pushing a tag cannot publish a second artifact set. Manual `workflow_dispatch` of `release.yml` is recovery-only for an existing `release-plz` tag.

### First crates.io release / authentication

- crates.io trusted publishing requires an initial version to be published manually (or with a token) for the crate; configure trusted publishing for repository `nledford/rustfm-scraper` and workflow `release-plz.yml` afterward.
- Until trusted publishing is configured, add a repository secret `CARGO_REGISTRY_TOKEN` with `publish-new`/`publish-update` scopes. Never expose this secret to pull-request workflows or forks.
- To switch to trusted publishing: configure the trusted publisher on crates.io, add `id-token: write` only to the release job, and remove `CARGO_REGISTRY_TOKEN` from both jobs.

## First release checklist

1. Confirm the release PR changes `Cargo.toml`/`Cargo.lock` to the intended version and `CHANGELOG.md` is accurate.
2. Merge the release PR only after required checks and release review pass.
3. Confirm `release-plz release` creates `vX.Y.Z`, the GitHub Release, and dispatches `.github/workflows/release.yml`.
4. Confirm the dispatched artifact workflow passes: verification, Linux/macOS/Windows binary matrices, GHCR multi-arch image, checksums, provenance, and release asset upload.
5. Verify `cargo install rustfm-scraper --version X.Y.Z --locked` in a clean environment.
6. Verify `rustfm-scraper --version` reports `X.Y.Z`, archive/checksum contents are correct, and `docker run --rm ghcr.io/nledford/rustfm-scraper:X.Y.Z --version` succeeds.
7. Download one artifact and verify its checksum/provenance; verify the container image digest and attestation.
8. Update support/changelog docs if needed and announce the release.

## Binary and container artifacts

`.github/workflows/release.yml` is dispatched by the `release-plz` release job for the new `vX.Y.Z` tag and publishes:

- Linux `x86_64` tar.gz, macOS `x86_64`/`arm64` tar.gz, Windows `x86_64` zip; each includes the binary, README, LICENSE, and LICENSE-APACHE.
- Per-artifact `.sha256` files and a combined `SHA256SUMS`.
- GitHub build provenance attestations for release assets.
- Multi-arch GHCR images (`linux/amd64`, `linux/arm64`) with OCI labels, provenance, and SBOM generation enabled.
- Homebrew formula in `nledford/homebrew-rustfm-scraper` updated from `SHA256SUMS` when `HOMEBREW_TAP_TOKEN` is configured (`brew tap nledford/rustfm-scraper && brew install rustfm-scraper`).

macOS notarization, Windows code signing, and cosign keyless signing require maintainer credentials/tooling. Do not publish unsigned artifacts as a stable release without documenting the limitation; add those secret-backed steps when credentials are provisioned.

### Container tag policy

| Release | Tags |
|---|---|
| Stable `X.Y.Z` | `X.Y.Z`, `X.Y`, `X`, `latest` |
| Pre-release `X.Y.Z-rc.N` | `X.Y.Z-rc.N`, `next` (never `latest`/`X`/`X.Y`) |
| Development | optional `edge` from `main` (only if separately configured) |

Images run as non-root UID `10001`, set `RUSTFM_DATA_DIR=/data`, and expose `/data` and `/home/app/.config` as volumes. Config includes secrets; mount it privately or supply environment credentials.

## Support policy

- The latest stable `1.x` release receives bug and security fixes.
- Security fixes may be backported to the previous minor when needed and documented in the changelog.
- Pre-release builds are not supported for production use.
- Deprecated public APIs/flags remain for at least one minor release before removal.

## Yanking and rollback

- **Bad crates.io release:** `cargo yank --version X.Y.Z` (never delete); publish a fixed patch. Yanking prevents new resolutions but does not remove already-downloaded versions.
- **Bad Git tag/GitHub Release:** do not move or delete a published tag; mark the GitHub Release as superseded and publish a corrected patch. If a tag was never published to crates.io and workflow failed, delete/recreate the unpublished tag only after maintainer approval.
- **Bad container tag:** never mutate an immutable `X.Y.Z` digest; overwrite moving aliases (`latest`, `X.Y`, `X`) only after the replacement is verified, or publish a patch and retag. Document the incident in release notes.
- **Data migration rollback:** automatic SQLite migrations are forward-only. Back up `rustfm-scraper.db` before upgrading major versions; recover by restoring the backup and running the last known-good binary.
- **Release failure:** fix forward with a patch/minor release; do not silently overwrite artifacts or tags.

## CI and local verification

Before merging any release PR run:

```sh
just verify
just msrv
```

Local mutation testing uses changed-code diff (`just mutants`); the scheduled nightly workflow runs the full scoped mutation set (`just mutants-full`) and larger property tests.
