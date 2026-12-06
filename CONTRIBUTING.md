# Contributing to CapInk

Thank you for contributing to **CapInk**!

## Development Workflow

1. Fork `CAPDESIS/CapInk` and create a feature branch from `main`.
2. Ensure all checks pass locally:
   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   cargo run --release --bin capink -- --smoke --bench
   ```
3. Any change affecting rendering latency, DPI scaling, palm rejection, or hotkey bindings must include unit tests and pass the `--smoke --bench` thresholds.
4. Contributions are dual-licensed under `MIT OR Apache-2.0`.
