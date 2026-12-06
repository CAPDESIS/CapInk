# CapInk Agent & Engineering Guidelines

1. **Performance First:** Never introduce WebView or heap-allocating full-screen clears in the live ink hot path. Keep rendering incremental via `256×256` dirty tiles (`capink-core::tiles`) and hardware composition (`Direct2D + DirectComposition` on Windows).
2. **Safety Boundaries:**
   - Keep `#![forbid(unsafe_code)]` on `capink-core`, `capink-license`, `capink-protocol`, and `capink-diag`.
   - Every `unsafe` block in `capink-platform`, `capink-render::windows_d2d`, or `capink-ffi` must include a `// SAFETY:` comment explaining invariants.
3. **Zero Warnings & Deterministic Tests:**
   - Always run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `capink --smoke --bench` before committing.
   - Never relax performance budgets or silence failing assertions.
4. **Cross-Market Keyboard & Accessibility Rules:**
   - Default hotkeys must remain `AltGr`-safe (`Ctrl+RAlt`) for LATAM Spanish keyboards and compatible with US ANSI layouts.
5. **Privacy-First Diagnostics:**
   - Never log pointer coordinates, stroke payloads, screenshots, emails, or license keys in telemetry or `diag.zip`.
