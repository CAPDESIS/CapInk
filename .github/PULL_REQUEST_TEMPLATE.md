## Summary

<!-- Describe what this PR changes and why. Reference any related issue. -->

## Verification Checklist

- [ ] `cargo fmt --all -- --check` passes with no formatting diffs.
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes with zero warnings.
- [ ] `cargo test --workspace` passes with non-tautological unit tests (edge & negative cases covered).
- [ ] `cargo run --release --bin capink -- --smoke --bench` passes all deterministic P01–P08 checks.
- [ ] Documentation (`README.md`, `docs/*.md`) and `CHANGELOG.md` are synced if user-facing behavior or APIs changed.
- [ ] `#![forbid(unsafe_code)]` is preserved on `capink-core`, `capink-license`, `capink-protocol`, and `capink-diag`, and every `unsafe` block in `capink-render`, `capink-platform`, or `capink-ffi` has a clear `// SAFETY:` comment.
- [ ] No banned heavy crates (`tracing-subscriber`, `tokio`, `winit`, `egui`), secrets, or deprecated `.com` domain references were introduced (canonical domain is `https://capink.pro/`).
