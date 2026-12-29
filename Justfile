# List available recipes
default:
    @just --list

# Build the debug binary
build:
    cargo build

# Build the release binary
release:
    cargo build --release

# Type-check the library, binary, and tests
check:
    cargo check --locked --all-targets

# Format the code
fmt:
    cargo fmt

# Check formatting without changing files
fmt-check:
    cargo fmt --check

# Run clippy on all targets, treating warnings as errors
lint:
    cargo clippy --locked --all-targets -- -D warnings

# Run the test suite, optionally filtered
test *filter:
    cargo test --locked {{filter}}

# Run the BDD acceptance scenarios
test-bdd:
    cargo test --locked --test acceptance

# Check the hexagonal dependency rules
check-boundaries:
    cargo test --locked --test architecture

# Run the checks CI requires
verify: fmt-check lint check-boundaries test

# Check the declared minimum supported Rust version
msrv:
    cargo +1.101.0 check --locked --all-targets

# Run bounded property-based tests
test-property:
    cargo test --locked --test properties

# Run mutation testing on locally changed code vs origin/main
mutants:
    git diff origin/main > .git/mutants.diff
    cargo mutants --config .cargo/mutants.toml --in-diff .git/mutants.diff -- --lib --test domain --test export_engine --test fetch_history --test properties

# Run the full scoped mutation suite (scheduled nightly on GitHub)
mutants-full:
    cargo mutants --config .cargo/mutants.toml -- --lib --test domain --test export_engine --test fetch_history --test properties

# Alias for verify
ci: verify

# Apply formatting and clippy fixes
fix:
    cargo fmt
    cargo clippy --all-targets --fix --allow-dirty --allow-staged -- -D warnings

# Build documentation without dependencies
doc:
    cargo doc --no-deps

# Run the application with the given arguments
run *args:
    cargo run -- {{args}}

# Run the fetch subcommand with the given arguments
fetch *args:
    cargo run -- fetch {{args}}

# Run the stats subcommand with the given arguments
stats *args:
    cargo run -- stats {{args}}

# Run the config subcommand with the given arguments
config *args:
    cargo run -- config {{args}}

# Run the export subcommand with the given arguments
export *args:
    cargo run -- export {{args}}

# Install the binary from this checkout
install:
    cargo install --path .

# Update dependencies in Cargo.lock
update:
    cargo update

# Remove build artifacts
clean:
    cargo clean
