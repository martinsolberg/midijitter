# midijitter

This project is an experimental, vibe coded Linux CLI tool for measuring and analyzing
timing jitter in MIDI Clock streams. It captures MIDI 1.0 Timing Clock messages 
(`0xF8`, 24 PPQN) with kernel/graph timing, fits an ideal clock, and reports
phase and period jitter. An optional desktop monitor displays jitter continuously.

midijitter is an **engineering and benchmarking tool**, not a general MIDI
utility. It measures the timing stability of MIDI Clock events as presented at
a specific Linux measurement boundary — by default, the PipeWire application
boundary. 

Be advised that this tool has been developed without in-depth knowledge of neither 
MIDI protocol implementation nor Rust programming.

## What it measures

The default PipeWire backend answers: *how stable is this MIDI Clock stream as
presented to applications using PipeWire on Linux?*

MIDI events arrive as timed control events inside a PipeWire graph cycle.
midijitter timestamps each event from the **graph cycle position plus the
event's offset within the cycle** — never from when the callback happens to
execute, and never quantized to cycle boundaries. The optional ALSA RawMIDI
backend provides a lower-level reference point, using kernel timestamped reads
with `CLOCK_MONOTONIC_RAW`.

Both backends write a versioned JSON capture that preserves the raw timing
metadata, so captures can be re-analyzed later.

## Requirements

- Debian GNU/Linux 13 (or any distro with recent PipeWire/ALSA), x86-64
- PipeWire + WirePlumber (default backend)
- Rust (current stable, e.g. via rustup) and the C dev headers:

```bash
sudo apt install build-essential pkg-config libpipewire-0.3-dev libspa-0.2-dev libasound2-dev libclang-dev libfontconfig-dev
```

## Build

```bash
cargo build --release
```

The binary is `target/release/midijitter`. No JACK, desktop, or DAW required.

## Usage

### Live monitor (optional GUI)

Build with the `gui` feature on a Wayland or X11 desktop. The demo uses a
simulated 120 BPM clock and runs without a PipeWire daemon or MIDI device.
It adds 5 ms of delay to one tick every ten seconds, starting at 2.5 seconds.
The simulated background jitter also contributes to the displayed peak.

```bash
cargo build --locked --release --features gui
./target/release/midijitter monitor --demo
./target/release/midijitter monitor
```

![Five seconds of simulated MIDI Clock phase error in the desktop monitor](docs/monitor.png)

1. Choose a **PipeWire** or **ALSA RawMIDI** source under **Input**, select a 2, 5, 10 or 30
   second window, then press **Start**. Use **Refresh** to rescan ports.
   For manual routing, choose **Manual routing**, press **Start** and connect
   one clock source to `midijitter-monitor:input_1` in your patchbay.
2. Send MIDI Clock (`0xF8`). The monitor confirms eight plausible intervals
   before showing the first fit. Switch between **Phase error** and
   **Period error** while running. Hover over a sample to read its value.
3. Select **Raw** or **Filtered** to change the plotted data. Both rows of
   statistics remain visible. Amber points on the raw trace mark observations
   excluded from the filtered view.
4. Press **Stop** to release the input and change sources or window length.
   Monitoring keeps no capture file. Use `record` for a reproducible benchmark.

Both rows use the same fitted clock, updated about ten times per second.
**Phase RMS**, **Phase P99** and **Phase peak** describe the timing error of
individual clocks. Peak is the largest absolute error. **Period RMS** measures
the error in the interval between adjacent clocks against one fitted period.

- **Raw** includes all received clocks after startup and every adjacent interval.
  A missing tick produces a long interval. The phase fit preserves the inferred
  tick positions, so a gap need not cause a lasting phase shift.
- **Filtered** includes valid clocks and clean one-tick intervals. If a late tick
  is followed by a short interval that brings the clock back on schedule, the
  classifier can retain the tick's position while excluding the anomaly and
  both adjacent intervals. Counts describe the current window.

The plot autoscales in milliseconds. A moving fit can absorb slow drift.
See the [comparison with takt4](docs/jitter-measurement-comparison.txt)
for the test results and the limits of each timestamp source.

**ALSA RawMIDI** requires kernel timestamps from `CLOCK_MONOTONIC_RAW`.
Bytes in the same read share one timestamp. The monitor never falls back to
userspace timestamps. A device may be busy if another client already owns it.
Use **Stop** and **Refresh** to switch sources. Monitoring one device at a
time avoids combining different timestamp origins.

The PipeWire callback forwards graph timestamps through a preallocated ring.
Analysis and rendering run outside that callback. A graph clock, rate or
quantum change starts a fresh window. A second without clocks clears stale
readings and the monitor waits for cadence again. Buffer overflow stops the
session with an error. The analysis window holds up to 4,096 clocks.

### List MIDI sources

```bash
midijitter devices                        # PipeWire sources (default)
midijitter devices --backend alsa-raw     # ALSA RawMIDI devices (hw:card,device,subdevice)
```

### Manual PipeWire capture

1. Find the source port id (ids shift between sessions, always re-check):

```bash
midijitter devices
```

2. Start the capture — it waits for you to create the link:

```bash
midijitter record \
  --source "Scarlett 18i20 USB MIDI 1 (capture)" \
  --duration 60 \
  --output capture.json \
  --manual-connect
```

3. In another terminal, link the source port to the exposed sink input
(e.g. source port `114`; use the id from step 1, not this example):

```bash
pw-link 114 $(pw-cli ls Port | awk '/^\tid /{id=$2; gsub(/,/,"",id)} /port.alias = "midijitter-capture:input_1"/{print id; exit}')
```

or connect them in a patchbay such as `qpwgraph`. The app prints
`Link active: recording started.` once the link streams. Recording ends on
its own after `--duration`, or cleanly on `Ctrl-C`.

### Raw ALSA capture

```bash
midijitter devices --backend alsa-raw
```

```bash
midijitter record \
  --backend alsa-raw \
  --source hw:2,0,0 \
  --duration 60 \
  --output alsa.json
```

### Analyze

```bash
midijitter analyze capture.json              # human-readable report
midijitter analyze capture.json --json       # machine-readable JSON
midijitter analyze capture.json --csv out.csv
```

`analyze` detects the capture format from `format_version`: v1 files use the
existing single-stream report, while v2 paired files produce a paired text or
JSON report. Pair CSV output and paired plots are intentionally deferred.

### Compare a live round-trip

```bash
midijitter compare-live \
  --reference "DAW MIDI Clock" \
  --returned "Interface MIDI In" \
  --duration 60 \
  --output paired.json
```

This PipeWire-only command resolves both selectors from the same `devices`
list, rejects an identical source selection, and records both inputs through
one filter process callback. The reference and returned events therefore share
one PipeWire graph clock and one common timestamp origin; they are not
timestamped or aligned in separate captures. The completed v2 capture is saved,
reloaded, and then passed to the same paired analyzer used by offline
`analyze`.

The topology is two MIDI input ports (`reference` and `returned`) on the
`midijitter-paired-capture` filter. Use stable identities when display names are
ambiguous. A disconnected source or unavailable PipeWire daemon is reported as
an actionable command error rather than being treated as a valid comparison.

The report includes measured BPM, fitted clock period, phase jitter (RMS, σ,
mean/median absolute, P95/P99, min/max, peak-to-peak), period jitter, and
counts of missing/duplicate/anomalous clocks. Startup classification and
anomaly details are also included in the text report, JSON, and CSV. Anomalous
events are preserved in the capture and excluded from clean statistics
explicitly. Captures with graph-rate or quantum transitions are preserved but
rejected from analysis (v0.1).

Single-stream text and JSON reports include both populations. In JSON,
`phase` and `period` retain the filtered values, and `raw_phase` and
`raw_period` provide their raw counterparts.

JSON and CSV retain every analyzed clock row. Each row records its event
disposition (`Valid`, `StartupTransient`, `Duplicate`, or `Anomalous`) and its
independent interval disposition (`Normal`, `Missing`, or `Anomalous`), plus
`missing_before`. A missing clock is an interval property; the first event
after a gap may still be a valid phase observation.

### Plot

```bash
midijitter plot capture.json --output-dir plots/
```

Creates `phase.png` (phase error over time, zero reference),
`period.png` (inter-clock interval with fitted-period reference), and
`phase-histogram.png`.

### Compare captures

```bash
midijitter compare capture.json alsa.json
```

Re-analyzes each capture and renders metrics side by side, warning when
backends/interfaces/rates/versions differ. Independent runs cannot isolate a
backend's contribution exactly — the source may vary between runs.

### Synthetic testing

```bash
midijitter simulate --bpm 120 --duration 60 --jitter-std 1ms --output synthetic.json
```

Generates a deterministic, versioned capture for regression testing. Supports
periodic jitter, missing/duplicate rates, linear drift (`10ppm/s`), and a
`--seed`.

### Advanced metrics

```bash
midijitter rolling capture.json --window 5    # rolling BPM over a 5 s window
```

## Startup detection

PipeWire/ALSA-seq analysis waits for eight consecutive plausible one-tick
intervals by default before selecting the live anchor. The first event of that
confirmed run receives tick zero; earlier events remain in the capture as
startup transients and are excluded from fit, statistics, rolling output, and
plots. This prevents the link-time stale backlog from becoming a phase
extreme. Other backends do not enable cadence filtering unless requested.

```bash
midijitter analyze capture.json
```

Tune or disable cadence detection when diagnosing a capture:

```bash
midijitter analyze capture.json --startup-cadence 16
midijitter analyze capture.json --startup-cadence 0
```

Use `--settle` as an additional lower bound when the link needs a known warm-up
period. It does not replace cadence confirmation:

```bash
midijitter analyze capture.json --settle 1s
```

`--settle` accepts durations like `500ms` or `1s`. The report uses neutral
terms such as `Zero/duplicate backlog`; it does not claim ALSA-seq bridge
provenance unless the capture provides that evidence.

The settle boundary is strict: a candidate cadence run must begin at or after
`capture_start + settle`. Once the run is confirmed, all events before its
first event are startup transients.

## Interpretation notes

- Constant latency is removed by the fitted clock intercept; variable latency
  is part of the observed jitter.
- A stable source at 119.98 BPM reports near-zero jitter — the measured tempo
  is fitted, never assumed.
- Missing/duplicate clocks and USB batching are part of the system under test
  and are preserved, not smoothed away. Startup transients are excluded from
  the benchmark population; post-startup anomalies remain visible and receive
  a separate count and worst-residual summary.
- Clean phase metrics use only `Valid` events. Clean period metrics require
  both adjacent events to be `Valid`, a one-tick step, and a `Normal` interval,
  so an anomaly cannot contaminate either neighboring period measurement.
- Prefer RMS/P99 over peak-to-peak as the stability headline: a single
  exceptional excursion (for example, an unfiltered startup flush) dominates
  peak-to-peak while telling you nothing about the clock population.

## Development

```bash
cargo test
cargo test --features gui
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
```

The capture backends live behind a `CaptureBackend` trait; analysis is fully
independent of PipeWire and ALSA, so offline analysis works on any capture.
