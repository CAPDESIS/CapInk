class Capink < Formula
  desc "Sub-millisecond native Rust screen annotation overlay and ink engine"
  homepage "https://capink.pro"
  license "MIT OR Apache-2.0"
  version "0.1.0"

  # Release formula template: populate `sha256` on each platform block from
  # `SHA256SUMS.txt` published with the `v0.1.0` GitHub Release tag before
  # submitting to a Homebrew tap.
  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-macos-arm64",
          using: :nounzip
      # sha256 "<POPULATE_FROM_v0.1.0_SHA256SUMS>"
    else
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-macos-x86_64",
          using: :nounzip
      # sha256 "<POPULATE_FROM_v0.1.0_SHA256SUMS>"
    end
  end

  on_linux do
    if Hardware::CPU.arm?
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-linux-arm64",
          using: :nounzip
      # sha256 "<POPULATE_FROM_v0.1.0_SHA256SUMS>"
    else
      url "https://github.com/CAPDESIS/CapInk/releases/download/v#{version}/capink-linux-x86_64",
          using: :nounzip
      # sha256 "<POPULATE_FROM_v0.1.0_SHA256SUMS>"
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
    system "#{bin}/capink", "--smoke"
  end
end
