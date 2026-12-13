namespace LeonardoFormal

/-- Observable difference lattice classifications between old (`O`) and new (`N`) specs on `D`. -/
inductive DiffClass where
  | equivalent
  | strictRefinement
  | strictRelaxation
  | incomparable
  deriving Repr, DecidableEq

/-- Established inclusion direction on the frozen reachable domain `D`. -/
inductive InclusionDir where
  | newSubsetOld
  | oldSubsetNew
  deriving Repr, DecidableEq

/-- Outcome of an individual directional witness query `Q+` or `Q-`. -/
inductive QueryOutcome (n : Nat) where
  | unsat
  | sat (witness : Fin n)
  | unresolved
  deriving Repr, DecidableEq

/-- Full differential comparison report; inconclusive runs never manufacture a lattice class. -/
inductive DiffReport (n : Nat) where
  | complete (cls : DiffClass)
  | inconclusive
      (inclusions   : List InclusionDir)
      (witnessPlus  : Option (Fin n))
      (witnessMinus : Option (Fin n))
  deriving Repr, DecidableEq

/-- `Q+` existence: some reachable observable `u` admitted by `N` and rejected by `O`. -/
def QPlusExists {n : Nat} (D O N : Fin n → Bool) : Prop :=
  ∃ u : Fin n, D u = true ∧ N u = true ∧ O u = false

/-- `Q-` existence: some reachable observable `u` admitted by `O` and rejected by `N`. -/
def QMinusExists {n : Nat} (D O N : Fin n → Bool) : Prop :=
  ∃ u : Fin n, D u = true ∧ O u = true ∧ N u = false

/-- Exact observable equivalence on `D`. -/
def EqOnD {n : Nat} (D O N : Fin n → Bool) : Prop :=
  ∀ u : Fin n, D u = true → N u = O u

/-- Strict refinement on `D`: `N|_D ⊂ O|_D`. -/
def StrictRefinementOnD {n : Nat} (D O N : Fin n → Bool) : Prop :=
  (∀ u : Fin n, D u = true → N u = true → O u = true) ∧ QMinusExists D O N

/-- Strict relaxation on `D`: `O|_D ⊂ N|_D`. -/
def StrictRelaxationOnD {n : Nat} (D O N : Fin n → Bool) : Prop :=
  (∀ u : Fin n, D u = true → O u = true → N u = true) ∧ QPlusExists D O N

/-- Incomparability on `D`: neither `N|_D ⊆ O|_D` nor `O|_D ⊆ N|_D`. -/
def IncomparableOnD {n : Nat} (D O N : Fin n → Bool) : Prop :=
  QPlusExists D O N ∧ QMinusExists D O N

/-- Soundness contract for an individual `Q+` outcome. -/
def ValidQPlus {n : Nat} (D O N : Fin n → Bool) : QueryOutcome n → Prop
  | .unsat      => ¬ QPlusExists D O N
  | .sat w      => D w = true ∧ N w = true ∧ O w = false
  | .unresolved => True

/-- Soundness contract for an individual `Q-` outcome. -/
def ValidQMinus {n : Nat} (D O N : Fin n → Bool) : QueryOutcome n → Prop
  | .unsat      => ¬ QMinusExists D O N
  | .sat w      => D w = true ∧ O w = true ∧ N w = false
  | .unresolved => True

/-- Exact 4-way classifier on decided `(Q+ is SAT, Q- is SAT)` outcomes. -/
def classifyExact (qPlusSat qMinusSat : Bool) : DiffClass :=
  match qPlusSat, qMinusSat with
  | false, false => .equivalent
  | false, true  => .strictRefinement
  | true,  false => .strictRelaxation
  | true,  true  => .incomparable

/-- Full classifier preserving partial directional evidence without collapsing `unresolved`. -/
def classifyReport {n : Nat} (rPlus rMinus : QueryOutcome n) : DiffReport n :=
  match rPlus, rMinus with
  | .unsat, .unsat => .complete .equivalent
  | .unsat, .sat _ => .complete .strictRefinement
  | .sat _, .unsat => .complete .strictRelaxation
  | .sat _, .sat _ => .complete .incomparable
  | _,      _      =>
      let incP := match rPlus  with | .unsat => [.newSubsetOld] | _ => []
      let incM := match rMinus with | .unsat => [.oldSubsetNew] | _ => []
      let wP   := match rPlus  with | .sat w => some w | _ => none
      let wM   := match rMinus with | .sat w => some w | _ => none
      .inconclusive (incP ++ incM) wP wM

/-- Exact finite-domain witness search for `Q+`. -/
def evalQPlus {n : Nat} (D O N : Fin n → Bool) : QueryOutcome n :=
  match (List.finRange n).find? (fun u => D u && N u && !(O u)) with
  | some w => .sat w
  | none   => .unsat

/-- Exact finite-domain witness search for `Q-`. -/
def evalQMinus {n : Nat} (D O N : Fin n → Bool) : QueryOutcome n :=
  match (List.finRange n).find? (fun u => D u && O u && !(N u)) with
  | some w => .sat w
  | none   => .unsat

private theorem not_qPlus_iff_subset {n : Nat} (D O N : Fin n → Bool) :
    ¬ QPlusExists D O N ↔ (∀ u : Fin n, D u = true → N u = true → O u = true) := by
  constructor
  · intro hNot u hD hN
    cases hO : O u with
    | true  => rfl
    | false => exact False.elim (hNot ⟨u, hD, hN, hO⟩)
  · intro hSub ⟨u, hD, hN, hO⟩
    have := hSub u hD hN
    rw [this] at hO
    contradiction

private theorem not_qMinus_iff_subset {n : Nat} (D O N : Fin n → Bool) :
    ¬ QMinusExists D O N ↔ (∀ u : Fin n, D u = true → O u = true → N u = true) := by
  constructor
  · intro hNot u hD hO
    cases hN : N u with
    | true  => rfl
    | false => exact False.elim (hNot ⟨u, hD, hO, hN⟩)
  · intro hSub ⟨u, hD, hO, hN⟩
    have := hSub u hD hO
    rw [this] at hN
    contradiction

private theorem eqOnD_iff_not_both {n : Nat} (D O N : Fin n → Bool) :
    EqOnD D O N ↔ (¬ QPlusExists D O N ∧ ¬ QMinusExists D O N) := by
  constructor
  · intro hEq
    constructor
    · intro ⟨u, hD, hN, hO⟩
      have := hEq u hD
      rw [hN, hO] at this
      contradiction
    · intro ⟨u, hD, hO, hN⟩
      have := hEq u hD
      rw [hN, hO] at this
      contradiction
  · intro ⟨hNoP, hNoM⟩ u hD
    have hNO := (not_qPlus_iff_subset D O N).mp hNoP u hD
    have hON := (not_qMinus_iff_subset D O N).mp hNoM u hD
    cases hN : N u <;> cases hO : O u
    · rfl
    · have hTrue := hON hO
      rw [hTrue] at hN
      contradiction
    · have hTrue := hNO hN
      rw [hTrue] at hO
      contradiction
    · rfl

/--
Theorem 4 (`diff_classifies`):
1. On exact decisions for `(Q+, Q-)`, the 4 lattice classes coincide iff with equality,
   strict refinement (`N ⊂ O` on `D`), strict relaxation (`O ⊂ N` on `D`), and
   incomparability (`N ⊄ O` and `O ⊄ N` on `D`).
2. `classifyReport` establishes the corresponding lattice relation whenever resolved, and when
   inconclusive retains only verified directional inclusions and replayed witnesses.
-/
theorem diff_classifies {n : Nat} (D O N : Fin n → Bool) :
    (∀ qPlus qMinus : Bool,
      (qPlus = true ↔ QPlusExists D O N) →
      (qMinus = true ↔ QMinusExists D O N) →
        (classifyExact qPlus qMinus = .equivalent ↔ EqOnD D O N) ∧
        (classifyExact qPlus qMinus = .strictRefinement ↔ StrictRefinementOnD D O N) ∧
        (classifyExact qPlus qMinus = .strictRelaxation ↔ StrictRelaxationOnD D O N) ∧
        (classifyExact qPlus qMinus = .incomparable ↔ IncomparableOnD D O N)) ∧
    (∀ rPlus rMinus : QueryOutcome n,
      ValidQPlus D O N rPlus →
      ValidQMinus D O N rMinus →
        (classifyReport rPlus rMinus = .complete .equivalent → EqOnD D O N) ∧
        (classifyReport rPlus rMinus = .complete .strictRefinement → StrictRefinementOnD D O N) ∧
        (classifyReport rPlus rMinus = .complete .strictRelaxation → StrictRelaxationOnD D O N) ∧
        (classifyReport rPlus rMinus = .complete .incomparable → IncomparableOnD D O N) ∧
        (∀ incs wP wM, classifyReport rPlus rMinus = .inconclusive incs wP wM →
          (.newSubsetOld ∈ incs → ∀ u, D u = true → N u = true → O u = true) ∧
          (.oldSubsetNew ∈ incs → ∀ u, D u = true → O u = true → N u = true) ∧
          (∀ u, wP = some u → D u = true ∧ N u = true ∧ O u = false) ∧
          (∀ u, wM = some u → D u = true ∧ O u = true ∧ N u = false))) := by
  constructor
  · intro qPlus qMinus hP hM
    have hPFalse : qPlus = false ↔ ¬ QPlusExists D O N := by
      cases qPlus <;> simp_all
    have hMFalse : qMinus = false ↔ ¬ QMinusExists D O N := by
      cases qMinus <;> simp_all
    refine ⟨?_, ?_, ?_, ?_⟩
    · cases qPlus <;> cases qMinus <;> dsimp only [classifyExact]
      · exact ⟨fun _ => (eqOnD_iff_not_both D O N).mpr ⟨hPFalse.mp rfl, hMFalse.mp rfl⟩,
               fun _ => rfl⟩
      · constructor
        · intro h; contradiction
        · intro hEq
          have := (eqOnD_iff_not_both D O N).mp hEq
          exact absurd (hM.mp rfl) this.2
      · constructor
        · intro h; contradiction
        · intro hEq
          have := (eqOnD_iff_not_both D O N).mp hEq
          exact absurd (hP.mp rfl) this.1
      · constructor
        · intro h; contradiction
        · intro hEq
          have := (eqOnD_iff_not_both D O N).mp hEq
          exact absurd (hP.mp rfl) this.1
    · cases qPlus <;> cases qMinus <;> dsimp only [classifyExact]
      · constructor
        · intro h; contradiction
        · intro ⟨_, hQ⟩; exact absurd hQ (hMFalse.mp rfl)
      · exact ⟨fun _ => ⟨(not_qPlus_iff_subset D O N).mp (hPFalse.mp rfl), hM.mp rfl⟩,
               fun _ => rfl⟩
      · constructor
        · intro h; contradiction
        · intro ⟨hSub, _⟩
          exact absurd (hP.mp rfl) ((not_qPlus_iff_subset D O N).mpr hSub)
      · constructor
        · intro h; contradiction
        · intro ⟨hSub, _⟩
          exact absurd (hP.mp rfl) ((not_qPlus_iff_subset D O N).mpr hSub)
    · cases qPlus <;> cases qMinus <;> dsimp only [classifyExact]
      · constructor
        · intro h; contradiction
        · intro ⟨_, hQ⟩; exact absurd hQ (hPFalse.mp rfl)
      · constructor
        · intro h; contradiction
        · intro ⟨hSub, _⟩
          exact absurd (hM.mp rfl) ((not_qMinus_iff_subset D O N).mpr hSub)
      · exact ⟨fun _ => ⟨(not_qMinus_iff_subset D O N).mp (hMFalse.mp rfl), hP.mp rfl⟩,
               fun _ => rfl⟩
      · constructor
        · intro h; contradiction
        · intro ⟨hSub, _⟩
          exact absurd (hM.mp rfl) ((not_qMinus_iff_subset D O N).mpr hSub)
    · cases qPlus <;> cases qMinus <;> dsimp only [classifyExact]
      · constructor
        · intro h; contradiction
        · intro ⟨hQ, _⟩; exact absurd hQ (hPFalse.mp rfl)
      · constructor
        · intro h; contradiction
        · intro ⟨hQ, _⟩; exact absurd hQ (hPFalse.mp rfl)
      · constructor
        · intro h; contradiction
        · intro ⟨_, hQ⟩; exact absurd hQ (hMFalse.mp rfl)
      · exact ⟨fun _ => ⟨hP.mp rfl, hM.mp rfl⟩, fun _ => rfl⟩
  · intro rPlus rMinus hVP hVM
    refine ⟨?_, ?_, ?_, ?_, ?_⟩
    · intro hEq
      cases rPlus <;> cases rMinus <;> simp [classifyReport] at hEq
      exact (eqOnD_iff_not_both D O N).mpr ⟨hVP, hVM⟩
    · intro hRef
      cases rPlus <;> cases rMinus <;> simp [classifyReport] at hRef
      exact ⟨(not_qPlus_iff_subset D O N).mp hVP, ⟨_, hVM⟩⟩
    · intro hRel
      cases rPlus <;> cases rMinus <;> simp [classifyReport] at hRel
      exact ⟨(not_qMinus_iff_subset D O N).mp hVM, ⟨_, hVP⟩⟩
    · intro hInc
      cases rPlus <;> cases rMinus <;> simp [classifyReport] at hInc
      exact ⟨⟨_, hVP⟩, ⟨_, hVM⟩⟩
    · intro incs wP wM hPart
      cases rPlus <;> cases rMinus <;> simp [classifyReport] at hPart
      all_goals
        obtain ⟨rfl, rfl, rfl⟩ := hPart
        refine ⟨?_, ?_, ?_, ?_⟩
        · intro hIn u hD hN
          first
          | exact (not_qPlus_iff_subset D O N).mp hVP u hD hN
          | simp at hIn
        · intro hIn u hD hO
          first
          | exact (not_qMinus_iff_subset D O N).mp hVM u hD hO
          | simp at hIn
        · intro u hu
          first
          | (injection hu with hw; subst hw; exact hVP)
          | contradiction
        · intro u hu
          first
          | (injection hu with hw; subst hw; exact hVM)
          | contradiction

section FiniteDesignCheck

private def maskPred (m : Fin 16) (u : Fin 4) : Bool :=
  (m.val >>> u.val) % 2 == 1

private def allTrue4 (_ : Fin 4) : Bool := true

private def classifyPair4 (mO mN : Fin 16) : DiffClass :=
  let qP := match evalQPlus allTrue4 (maskPred mO) (maskPred mN) with
    | .sat _ => true | _ => false
  let qM := match evalQMinus allTrue4 (maskPred mO) (maskPred mN) with
    | .sat _ => true | _ => false
  classifyExact qP qM

private def countClass4 (target : DiffClass) : Nat :=
  (List.finRange 16).foldl (fun acc mO =>
    acc + (List.finRange 16).countP (fun mN => classifyPair4 mO mN == target)) 0

/-- Astra Section 2 finite design verification over all 256 pairs of subsets of 4 observables. -/
theorem diff_256_pairs_check :
    countClass4 .equivalent = 16 ∧
    countClass4 .strictRefinement = 65 ∧
    countClass4 .strictRelaxation = 65 ∧
    countClass4 .incomparable = 110 := by
  decide

end FiniteDesignCheck

end LeonardoFormal
