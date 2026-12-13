# Independent public fixture review

Scope: hand review of the Luna public conformance response at `/data/violet/campaign-workspaces.MrzjIXSp/luna/response.json`; this is not a generator or held-out-data verification.

All six graph examples have the stated reachability and shortest distance. In the bridge pair, replacing `1→2, 3→4` with `1→4, 3→2` preserves all in- and out-degrees, and changes the query from reachable in three edges to unreachable.

The repair example `equivalent-assignments` has only four valid masks: `000`, `001`, `100`, and `101`. The middle slot changes the operation between `x` and `y`; for `010` at `(0,3)` the output is −3 instead of the expected 3. The `unique-correct-assignment` example's stated incorrect-patch witness is wrong: mask `100` at `(1,0)` outputs 3, equal to the expected 3. At `(0,1)` it outputs −1 instead of 3. Its claimed unique valid mask remains correct. The public-tie example's valid masks and stated witness check out.

These findings must be incorporated and independently verified before those fixtures are frozen. This review does not establish generator correctness or qualify a scorer.
