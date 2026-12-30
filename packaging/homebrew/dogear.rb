# Rendered from packaging/homebrew/dogear.rb in lineofflight/dogear on each release.
class Dogear < Formula
  desc "Ledger of open questions and parked ideas for coding agents"
  homepage "https://lineofflight.dev/dogear/"
  version "@VERSION@"
  license "MIT"

  on_macos do
    on_arm do
      url "https://github.com/lineofflight/dogear/releases/download/@TAG@/dogear-@TAG@-aarch64-apple-darwin.tar.gz"
      sha256 "@SHA256_AARCH64_APPLE_DARWIN@"
    end
    on_intel do
      url "https://github.com/lineofflight/dogear/releases/download/@TAG@/dogear-@TAG@-x86_64-apple-darwin.tar.gz"
      sha256 "@SHA256_X86_64_APPLE_DARWIN@"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/lineofflight/dogear/releases/download/@TAG@/dogear-@TAG@-aarch64-unknown-linux-musl.tar.gz"
      sha256 "@SHA256_AARCH64_UNKNOWN_LINUX_MUSL@"
    end
    on_intel do
      url "https://github.com/lineofflight/dogear/releases/download/@TAG@/dogear-@TAG@-x86_64-unknown-linux-musl.tar.gz"
      sha256 "@SHA256_X86_64_UNKNOWN_LINUX_MUSL@"
    end
  end

  def install
    bin.install "dogear"
  end

  def caveats
    <<~EOS
      Add Dogear to Claude Code, Codex, Antigravity, Pi and Herdr,
      whichever you have (again after each upgrade):
        dogear setup

      Other agents take the server command: dogear mcp
    EOS
  end

  test do
    assert_match "Check the formula", shell_output("#{bin}/dogear add 'Check the formula'")
  end
end
