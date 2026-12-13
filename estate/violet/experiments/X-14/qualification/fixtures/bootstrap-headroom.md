# How much room does the harness comparison need?

On 40 held families with one binary-scored question per family, **11 gains**
are needed to clear the registered statistical margin against a comparator
if there are no losses. The observed paired gain at that
boundary is 27.5 percentage points. With ten gains, the exact lower
percentile bound is 10 points and the gate requires it to be strictly higher.
This calculation uses the [registered rule](harness-preregistration.md) and
does not use held predictions.

| Independent families | Losses | Minimum gains | Observed net gain | Lower bound |
| ---: | ---: | ---: | ---: | ---: |
| 40 | 0 | 11 | 27.5 pp | 12.5 pp |
| 40 | 1 | 13 | 30.0 pp | 12.5 pp |
| 40 | 2 | 15 | 32.5 pp | 12.5 pp |
| 40 | 4 | 18 | 35.0 pp | 12.5 pp |
| 60 | 0 | 14 | 23.33 pp | 11.67 pp |
| 80 | 0 | 17 | 21.25 pp | 11.25 pp |

For example, a single-method comparator scoring 30 of 40 leaves only ten
cases to improve. Even a perfect combined arm misses the registered gate on
that panel under this exact percentile calculation. The exploratory harness
trial reached a ceiling on both of its held questions. Use a
separate development panel to detect such ceilings before freezing held
families. Count performance against each single-method comparator and avoid
selecting held cases from their observed model outcomes.

## Calculation

For a paired vector with `n` families, `g` gains and `l` losses, count the
number of possible bootstrap resamples with each signed total. Start with one
way to obtain zero. At each of `n` draws, increase the count at signed total
`s+1` by `g` times the previous count at `s`, the count at `s-1` by `l`
times that count, and the count at `s` by `n-g-l` times that count. Divide
by `n^n` to get the exact bootstrap distribution. The 1.25th percentile of
the signed total divided by `n` is the lower bound for the registered
97.5% two-sided interval. As an independent check, with zero losses this
reduces to the binomial distribution with parameters `n` and `g/n`.

These are exact boundaries for the empirical bootstrap distribution under the
one-question binary scoring assumption. The protocol uses 10,000 seeded
bootstrap draws, which can differ when close to a discrete boundary.
Multiple questions per family can give fractional family effects. This
calculation leaves unsupported-answer and matched-cost requirements in force
and establishes no adaptation benefit.

## Independent families for a prospective run

The current Violet index records 33 study IDs and 206 distinct evidence
paths. Thirteen paths appear under more than one study. Treat a source paper,
its graph claims, and a report reusing its evidence as one family when that
source determines the answer. Use independent measurement campaigns or
observations as family roots where their separation can be verified. An
independent custodian must group and partition roots before question
nomination. The current counts establish neither 40 independent held roots
nor the additional roots needed for development.

Use an eight-root development screen before spending the 480 calls required
by the minimum held study. Require both comparison arms to solve at least two
of the eight cases. A prospective feasibility signal is at least three paired
wins with zero losses over each comparison arm, with no additional unsupported
answers. For a development miss, inspect the retrieved records for a complete
acceptable proof. A matched replay on a known-sufficient pack can distinguish
missing evidence from failure to use available evidence. The eight-root screen
does not change the 40-family minimum or a release gate.
