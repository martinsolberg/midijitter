# Receiver test protocol for a local agent

Measure whether MIDI timing spikes follow PipeWire, the interface, or Bitwig
load. The Octatrack sends a steady 120 BPM clock through a MIDI Solutions
Thru to the MIDI Dispatch and Scarlett 18i20. Leave the clock, cabling, USB
ports, routing, audio settings and scheduling policy unchanged throughout.
Keep measurement files local and outside version control.

## Prepare

1. From the updated midijitter checkout, record the Git revision and build
   the CLI. Use the binary from this build for every run.
2. List the devices. Resolve each input from its current name and identity.
   Verify the physical devices are distinct. Use the exact PipeWire capture
   port, including spaces. A numeric serial alone is insufficient.
3. Record the current graph rate and quantum from the running graph when
   available. The reported baseline is 24 kHz and 512 frames. If the active
   graph differs, record the actual values. Do not force a rate or quantum.
4. Verify Bitwig is closed for A and B. If a port is busy, inspect
   `aconnect -l`, `pw-link -l` and device ownership. Report the conflict and
   pause before changing subscriptions, killing clients or stopping services.

```bash
cargo build --locked --release
mj=./target/release/midijitter
git rev-parse HEAD
"$mj" devices --backend alsa-raw
"$mj" devices --backend pipewire
```

## Capture

Use a fresh parent directory and a new output directory for every attempt.
Start with a 15-second check in each orientation. Verify both streams have
about 720 clocks after warmup, about 120 BPM and matching spans. If one
stream is absent or has severe gaps, diagnose the routing before continuing.
Keep the check runs separate from the full measurements.

```bash
"$mj" diagnose --alsa "$raw_input" --pipewire "$pw_input" \
  --duration 15 --warmup 5 --thresholds-ms 0.5,1,2 --output-dir "$new_dir"
```

Use the same command with `--duration 600` for each full run. Each command
records both inputs together. Wait for it to finish before starting the next.

| Run | RawMIDI | PipeWire | Workload |
| --- | --- | --- | --- |
| A | Dispatch | Scarlett | Bitwig closed |
| B | Scarlett | Dispatch | Bitwig closed |
| C | Dispatch | Scarlett | Bitwig running |
| D | Scarlett | Dispatch | Bitwig running |

After B, pause for the operator to start Bitwig and confirm a repeatable
workload. Keep the same project and playback state for C and D. Log any
change in the actual graph rate or quantum. If a session fails, preserve
the partial files and use a new directory for any retry.

## Return

- Keep all five JSON files per completed session. Include the commit,
  commands, device mapping, Bitwig state and any warnings in a short log.
- Summarize each backend per run with clock count, span, missing clocks,
  duplicates, anomalies, spikes per minute at each threshold, P99.9,
  P99.99 and peak absolute phase error. Expect about 28,800 clocks per
  stream per full run. Flag incomplete runs and configuration changes.
- Check whether the largest PipeWire spikes coincide with unusual callback
  offsets in that cycle or the preceding one. Include graph discontinuities,
  callbacks past the estimated next wakeup and ALSA read delays. Use the
  shared raw observation timestamps to inspect nearby activity.
- Report which patterns follow the interface, backend or workload and
  which remain uncertain. Treat Bitwig as a workload. Its internal event
  timing and absolute source-to-receiver latency are outside this test.
  Leave workstation tuning for a separate experiment.
