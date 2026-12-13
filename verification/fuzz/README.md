# In-Tree Fuzz Corpora (`cargo xtask fuzz`)

Seed and regression inputs replayed deterministically on every `ci/check` run (`ADR 0033 §3`). This directory is a protected verifier path (`Trust-Boundary: verifier`).

- `nix-store-path/`: hostile and canonical `/nix/store/<hash>-<name>` inputs.
- `narinfo-codec/`: `.narinfo` records, oversize payload negative controls, and traversal filenames.
