# Record a capture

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

See [Analysis](analysis.md) for reporting and startup handling.
