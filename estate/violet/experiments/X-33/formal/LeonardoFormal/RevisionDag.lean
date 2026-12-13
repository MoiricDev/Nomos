namespace LeonardoFormal

/-- A committed revision node in the trusted causal DAG. -/
structure RevNode where
  id            : Nat
  parents       : List Nat
  height        : Nat
  specRoot      : Nat
  epoch         : Nat
  supportNode   : Nat
  cost          : Nat
  exclusiveUnit : Option Nat
  transitionTag : Nat
  deriving Repr, DecidableEq

/-- Trusted specification & DAG state for commits and branch merges. -/
structure RevDag where
  specRoot      : Nat
  budgetCap     : Nat
  liveSupportAt : Nat → Nat → Bool
  validStep     : List RevNode → RevNode → Bool
  nodes         : List RevNode

/-- Candidate commit request naming its expected parent heads. -/
structure CommitRequest where
  expectedParents : List Nat
  specRoot        : Nat
  epoch           : Nat
  supportNode     : Nat
  cost            : Nat
  exclusiveUnit   : Option Nat
  transitionTag   : Nat
  deriving Repr, DecidableEq

/-- Lookup a committed node by ID. -/
def findNode (nodes : List RevNode) (id : Nat) : Option RevNode :=
  nodes.find? (fun n => n.id == id)

/-- Resolve a list of expected parent IDs against committed nodes; fails if any parent is absent. -/
def resolveParents (nodes : List RevNode) : List Nat → Option (List RevNode)
  | [] => some []
  | pId :: rest =>
      match findNode nodes pId, resolveParents nodes rest with
      | some p, some ps => some (p :: ps)
      | _, _ => none

/-- Decidable duplicate-free check on lists. -/
def noDups {α : Type} [DecidableEq α] : List α → Bool
  | [] => true
  | x :: xs => !(x ∈ xs) && noDups xs

/-- Fresh node ID strictly above every existing node ID in `nodes`. -/
def nextFreshId (nodes : List RevNode) : Nat :=
  (nodes.foldl (fun acc n => max acc n.id) 0) + 1

/-- Sum of costs across a list of revision nodes. -/
def sumCost (nodes : List RevNode) : Nat :=
  nodes.foldl (fun acc n => acc + n.cost) 0

/--
Collect all distinct causal ancestors of `roots` in one reverse pass over `nodes.reverse`.
When `nodes` is appended in commit order (parents always precede children), each common
ancestor across merged branches is visited and counted at most once.
-/
def collectAncestorsRev : List RevNode → List Nat → List RevNode
  | [], _ => []
  | n :: rest, needed =>
      if n.id ∈ needed then
        n :: collectAncestorsRev rest (n.parents ++ needed)
      else
        collectAncestorsRev rest needed

/-- Total causal cost of node `n` within `nodes`. -/
def causalCost (nodes : List RevNode) (rootIds : List Nat) : Nat :=
  sumCost (collectAncestorsRev nodes.reverse rootIds)

/-- Multiset of exclusive capability units spent in the causal past of `rootIds`. -/
def causalUnits (nodes : List RevNode) (rootIds : List Nat) : List Nat :=
  (collectAncestorsRev nodes.reverse rootIds).filterMap (·.exclusiveUnit)

/--
Per-node history invariant `I_S(dag, nodes, n)`:
1. Bound to `dag.specRoot`.
2. Support node live at commit epoch `n.epoch`.
3. Every parent exists in `nodes` with strictly smaller topological `height`, and `validStep` holds.
4. Joint causal invariant: total distinct-ancestor cost ≤ `budgetCap` and no exclusive unit is
   double-spent across any ancestor path or merged branches.
-/
def NodeInvariant (dag : RevDag) (nodes : List RevNode) (n : RevNode) : Prop :=
  n.specRoot = dag.specRoot ∧
  dag.liveSupportAt n.supportNode n.epoch = true ∧
  (∃ ps, resolveParents nodes n.parents = some ps ∧
    dag.validStep ps n = true ∧
    ∀ p ∈ ps, p.height < n.height) ∧
  causalCost nodes [n.id] ≤ dag.budgetCap ∧
  noDups (causalUnits nodes [n.id]) = true

/-- Structural DAG invariant preserved across every finite sequence of admitted commits. -/
def DagInvariant (dag : RevDag) : Prop :=
  noDups (dag.nodes.map (·.id)) = true ∧
  (∀ n ∈ dag.nodes, ∀ pId ∈ n.parents,
    ∃ p ∈ dag.nodes, p.id = pId ∧ p.height < n.height) ∧
  (∀ n ∈ dag.nodes, NodeInvariant dag dag.nodes n)

/--
Trusted admission gate for single commits and multi-parent DAG branch merges.
Checks expected parent heads, pinned spec root, live support at `epoch`, transition relation
`validStep`, and the **joint merge invariant** across the causal union of all parent branches.
-/
def admitCommit (dag : RevDag) (req : CommitRequest) : Option (RevDag × RevNode) :=
  if req.specRoot = dag.specRoot ∧ dag.liveSupportAt req.supportNode req.epoch = true then
    match resolveParents dag.nodes req.expectedParents with
    | none => none
    | some ps =>
      let newId := nextFreshId dag.nodes
      let maxParentH := ps.foldl (fun acc p => max acc p.height) 0
      let newNode : RevNode := {
        id            := newId
        parents       := req.expectedParents
        height        := maxParentH + 1
        specRoot      := req.specRoot
        epoch         := req.epoch
        supportNode   := req.supportNode
        cost          := req.cost
        exclusiveUnit := req.exclusiveUnit
        transitionTag := req.transitionTag
      }
      let anc := collectAncestorsRev dag.nodes.reverse req.expectedParents
      let totalCost := req.cost + sumCost anc
      let totalUnits := req.exclusiveUnit.toList ++ anc.filterMap (·.exclusiveUnit)
      if dag.validStep ps newNode = true ∧
         totalCost ≤ dag.budgetCap ∧
         noDups totalUnits = true then
        let dag' : RevDag := { dag with nodes := dag.nodes ++ [newNode] }
        some (dag', newNode)
      else
        none
  else
    none

/-- Empty root DAG satisfies `DagInvariant`. -/
theorem emptyDag_invariant (specRoot budgetCap : Nat)
    (liveSupportAt : Nat → Nat → Bool)
    (validStep : List RevNode → RevNode → Bool) :
    DagInvariant { specRoot, budgetCap, liveSupportAt, validStep, nodes := [] } := by
  refine ⟨rfl, ?_, ?_⟩ <;> intro n hMem <;> cases hMem

private theorem foldl_max_ge_init (nodes : List RevNode) (init : Nat) :
    init ≤ nodes.foldl (fun acc n => max acc n.id) init := by
  induction nodes generalizing init with
  | nil => exact Nat.le_refl _
  | cons x xs ih =>
    simp only [List.foldl_cons]
    exact Nat.le_trans (Nat.le_max_left _ _) (ih _)

private theorem foldl_max_ge_mem (nodes : List RevNode) (init : Nat) :
    ∀ n ∈ nodes, n.id ≤ nodes.foldl (fun acc m => max acc m.id) init := by
  induction nodes generalizing init with
  | nil => intro _ h; cases h
  | cons x xs ih =>
    intro n hn
    simp only [List.foldl_cons]
    rcases List.mem_cons.mp hn with rfl | hMem
    · exact Nat.le_trans (Nat.le_max_right _ _) (foldl_max_ge_init xs _)
    · exact ih _ n hMem

private theorem lt_nextFreshId {nodes : List RevNode} {n : RevNode} (hn : n ∈ nodes) :
    n.id < nextFreshId nodes := by
  unfold nextFreshId
  have := foldl_max_ge_mem nodes 0 n hn
  omega

private theorem freshId_not_mem_ids {nodes : List RevNode} :
    nextFreshId nodes ∉ nodes.map (·.id) := by
  intro hMem
  rcases List.mem_map.mp hMem with ⟨n, hn, hEq⟩
  have hLt := lt_nextFreshId hn
  omega

private theorem foldl_max_height_ge_init (ps : List RevNode) (init : Nat) :
    init ≤ ps.foldl (fun acc p => max acc p.height) init := by
  induction ps generalizing init with
  | nil => exact Nat.le_refl _
  | cons x xs ih =>
    simp only [List.foldl_cons]
    exact Nat.le_trans (Nat.le_max_left _ _) (ih _)

private theorem foldl_max_height_ge_mem (ps : List RevNode) (init : Nat) :
    ∀ p ∈ ps, p.height ≤ ps.foldl (fun acc q => max acc q.height) init := by
  induction ps generalizing init with
  | nil => intro _ h; cases h
  | cons x xs ih =>
    intro p hp
    simp only [List.foldl_cons]
    rcases List.mem_cons.mp hp with rfl | hMem
    · exact Nat.le_trans (Nat.le_max_right _ _) (foldl_max_height_ge_init xs _)
    · exact ih _ p hMem

private theorem findNode_mem {nodes : List RevNode} {id : Nat} {p : RevNode}
    (h : findNode nodes id = some p) : p ∈ nodes ∧ p.id = id := by
  unfold findNode at h
  have hMem := List.mem_of_find?_eq_some h
  have hPred := List.find?_some h
  exact ⟨hMem, beq_iff_eq.mp hPred⟩

private theorem findNode_append_right {nodes : List RevNode} {x : RevNode} {id : Nat}
    (hFresh : ∀ m ∈ nodes, m.id ≠ x.id) :
    ∀ {p}, findNode nodes id = some p → findNode (nodes ++ [x]) id = some p := by
  induction nodes with
  | nil => intro p h; simp [findNode] at h
  | cons m ms ih =>
    intro p h
    simp only [findNode, List.cons_append, List.find?_cons] at h ⊢
    cases hEq : (m.id == id) with
    | true =>
      rw [hEq] at h
      exact h
    | false =>
      rw [hEq] at h
      exact ih (fun y hy => hFresh y (List.mem_cons_of_mem m hy)) h

private theorem resolveParents_mem {nodes : List RevNode} {ids : List Nat} {ps : List RevNode}
    (h : resolveParents nodes ids = some ps) :
    (∀ p ∈ ps, p ∈ nodes) ∧ (∀ pId ∈ ids, ∃ p ∈ ps, p.id = pId) := by
  induction ids generalizing ps with
  | nil =>
    simp [resolveParents] at h
    subst h
    constructor <;> (intro _ hm; cases hm)
  | cons pId rest ih =>
    simp only [resolveParents] at h
    cases hFind : findNode nodes pId with
    | none => simp [hFind] at h
    | some p =>
      cases hRest : resolveParents nodes rest with
      | none => simp [hFind, hRest] at h
      | some ps' =>
        simp [hFind, hRest] at h
        subst h
        obtain ⟨hM, hId⟩ := findNode_mem hFind
        obtain ⟨hM', hId'⟩ := ih hRest
        constructor
        · intro q hq
          rcases List.mem_cons.mp hq with rfl | hq'
          · exact hM
          · exact hM' q hq'
        · intro x hx
          rcases List.mem_cons.mp hx with rfl | hx'
          · exact ⟨p, List.mem_cons_self, hId⟩
          · obtain ⟨q, hqMem, hqId⟩ := hId' x hx'
            exact ⟨q, List.mem_cons_of_mem p hqMem, hqId⟩

private theorem resolveParents_append {nodes : List RevNode} {x : RevNode}
    (hFresh : ∀ m ∈ nodes, m.id ≠ x.id) :
    ∀ ids ps, resolveParents nodes ids = some ps →
      resolveParents (nodes ++ [x]) ids = some ps := by
  intro ids
  induction ids with
  | nil =>
    intro ps h
    simp [resolveParents] at h ⊢
    exact h
  | cons pId rest ih =>
    intro ps h
    simp only [resolveParents] at h ⊢
    cases hFind : findNode nodes pId with
    | none => simp [hFind] at h
    | some p =>
      cases hRest : resolveParents nodes rest with
      | none => simp [hFind, hRest] at h
      | some ps' =>
        simp [hFind, hRest] at h
        subst h
        rw [findNode_append_right hFresh hFind, ih ps' hRest]

private theorem noDups_append_singleton {α : Type} [DecidableEq α] {xs : List α} {a : α}
    (hNo : noDups xs = true) (hNot : a ∉ xs) : noDups (xs ++ [a]) = true := by
  induction xs with
  | nil => simp [noDups]
  | cons y ys ih =>
    simp only [noDups, Bool.and_eq_true, Bool.not_eq_true'] at hNo
    simp only [List.cons_append, noDups, Bool.and_eq_true, Bool.not_eq_true']
    constructor
    · apply decide_eq_false
      intro hMem
      rcases List.mem_append.mp hMem with hY | hA
      · have hFalse : decide (y ∈ ys) = false := hNo.1
        rw [decide_eq_true hY] at hFalse
        contradiction
      · simp at hA
        subst hA
        exact hNot List.mem_cons_self
    · exact ih hNo.2 (fun hMem => hNot (List.mem_cons_of_mem y hMem))

private theorem collectAncestorsRev_extra_unused (rnodes : List RevNode) (x : Nat)
    (hNot : ∀ m ∈ rnodes, m.id ≠ x) (xs : List Nat) :
    collectAncestorsRev rnodes (xs ++ [x]) = collectAncestorsRev rnodes xs := by
  induction rnodes generalizing xs with
  | nil => rfl
  | cons m ms ih =>
    simp only [collectAncestorsRev]
    have hNeq : m.id ≠ x := hNot m List.mem_cons_self
    have hIff : m.id ∈ (xs ++ [x]) ↔ m.id ∈ xs := by
      simp [List.mem_append, hNeq]
    split <;> split
    · congr 1
      have hAssoc : m.parents ++ (xs ++ [x]) = (m.parents ++ xs) ++ [x] := by
        simp [List.append_assoc]
      rw [hAssoc]
      exact ih (fun y hy => hNot y (List.mem_cons_of_mem m hy)) (m.parents ++ xs)
    · rename_i h1 h2; exact absurd (hIff.mp h1) h2
    · rename_i h1 h2; exact absurd (hIff.mpr h2) h1
    · exact ih (fun y hy => hNot y (List.mem_cons_of_mem m hy)) xs

private theorem sumCost_foldl (init : Nat) (xs : List RevNode) :
    xs.foldl (fun acc n => acc + n.cost) init = init + sumCost xs := by
  induction xs generalizing init with
  | nil => simp [sumCost]
  | cons y ys ih =>
    unfold sumCost
    simp only [List.foldl_cons, Nat.zero_add]
    have h1 := ih (init + y.cost)
    have h2 := ih y.cost
    dsimp only [sumCost] at h1 h2
    omega

private theorem sumCost_cons (x : RevNode) (xs : List RevNode) :
    sumCost (x :: xs) = x.cost + sumCost xs := by
  unfold sumCost
  simp only [List.foldl_cons, Nat.zero_add]
  have h1 := sumCost_foldl x.cost xs
  dsimp only [sumCost] at h1
  omega

/-- Topological induction over a revision DAG using strictly decreasing parent heights. -/
theorem dag_topological_induction (dag : RevDag) (hInv : DagInvariant dag)
    (P : RevNode → Prop)
    (hStep : ∀ n ∈ dag.nodes, (∀ p ∈ dag.nodes, p.id ∈ n.parents → P p) → P n) :
    ∀ n ∈ dag.nodes, P n := by
  suffices h : ∀ r (n : RevNode), n ∈ dag.nodes → n.height < r → P n from
    fun n hn => h (n.height + 1) n hn (Nat.lt_succ_self _)
  intro r
  induction r with
  | zero =>
    intro n _ hLt
    omega
  | succ r ih =>
    intro n hn hLt
    apply hStep n hn
    intro p hpMem hpPar
    obtain ⟨q, hqMem, hqId, hqHeight⟩ := hInv.2.1 n hn p.id hpPar
    have hIdEq : q.id = p.id := hqId
    have hpq : q = p := by
      have hNodup := hInv.1
      clear hStep ih hLt hpPar hqHeight
      generalize dag.nodes = xs at hNodup hqMem hpMem
      induction xs with
      | nil => cases hqMem
      | cons x xs ihList =>
        simp only [List.map_cons, noDups, Bool.and_eq_true, Bool.not_eq_true'] at hNodup
        rcases List.mem_cons.mp hqMem with rfl | hqXs
        · rcases List.mem_cons.mp hpMem with rfl | hpXs
          · rfl
          · exfalso
            have hMem : q.id ∈ xs.map (·.id) := List.mem_map.mpr ⟨p, hpXs, hIdEq.symm⟩
            have hFalse := hNodup.1
            rw [decide_eq_true hMem] at hFalse
            contradiction
        · rcases List.mem_cons.mp hpMem with rfl | hpXs
          · exfalso
            have hMem : p.id ∈ xs.map (·.id) := List.mem_map.mpr ⟨q, hqXs, hIdEq⟩
            have hFalse := hNodup.1
            rw [decide_eq_true hMem] at hFalse
            contradiction
          · exact ihList hNodup.2 hqXs hpXs
    subst hpq
    exact ih q hqMem (by omega)

/--
Theorem 2 (`commit_sound_at_revision`):
1. Any successful `admitCommit dag req = some (dag', newNode)` yields a node with exact
   `expectedParents`, `dag.specRoot`, live support at `req.epoch`, checked transition `validStep`,
   strictly decreasing parent heights along backward edges, and preserves `DagInvariant`.
2. Any finite sequence of admitted commits preserves `DagInvariant`.
3. Joint merge guard: any merge attempt whose combined parent-branch causal past exceeds
   `budgetCap` or double-spends an `exclusiveUnit` is rejected (`admitCommit = none`).
-/
theorem commit_sound_at_revision (dag : RevDag) (hInv : DagInvariant dag)
    (req : CommitRequest) :
    (∀ dag' newNode, admitCommit dag req = some (dag', newNode) →
      newNode.parents = req.expectedParents ∧
      newNode.specRoot = dag.specRoot ∧
      dag.liveSupportAt newNode.supportNode newNode.epoch = true ∧
      (∃ ps, resolveParents dag.nodes req.expectedParents = some ps ∧
        dag.validStep ps newNode = true) ∧
      (∀ pId ∈ newNode.parents, ∃ p ∈ dag'.nodes, p.id = pId ∧ p.height < newNode.height) ∧
      DagInvariant dag') ∧
    (∀ ps, resolveParents dag.nodes req.expectedParents = some ps →
      (req.cost + sumCost (collectAncestorsRev dag.nodes.reverse req.expectedParents) > dag.budgetCap ∨
       noDups (req.exclusiveUnit.toList ++
         (collectAncestorsRev dag.nodes.reverse req.expectedParents).filterMap (·.exclusiveUnit)) = false) →
      admitCommit dag req = none) := by
  constructor
  · intro dag' newNode hAdmit
    unfold admitCommit at hAdmit
    split at hAdmit
    · rename_i hHead
      cases hRes : resolveParents dag.nodes req.expectedParents with
      | none => simp [hRes] at hAdmit
      | some ps =>
        simp only [hRes] at hAdmit
        split at hAdmit
        · rename_i hCheck
          injection hAdmit with hPair
          let candNode : RevNode := {
            id            := nextFreshId dag.nodes
            parents       := req.expectedParents
            height        := ps.foldl (fun acc p => max acc p.height) 0 + 1
            specRoot      := req.specRoot
            epoch         := req.epoch
            supportNode   := req.supportNode
            cost          := req.cost
            exclusiveUnit := req.exclusiveUnit
            transitionTag := req.transitionTag
          }
          have hDag' : dag' = { dag with nodes := dag.nodes ++ [candNode] } :=
            (congrArg Prod.fst hPair).symm
          have hNode : newNode = candNode := (congrArg Prod.snd hPair).symm
          rw [hDag', hNode]
          have hFreshMem : ∀ m ∈ dag.nodes, m.id ≠ candNode.id := by
            intro m hm hEq
            have hLt := lt_nextFreshId hm
            dsimp [candNode] at hEq
            omega
          have hFreshRev : ∀ m ∈ dag.nodes.reverse, m.id ≠ candNode.id := by
            intro m hm
            exact hFreshMem m (List.mem_reverse.mp hm)
          obtain ⟨hPsMem, hIds⟩ := resolveParents_mem hRes
          refine ⟨rfl, hHead.1, hHead.2, ⟨ps, rfl, hCheck.1⟩, ?_, ?_⟩
          · intro pId hpId
            obtain ⟨p, hpPs, hpEq⟩ := hIds pId hpId
            have hpNodes : p ∈ dag.nodes := hPsMem p hpPs
            have hMax := foldl_max_height_ge_mem ps 0 p hpPs
            exact ⟨p, List.mem_append_left [candNode] hpNodes, hpEq, by change p.height < ps.foldl (fun acc p => max acc p.height) 0 + 1; omega⟩
          · refine ⟨?_, ?_, ?_⟩
            · rw [List.map_append, List.map_singleton]
              exact noDups_append_singleton hInv.1 freshId_not_mem_ids
            · intro n hn pId hpId
              rcases List.mem_append.mp hn with hnOld | hnNew
              · obtain ⟨p, hpOld, hpEq, hpH⟩ := hInv.2.1 n hnOld pId hpId
                exact ⟨p, List.mem_append_left [candNode] hpOld, hpEq, hpH⟩
              · simp at hnNew
                subst hnNew
                obtain ⟨p, hpPs, hpEq⟩ := hIds pId hpId
                have hMax := foldl_max_height_ge_mem ps 0 p hpPs
                exact ⟨p, List.mem_append_left [candNode] (hPsMem p hpPs), hpEq,
                  by change p.height < ps.foldl (fun acc p => max acc p.height) 0 + 1; omega⟩
            · intro n hn
              rcases List.mem_append.mp hn with hnOld | hnNew
              · obtain ⟨hS, hL, ⟨psOld, hResOld, hValOld, hHOld⟩, hCostOld, hUnitOld⟩ :=
                  hInv.2.2 n hnOld
                have hNeq : candNode.id ≠ n.id := (hFreshMem n hnOld).symm
                have hAncEq :
                    collectAncestorsRev (dag.nodes ++ [candNode]).reverse [n.id] =
                    collectAncestorsRev dag.nodes.reverse [n.id] := by
                  rw [List.reverse_append]
                  simp only [List.reverse_cons, List.reverse_nil, List.nil_append,
                    List.singleton_append]
                  have hSkip : collectAncestorsRev (candNode :: dag.nodes.reverse) [n.id] =
                      if candNode.id ∈ [n.id] then
                        candNode :: collectAncestorsRev dag.nodes.reverse (candNode.parents ++ [n.id])
                      else
                        collectAncestorsRev dag.nodes.reverse [n.id] := rfl
                  rw [hSkip]
                  simp [hNeq]
                refine ⟨hS, hL, ⟨psOld, resolveParents_append hFreshMem _ _ hResOld, hValOld, hHOld⟩,
                  ?_, ?_⟩
                · unfold causalCost; rw [hAncEq]; exact hCostOld
                · unfold causalUnits; rw [hAncEq]; exact hUnitOld
              · simp at hnNew
                subst hnNew
                have hAncNew :
                    collectAncestorsRev (dag.nodes ++ [candNode]).reverse [candNode.id] =
                    candNode :: collectAncestorsRev dag.nodes.reverse req.expectedParents := by
                  rw [List.reverse_append]
                  simp only [List.reverse_cons, List.reverse_nil, List.nil_append,
                    List.singleton_append]
                  have hTake : collectAncestorsRev (candNode :: dag.nodes.reverse) [candNode.id] =
                      if candNode.id ∈ [candNode.id] then
                        candNode :: collectAncestorsRev dag.nodes.reverse (candNode.parents ++ [candNode.id])
                      else
                        collectAncestorsRev dag.nodes.reverse [candNode.id] := rfl
                  rw [hTake]
                  simp only [List.mem_singleton, ↓reduceIte]
                  congr 1
                  exact collectAncestorsRev_extra_unused dag.nodes.reverse candNode.id
                    hFreshRev req.expectedParents
                refine ⟨hHead.1, hHead.2,
                  ⟨ps, resolveParents_append hFreshMem _ _ hRes, hCheck.1, ?_⟩, ?_, ?_⟩
                · intro p hpPs
                  have hMax := foldl_max_height_ge_mem ps 0 p hpPs
                  change p.height < ps.foldl (fun acc p => max acc p.height) 0 + 1
                  omega
                · unfold causalCost
                  rw [hAncNew, sumCost_cons]
                  exact hCheck.2.1
                · unfold causalUnits
                  rw [hAncNew, List.filterMap_cons]
                  cases hU : req.exclusiveUnit with
                  | none   => simpa [candNode, hU] using hCheck.2.2
                  | some u => simpa [candNode, hU] using hCheck.2.2
        · contradiction
    · contradiction
  · intro ps hRes hBad
    unfold admitCommit
    split
    · simp only [hRes]
      split
      · rename_i hOk
        rcases hBad with hCost | hDup
        · exfalso; exact Nat.not_le_of_gt hCost hOk.2.1
        · exfalso; rw [hOk.2.2] at hDup; contradiction
      · rfl
    · rfl

private theorem foldl_admit_none (rs : List CommitRequest) :
    rs.foldl (fun acc req =>
      match acc with
      | none => none
      | some d => (admitCommit d req).map Prod.fst) none = none := by
  induction rs with
  | nil => rfl
  | cons _ _ ih => simp only [List.foldl_cons, ih]

/-- Horizon induction: any finite sequence of admitted commits preserves `DagInvariant`. -/
theorem commit_sequence_preserves_invariant :
    ∀ (reqs : List CommitRequest) (dag dag' : RevDag),
      DagInvariant dag →
      reqs.foldl (fun acc req =>
        match acc with
        | none => none
        | some d => (admitCommit d req).map Prod.fst) (some dag) = some dag' →
      DagInvariant dag' := by
  intro reqs
  induction reqs with
  | nil =>
    intro dag dag' hInv hFold
    simp at hFold
    subst hFold
    exact hInv
  | cons req rest ih =>
    intro dag dag' hInv hFold
    simp only [List.foldl_cons] at hFold
    cases hStep : admitCommit dag req with
    | none =>
      simp only [hStep, Option.map_none, foldl_admit_none] at hFold
      contradiction
    | some pair =>
      simp only [hStep, Option.map_some] at hFold
      obtain ⟨_, _, _, _, _, hInvNext⟩ :=
        (commit_sound_at_revision dag hInv req).1 pair.1 pair.2 hStep
      exact ih pair.1 dag' hInvNext hFold

/--
Generalized branch-merge double-spend guard:
If two parent branches `b1` and `b2` in `dag` independently carry nodes `x` and `y` in their
respective causal ancestor lists that share the same exclusive unit `u` (and are distinct node
elements in `dag.nodes.reverse`), any merge attempt with `expectedParents = [b1, b2]` is rejected
even when `req.cost = 0` and `req.exclusiveUnit = none`.
-/
theorem merge_rejects_conflicting_branches (dag : RevDag)
    (b1 b2 u : Nat)
    (hAnc :
      (collectAncestorsRev dag.nodes.reverse [b1, b2]).countP
        (fun n => n.exclusiveUnit == some u) ≥ 2)
    (req : CommitRequest) (hParents : req.expectedParents = [b1, b2]) :
    admitCommit dag req = none := by
  unfold admitCommit
  split
  · cases hRes : resolveParents dag.nodes req.expectedParents with
    | none => rfl
    | some ps =>
      dsimp only
      split
      · rename_i hCheck
        exfalso
        have hNoDups : noDups (req.exclusiveUnit.toList ++
            (collectAncestorsRev dag.nodes.reverse req.expectedParents).filterMap
              (·.exclusiveUnit)) = true := hCheck.2.2
        have hSub : noDups ((collectAncestorsRev dag.nodes.reverse [b1, b2]).filterMap
            (·.exclusiveUnit)) = true := by
          rw [hParents] at hNoDups
          cases hReqU : req.exclusiveUnit with
          | none => simpa [hReqU] using hNoDups
          | some w =>
            simp only [hReqU, Option.toList_some, List.singleton_append, noDups,
              Bool.and_eq_true] at hNoDups
            exact hNoDups.2
        have hCount :
            ∀ xs : List RevNode,
              noDups (xs.filterMap (·.exclusiveUnit)) = true →
              xs.countP (fun n => n.exclusiveUnit == some u) ≤ 1 := by
          intro xs hnd
          induction xs with
          | nil => simp
          | cons n ns ih =>
            cases hn : n.exclusiveUnit with
            | none =>
              simp only [hn, List.countP_cons, beq_iff_eq, reduceCtorEq, ↓reduceIte, Nat.add_zero]
              exact ih (by simpa [hn] using hnd)
            | some w =>
              simp only [hn, List.filterMap_cons, noDups, Bool.and_eq_true,
                Bool.not_eq_true'] at hnd
              simp only [List.countP_cons, hn]
              by_cases hw : w = u
              · subst hw
                have hZero : ns.countP (fun m => m.exclusiveUnit == some w) = 0 := by
                  have hNotMem : ∀ a ∈ ns, a.exclusiveUnit ≠ some w := by
                    intro a ha hEq
                    have hIn : w ∈ ns.filterMap (·.exclusiveUnit) :=
                      List.mem_filterMap.mpr ⟨a, ha, hEq⟩
                    have hF := hnd.1
                    rw [decide_eq_true hIn] at hF
                    contradiction
                  clear ih hnd hCheck hNoDups hSub hAnc hRes hParents
                  induction ns with
                  | nil => simp
                  | cons m ms ih2 =>
                    cases hm : m.exclusiveUnit with
                    | none =>
                      simp only [List.countP_cons, hm]
                      have hStep0 : ((none : Option Nat) == some w) = false := rfl
                      simp only [hStep0, Bool.false_eq_true, ↓reduceIte, Nat.add_zero]
                      exact ih2 (fun a ha => hNotMem a (List.mem_cons_of_mem m ha))
                    | some v =>
                      have hvNe : v ≠ w := by
                        intro hEq
                        apply hNotMem m List.mem_cons_self
                        rw [hm, hEq]
                      have hNeB : (some v == some w) = false := by
                        apply beq_false_of_ne
                        intro hEq
                        injection hEq with hVW
                        exact hvNe hVW
                      simp only [List.countP_cons, hm, hNeB, Bool.false_eq_true, ↓reduceIte,
                        Nat.add_zero]
                      exact ih2 (fun a ha => hNotMem a (List.mem_cons_of_mem m ha))
                simp [hZero]
              · have hNeB : (some w == some u) = false := by
                  apply beq_false_of_ne
                  intro hEq
                  injection hEq with hWU
                  exact hw hWU
                simp only [hNeB, Bool.false_eq_true, ↓reduceIte, Nat.add_zero]
                exact ih hnd.2
        have hLe := hCount _ hSub
        omega
      · rfl
  · rfl

section DoubleSpendCountermodel

private def dsDag0 : RevDag :=
  { specRoot := 1, budgetCap := 1, liveSupportAt := fun _ _ => true,
    validStep := fun _ _ => true, nodes := [] }

private def dsReqRoot : CommitRequest :=
  { expectedParents := [], specRoot := 1, epoch := 0, supportNode := 0,
    cost := 0, exclusiveUnit := none, transitionTag := 0 }

private def dsReqBranch1 : CommitRequest :=
  { expectedParents := [1], specRoot := 1, epoch := 1, supportNode := 0,
    cost := 1, exclusiveUnit := some 7, transitionTag := 1 }

private def dsReqBranch2 : CommitRequest :=
  { expectedParents := [1], specRoot := 1, epoch := 1, supportNode := 0,
    cost := 1, exclusiveUnit := some 7, transitionTag := 2 }

private def dsReqMerge : CommitRequest :=
  { expectedParents := [2, 3], specRoot := 1, epoch := 2, supportNode := 0,
    cost := 0, exclusiveUnit := none, transitionTag := 3 }

/--
Concrete branch-merge double-spend countermodel:
- Root `id=1` commits legally (`cost=0`).
- Branch 1 (`id=2`, parent `[1]`) spends unit 7 / cost 1 legally (`admitCommit = some`).
- Branch 2 (`id=3`, parent `[1]`) spends unit 7 / cost 1 legally (`admitCommit = some`).
- Merging `[2, 3]` fails (`admitCommit = none`) due to the joint invariant over both branches.
-/
theorem branch_merge_double_spend_rejected :
    match admitCommit dsDag0 dsReqRoot with
    | none => False
    | some (dag1, n1) =>
      n1.id = 1 ∧
      match admitCommit dag1 dsReqBranch1 with
      | none => False
      | some (dag1b, n2) =>
        n2.id = 2 ∧
        match admitCommit dag1 dsReqBranch2 with
        | none => False
        | some (_, _) =>
          let dagBoth : RevDag := { dag1b with nodes := dag1b.nodes ++
            [{ id := 3, parents := [1], height := 2, specRoot := 1, epoch := 1,
               supportNode := 0, cost := 1, exclusiveUnit := some 7, transitionTag := 2 }] }
          admitCommit dagBoth dsReqMerge = none := by
  dsimp only [admitCommit, dsDag0, dsReqRoot, dsReqBranch1, dsReqBranch2, dsReqMerge,
    resolveParents, findNode, nextFreshId, collectAncestorsRev, sumCost, noDups]
  refine ⟨rfl, rfl, ?_⟩
  simp only [List.foldl, List.reverse, Option.toList]
  rfl

end DoubleSpendCountermodel

end LeonardoFormal
