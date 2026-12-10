#!/usr/bin/env bash
# Prepare an isolated Rust toolchain on a shared self-hosted macOS runner.
#
# Several runners share one $HOME on the Mac hosts, so CARGO_HOME and
# RUSTUP_HOME are scoped per RUNNER_NAME and never touch ~/.cargo or
# ~/.rustup used by other repos. Usage: setup-rust-macos.sh [extra-target ...]
set -euo pipefail

: "${RUNNER_NAME:?RUNNER_NAME must be set (self-hosted runner)}"
: "${GITHUB_ENV:?GITHUB_ENV must be set}"
: "${GITHUB_PATH:?GITHUB_PATH must be set}"

ROOT="${HOME}/.capink-ci/${RUNNER_NAME}"
export CARGO_HOME="${ROOT}/cargo"
export RUSTUP_HOME="${ROOT}/rustup"
mkdir -p "$CARGO_HOME" "$RUSTUP_HOME"

if [ ! -x "${CARGO_HOME}/bin/rustup" ] || [ ! -e "${CARGO_HOME}/bin/cargo" ]; then
  # Bootstrap rustup into the per-runner home. Prefer a rustup already on the
  # host (no network); otherwise download rustup-init over TLS 1.2+.
  if ! command -v rustup >/dev/null 2>&1; then
    curl --proto '=https' --tlsv1.2 -fsSL --retry 3 \
      https://static.rust-lang.org/rustup/dist/aarch64-apple-darwin/rustup-init \
      -o "${ROOT}/rustup-init"
    chmod +x "${ROOT}/rustup-init"
    "${ROOT}/rustup-init" -y --no-modify-path --profile minimal \
      --default-toolchain none >/dev/null
    rm -f "${ROOT}/rustup-init"
  else
    mkdir -p "${CARGO_HOME}/bin"
    # rustup dispatches on argv[0], so each proxy is a link named after the tool.
    for tool in rustup cargo rustc rustdoc rustfmt cargo-fmt cargo-clippy clippy-driver; do
      ln -sf "$(command -v rustup)" "${CARGO_HOME}/bin/${tool}"
    done
  fi
fi

export PATH="${CARGO_HOME}/bin:${PATH}"
targets=(aarch64-apple-darwin "$@")
args=()
for t in "${targets[@]}"; do args+=(-t "$t"); done
rustup toolchain install stable --profile minimal \
  -c rustfmt -c clippy "${args[@]}" --no-self-update

{
  echo "CARGO_HOME=${CARGO_HOME}"
  echo "RUSTUP_HOME=${RUSTUP_HOME}"
  echo "RUSTUP_TOOLCHAIN=stable"
} >> "$GITHUB_ENV"
echo "${CARGO_HOME}/bin" >> "$GITHUB_PATH"
rustc --version
cargo --version
