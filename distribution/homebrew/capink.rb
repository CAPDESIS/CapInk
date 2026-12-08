class Capink < Formula
  desc "Low-latency native Rust screen annotation overlay and ink engine"
  homepage "https://capink.pro"
  license "MIT OR Apache-2.0"
  version "0.2.1"

  # Verified SHA-256 digests matching v0.2.1 SHA256SUMS.txt on GitHub Releases.
  on_macos do
    on_arm do
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-macos-arm64",
          using: :nounzip
      sha256 "34b056cbb521a8567b7870f5e14c17c7ae3eb388fac0ad9e1e32b363cffa334f"
    end

    on_intel do
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-macos-x86_64",
          using: :nounzip
      sha256 "9bc3f89176b33b342f3145406037145810ce0244cfc64a42f976f5b64e5ad2b8"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-linux-arm64",
          using: :nounzip
      sha256 "bac2a0776911dc3e6ed8098a9ec3509163054baa9ca41b55a1671946420e399b"
    end

    on_intel do
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-linux-x86_64",
          using: :nounzip
      sha256 "a869dc14ec928f826e10839cc7ccf284d48eedafeccc4a9f497eee491b4502e4"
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
