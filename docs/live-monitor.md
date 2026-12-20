# Live monitor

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

See [Reading statistics](statistics.md) for definitions and examples.
