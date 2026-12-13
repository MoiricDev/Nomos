# Perception Test validation subset

This lane evaluates four evidence contexts on the official multiple-choice video QA validation data from [Google DeepMind Perception Test](https://github.com/google-deepmind/perception_test/tree/3938d2f1ba3a6b502025741cea4cd73c7b3bdfaf). It uses one question per source. The roster contains 16 development sources and 64 held sources sampled from 5,260 official challenge sources. The held subset supports a local comparison. The benchmark’s challenge test split and server leaderboard are separate evaluations.

## Inputs and acquisition

`roster.py` verifies the SHA-256 digest of the official challenge validation source list, annotation ZIP and cut map. The source list and annotation keys must agree. It selects the minimum SHA-256 ranked question within each source, then ranks sources by SHA-256. In each hash the UTF-8 string `X-31 Perception Test valid v1` precedes the domain `question` or `source`. NUL bytes delimit the domain, original source ID and decimal question index where present. The first 16 ranked sources are the development partition and the next 64 are held. The roster preserves the original question, index and three ordered options. The export stays outside the official annotation directory and omits the answer and question category fields.

`acquire.py` reads the central directory of the official Google Cloud Storage validation ZIP64 and addresses only selected video members. Each HTTPS request specifies the object generation, `If-Match` ETag, identity encoding and one exact range. It checks the partial-response status, byte count and identity before reading the bounded body. Python’s ZIP reader checks member bounds and CRC. The extraction receipt records offsets, ranges, CRCs and file SHA-256 digests. A targeted retry can use a previous split receipt to request failed members. The original attempt used a 64 MiB member cap. One official development member exceeded it. The 128 MiB cap admitted that member in the retained retry. The 80 enrolled members represent 970,797,316 compressed bytes from the 75,375,143,328-byte archive.

`project.py` admits files whose SHA-256 matches the acquisition receipt. Seven official validation videos have explicit cut frames. For those videos, the projector uses the zero-based cut index as an exclusive boundary, verifies the decoded frame count, physically trims the clip, and verifies that exactly the preceding frames remain. It limits audio and the observed timeline to the first excluded frame’s presentation timestamp, rounded down to a millisecond. A cutoff of `-1` admits the full video. The projector applies X-30’s 30-second windows, four contact-sheet images per window and 10-second mono speech chunks. Projected window boundaries and hashes appear in the worker’s `projection.json`.

## Candidate contexts

| Arm | Candidate context |
| --- | --- |
| `question_only` | The official question and ordered options |
| `transcript` | The same question and options, with timecoded SONAR speech reports |
| `flat` | The same question and options, with timecoded SONAR speech reports and SmolVLM visual reports |
| `journal` | The flat context plus bounded provisional claims whose referenced reports are already in the flat context. With no admitted claims, the full prompt bytes match the flat case. |

The X-30 offline runner uses the same pinned Qwen2.5-1.5B-Instruct checkpoint for all four answers. A deterministic generation yields one of `A`, `B`, or `C` mapped to zero-based original option indices. The parser admits an optional period after the letter. The journal applies the X-30 proposal extractor to retained reports, writes the proposals into the Rust-backed event journal, and checks replay before the arm uses them. The model sees the journal claims as provisional. Text and image inference use local Bubblewrap sandboxes with minimal mounts and no networking. The official annotations and answer key stay outside those sandboxes.

An evidence arm requires all of its model stages to return and the required reports to be present. Untranscribed speech can yield a missing transcript outcome even when the visual arm remains available. The terminal worker evidence records all four outcomes per enrolled unit, along with input hashes, prompt and model receipts, observations, context, and journal replay. An unavailable condition remains an enrolled row with a null choice and its status. The official notebook’s `calc_top1` expects a complete result and validates the selected option string. Score complete arms with that definition on the enrolled subset and retain coverage on every arm. For incomplete arms, report the number correct over all enrolled rows and the number answered. A complete-case score uses its answered denominator explicitly.

## Local replay

The private source archive is `/data/violet/x31-runs/native`, with `custody`, `source`, and `roster.json` derived from official downloads. With the X-31 archive enabled in the X-30 lifecycle wrapper, run each projection and evaluation batch from a Violet workspace. Each batch is bounded to 16 sources.

```sh
python3 -B experiments/X-31/native/roster.py "$native/custody" "$native/roster.json"
python3 -B experiments/X-31/native/acquire.py "$native/roster.json" "$native/source/development" development
python3 -B experiments/X-30/lifecycle.py /data/violet/x31-runs x31-native-dev-project-01 600 -- \
  python3 -B experiments/X-31/native/project.py "$native/roster.json" "$native/source" development 0 16
python3 -B experiments/X-30/lifecycle.py /data/violet/x31-runs x31-native-dev-infer-01 2700 -- \
  python3 -B experiments/X-31/native/evaluate.py "$native/roster.json" \
  /data/violet/x31-runs/attempts/x31-native-dev-project-01/evidence/projection.json "$world"
```

The reused `violet-world` debug executable was retained under the X-30 archive at `trash/derived-core-target/debug/violet-world`. Its pinned SHA-256 is `8c4e66d01f1257f1ecee783bc727dd5715dec25942ecb4af83ec03f8af008c4f`.

`run_batch.sh` combines the projection and evaluation commands in one worker attempt. Use held ranges `[0,16)`, `[16,32)`, `[32,48)`, and `[48,64)` with distinct attempt IDs.

The original development run rendered an empty proposal field for some journal prompts. The amended prompt omits that field when no claims are admitted. `evaluate.py --reuse-development TERMINAL` verifies and reads the original sealed observations and journal state, then replays only the development answer stage. The replay proves the model pins, request budget and all prompt bytes other than that empty field agree with the original. The output includes per-request old and new hashes. Held runs recompute all their evidence with the amended renderer.
