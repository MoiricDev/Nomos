# Composite FabricO11y reporting

The campaign uses a private Fedora 44 deployment extracted from the signed
FabricO11y `v0.1.0-alpha.2` x86-64 RPM. `deploy install` verifies the exact
package and key digests, the full signing fingerprint, the RPM signature and
payload/header digests, then extracts the six executable files into the
campaign's state. It leaves the RPM database, configuration and services of the
host installation untouched. The isolated services run as the current user in
transient units under `violet-composite-fabric.slice`. Spindle binds an owned
Unix socket. The receiver binds loopback, stores canonical history separately
from the analytical projection and authenticates both callers. Shadow
forwarding preserves original records in Spindle.

```
./experiments/composite/fabric/deploy install
./experiments/composite/fabric/deploy status
./experiments/composite/fabric/deploy restart
./experiments/composite/fabric/report "$campaign_dir" "$sanitized_record"
```

The default state is `/data/violet/composite-v1/fabric`. Deploy into a fresh
private directory with `--state` and override the local signed RPM and release
key paths with `--rpm` and `--release-key` when needed. `start` reopens an
existing stopped deployment. `restart` stops and starts only its two transient
units. `stop` retains its stores. `report --config "$state/env"` selects an
alternate deployment. `FABRICO11Y_ENDPOINT` can override the reader address
while retaining the deployment's expected authority, origin and reader key.

## Review records

Provide the complete sanitized JSON object. The caller owns sanitization. The
required `record_id` is a globally scoped immutable label of up to 128 ASCII
letters, digits, dots, dashes or underscores, beginning with a letter or digit.
The reporter derives a UUIDv5 from `urn:violet:composite:record:<record_id>`.
It stores the complete canonical UTF-8 JSON (up to 28 KiB), its SHA-256 and
its label in a single v3 JSON log keyed by that UUID. Keys, raw provider output
and private benchmark material belong in private campaign storage.

The packaged `fabric-adapter --batch-outbox` supports only matching
`agent_run` and `tool_execution` terminal data. The full review record uses
Spindle's origin-qualified lease and v3 JSON-log wire contract. The reporter
serializes writes through a private outbox and fsyncs the immutable journal and
lease sequence before delivery. It retries the exact bytes under the original
identity after an uncertain reply. An expired pending lease stays unresolved
until an exact canonical query can identify the original submission. Retain the
report journal, outbox and receiver stores across restarts.

The reporter exits 0 after a fresh, complete canonical query returns exactly
one matching record, 2 when visibility is pending and 1 for invalid input,
conflicting bytes, duplicate results or a rejected binding. The JSON result
identifies the input, custody receipt if available, projection status and
canonical row when visible. It is also saved atomically to
`$campaign_dir/fabric-receipts/<UUID>.json`. Retry the same command for a fresh
readback. The campaign directory must already be owned by the caller and private.

## Live qualification

```
./experiments/composite/fabric/qualify /data/violet/composite-v1/fabric-qual-fresh
```

Qualification creates a separate deployment and uses only synthetic review
records. It suppresses real Spindle commit replies through a private local
relay, stops the canonical receiver to distinguish custody from visibility,
and restarts both isolated units on preserved disk state. It verifies replay,
conflicts, exact raw records and one projected event for each accepted report.
It also exercises the RPM's own terminal batch adapter and compares the original
user service PIDs and settings before and after. Qualification stops its test
units and retains its receipts and stores.
