class Capink < Formula
  desc "Low-latency native Rust screen annotation overlay and ink engine"
  homepage "https://capink.pro"
  license "MIT OR Apache-2.0"
  version "0.1.0"

  # Verified SHA-256 digests matching v0.1.0 SHA256SUMS.txt on GitHub Releases.
  on_macos do
    on_arm do
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-macos-arm64",
          using: :nounzip
      sha256 "3950aabea9053bdec1cd73145988c31b5ae76c9b170e4f24a180d8ee8e908aad"
    end

    on_intel do
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-macos-x86_64",
          using: :nounzip
      sha256 "b4f9491ba9d9a1a6232896b175f3c9635da2302ff4a6a9974d211a0006a33579"
    end
  end

  on_linux do
    on_arm do
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-linux-arm64",
          using: :nounzip
      sha256 "5b3a77f174dbcda81f7d1b474f140155988453e7553f60cacfad7e4be755de41"
    end

    on_intel do
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-linux-x86_64",
          using: :nounzip
      sha256 "125db7b7cd5ea7f21a6133cf7488e4566a898bedde4b5c4c48f702a4fa435d44"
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
