class Mailwake < Formula
  desc "Read email and prepare replies from a terminal or local MCP client"
  homepage "https://github.com/x3n-network/Mailwake"
  version "0.1.0"
  license "MIT"

  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/x3n-network/Mailwake/releases/download/v#{version}/mailwake-#{version}-darwin-aarch64.zip"
      sha256 "b2c1a2256eb9c84d212209ed1838be1622a517e52c88427a63cb9fe1068627d5"
    else
      url "https://github.com/x3n-network/Mailwake/releases/download/v#{version}/mailwake-#{version}-darwin-x86_64.zip"
      sha256 "565811b5315c06fea53034b34fd8bdf85b2f26d37511b328d231f8fb65071572"
    end
  end

  on_linux do
    if Hardware::CPU.arm?
      url "https://github.com/x3n-network/Mailwake/releases/download/v#{version}/mailwake-#{version}-linux-aarch64.zip"
      sha256 "d995085c4a36e5cf7fb5cf8ea22854955b7c8db7f12cfe48321af4946c9759bd"
    else
      url "https://github.com/x3n-network/Mailwake/releases/download/v#{version}/mailwake-#{version}-linux-x86_64.zip"
      sha256 "a3546559fd60cf707143dcdac58bcb18aba86cfc9869b101ffc6202b5a911737"
    end
  end

  def install
    bin.install "mailwake"
    doc.install Dir["*.md"], "skills", "assets", "fixtures"
  end

  test do
    assert_equal "demo", JSON.parse(shell_output("#{bin}/mailwake check --json"))["mode"]
  end
end
