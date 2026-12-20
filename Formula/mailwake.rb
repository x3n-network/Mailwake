class Mailwake < Formula
  desc "Read email and prepare replies from a terminal or local MCP client"
  homepage "https://github.com/x3n-network/Mailwake"
  version "0.4.1"
  license "MIT"

  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/x3n-network/Mailwake/releases/download/v#{version}/mailwake-#{version}-darwin-aarch64.zip"
      sha256 "1e29577c3ce9406ebabc04e2c9928fd23ae99ce8fcde22167c2ed8d9079d6696"
    else
      url "https://github.com/x3n-network/Mailwake/releases/download/v#{version}/mailwake-#{version}-darwin-x86_64.zip"
      sha256 "ca3c72a33257fab1bad16d73cc5ec7f0477a5d5cefb0e58ada5e8f993d45255b"
    end
  end

  on_linux do
    if Hardware::CPU.arm?
      url "https://github.com/x3n-network/Mailwake/releases/download/v#{version}/mailwake-#{version}-linux-aarch64.zip"
      sha256 "7f09c57dc9b5d1a4b5a6689daec72a02a1aebe616474f00da1eb5ecc894e6be8"
    else
      url "https://github.com/x3n-network/Mailwake/releases/download/v#{version}/mailwake-#{version}-linux-x86_64.zip"
      sha256 "1d2d7ec767f97359056bfe138a2ad90ecdc6e7ebefa610baf73b777776ea25e2"
    end
  end

  def install
    bin.install "mailwake"
    doc.install Dir["*.md"], "skills", "assets", "fixtures"
  end

  test do
    ENV["MAILWAKE_HOME"] = testpath/"private"
    assert_equal "demo", JSON.parse(shell_output("#{bin}/mailwake --profile demo check --json"))["mode"]
  end
end
