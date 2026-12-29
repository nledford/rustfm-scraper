#!/usr/bin/env bash
set -euo pipefail

if [[ -z "${HOMEBREW_TAP_TOKEN:-}" ]]; then
  echo "::notice::HOMEBREW_TAP_TOKEN is not configured; skipping Homebrew tap update"
  exit 0
fi

TAG="${RELEASE_TAG:?RELEASE_TAG is required}"
VERSION="${TAG#v}"
REPO="nledford/rustfm-scraper"
TAP_REPO="nledford/homebrew-rustfm-scraper"
TMPDIR="$(mktemp -d)"
trap 'rm -rf "$TMPDIR"' EXIT

gh release download "$TAG" --repo "$REPO" --pattern SHA256SUMS --dir "$TMPDIR"

sha_for() {
  local file="$1"
  local digest
  digest="$(awk -v file="$file" '$2 == file { print $1 }' "$TMPDIR/SHA256SUMS")"
  if [[ -z "$digest" ]]; then
    echo "missing SHA256SUMS entry for $file" >&2
    exit 1
  fi
  echo "$digest"
}

ARM_SHA="$(sha_for "rustfm-scraper-${VERSION}-aarch64-apple-darwin.tar.gz")"
INTEL_SHA="$(sha_for "rustfm-scraper-${VERSION}-x86_64-apple-darwin.tar.gz")"
LINUX_SHA="$(sha_for "rustfm-scraper-${VERSION}-x86_64-unknown-linux-gnu.tar.gz")"

git clone "https://x-access-token:${HOMEBREW_TAP_TOKEN}@github.com/${TAP_REPO}.git" "$TMPDIR/tap"
mkdir -p "$TMPDIR/tap/Formula"

cat > "$TMPDIR/tap/Formula/rustfm-scraper.rb" <<FORMULA
class RustfmScraper < Formula
  desc "Scrape Last.fm listening history and export to Koito or teal.fm"
  homepage "https://github.com/${REPO}"
  version "${VERSION}"
  license "MIT OR Apache-2.0"

  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/${REPO}/releases/download/v${VERSION}/rustfm-scraper-${VERSION}-aarch64-apple-darwin.tar.gz"
      sha256 "${ARM_SHA}"
    else
      url "https://github.com/${REPO}/releases/download/v${VERSION}/rustfm-scraper-${VERSION}-x86_64-apple-darwin.tar.gz"
      sha256 "${INTEL_SHA}"
    end
  end

  on_linux do
    if Hardware::CPU.intel?
      url "https://github.com/${REPO}/releases/download/v${VERSION}/rustfm-scraper-${VERSION}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "${LINUX_SHA}"
    else
      odie "Prebuilt binaries are only available for x86_64 Linux"
    end
  end

  def install
    bin.install "rustfm-scraper"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/rustfm-scraper --version")
  end
end
FORMULA

cd "$TMPDIR/tap"
git config user.name "github-actions[bot]"
git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
git add Formula/rustfm-scraper.rb
if git diff --cached --quiet; then
  echo "Homebrew formula is already up to date"
else
  git commit -m "rustfm-scraper ${VERSION}"
  git push
fi
