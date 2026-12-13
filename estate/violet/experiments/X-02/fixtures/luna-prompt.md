Work only from this prompt. Do not use tools, read workspace, or write files. Hand-derive cases before any implementation exists. Return JSON only with keys derivation, transitions, replay, development.

X-02 tiny world: state is (visible bit, hidden latch bit); observation is the visible bit only. arm sets latch true and preserves visible bit. clear resets latch false and preserves visible bit. pulse flips visible bit iff latched, then resets latch false. Hand-derive explicitly every 12 next states and observations. transitions must be 12 arrays [visible, latch, action, next_visible, next_latch, observation] using integer 0 or 1. In replay derive arrays [action, next_visible, next_latch, observation] starting at both bits 0, for arm,pulse,pulse,arm,clear,pulse,arm,arm,pulse. Give reasoning in derivation.

X-14 development only: propose four or more questions and manually derive an answer, evidence record IDs, and a rationale from this supplied excerpt of a research graph. Do not request external facts. Include a direct prerequisite, a multi-hop prerequisite, source attribution, and unresolved questions with scoped supporting citations as available. Use only the X-03/X-04 representation family and its immediate prerequisites, X-02 cannot be directly observed to have passed in this snapshot, and F-02 attribution for development. Every development item includes fields id (D-01 etc), family (representation), question (natural language), query (typed structured object), verdict (supported/contradicted/unknown), answer (true/false for reachability, sorted ID arrays for listing or attribution, null for unknown), evidence_ids (list), rationale. Query forms: {"kind":"prerequisite","subject":"X-03","target":"X-02","scope":"direct" or "transitive"}; {"kind":"source_attribution","subject":"F-02"}; {"kind":"qualification","subject":"X-02"}. For qualification of X-02, excerpt only records a proposal and no receipt. Evidence scope matters.
G-101 requires: X-01 -> X-00
G-102 requires: X-03 -> X-00
G-103 requires: X-03 -> X-01
G-104 requires: X-03 -> X-02
G-105 requires: X-04 -> X-00
G-106 requires: X-04 -> X-01
G-107 requires: X-04 -> X-02
F-02: LeJEPA introduces SIGReg and evaluates representation learning across datasets and architectures. Source S-P02. Limitation: Violet must measure latent aliasing, rank and held-out control for its exact symbolic worlds.
X-02: proposed exact transition worlds experiment; status planned.
If every indirect prerequisite also has a direct edge, phrase the multi-hop question as testing existence of a chain of at least two edges and put min_hops:2 in its query. Return raw JSON without markdown fences or commentary.
