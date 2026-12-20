# Where timestamps come from

| Backend | Measurement |
| --- | --- |
| PipeWire (default) | The graph cycle position plus each event's frame offset. This measures timing presented to PipeWire applications. Use a running PipeWire session with a session manager such as WirePlumber. |
| ALSA RawMIDI | Kernel-timestamped reads using `CLOCK_MONOTONIC_RAW`. Bytes in the same read share a timestamp. The monitor requires kernel timestamps. Only the CLI offers an explicit `--allow-userspace-timestamps` fallback, labeled in the capture. |

A single-stream fit removes constant latency. Variable delays from the
source, interface, USB transport and software can all affect the result.
Separate runs cannot isolate an individual component. See the
[measurement comparison with takt4](jitter-measurement-comparison.txt)
for the synthetic tests and their limitations.
