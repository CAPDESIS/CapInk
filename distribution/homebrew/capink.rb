class Capink < Formula
  desc "Low-latency native Rust screen annotation overlay and ink engine"
  homepage "https://capink.pro"
  license "MIT OR Apache-2.0"
  version "0.2.0"

  # Verified SHA-256 digests matching v0.2.0 SHA256SUMS.txt on GitHub Releases.
  on_macos do
    on_arm do
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-macos-arm64",
          using: :nounzip
      sha256 "491b9b95a563d80d3dd3e4608cfb5b8aff60eb7e193aee5a8a479d11bb92c659"
    end

    on_intel do
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-macos-x86_64",
          using: :nounzip
      sha256 "990749b442e3d10d1e41312ec400f8c3e41d3b75c455ad8ba9e32d708b3aeee5"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-linux-arm64",
          using: :nounzip
      sha256 "c22de063509fdd38eac23774b52796d6259a7809d15889e230e985a9ddd17ac2"
    end

    on_intel do
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-linux-x86_64",
          using: :nounzip
      sha256 "5be718563b0521be50bb962c42bc8673bbaf671969bde1260d5bbd3c6cc7c8ce"
    end
  end

  def install
    binary = if OS.mac?
      Hardware::CPU.arm? ? "capink-macos-arm64" : "capink-macos-x86_64"
    elsif Hardware::CPU.arm?
      "capink-linux-arm64"
    else
      "capink-linux-x86_64"
    end
    bin.install binary => "capink"
  end

  test do
    system bin/"capink", "--smoke"
  end
end
