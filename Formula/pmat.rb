class Pmat < Formula
  desc "Zero-config AI context generation and code quality toolkit with Claude Code Agent Mode"
  homepage "https://github.com/paiml/paiml-mcp-agent-toolkit"
  url "https://github.com/paiml/paiml-mcp-agent-toolkit/archive/v2.171.1.tar.gz"
  sha256 "skip_verification"
  license "MIT"
  head "https://github.com/paiml/paiml-mcp-agent-toolkit.git", branch: "master"

  depends_on "rust" => :build

  def install
    cd "server" do
      system "cargo", "install", "--root", prefix, "--path", ".", "--locked"
    end
  end

  test do
    assert_match "pmat 2.171.1", shell_output("#{bin}/pmat --version")
    
    # Test basic functionality
    system "#{bin}/pmat", "context", "--help"
    
    # The MCP server answers
    init = %q({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"test","version":"1"}}})
    assert_match "serverInfo", pipe_output("#{bin}/pmat --mode mcp", "#{init}\n")
  end
end