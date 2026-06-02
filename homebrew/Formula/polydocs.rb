# Homebrew formula for polydocs.
#
# This file is a reference template for the lihs-ie/homebrew-polydocs tap.
# The release.yml workflow automatically updates Formula/polydocs.rb in that
# tap repository on every GitHub Release.
#
# Manual tap installation:
#   brew tap lihs-ie/polydocs
#   brew install polydocs
#
# Or one-liner (REQ-NF-032):
#   brew install lihs-ie/polydocs/polydocs

class Polydocs < Formula
  desc "Local docs context provider for AI coding agents (MCP + CLI)"
  homepage "https://github.com/lihs-ie/polydocs"
  version "0.1.0"
  license "MIT OR Apache-2.0"

  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/lihs-ie/polydocs/releases/download/v#{version}/polydocs-v#{version}-aarch64-apple-darwin.tar.gz"
      sha256 "PLACEHOLDER_SHA256_ARM64"
    else
      url "https://github.com/lihs-ie/polydocs/releases/download/v#{version}/polydocs-v#{version}-x86_64-apple-darwin.tar.gz"
      sha256 "PLACEHOLDER_SHA256_X86_64"
    end
  end

  on_linux do
    if Hardware::CPU.arm?
      url "https://github.com/lihs-ie/polydocs/releases/download/v#{version}/polydocs-v#{version}-aarch64-unknown-linux-gnu.tar.gz"
      sha256 "PLACEHOLDER_SHA256_LINUX_ARM64"
    else
      url "https://github.com/lihs-ie/polydocs/releases/download/v#{version}/polydocs-v#{version}-x86_64-unknown-linux-gnu.tar.gz"
      sha256 "PLACEHOLDER_SHA256_LINUX_X86_64"
    end
  end

  def install
    bin.install "polydocs"
    bin.install "polydocs-mcp"
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/polydocs --version")
    assert_match "polydocs-mcp", shell_output("#{bin}/polydocs-mcp --help 2>&1", 0)
  end
end
