# Diagnose receiver spikes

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
For the four-run comparison see [Receiver test protocol](receiver-test.md).

## Measure round-trip latency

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
