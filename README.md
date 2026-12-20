# midijitter

Measure MIDI Clock jitter on Linux with a live desktop monitor or the CLI.
Capture and analyze clock timing through PipeWire or ALSA RawMIDI.

![Live monitor showing a simulated MIDI clock](docs/monitor.png)

## Build

Install a current stable Rust toolchain and the development libraries.
On Debian 13

```bash
sudo apt install build-essential pkg-config libpipewire-0.3-dev libspa-0.2-dev libasound2-dev libclang-dev libfontconfig-dev
```

Build the CLI and optional desktop monitor

```bash
cargo build --locked --release --features gui
```

For CLI only, omit `--features gui`. The binary is at
`target/release/midijitter`.

## Run

Try the monitor without a MIDI device

```bash
./target/release/midijitter monitor --demo
```

For a real input, list devices and open the monitor

```bash
./target/release/midijitter devices
./target/release/midijitter monitor
```

Or record and analyze a capture, replacing the source with a name from
`devices`

```bash
./target/release/midijitter record --source "MIDI Dispatch: MIDI 1 (capture)" --duration 60 --output capture.json
./target/release/midijitter analyze capture.json
```

## Documentation

- [Live monitor](docs/live-monitor.md)
- [Recording inputs](docs/recording.md)
- [Analyzing captures and CLI tools](docs/analysis.md)
- [Reading statistics](docs/statistics.md)
- [Measurement methods and limitations](docs/measurement.md)
- [Receiver diagnostics](docs/diagnostics.md) and [test protocol](docs/receiver-test.md)
- [Development](docs/development.md)

This is an experimental, AI-assisted project. Validate measurements against
a known source before drawing conclusions about hardware.
