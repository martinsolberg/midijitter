# Reading the statistics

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

![Period error view of the same simulated window, with one long and one short interval marked in amber](monitor-period.png)

For timestamp sources and limitations, see [Measurement methods](measurement.md).
