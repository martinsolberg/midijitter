# midijitter

Measure MIDI Clock jitter on Linux. Watch a clock in real time with the optional
desktop monitor, or record timestamped events with the CLI and analyze them
later. Both use the same clock fit and support PipeWire and ALSA RawMIDI.

![Demo monitor at 120 BPM showing a late clock in the raw phase trace and the raw and filtered statistics](docs/monitor.png)

*Five seconds of simulated MIDI Clock. The amber point is one late tick.
Its 4.592 ms phase error dominates the raw peak but barely moves the 99th
percentile. The filtered peak is 0.728 ms.*

[Build and run](#build-and-run) · [Read the statistics](#reading-the-statistics) ·
[Record a capture](#record-a-capture) · [Handle startup bursts](#startup-bursts) ·
[Diagnose receiver spikes](#diagnose-receiver-spikes)

This is an experimental, AI-assisted project. The author is learning Rust
and MIDI protocol implementation. Validate results against a known source
before drawing conclusions about hardware.

## Build and run

Use a current stable Rust toolchain and the PipeWire, ALSA, Clang and
Fontconfig development libraries. On Debian 13 (x86-64), install them with

```bash
sudo apt install build-essential pkg-config libpipewire-0.3-dev libspa-0.2-dev libasound2-dev libclang-dev libfontconfig-dev
```

For the CLI and desktop monitor on Wayland or X11, build with the `gui`
feature and try the demo. It runs without a MIDI device or PipeWire daemon.

```bash
cargo build --locked --release --features gui
./target/release/midijitter monitor --demo
```

For a CLI-only build, run `cargo build --locked --release`. Both builds write
`target/release/midijitter`. The examples below assume the binary is on your
`PATH`. From the repository root you can use `./target/release/midijitter`
in place of `midijitter`.

### Live monitor

Run `midijitter monitor` and enable MIDI Clock transmission on your source.

1. Choose an **Input** and a **Window** of 2, 5, 10 or 30 seconds. Press
   **Start**. For manual PipeWire routing, select **Manual routing** and link
   one source to `midijitter-monitor:input_1` in your patchbay.
2. Switch between **Phase error** and **Period error**. Select **Raw** or
   **Filtered** to change the trace. Hover over a point to read its value.
   The vertical scale adjusts automatically, so check the axis when comparing runs.
3. Press **Stop** to release the port before switching inputs or changing
   the window. **Refresh** rescans devices. Use `record` to save a capture.

The monitor waits for eight plausible intervals, then updates the fit about
ten times a second. Statistics and counts cover the current window, up to
4,096 clocks. A short window can hide slow tempo drift. A second of silence
or a PipeWire clock, rate or quantum change starts a fresh window. Buffer
overflow stops monitoring with an error.

## Reading the statistics

MIDI Clock sends 24 timing messages (`0xF8`) per quarter note. At 120 BPM
that is 48 ticks per second, or **20.833 ms between ticks**. midijitter fits
a straight line through valid tick positions and timestamps to estimate the
tempo and starting time. A steady 119.98 BPM clock can have almost zero jitter.

**Phase error** is how early (negative) or late (positive) a tick arrived
relative to that grid. **Period error** is the interval since the previous
tick minus the fitted period. A positive value means a longer gap.

| Display | How to read it |
| --- | --- |
| BPM | Tempo calculated from the fitted period at 24 ticks per quarter note. |
| Phase RMS | Root mean square of the phase errors. Larger deviations carry more weight. |
| Phase P99 | 99th percentile of absolute phase error. A reading of 0.200 ms means about 99% of ticks landed within ±0.200 ms of the grid. |
| Phase peak | Largest absolute phase error. Check this alongside P99 for rare spikes. |
| Period RMS | Root mean square of the interval errors. This shows how evenly adjacent ticks are spaced. |
| Clocks | Received clock messages in the live window after startup, including duplicates and anomalies. |
| Missing | Inferred skipped ticks when a gap fits a multiple of the period. No replacement events are generated. |
| Duplicates | Ticks with a timestamp equal to or earlier than the preceding tick. Batched delivery can cause this. |
| Anomalies | Ticks the interval classifier cannot place normally, including isolated displaced ticks. |

The classifier allows a one-tick interval to vary by ±20% of the fitted
period (about ±4.17 ms at 120 BPM). It also checks for gaps and recovery
after a displaced tick. **Zero anomalies can coexist with a 1 ms phase
spike.** Use the peak and the plot to spot these excursions.

### Raw and filtered views

Both rows use the same fitted clock. **Raw** includes every received tick
and adjacent interval after startup. **Filtered** uses valid ticks for phase
and only normal one-tick intervals between two valid ticks for period.
The amber markers on the raw trace identify excluded observations.

The demo adds 5 ms to one tick every ten seconds, starting at 2.5 seconds.
Background jitter affects its exact position. In the same window shown
above, the late tick lengthens one interval and shortens the next. That
produces **one phase spike and two period errors**. The filtered view omits
both affected intervals.

![Period error view of the same simulated window, with one long and one short interval marked in amber](docs/monitor-period.png)

## Where timestamps come from

| Backend | Measurement |
| --- | --- |
| PipeWire (default) | The graph cycle position plus each event's frame offset. This measures timing presented to PipeWire applications. Use a running PipeWire session with a session manager such as WirePlumber. |
| ALSA RawMIDI | Kernel-timestamped reads using `CLOCK_MONOTONIC_RAW`. Bytes in the same read share a timestamp. The monitor requires kernel timestamps. Only the CLI offers an explicit `--allow-userspace-timestamps` fallback, labeled in the capture. |

A single-stream fit removes constant latency. Variable delays from the
source, interface, USB transport and software can all affect the result.
Separate runs cannot isolate an individual component. See the
[measurement comparison with takt4](docs/jitter-measurement-comparison.txt)
for the synthetic tests and their limitations.

## Record a capture

```bash
midijitter devices
midijitter devices --backend alsa-raw
```

For `--source`, copy the exact display name or the full identity from the
second column. Quote names containing spaces. A bare PipeWire port ID or
the serial number after `#` will fail to match. Recheck the list after
reconnecting a device.

### PipeWire

```bash
midijitter record --source "MIDI Dispatch: MIDI 1 (capture)" \
  --duration 125 --output pipewire.json
```

If automatic routing captures no clocks, check that the source is sending
clock and repeat the command with `--manual-connect`. While it waits, link
the chosen output to `midijitter-capture:input_1` in a patchbay such as
qpwgraph. To link from a second terminal, find the current output and input
IDs and substitute them for the example IDs below.

```bash
pw-link -oI
pw-link -iI
pw-link 129 145
```

The manual recorder prints `Link active: recording started.` when the link
streams. Verify the route with `pw-link -l`. A streaming link can still
carry no MIDI Clock messages.

### ALSA RawMIDI

```bash
midijitter record --backend alsa-raw --source hw:3,0,0 \
  --duration 125 --output alsa.json
```

If the input is busy, stop monitoring and check for clients or ALSA
sequencer subscriptions using that input (`aconnect -l`). Release the
input before retrying. For either backend, use `--ticks` instead of
`--duration` to stop after a specified number of clock messages.

## Analyze a saved capture

```bash
midijitter analyze pipewire.json
midijitter analyze pipewire.json --json > report.json
midijitter analyze pipewire.json --csv ticks.csv
```

- **Capture JSON** preserves source and timestamp metadata, event order,
  timestamps and recognized real-time messages. Only Clock events contribute
  to jitter. The report counts Start, Continue and Stop separately.
- **Text report** includes fitted BPM and period, raw and filtered jitter,
  startup and exclusion counts, and details of the worst anomalies. Use
  earliest and latest phase errors to distinguish early and late ticks.
  Peak-to-peak is the difference between those extremes.
- **Analysis JSON** includes per-clock rows and both sets of statistics.
  `phase` and `period` are filtered, while `raw_phase` and `raw_period` include
  all post-startup observations. Timing fields ending in `_ns` use nanoseconds.
  Summaries include standard deviation and absolute P95 and P99 errors.
- **CSV** gives each clock's time, tick index, ideal time, errors and
  classifications. A valid tick can follow a gap, so check both `disposition`
  and `interval_disposition` along with `missing_before`. The `period_error_ms`
  field is blank for intervals excluded from the filtered statistics.

Single-stream captures use format v1. Analysis rejects captures with graph
rate or quantum transitions. The original recording remains available.

### Startup bursts

Opening an input can release many buffered clocks within a millisecond.
Both the live monitor and offline analysis now require eight consecutive
plausible intervals for PipeWire and ALSA RawMIDI by default. A recording
needs at least nine live clocks to satisfy this check.

For matching two-minute comparisons from the 125-second recordings above,
skip the first five seconds and require eight plausible intervals on both
inputs. The first tick of the confirmed run becomes tick zero. Earlier
events remain in the file and are excluded from both statistics rows.

```bash
midijitter analyze alsa.json --startup-cadence 8 --settle 5s
midijitter analyze pipewire.json --startup-cadence 8 --settle 5s
```

Use `--startup-cadence 8` alone to keep the first regular ticks. With
`--startup-cadence 0`, the analyzer bypasses the entire startup check,
including `--settle`. The `plot`, `rolling` and `compare` commands reanalyze
the original captures using backend defaults.

## Diagnose receiver spikes

Split a single MIDI clock into **two different physical interfaces**.
Use one as a kernel-timestamped ALSA RawMIDI input and the other as a
PipeWire input. Keep the clock running before opening the ports. Discover
both selectors first, since card numbers and port identities can change.

```bash
midijitter devices --backend alsa-raw
midijitter devices --backend pipewire
midijitter diagnose --alsa hw:3,0,0 \
  --pipewire "Scarlett 18i20 USB: MIDI 1 (capture)" \
  --duration 600 --warmup 5 --thresholds-ms 0.5,1,2 \
  --output-dir measurements/idle-A
```

`diagnose` opens RawMIDI before linking the exact PipeWire port. The graph
runs for the requested duration **plus** warmup. Both workers record
application observation times on the same Linux monotonic raw clock.
The report uses the interval from the first observed callback plus warmup
up to the final callback, then confirms cadence on each input. Jitter is
fitted separately on each backend's original timeline. Swap interfaces
and repeat to see whether the spikes follow the backend or the hardware.

The output directory must be new. A successful session contains five files.

| File | Contents |
| --- | --- |
| `session.json` | Run settings, source identities, start time, kernel, ALSA, PipeWire library and CPU 0 governor where available. |
| `alsa.json`, `pipewire.json` | Original v1 captures including warmup. PipeWire server version is recorded when available. |
| `trace.json` | ALSA read times indexed by event sequence and PipeWire cycle samples including empty MIDI buffers. |
| `report.json` | Common time bounds, per-input phase and period statistics, threshold counts, spike history and callback timing. |

For any v1 capture, including older recordings, recompute spike statistics
on that file's timeline. This mode cannot reconstruct application observations
or the shared window from a single file.

```bash
midijitter spikes measurements/idle-A/pipewire.json --settle 5s --thresholds-ms 0.25,0.5,1
```

**Reading the report**

- Thresholds count individual clocks whose absolute raw phase error strictly
  exceeds each limit. A large spike can count towards several limits. Rates
  use elapsed time between the first and last retained clocks. History lists
  each clock above the smallest limit once, with signed error and sequence.
- `p999_ms` and `p9999_ms` are P99.9 and P99.99. The phase and period
  tails use absolute errors including anomalies. On short runs these
  percentiles can equal the peak. Check clock counts and span first.
- `alsa_read_minus_kernel` measures the time from the kernel timestamp to
  completion of the application read. Events from one read share a time.
- `callback_minus_driver` compares the PipeWire callback observation with
  the driver's cycle timestamp on CLOCK_MONOTONIC. A spike includes the
  current and previous offsets and the MIDI event offset in frames. Compare
  these with the usual callback offset, position discontinuities and
  callbacks past the next estimated wakeup. These are clues about scheduling.
  A large offset alone cannot establish an xrun or its cause.
- `observed_raw_ns` locates a spike on the shared application timeline.
  For PipeWire, `cycle_index` points directly into `pipewire_cycles`.
  A cycle owns events from `first_event_index` up to the next cycle's
  index, excluding that endpoint. The last cycle ends at the event count.
  `sample_span_ns` measures the gap between the two raw clock reads around
  the monotonic sample. Large gaps reduce timing precision.

Avoid subtracting independently normalized capture times or assuming equal
sequence numbers identify the same clock. The app does not measure the
Octatrack's send time, absolute DIN latency or Bitwig's internal timing.
For the four-run comparison see [Receiver test protocol](docs/receiver-test.md).

## Other CLI tools

### Compare recordings and plot jitter

Use two captures that analyze successfully with their default settings.
If an ALSA recording starts with a burst, use the separate `analyze`
commands above to compare the same settling period.

```bash
midijitter compare idle.json load.json
midijitter plot pipewire.json --output-dir plots/
midijitter rolling pipewire.json --window 5
```

`compare` shows independent runs side by side and warns about differing
backends, interfaces, rates or versions. `plot` writes `phase.png`,
`period.png` (actual intervals against the fitted period) and
`phase-histogram.png`. `rolling` reports tempo over an approximate five-second
window in this example.

### Measure round-trip latency

```bash
midijitter compare-live \
  --reference "DAW MIDI Clock" \
  --returned "Interface MIDI In" \
  --duration 60 --output paired.json
midijitter analyze paired.json --json > paired-report.json
```

Select two distinct PipeWire sources. Both enter the same filter callback
on a shared graph clock. The command saves a paired v2 capture, reloads it
and reports the results. Paired analysis matches ticks and reports latency
for valid pairs, including median, P95, range and standard deviation.
It supports text and JSON output. CSV and plots require a single stream.

### Generate a repeatable test signal

```bash
midijitter simulate --bpm 120 --duration 60 --jitter-std 1ms --output synthetic.json
midijitter analyze synthetic.json
```

Use `--seed` to reproduce a run. The simulator also supports periodic jitter,
missing and duplicate ticks, and linear tempo drift.

## Development

```bash
cargo test --locked
cargo test --locked --features gui
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
```

The capture backends implement `CaptureBackend`. The analysis code runs
independently of PipeWire and ALSA, so saved captures can be analyzed offline.
