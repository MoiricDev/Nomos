# Architecture records in FabricO11y

The first published register contains 176 architecture and checkpoint rows from Violet revision `ac5f423587fb194953c06ef887077047c77f2227`. All 176 payloads were read from the canonical query service and verified by digest. Each record describes its evidence status, so a paper, a blocked hardware evaluation and a measured native run remain distinguishable. The manifest gives a report ID and canonical row for each entry. [First register and receipt IDs](initial.json)

The 20 November register at `82c67674` has 182 architecture and local-variant records. All 182 have complete canonical query receipts with exact payload digests. This is a count of registered entries across all evidence states. [Register readback](current.json)

The local service used the signed FabricO11y `v0.1.0-alpha.2` Fedora package, SHA-256 `14b180a38119844d2e64ecbfff30b8451d77611a58193a691a9c0c7cc5645f56`. The publisher generates a stable ID from the architecture name, table path and table digest. A study at a later revision can refer to the changed record and still recover the preceding version.

Run `python3 -B knowledge/publish_map.py REVISION CAMPAIGN --publish` from this study's directory, saving its stdout to a JSON file. Run `python3 -B knowledge/fabric_readback.py FILE CAMPAIGN/fabric-receipts` to match every receipt to the pinned revision and payload. A partial query or missing record fails the check. [Publisher](../../knowledge/publish_map.py) · [Readback verifier](../../knowledge/fabric_readback.py)

The [knowledge record manifest](knowledge.json) binds each current independently reviewed finding and the CLadder supersession to an exact FabricO11y query result. The claim manifest hash identifies the reviewed knowledge revision.

To refresh the finding manifest from independently reviewed claims, run `python3 -B knowledge/publish_findings.py CAMPAIGN` from the study directory. It verifies each returned canonical digest and complete query coverage before emitting the updated manifest. [Finding publisher](../../knowledge/publish_findings.py)

Astra's 11:07 decision used a public review packet with 182 registry rows, the nine independently reviewed findings then available, and the original CLadder supersession. The exact evidence digest in the PI memo matches the projected FabricO11y record. [Review packet receipt](astra-review.json) · [PI decision](../../scientific-decision.md)

The workstation’s default spool reached its active-generation limit during the November run. A successful worker and a pending-custody response identify different stages. The study archives both, and uses the isolated signed release to retain a canonical result when available. For example, the V-JEPA 2 grade has its own query receipt even though the original outer inference receipt was incomplete. [Video score and reporting boundaries](../../video-control/result.md)

At the second scientific checkpoint, Astra read the 182-entry register and the 14 reviewed findings available at that cutoff. The frozen comparisons stayed intact. The final checkpoint records the three machine decisions, 182 verified register entries, 18 current reviewed findings and four preserved supersession links. Its canonical FabricO11y row is 1916. Sol applied the frozen rules; assembling that last checkpoint required no additional xhigh consultation. [Second checkpoint](astra-review-02.json) · [Final checkpoint receipt](final-checkpoint.json) · [Frozen statistical outcome](../final-native/README.md)
