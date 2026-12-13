# Episode grounding and state revision

This lane compares report extraction, temporal encoding, structured state and visual readback for an entire video. The [initial availability snapshot](availability.json) records source status at the synthetic qualification. The [full-film evidence](../disposition.md#full-creator-films) records subsequent acquisition and independent scoring of the three planned titles.

## Input contract

Place an authorized, full audiovisual file beside a private manifest. The manifest contains exactly five fields. Set `id` to an episode ID from [availability.json](availability.json), `media` to a local basename, `media_sha256` to its SHA-256, `source_url` to its creator source, and `authorization` to the recorded basis for using the file. Full-length authorized inputs and held evidence stay outside version control. The runner verifies the hash before and after projection. The manifest records an asserted authorization and episode identity. It cannot establish either from the media bytes.

For a YouTube release with a publisher-provided file or uploader export, use [publisher-file intake](INTAKE.md). This supports viewing a new source and journaling observations outside the fixed comparison roster.

The projector enrolls every consecutive 30-second window, including the final partial interval. It retains four ordered samples for a contact sheet, a native 16-frame clip where duration permits, and mono 16 kHz PCM audio in consecutive intervals up to 10 seconds. Sampling times describe the resampled timeline. Failed windows remain in the enrollment denominator. Temporal diagnostics use exactly the same frames in forward and reversed order. Explicitly supply a frozen JSON array of window IDs for native clip diagnostics on public episodes. The audio-shift control holds the visual report fixed and changes only to an earlier audio report, so the control does not supply future evidence.

## Run path

Projection requires FFmpeg and FFprobe. The synthetic generator also requires `espeak-ng`. Model inference uses Bubblewrap, the retained X-29 runtime at `/data/violet`, and the pinned checkpoints recorded in runtime receipts. SVG readback requires ImageMagick’s `convert` with SVG support. State integration requires the Rust `violet-world` binary and the media journal adapter. Missing inputs and model artifacts appear in per-stage receipts.

Run CPU work through the X-30 lifecycle wrapper. Give each command a fresh destination in the attempt’s scratch or evidence directory.

```sh
python3 -B experiments/X-30/media/media.py stage /path/to/private-source.json "$VIOLET_X30_SCRATCH/derived"
python3 -B experiments/X-30/media/inference.py observe "$VIOLET_X30_SCRATCH/derived" \
  "$VIOLET_X30_ARTIFACTS/native" --anchors /path/to/frozen-anchors.json
python3 -B experiments/X-30/media/reason.py integrate "$VIOLET_X30_ARTIFACTS/native/observations.json" \
  "$VIOLET_X30_ARTIFACTS/integrate" --journal experiments/X-30/state/journal.py \
  --world /path/to/violet-world --db "$VIOLET_X30_SCRATCH/episode.sqlite"
python3 -B experiments/X-30/media/reason.py evaluate "$VIOLET_X30_ARTIFACTS/integrate/timeline.json" \
  /path/to/frozen-questions.json "$VIOLET_X30_ARTIFACTS/comparison"
python3 -B experiments/X-30/media/reason.py shift-audio "$VIOLET_X30_ARTIFACTS/native/observations.json" \
  /path/to/frozen-questions.json "$VIOLET_X30_ARTIFACTS/shifted"
python3 -B experiments/X-30/media/media.py timeline "$VIOLET_X30_SCRATCH/derived" \
  "$VIOLET_X30_ARTIFACTS/timeline.md" --diagnostics "$VIOLET_X30_ARTIFACTS/native/observations.json" \
  --state "$VIOLET_X30_ARTIFACTS/integrate/timeline.json"
```

For local qualification, make material with `media.py fixture`, stage it with `--synthetic`, and use [the fixture roster](fixture-roster.json). The deterministic pixel control reads the projected contact PNGs, independent of model text. Use `control.py DERIVED OUTPUT --journal JOURNAL --world BINARY --db FRESH_DB` to bind its measured colors through the same Rust event and review protocol. Pass its report to `media.py timeline --control` to show the accepted measurements alongside model proposals.

The model adapters reuse pinned local X-29 assets. SONAR maps waveform to speech embedding and decodes that embedding as English text. SmolVLM labels a contact image or reads a rendered diagram. V-JEPA 2 produces visual clip features whose hashes and pooling statistics characterize sensitivity to order. Qwen2.5-1.5B-Instruct translates reports into proposed claims and answers questions. Candidate models run in the existing offline sandbox with only their input and pinned assets. A changed clip vector establishes order sensitivity for the sampled pixels. It does not assign a semantic meaning to any vector coordinate.

## Comparison

The answer-free roster contains `episode` and `questions`. Each question contains `id`, `kind` (`evidence` or `transfer`), `pair` (null for evidence or a pair ID for transfer), `at_ms` (a frozen window boundary), and `question`. Hold out 12 evidence questions and four balanced transfer pairs for each public episode. Freeze the roster and independent key before candidate inference. The fixture roster checks mechanics on known synthetic colors.

Use the same Qwen checkpoint and context ceiling across five arms. Prior supplies the question alone, transcript supplies timecoded speech, and flat supplies chronological speech and image reports. Typed uses the identical retained reports plus provenance-linked provisional claims. Rendered adds SmolVLM’s readback of an SVG generated from those same proposals. Later windows are withheld at earlier cutoffs. The arms share an outer context ceiling, with typed and rendered arms adding their respective representations to the fixed flat report subset. Their realized token counts can differ and are logged. Neither a proposal nor reading it from an SVG writes a verified fact. If input, model output or a rendered read is unavailable, the row retains that status against the original denominator.

After freezing the candidates, evaluate with `grade.py CANDIDATES ROSTER HELD_KEY SCORE` outside the candidate sandbox. The private key contains `episode`, `roster_sha256`, and `entries` keyed by question ID. Each entry contains `accepted` (the independently frozen answer aliases) and `supporting_ms` (supporting half-open intervals). Report exact answer matches, timestamp overlap, their intersection and complete transfer pairs. Timestamp overlap measures localization. Review whether the cited content actually entails the answer separately.
