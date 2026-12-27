# Working on Liquid-Rust

- Never put links to Claude sessions in commits, pull requests, code or documents.
- `cargo test --workspace` draws without a window or a graphics card. Pictures land in `out/`:
  look at them after changing how something looks.
- Lint with `cargo clippy --workspace --all-targets -- -D warnings`, and for Windows and macOS
  with `--target x86_64-pc-windows-gnu` and `--target aarch64-apple-darwin`.
- `docs/` is part of the tests: every sample is compiled.
