#!/usr/bin/env bash
# Prints the Homebrew formula for a release, using its prebuilt binaries.
#
#   packaging/homebrew-formula.sh <version> <owner/repo> <folder>
#
# <folder> holds the release's just-run-v<version>-<target>.tar.gz.sha256
# files. The release workflow runs this; run it by hand to check a formula.
set -euo pipefail

if [ $# -ne 3 ]; then
  echo "usage: $0 <version> <owner/repo> <folder with .sha256 files>" >&2
  exit 1
fi
version=$1 repo=$2 sums=$3

asset() { echo "just-run-v$version-$1.tar.gz"; }
url() { echo "https://github.com/$repo/releases/download/v$version/$(asset "$1")"; }
sha() {
  local file
  file="$sums/$(asset "$1").sha256"
  [ -f "$file" ] || { echo "missing $file" >&2; return 1; }
  cut -d' ' -f1 < "$file"
}

# Read every checksum before printing, so a missing one stops the script.
mac_arm=$(sha aarch64-apple-darwin)
mac_intel=$(sha x86_64-apple-darwin)
linux_arm=$(sha aarch64-unknown-linux-musl)
linux_intel=$(sha x86_64-unknown-linux-musl)

cat <<EOF
class JustRun < Formula
  desc "Run any project's tasks with one command, whatever tool it uses"
  homepage "https://github.com/$repo"
  version "$version"

  on_macos do
    on_arm do
      url "$(url aarch64-apple-darwin)"
      sha256 "$mac_arm"
    end
    on_intel do
      url "$(url x86_64-apple-darwin)"
      sha256 "$mac_intel"
    end
  end

  on_linux do
    on_arm do
      url "$(url aarch64-unknown-linux-musl)"
      sha256 "$linux_arm"
    end
    on_intel do
      url "$(url x86_64-unknown-linux-musl)"
      sha256 "$linux_intel"
    end
  end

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
