#!/usr/bin/env bash
# Prints the Homebrew formula for a release, using its prebuilt binary.
#
#   packaging/homebrew-formula.sh <version> <owner/repo> <folder>
#
# <folder> holds the release's just-run-v<version>-aarch64-apple-darwin.tar.gz.sha256
# file. The release workflow runs this; run it by hand to check a formula.
set -euo pipefail

if [ $# -ne 3 ]; then
  echo "usage: $0 <version> <owner/repo> <folder with the .sha256 file>" >&2
  exit 1
fi
version=$1 repo=$2 sums=$3

asset="just-run-v$version-aarch64-apple-darwin.tar.gz"
sum_file="$sums/$asset.sha256"
[ -f "$sum_file" ] || { echo "missing $sum_file" >&2; exit 1; }
sha=$(cut -d' ' -f1 < "$sum_file")

cat <<EOF
class JustRun < Formula
  desc "Run any project's tasks with one command, whatever tool it uses"
  homepage "https://github.com/$repo"
  url "https://github.com/$repo/releases/download/v$version/$asset"
  version "$version"
  sha256 "$sha"

  depends_on arch: :arm64
  depends_on :macos

  def install
    bin.install "run"
  end

  test do
    assert_match "No tasks found", shell_output("#{bin}/run help")
    (testpath/"Makefile").write "hello: ## Say hello\n\t@echo hi\n"
    assert_match "Say hello", shell_output("#{bin}/run help")
  end
end
EOF
