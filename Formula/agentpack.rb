class Agentpack < Formula
  desc "Dependency manager for MCP servers and AI agents"
  homepage "https://github.com/ricardosalcedo/agentpack"
  version "0.3.0"
  license "MIT"

  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/ricardosalcedo/agentpack/releases/download/v#{version}/agentpack-darwin-arm64"
      sha256 "2de649939aad50c0c0abebc18d8fbb4b2e1ec7e8a0499195b279c08446008fef"
    else
      url "https://github.com/ricardosalcedo/agentpack/releases/download/v#{version}/agentpack-darwin-amd64"
      sha256 "c385ee2828de70ced47372e997e782f6b055d02df76495a4fe4de2d63ecff2f8"
    end
  end

  on_linux do
    if Hardware::CPU.arm?
      url "https://github.com/ricardosalcedo/agentpack/releases/download/v#{version}/agentpack-linux-arm64"
      sha256 "2ba4db2d859d6972b03cc91d3fc7c051e685e26254e77a247514eee47f2e1ad0"
    else
      url "https://github.com/ricardosalcedo/agentpack/releases/download/v#{version}/agentpack-linux-amd64"
      sha256 "46982ed8bd923cf7cf703edfd5b966233b16c61b2a8899558403395c1f51aa0b"
    end
  end

  def install
    binary = Dir["agentpack-*"].first || "agentpack"
    bin.install binary => "agentpack"
  end

  test do
    assert_match "agentpack", shell_output("#{bin}/agentpack --version")
  end
end
