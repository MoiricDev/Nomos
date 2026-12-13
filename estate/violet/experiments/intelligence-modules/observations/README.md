# X-26 module map

The module map links a checkpoint or control to its input and output contract,
stored tensors, calculation, and task evidence. Its records are queryable in
the local FabricO11y v0.1.0-alpha.2 deployment. The overview links module
records by run UUID and SHA-256. Each module links its weight inventories,
runtime pages and task results. A weight inventory links group summaries and
pages of exact native tensor paths, shapes, dtypes, stored-value statistics
and hashes.

A runtime page identifies the actual probe, source revision, checkpoint and
measured call sites. Parameter bindings preserve the runtime path and the
stored path within its checkpoint, with the observed match basis. Where a
collector reports only a weight family or a call without its exact parameter
accesses, the record keeps that narrower scope. Stage tensors report the
recorded hashes and summaries. A call count refers to the instrumented
invocation. Module descriptions explain operations from the documented
implementation, and runtime pages give the separately measured evidence.

The hosted Luna records document the external request and response boundary.
Their learned weights and internal calculation are unobservable. Deterministic
controls and the analytic DFM oracle have no learned weights. Historical repairs
and interventions retain their original case sets, evaluation boundaries and
checkpoint digests.

## Locate a record

From the Violet repository root on the Fedora workstation:

```bash
map=./experiments/intelligence-modules/observations/fabric-map
"$map" show overview
"$map" show ncm-xsum
"$map" get ncm-xsum
"$map" find transformer.wte.weight
"$map" find model.layers.23.mlp.down_proj.weight
"$map" verify
```

`show` accepts a module ID, immutable record label or Fabric run UUID. `find`
returns matching runtime and tensor rows. `get` queries and checks one record.
`verify` queries Fabric again for
every reachable record, checks the complete projection and compares the
canonical bytes, digest and custody identity. Use `--snapshot <overview UUID>`
after a subcommand to examine an older publication. The active snapshot, exact
record payloads and verification result live under
`/data/violet/public-models/module-survey-01/observations/fabric/`. Native
weights, raw prediction material and detailed collector artifacts remain under
the campaign and registry archives.

## Publish a snapshot

Pin the publisher source with Jujutsu. Check that the campaign has the verified
weight index and the latest runtime and task evidence. The overview lists
observations whose expected collector artifacts are still pending.

```bash
map=./experiments/intelligence-modules/observations/fabric-map
snapshot=$("$map" build --revision "$immutable_commit_id")
"$map" publish --snapshot "$snapshot"
```

The publisher uses the existing immutable Fabric reporter. Each record fits
its 28 KiB limit. Publishing the same snapshot after an interruption verifies
the same record identities. The active pointer advances after the complete
snapshot has passed a fresh canonical readback. See the [deployment and
reporter guide](../../composite/fabric/README.md).
