namespace LeonardoFormal

/--
Disjunctive-conjunctive support DAG on `n` claims/records:
`groups v` is the family `H(v)` of complete support groups for `v`.
Within a group `H`, every premise `p ∈ H` is required; across `H ∈ groups v`, any one group suffices.
An authorized foundation has `groups v = [[]]`.
-/
structure SupportDag (n : Nat) where
  groups  : Fin n → List (List (Fin n))
  rank    : Fin n → Nat
  acyclic : ∀ (v : Fin n) (H : List (Fin n)) (p : Fin n),
    H ∈ groups v → p ∈ H → rank p < rank v

/-- Fuel-bounded recursive evaluation of `Live_R(v)`. -/
def isLiveFuel {n : Nat} (dag : SupportDag n) (R : Fin n → Bool) : Nat → Fin n → Bool
  | 0, _ => false
  | fuel + 1, v =>
      !(R v) && (dag.groups v).any (fun H => H.all (fun p => isLiveFuel dag R fuel p))

/-- Exact live predicate `Live_R(v)` on a support DAG under revocation indicator `R`. -/
def isLive {n : Nat} (dag : SupportDag n) (R : Fin n → Bool) (v : Fin n) : Bool :=
  isLiveFuel dag R (dag.rank v + 1) v

/-- Withdrawal closure operator mapping `R` to all nodes not live under `R`. -/
def closeRevoked {n : Nat} (dag : SupportDag n) (R : Fin n → Bool) : Fin n → Bool :=
  fun v => !(isLive dag R v)

/-- Subset relation on Boolean indicator sets. -/
def SubSet {n : Nat} (A B : Fin n → Bool) : Prop :=
  ∀ u : Fin n, A u = true → B u = true

/-- Symmetric difference (changed revocation status) between `R_old` and `R_new`. -/
def revDiff {n : Nat} (R_old R_new : Fin n → Bool) : Fin n → Bool :=
  fun u => R_old u != R_new u

/-- Predicate asserting `Region` is closed under reverse dependencies from `changed`. -/
def IsRevDepClosed {n : Nat} (dag : SupportDag n) (changed Region : Fin n → Bool) : Prop :=
  (∀ v : Fin n, changed v = true → Region v = true) ∧
  (∀ (v : Fin n) (H : List (Fin n)) (p : Fin n),
    H ∈ dag.groups v → p ∈ H → Region p = true → Region v = true)

/-- Fuel-bounded computation of the minimal reverse-dependency region of `changed`. -/
def revDepRegionFuel {n : Nat} (dag : SupportDag n) (changed : Fin n → Bool) :
    Nat → Fin n → Bool
  | 0, _ => false
  | fuel + 1, v =>
      changed v || (dag.groups v).any (fun H => H.any (fun p => revDepRegionFuel dag changed fuel p))

/-- Exact minimal reverse-dependency region of `changed`. -/
def revDepRegion {n : Nat} (dag : SupportDag n) (changed : Fin n → Bool) (v : Fin n) : Bool :=
  revDepRegionFuel dag changed (dag.rank v + 1) v

/-- Fuel-bounded regional recomputation reusing `prevLive` outside `Region`. -/
def recomputeRegionFuel {n : Nat} (dag : SupportDag n) (prevLive R_new Region : Fin n → Bool) :
    Nat → Fin n → Bool
  | 0, _ => false
  | fuel + 1, v =>
      if Region v then
        !(R_new v) &&
        (dag.groups v).any (fun H => H.all (fun p => recomputeRegionFuel dag prevLive R_new Region fuel p))
      else
        prevLive v

/-- Regional reverse-dependency recomputation from cached `isLive dag R_old`. -/
def recomputeRegion {n : Nat} (dag : SupportDag n) (R_old R_new Region : Fin n → Bool)
    (v : Fin n) : Bool :=
  recomputeRegionFuel dag (isLive dag R_old) R_new Region (dag.rank v + 1) v

private theorem isLiveFuel_stable {n : Nat} (dag : SupportDag n) (R : Fin n → Bool) :
    ∀ r fuel₁ fuel₂ (v : Fin n),
      dag.rank v < r → r ≤ fuel₁ → r ≤ fuel₂ →
      isLiveFuel dag R fuel₁ v = isLiveFuel dag R fuel₂ v := by
  intro r
  induction r with
  | zero =>
    intro _ _ v hLt
    omega
  | succ r ih =>
    intro fuel₁ fuel₂ v hLt h1 h2
    cases fuel₁ with
    | zero => omega
    | succ f₁ =>
      cases fuel₂ with
      | zero => omega
      | succ f₂ =>
        simp only [isLiveFuel]
        congr 1
        apply Bool.eq_iff_iff.mpr
        simp only [List.any_eq_true, List.all_eq_true]
        constructor
        · rintro ⟨H, hH, hAll⟩
          refine ⟨H, hH, fun p hp => ?_⟩
          have hRank : dag.rank p < r := by
            have := dag.acyclic v H p hH hp
            omega
          rw [← ih f₁ f₂ p hRank (by omega) (by omega)]
          exact hAll p hp
        · rintro ⟨H, hH, hAll⟩
          refine ⟨H, hH, fun p hp => ?_⟩
          have hRank : dag.rank p < r := by
            have := dag.acyclic v H p hH hp
            omega
          rw [ih f₁ f₂ p hRank (by omega) (by omega)]
          exact hAll p hp

/-- Fixed-point unfolding equation for `isLive` on the acyclic support DAG. -/
theorem isLive_eq {n : Nat} (dag : SupportDag n) (R : Fin n → Bool) (v : Fin n) :
    isLive dag R v =
      (!(R v) && (dag.groups v).any (fun H => H.all (fun p => isLive dag R p))) := by
  have hStep : isLive dag R v =
      (!(R v) && (dag.groups v).any (fun H => H.all (fun p => isLiveFuel dag R (dag.rank v) p))) := rfl
  rw [hStep]
  congr 1
  apply Bool.eq_iff_iff.mpr
  simp only [List.any_eq_true, List.all_eq_true]
  constructor
  · rintro ⟨H, hH, hAll⟩
    refine ⟨H, hH, fun p hp => ?_⟩
    have hRank := dag.acyclic v H p hH hp
    unfold isLive
    rw [isLiveFuel_stable dag R (dag.rank p + 1) (dag.rank p + 1) (dag.rank v) p
      (by omega) (by omega) (by omega)]
    exact hAll p hp
  · rintro ⟨H, hH, hAll⟩
    refine ⟨H, hH, fun p hp => ?_⟩
    have hRank := dag.acyclic v H p hH hp
    have hP := hAll p hp
    unfold isLive at hP
    rw [← isLiveFuel_stable dag R (dag.rank p + 1) (dag.rank p + 1) (dag.rank v) p
      (by omega) (by omega) (by omega)]
    exact hP

/-- Logical characterization `Live_R(v) = (v ∉ R) ∧ ∃ H ∈ H(v), ∀ p ∈ H, Live_R(p)`. -/
theorem isLive_iff {n : Nat} (dag : SupportDag n) (R : Fin n → Bool) (v : Fin n) :
    isLive dag R v = true ↔
      (R v = false ∧ ∃ H ∈ dag.groups v, ∀ p ∈ H, isLive dag R p = true) := by
  rw [isLive_eq]
  simp [Bool.and_eq_true, List.any_eq_true, List.all_eq_true]

/-- Antitonicity of `isLive`: larger revocation sets yield smaller live sets. -/
theorem isLive_antitone {n : Nat} (dag : SupportDag n) (R R' : Fin n → Bool)
    (hSub : SubSet R R') :
    SubSet (isLive dag R') (isLive dag R) := by
  suffices h : ∀ r (v : Fin n), dag.rank v < r → isLive dag R' v = true → isLive dag R v = true from
    fun v => h (dag.rank v + 1) v (Nat.lt_succ_self _)
  intro r
  induction r with
  | zero =>
    intro v hLt
    omega
  | succ r ih =>
    intro v hLt hLive'
    rw [isLive_iff] at hLive' ⊢
    obtain ⟨hRv', H, hH, hAll⟩ := hLive'
    have hRv : R v = false := by
      cases hR : R v with
      | false => rfl
      | true  =>
        have := hSub v hR
        rw [this] at hRv'
        contradiction
    refine ⟨hRv, H, hH, fun p hp => ?_⟩
    have hRank : dag.rank p < r := by
      have := dag.acyclic v H p hH hp
      omega
    exact ih p hRank (hAll p hp)

/-- Closing `R` preserves the exact live set of `R`. -/
theorem isLive_closeRevoked {n : Nat} (dag : SupportDag n) (R : Fin n → Bool) (v : Fin n) :
    isLive dag (closeRevoked dag R) v = isLive dag R v := by
  apply Bool.eq_iff_iff.mpr
  constructor
  · intro hClosed
    apply isLive_antitone dag R (closeRevoked dag R)
    · intro u hRu
      have hNotLive : isLive dag R u = false := by
        cases hL : isLive dag R u with
        | false => rfl
        | true  =>
          have := (isLive_iff dag R u).mp hL
          rw [hRu] at this
          exact Bool.noConfusion this.1
      simp [closeRevoked, hNotLive]
    · exact hClosed
  · suffices h : ∀ r (u : Fin n), dag.rank u < r →
        isLive dag R u = true → isLive dag (closeRevoked dag R) u = true from
      h (dag.rank v + 1) v (Nat.lt_succ_self _)
    intro r
    induction r with
    | zero =>
      intro u hLt
      omega
    | succ r ih =>
      intro u hLt hLive
      have hC : closeRevoked dag R u = false := by
        simp [closeRevoked, hLive]
      rw [isLive_iff] at hLive ⊢
      obtain ⟨_, H, hH, hAll⟩ := hLive
      refine ⟨hC, H, hH, fun p hp => ?_⟩
      have hRank : dag.rank p < r := by
        have := dag.acyclic u H p hH hp
        omega
      exact ih p hRank (hAll p hp)

private theorem revDepRegionFuel_stable {n : Nat} (dag : SupportDag n) (changed : Fin n → Bool) :
    ∀ r fuel₁ fuel₂ (v : Fin n),
      dag.rank v < r → r ≤ fuel₁ → r ≤ fuel₂ →
      revDepRegionFuel dag changed fuel₁ v = revDepRegionFuel dag changed fuel₂ v := by
  intro r
  induction r with
  | zero =>
    intro _ _ v hLt
    omega
  | succ r ih =>
    intro fuel₁ fuel₂ v hLt h1 h2
    cases fuel₁ with
    | zero => omega
    | succ f₁ =>
      cases fuel₂ with
      | zero => omega
      | succ f₂ =>
        simp only [revDepRegionFuel]
        congr 1
        apply Bool.eq_iff_iff.mpr
        simp only [List.any_eq_true]
        constructor
        · rintro ⟨H, hH, p, hp, hRec⟩
          have hRank : dag.rank p < r := by
            have := dag.acyclic v H p hH hp
            omega
          refine ⟨H, hH, p, hp, ?_⟩
          rw [← ih f₁ f₂ p hRank (by omega) (by omega)]
          exact hRec
        · rintro ⟨H, hH, p, hp, hRec⟩
          have hRank : dag.rank p < r := by
            have := dag.acyclic v H p hH hp
            omega
          refine ⟨H, hH, p, hp, ?_⟩
          rw [ih f₁ f₂ p hRank (by omega) (by omega)]
          exact hRec

/-- Unfolding equation for `revDepRegion`. -/
theorem revDepRegion_eq {n : Nat} (dag : SupportDag n) (changed : Fin n → Bool) (v : Fin n) :
    revDepRegion dag changed v =
      (changed v || (dag.groups v).any (fun H => H.any (fun p => revDepRegion dag changed p))) := by
  have hStep : revDepRegion dag changed v =
      (changed v || (dag.groups v).any (fun H => H.any (fun p => revDepRegionFuel dag changed (dag.rank v) p))) := rfl
  rw [hStep]
  congr 1
  apply Bool.eq_iff_iff.mpr
  simp only [List.any_eq_true]
  constructor
  · rintro ⟨H, hH, p, hp, hRec⟩
    have hRank := dag.acyclic v H p hH hp
    refine ⟨H, hH, p, hp, ?_⟩
    unfold revDepRegion
    rw [revDepRegionFuel_stable dag changed (dag.rank p + 1) (dag.rank p + 1) (dag.rank v) p
      (by omega) (by omega) (by omega)]
    exact hRec
  · rintro ⟨H, hH, p, hp, hRec⟩
    have hRank := dag.acyclic v H p hH hp
    unfold revDepRegion at hRec
    refine ⟨H, hH, p, hp, ?_⟩
    rw [← revDepRegionFuel_stable dag changed (dag.rank p + 1) (dag.rank p + 1) (dag.rank v) p
      (by omega) (by omega) (by omega)]
    exact hRec

/-- `revDepRegion` is reverse-dependency closed and covers `changed`. -/
theorem revDepRegion_closed {n : Nat} (dag : SupportDag n) (changed : Fin n → Bool) :
    IsRevDepClosed dag changed (revDepRegion dag changed) := by
  constructor
  · intro v hCh
    rw [revDepRegion_eq, hCh]
    rfl
  · intro v H p hH hp hRegP
    rw [revDepRegion_eq]
    apply Bool.or_eq_true_iff.mpr
    right
    rw [List.any_eq_true]
    refine ⟨H, hH, ?_⟩
    rw [List.any_eq_true]
    exact ⟨p, hp, hRegP⟩

private theorem recomputeRegionFuel_stable {n : Nat} (dag : SupportDag n)
    (prevLive R_new Region : Fin n → Bool) :
    ∀ r fuel₁ fuel₂ (v : Fin n),
      dag.rank v < r → r ≤ fuel₁ → r ≤ fuel₂ →
      recomputeRegionFuel dag prevLive R_new Region fuel₁ v =
      recomputeRegionFuel dag prevLive R_new Region fuel₂ v := by
  intro r
  induction r with
  | zero =>
    intro _ _ v hLt
    omega
  | succ r ih =>
    intro fuel₁ fuel₂ v hLt h1 h2
    cases fuel₁ with
    | zero => omega
    | succ f₁ =>
      cases fuel₂ with
      | zero => omega
      | succ f₂ =>
        simp only [recomputeRegionFuel]
        cases Region v with
        | false => rfl
        | true  =>
          simp only [↓reduceIte]
          congr 1
          apply Bool.eq_iff_iff.mpr
          simp only [List.any_eq_true, List.all_eq_true]
          constructor
          · rintro ⟨H, hH, hAll⟩
            refine ⟨H, hH, fun p hp => ?_⟩
            have hRank : dag.rank p < r := by
              have := dag.acyclic v H p hH hp
              omega
            rw [← ih f₁ f₂ p hRank (by omega) (by omega)]
            exact hAll p hp
          · rintro ⟨H, hH, hAll⟩
            refine ⟨H, hH, fun p hp => ?_⟩
            have hRank : dag.rank p < r := by
              have := dag.acyclic v H p hH hp
              omega
            rw [ih f₁ f₂ p hRank (by omega) (by omega)]
            exact hAll p hp

private theorem recomputeRegion_eq {n : Nat} (dag : SupportDag n)
    (R_old R_new Region : Fin n → Bool) (v : Fin n) :
    recomputeRegion dag R_old R_new Region v =
      if Region v then
        !(R_new v) &&
        (dag.groups v).any (fun H => H.all (fun p => recomputeRegion dag R_old R_new Region p))
      else
        isLive dag R_old v := by
  have hStep : recomputeRegion dag R_old R_new Region v =
      if Region v then
        !(R_new v) &&
        (dag.groups v).any (fun H => H.all (fun p => recomputeRegionFuel dag (isLive dag R_old) R_new Region (dag.rank v) p))
      else
        isLive dag R_old v := rfl
  rw [hStep]
  cases hReg : Region v with
  | false => rfl
  | true  =>
    simp only [↓reduceIte]
    congr 1
    apply Bool.eq_iff_iff.mpr
    simp only [List.any_eq_true, List.all_eq_true]
    constructor
    · rintro ⟨H, hH, hAll⟩
      refine ⟨H, hH, fun p hp => ?_⟩
      have hRank := dag.acyclic v H p hH hp
      unfold recomputeRegion
      rw [recomputeRegionFuel_stable dag (isLive dag R_old) R_new Region
        (dag.rank p + 1) (dag.rank p + 1) (dag.rank v) p (by omega) (by omega) (by omega)]
      exact hAll p hp
    · rintro ⟨H, hH, hAll⟩
      refine ⟨H, hH, fun p hp => ?_⟩
      have hRank := dag.acyclic v H p hH hp
      have hP := hAll p hp
      unfold recomputeRegion at hP
      rw [← recomputeRegionFuel_stable dag (isLive dag R_old) R_new Region
        (dag.rank p + 1) (dag.rank p + 1) (dag.rank v) p (by omega) (by omega) (by omega)]
      exact hP

private theorem isLive_eq_outside_region {n : Nat} (dag : SupportDag n)
    (R_old R_new Region : Fin n → Bool)
    (hClosed : IsRevDepClosed dag (revDiff R_old R_new) Region) :
    ∀ r (v : Fin n), dag.rank v < r → Region v = false →
      isLive dag R_old v = isLive dag R_new v := by
  intro r
  induction r with
  | zero =>
    intro v hLt
    omega
  | succ r ih =>
    intro v hLt hNotReg
    have hSameR : R_old v = R_new v := by
      cases hEq : (R_old v == R_new v) with
      | true  => exact beq_iff_eq.mp hEq
      | false =>
        have hDiff : revDiff R_old R_new v = true := by
          simp [revDiff, bne, hEq]
        have := hClosed.1 v hDiff
        rw [this] at hNotReg
        contradiction
    rw [isLive_eq dag R_old v, isLive_eq dag R_new v, hSameR]
    congr 1
    apply Bool.eq_iff_iff.mpr
    simp only [List.any_eq_true, List.all_eq_true]
    constructor
    · rintro ⟨H, hH, hAll⟩
      refine ⟨H, hH, fun p hp => ?_⟩
      have hRegP : Region p = false := by
        cases hRp : Region p with
        | false => rfl
        | true  =>
          have := hClosed.2 v H p hH hp hRp
          rw [this] at hNotReg
          contradiction
      have hRank : dag.rank p < r := by
        have := dag.acyclic v H p hH hp
        omega
      rw [← ih p hRank hRegP]
      exact hAll p hp
    · rintro ⟨H, hH, hAll⟩
      refine ⟨H, hH, fun p hp => ?_⟩
      have hRegP : Region p = false := by
        cases hRp : Region p with
        | false => rfl
        | true  =>
          have := hClosed.2 v H p hH hp hRp
          rw [this] at hNotReg
          contradiction
      have hRank : dag.rank p < r := by
        have := dag.acyclic v H p hH hp
        omega
      rw [ih p hRank hRegP]
      exact hAll p hp

/-- Regional reverse-dependency recomputation agrees with global recomputation on all nodes. -/
theorem recomputeRegion_eq_global {n : Nat} (dag : SupportDag n)
    (R_old R_new Region : Fin n → Bool)
    (hClosed : IsRevDepClosed dag (revDiff R_old R_new) Region) :
    ∀ v : Fin n, recomputeRegion dag R_old R_new Region v = isLive dag R_new v := by
  suffices h : ∀ r (v : Fin n), dag.rank v < r →
      recomputeRegion dag R_old R_new Region v = isLive dag R_new v from
    fun v => h (dag.rank v + 1) v (Nat.lt_succ_self _)
  intro r
  induction r with
  | zero =>
    intro v hLt
    omega
  | succ r ih =>
    intro v hLt
    rw [recomputeRegion_eq]
    cases hReg : Region v with
    | false =>
      simp only [Bool.false_eq_true, ↓reduceIte]
      exact isLive_eq_outside_region dag R_old R_new Region hClosed (dag.rank v + 1) v
        (Nat.lt_succ_self _) hReg
    | true =>
      simp only [↓reduceIte]
      rw [isLive_eq dag R_new v]
      congr 1
      apply Bool.eq_iff_iff.mpr
      simp only [List.any_eq_true, List.all_eq_true]
      constructor
      · rintro ⟨H, hH, hAll⟩
        refine ⟨H, hH, fun p hp => ?_⟩
        have hRank : dag.rank p < r := by
          have := dag.acyclic v H p hH hp
          omega
        rw [← ih p hRank]
        exact hAll p hp
      · rintro ⟨H, hH, hAll⟩
        refine ⟨H, hH, fun p hp => ?_⟩
        have hRank : dag.rank p < r := by
          have := dag.acyclic v H p hH hp
          omega
        rw [ih p hRank]
        exact hAll p hp

/--
Theorem 3 (`withdrawal_closure`):
On any fixed support DAG:
1. Exact characterization `Live_R(v) ↔ (v ∉ R) ∧ ∃ H ∈ H(v), ∀ p ∈ H, Live_R(p)`.
2. Antitonicity of live sets & monotonicity of `closeRevoked`: `R ⊆ R' → Live_{R'} ⊆ Live_R` and
   `closeRevoked R ⊆ closeRevoked R'`.
3. Extensivity (`R ⊆ closeRevoked R`) and idempotence (`closeRevoked (closeRevoked R) = closeRevoked R`).
4. Regional reverse-dependency recomputation over `revDepRegion (revDiff R_old R_new)`
   (or any reverse-dependency-closed region) equals global recomputation of `isLive dag R_new`.
-/
theorem withdrawal_closure {n : Nat} (dag : SupportDag n) :
    (∀ R v, isLive dag R v = true ↔
      (R v = false ∧ ∃ H ∈ dag.groups v, ∀ p ∈ H, isLive dag R p = true)) ∧
    (∀ R R', SubSet R R' →
      SubSet (isLive dag R') (isLive dag R) ∧
      SubSet (closeRevoked dag R) (closeRevoked dag R')) ∧
    (∀ R, SubSet R (closeRevoked dag R) ∧
      (∀ v, closeRevoked dag (closeRevoked dag R) v = closeRevoked dag R v)) ∧
    (∀ R_old R_new Region, IsRevDepClosed dag (revDiff R_old R_new) Region →
      ∀ v, recomputeRegion dag R_old R_new Region v = isLive dag R_new v) ∧
    (∀ R_old R_new v,
      recomputeRegion dag R_old R_new (revDepRegion dag (revDiff R_old R_new)) v =
        isLive dag R_new v) := by
  refine ⟨fun R v => isLive_iff dag R v, ?_, ?_, ?_, ?_⟩
  · intro R R' hSub
    refine ⟨isLive_antitone dag R R' hSub, ?_⟩
    intro v hClosed
    simp only [closeRevoked, Bool.not_eq_true'] at hClosed ⊢
    cases hL' : isLive dag R' v with
    | false => rfl
    | true  =>
      have := isLive_antitone dag R R' hSub v hL'
      rw [this] at hClosed
      contradiction
  · intro R
    constructor
    · intro v hR
      simp only [closeRevoked, Bool.not_eq_true']
      cases hL : isLive dag R v with
      | false => rfl
      | true  =>
        have := (isLive_iff dag R v).mp hL
        rw [hR] at this
        exact Bool.noConfusion this.1
    · intro v
      simp only [closeRevoked, isLive_closeRevoked]
  · intro R_old R_new Region hClosed v
    exact recomputeRegion_eq_global dag R_old R_new Region hClosed v
  · intro R_old R_new v
    exact recomputeRegion_eq_global dag R_old R_new
      (revDepRegion dag (revDiff R_old R_new))
      (revDepRegion_closed dag (revDiff R_old R_new)) v

section DiamondCounterexample

/-- Diamond DAG: 0 = foundation (empty group), 1 = branch a (needs 0),
    2 = branch b (needs 0), 3 = disjunctive claim (needs [1] OR [2]),
    4 = downstream claim (needs [3]). -/
private def diamondDag : SupportDag 5 where
  groups := fun v => match v.val with
    | 0 => [[]]
    | 1 => [[⟨0, by decide⟩]]
    | 2 => [[⟨0, by decide⟩]]
    | 3 => [[⟨1, by decide⟩], [⟨2, by decide⟩]]
    | _ => [[⟨3, by decide⟩]]
  rank := fun v => match v.val with
    | 0 => 0
    | 1 => 1
    | 2 => 1
    | 3 => 2
    | _ => 3
  acyclic := by
    intro v H p hH hp
    rcases v with ⟨_ | _ | _ | _ | _ | k, hk⟩
    · simp at hH; subst hH; cases hp
    · simp at hH; subst hH; simp at hp; subst hp; dsimp; omega
    · simp at hH; subst hH; simp at hp; subst hp; dsimp; omega
    · simp at hH
      rcases hH with rfl | rfl <;> simp at hp <;> subst hp <;> dsimp <;> omega
    · simp at hH; subst hH; simp at hp; subst hp; dsimp; omega
    · omega

private def revokeNone : Fin 5 → Bool := fun _ => false
private def revokeA    : Fin 5 → Bool := fun v => v.val == 1
private def revokeB    : Fin 5 → Bool := fun v => v.val == 2
private def revokeAB   : Fin 5 → Bool := fun v => v.val == 1 || v.val == 2

/-- Disjunctive claim 3 and downstream 4 survive revoking `a` alone, survive revoking `b` alone,
    and collapse only when both `a` and `b` are revoked (falsifying additive loss rules). -/
theorem diamond_disjunctive_survival :
    isLive diamondDag revokeNone ⟨4, by decide⟩ = true ∧
    isLive diamondDag revokeA ⟨3, by decide⟩ = true ∧
    isLive diamondDag revokeA ⟨4, by decide⟩ = true ∧
    isLive diamondDag revokeB ⟨3, by decide⟩ = true ∧
    isLive diamondDag revokeB ⟨4, by decide⟩ = true ∧
    isLive diamondDag revokeAB ⟨3, by decide⟩ = false ∧
    isLive diamondDag revokeAB ⟨4, by decide⟩ = false := by
  decide

end DiamondCounterexample

end LeonardoFormal
