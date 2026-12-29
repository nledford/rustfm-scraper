# syntax=docker/dockerfile:1
FROM lukemathwalker/cargo-chef:latest-rust-1.101-bookworm AS chef
WORKDIR /app

FROM chef AS planner
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY migrations ./migrations
COPY tests/acceptance.rs ./tests/acceptance.rs
COPY vendor ./vendor
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
COPY tests/acceptance.rs ./tests/acceptance.rs
COPY vendor ./vendor
RUN cargo chef cook --locked --release --recipe-path recipe.json
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY migrations ./migrations
COPY tests/acceptance.rs ./tests/acceptance.rs
COPY vendor ./vendor
RUN cargo build --locked --release

FROM debian:bookworm-slim
ARG VERSION=dev
LABEL org.opencontainers.image.title="rustfm-scraper" \
      org.opencontainers.image.source="https://github.com/nledford/rustfm-scraper" \
      org.opencontainers.image.version="${VERSION}"
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --uid 10001 --shell /usr/sbin/nologin app
COPY --from=builder /app/target/release/rustfm-scraper /usr/local/bin/rustfm-scraper
USER app
ENV HOME=/home/app \
    RUSTFM_DATA_DIR=/data
VOLUME ["/data", "/home/app/.config"]
ENTRYPOINT ["rustfm-scraper"]
CMD ["--help"]
