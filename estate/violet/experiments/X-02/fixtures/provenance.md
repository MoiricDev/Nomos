# Fixture provenance

The CLI reported Codex 0.167.1, model `gpt-6-luna`, read-only sandbox, reasoning effort none. Session `01a1ed3f-1309-7403-b9bc-fe2c211981f5` received the exact prompt in `luna-prompt.md` and returned `luna-response.json` before the oracle was implemented. The TSV files are direct serializations of its transition and replay arrays. An independent GPT-6.1 Terra derivation and replay appear in `../terra/independent-oracle.md`.

The companion development block in the first response is historical model output. It omitted G-101 in one rationale and overlapped a held-out qualification subject. The second development request and its selected cases are retained under X-14. Both requests ran in an ephemeral session from a temporary directory with only the stated research excerpt.

```bash
systemd-run --user --unit=violet-research --wait --pipe --quiet --collect --same-dir \
  -p MemoryMax=3999997952 -p MemorySwapMax=0 -p Nice=10 -p CPUWeight=10 -p IOWeight=10 \
  -p IOSchedulingClass=idle -E CUDA_VISIBLE_DEVICES= \
  /home/kmosoti/.local/bin/codex exec -m gpt-6-luna -s read-only --ephemeral \
  --ignore-user-config --skip-git-repo-check -C /tmp/violet-luna-fixtures \
  --color never -o /tmp/violet-luna-fixtures/response.json - \
  </tmp/violet-luna-fixtures/prompt.md
```
