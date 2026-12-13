# Study X-34: CPU Oracle Search-Headroom Screen

- **Git HEAD**: `9fcf0559905aeb1bc75643c8568672f6d7086dce`
- **Primary deadline**: 2000 ms warm (cold start measured separately)
- **Decision**: CLOSE INTERFACE: dev Oracle-menu delta=+0.0000 (<+0.05 threshold over max baseline 1.0000)
- **result.json SHA-256**: `29d2e4c8b06f4656bda1bbd317e20cbfe12e1d75270aae52e2d4a9be4a577ddc`

## Cohort `dev` (N = 64)

| Arm | 250 ms | 500 ms | 2,000 ms (Primary) | 10,000 ms |
| --- | ---: | ---: | ---: | ---: |
| B0-cdcl | 0.8281 | 0.9062 | 1.0000 | 1.0000 |
| B0-reduced | 0.8594 | 0.8750 | 1.0000 | 1.0000 |
| H-cheap | 0.8750 | 0.8750 | 1.0000 | 1.0000 |
| Oracle-menu | 1.0000 | 1.0000 | 1.0000 | 1.0000 |

Per-stratum primary (2,000 ms) certified rates:

- `checked_unsat`: B0-cdcl=1.0000, B0-reduced=1.0000, H-cheap=1.0000, Oracle-menu=1.0000
- `forced_chain`: B0-cdcl=1.0000, B0-reduced=1.0000, H-cheap=1.0000, Oracle-menu=1.0000
- `phase_transition_hard`: B0-cdcl=1.0000, B0-reduced=1.0000, H-cheap=1.0000, Oracle-menu=1.0000

Headroom delta = `+0.0000` (cold=2.0 ms, block1=102547.3 ms, block2=101953.5 ms, block_flips=0, mean overhead=0.0218 ms).

## Cohort `confirm` (N = 64)

| Arm | 250 ms | 500 ms | 2,000 ms (Primary) | 10,000 ms |
| --- | ---: | ---: | ---: | ---: |
| B0-cdcl | 0.8438 | 0.8906 | 0.9844 | 1.0000 |
| B0-reduced | 0.8906 | 0.8906 | 1.0000 | 1.0000 |
| H-cheap | 0.8750 | 0.8750 | 1.0000 | 1.0000 |
| Oracle-menu | 1.0000 | 1.0000 | 1.0000 | 1.0000 |

Per-stratum primary (2,000 ms) certified rates:

- `checked_unsat`: B0-cdcl=1.0000, B0-reduced=1.0000, H-cheap=1.0000, Oracle-menu=1.0000
- `forced_chain`: B0-cdcl=1.0000, B0-reduced=1.0000, H-cheap=1.0000, Oracle-menu=1.0000
- `phase_transition_hard`: B0-cdcl=0.9688, B0-reduced=1.0000, H-cheap=1.0000, Oracle-menu=1.0000

Headroom delta = `+0.0000` (cold=1.8 ms, block1=113067.3 ms, block2=113143.1 ms, block_flips=0, mean overhead=0.0225 ms).

