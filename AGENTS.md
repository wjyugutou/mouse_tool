# Verification

Run from repo root:
- `pnpm check` (`node scripts/check-invariants.mjs && cargo clippy --manifest-path native/Cargo.toml --all-targets -- -D warnings && node scripts/nsh.mjs check`)
- `pnpm test` (`node scripts/check-invariants.mjs && node --test scripts/status.test.mjs && node scripts/nsh.mjs test`)
- `cargo test --manifest-path native/Cargo.toml`
