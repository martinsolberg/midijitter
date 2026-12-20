# Analyze a saved capture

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

## Startup bursts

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

## Compare recordings and plot jitter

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

## Generate a repeatable test signal

```bash
midijitter simulate --bpm 120 --duration 60 --jitter-std 1ms --output synthetic.json
midijitter analyze synthetic.json
```

Use `--seed` to reproduce a run. The simulator also supports periodic jitter,
missing and duplicate ticks, and linear tempo drift.
