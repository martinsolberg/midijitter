# Development

```bash
cargo test --locked
cargo test --locked --features gui
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
```

The capture backends implement `CaptureBackend`. The analysis code runs
independently of PipeWire and ALSA, so saved captures can be analyzed offline.
