# X-30 architecture decisions

```text
Source window
  ↓
Module reports and timecoded observations
  ↓
Proposed claims with evidence
  ↓ independent review
Accepted fact, conflict, or unknown
  ↓
Evidence-bound view for a specialist
```

The journal is the canonical record. Rust reduces that record to a bounded view for a particular query and time. It distinguishes the time a claim concerns from the time its supporting review became available. A corrected view of an earlier scene can coexist with an exact replay of what Violet knew then. The SQLite host commits content digests and source-window membership with the journal. The Rust projection command exports graph, causal, text, code, or SVG inputs with provenance. A projection can abstain if information is incomplete or the output budget is exhausted.

## Memory and corrections

Retain the guarded journal scan as the incumbent for this workload. It and the typed index each matched all 32 correction pairs across eight fixture templates, including provenance, rejection, and fresh-process replay. The historical X-29 adapter answered 24/32 after correction under its own chronology and conflict contract. The two matched arms share validation and review semantics. This workload supplied no index accuracy or latency advantage. [Independent state result](state/result.md)

The final SQLite host proof, `state-host-proof-02`, covers exact retries, atomic window admission, missing event and window entries, and edited source objects. It rebuilt the identical read after restoring a missing window record.

## Episode perception and rendered views

Preserve the observational boundary before changing formats. On the 35-second fixture a direct RGB measuring adapter recovered both color states. The learned audio and vision routes omitted the second state, so the SVG projection carried only the first window's proposed colors. Its two readbacks could describe the layout without restoring the absent observation. The recipe for this input is measured color and position into the event journal, followed by optional visual readback. The same reasoning favors keeping a modality-specific observation path when programmatic projection adds an extra decoding step. [Media results](media/RESULTS.md)

The rendered episode arm uses a research adapter for draft claims. The Rust `violet-project` entry point serves bounded verified inputs and does not admit facts from the draft arm. The simulator experiments use their own projection from visible pixels to control the information available to each policy.

### Localizing a named object over time

On 18 Ref-DAVIS17 videos, Grounding DINO with a published first-frame
description located the initial object in 17 clips. SAM 2 retained
half-IoU support at all four checkpoints in 16 clips with either
automatic starting box. Independent redetection did so in 15 clips
and gave higher mean overlap. Keep repeated mapped detection as the
control for a bounded external-footage localization trial. The
tracker remains a comparison arm. The same panel had only two
quiet cases and zero directional events under the strict motion
rule. [Independent localization and motion results](media/object-motion/davis/result.md)

The original 3Blue1Brown film supplied a source-defined red dot
whose endpoints could be verified against the archived frames.
At all four moving checkpoints the DINO-seeded tracker estimated
the center within 3.31 native pixels, and its boxes missed the
half-IoU extent requirement. The native-resolution color probe
supported all four moving boxes and abstained after red text
introduced competing components in the quiet control. Future
projections should preserve center and extent as separate
observations. [Native creator-scene result](media/object-motion/creator/result.md)

The matched Perception Test crop comparison used 12 fresh small-object
tracks balanced across upward, downward and no-event motion. The native
crop improved mean overlap from 0.271 to 0.369 over the same degraded
crop. All three later boxes passed on two sources in each crop and on
three in the full frame. Among the nine fully contained sources, the
full frame still led by one. Keep the full frame as the static tracking
control and use separate claims for center and extent.
[Matched crop results](media/object-motion/crop/result.md)

### Full creator films

X-31 independently scored four answer arms over complete copies of the three
planned creator films and three publisher films. The archived audiovisual
bytes, completed observation and comparison manifests, score digests, and
signed readbacks match the release record for the original creator titles.
The case-sensitive video ID for *Linear Transformations and Matrices* is
`kYB8IZa5AuE`. The earlier availability snapshot showed `kYB8IZa5aUE`.

| Creator film | Runtime | Observation windows | Signed score record |
| --- | ---: | ---: | ---: |
| Veritasium · The Most Misunderstood Concept in Physics | 27:14 | 55 | 2004 |
| Kurzgesagt · How to Build a Dyson Sphere | 7:49 | 16 | 1994 |
| 3Blue1Brown · Linear Transformations and Matrices | 10:58 | 22 | 1999 |

The creator cohort produced one grounded transfer out of 24 for the flat
speech-and-vision arm and zero out of 24 for the typed journal. The matched
hosted reference grounded one out of 24. Each of the 60 sealed typed question
packets has at least one proposed claim, with cited evidence within the exact
question cutoff. That provides inputs for a rendered comparison. Film evidence
withdrawal had zero eligible rows. The subsequent fifth-arm run added
visual readback of the same claims. Independent review found all 138
citation arrays empty across that matched local comparison. A separate
11-question evidence-withdrawal pilot had zero grounded full-evidence
answers and no conditional coverage. [X-31 methods and findings](../X-31/README.md) · [Machine-readable release](../X-31/result.json) · [Creator evidence bindings](media/full-film-evidence.json) · [Fifth-arm readback](media/FILM-DIAGRAM-READBACK.md) · [Withdrawal results](media/FILM-WITHDRAWAL-RESULT.md)

## Simulated action selection

Keep rendered latent forecasts experimental on the held PushT workload. LeWM selected moves with mean terminal goal overlap of 0.262 from the default SVG view and 0.257 from native pixels. The geometry policy, given the same visible input and action options, reached 0.321. Default SVG minus geometry was −0.059, with a paired 95% interval of [−0.103, −0.019] across 32 held starts. The gap also persisted after the palette and layer-order change and under spatial reflection. Default SVG LeWM chose the retreat option on all 32 starts, and exact geometry ranked that option first on 17.

Changing palette and layer order preserved the silhouette at pixel IoU 1.0 and changed eight of 32 latent-policy choices. The pixel geometry policy changed none. A rendered contract should name the task geometry and retain presentation as a controlled intervention. When PushT's true state and simulator are available, exact search of the same four action sequences reached 0.336 mean goal overlap at a measured p95 of 76 ms for four cold simulations. Warm native latent inference was 155 ms p95. Those timings apply to this four-action comparison on the bounded CPU worker. [PushT protocol](pusht/protocol.md)

Replaying the 128 executed endpoints separated action forecasting
from branch selection. LeWM matched 119 of 128 forecasts to the
correct observed endpoint in its own encoder space. The goal score
still chose branches with mean IoU 0.256 when given executed native
endpoints, almost the 0.257 measured with forecasts. Omitting the
pusher circle on executed endpoints increased the oracle diagnostic
to 0.313, below the deployable geometry baseline's 0.321. Retain
LeWM's action-conditioned vectors as a candidate input to a
block-aligned objective on a fresh evaluation. [Action-consequence diagnostic](pusht/action-diagnostic-result.md)

The first block-aligned readout estimated terminal pose more
accurately than a matched readout of the observed embedding. On
32 fresh starts its selected moves reached 0.235 mean terminal IoU,
compared with 0.257 for pixel geometry. Keep the pose decoder as a
research measurement and retain pixel geometry for placement on
this task. [Fresh placement comparison](pusht/goal-readout-result.md)

Direct physical-pair supervision raised mean IoU on a further
64 held starts from 0.278 for fixed geometry to 0.288 for calibrated
geometry and 0.286 for the forecast correction. The forecast
correction missed its paired advancement gate. Preserve the
existing forecast and pose evidence and close the tested LeWM
placement-ranking line on this menu. [Physical preference comparison](pusht/pair-readout-result.md)

The standalone geometry calibration reproduced the archived
scores exactly. Its prospective 128-start replication gained
0.0057 mean terminal IoU over fixed pixel geometry, with a
stratified interval of [−0.0015, +0.0148]. Retain fixed geometry
under the registered threshold and keep the calibrated score
as research evidence. [Geometry calibration replication](pusht/geometry-replication-result.md)
