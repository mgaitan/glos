# Working on glos

Keep the Rust library independent of clap and terminal presentation. Read source files only during workspace refresh. Tracked queries must see every semantic input through Salsa. Update the cache schema when changing extraction or stored semantics.

Keep source offsets in original UTF-8 bytes. When changing navigation, compare incremental and fresh results and check actual parse counts. Add a fixture or a CLI snapshot for observable behavior.

Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `cargo build --release`. See `benchmarks/README.md` for measurements. Keep examples and documentation in English.
