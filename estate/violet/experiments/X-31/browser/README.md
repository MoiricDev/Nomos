# X-31 browser playback qualification

Use an isolated Chrome profile to check that the public YouTube watch page
provides rendered video and audible output. The probe records the player's
video ID, title, channel, media clock and terminal timestamp. Its frame
receipts use the presentation timestamps exposed by
`requestVideoFrameCallback`. Audio is sampled from the recording monitor of a
dedicated Pulse sink. The probe leaves the default sound device untouched.

Run on a machine with Chrome, PulseAudio or PipeWire's Pulse compatibility
server, and an FFmpeg build with the Pulse input.

```sh
python3 -B experiments/X-31/browser/capture.py DxL2HoqLbyA "$PRIVATE_PROBE_DIR"
python3 -B experiments/X-31/browser/qualify.py "$PRIVATE_PROBE_DIR" "$HARNESS_COMMIT"
```

The default 12-second probe retains four planned still targets and 16 planned
clip targets. A missed frame is recorded with its observed media time. The
qualification checks the ordered clip and an approximately eight-second audio
segment dated by the player and Pulse clocks. The measured synchronization
residual excludes uncertainty in browser and sound-server buffering. Treat the
clock alignment as approximate.

The private directory contains rendered images, captured audio and timestamp
logs. Its sealed qualification describes a short observation of the stated
video. Whole-episode coverage and candidate results use separate receipts.
