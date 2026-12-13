namespace LeonardoFormal

/-- Wire reference in a definitional Boolean circuit: public input or auxiliary wire. -/
inductive WireRef (nPub : Nat) where
  | pub (idx : Fin nPub)
  | aux (idx : Nat)
  deriving Repr, DecidableEq

/-- Supported Boolean CIR gate operators. -/
inductive GateOp (nPub : Nat) where
  | const (b : Bool)
  | copy  (w : WireRef nPub)
  | not   (w : WireRef nPub)
  | and   (w₁ w₂ : WireRef nPub)
  | or    (w₁ w₂ : WireRef nPub)
  | xor   (w₁ w₂ : WireRef nPub)
  | iff   (w₁ w₂ : WireRef nPub)
  | imp   (w₁ w₂ : WireRef nPub)
  deriving Repr, DecidableEq

/-- Structural Boolean expression AST over `nPub` public inputs. -/
inductive BoolExpr (nPub : Nat) where
  | const  (b : Bool)
  | pubVar (idx : Fin nPub)
  | not    (a : BoolExpr nPub)
  | and    (a b : BoolExpr nPub)
  | or     (a b : BoolExpr nPub)
  | xor    (a b : BoolExpr nPub)
  | iff    (a b : BoolExpr nPub)
  | imp    (a b : BoolExpr nPub)
  deriving Repr, DecidableEq

/-- Direct recursive semantics of `BoolExpr` on public input `u`. -/
def evalExpr {nPub : Nat} (u : Fin nPub → Bool) : BoolExpr nPub → Bool
  | .const b  => b
  | .pubVar i => u i
  | .not a    => !(evalExpr u a)
  | .and a b  => evalExpr u a && evalExpr u b
  | .or a b   => evalExpr u a || evalExpr u b
  | .xor a b  => xor (evalExpr u a) (evalExpr u b)
  | .iff a b  => (evalExpr u a) == (evalExpr u b)
  | .imp a b  => !(evalExpr u a) || evalExpr u b

/-- Wire index bound ensuring every auxiliary dependency points strictly earlier. -/
def WireRef.below {nPub : Nat} (k : Nat) : WireRef nPub → Prop
  | .pub _ => True
  | .aux j => j < k

/-- Gate dependency acyclicity condition at topological index `k`. -/
def GateOp.depsBelow {nPub : Nat} (k : Nat) : GateOp nPub → Prop
  | .const _ => True
  | .copy w  => w.below k
  | .not w   => w.below k
  | .and a b => a.below k ∧ b.below k
  | .or a b  => a.below k ∧ b.below k
  | .xor a b => a.below k ∧ b.below k
  | .iff a b => a.below k ∧ b.below k
  | .imp a b => a.below k ∧ b.below k

/-- Acyclic circuit property: gate `k` depends only on public inputs or auxiliary wires `< k`. -/
def IsAcyclic {nPub : Nat} (gates : List (GateOp nPub)) : Prop :=
  ∀ (k : Nat) (hk : k < gates.length), (gates[k]'hk).depsBelow k

/-- Verified acyclic definitional Boolean circuit with designated observable output wire `root`. -/
structure DefCircuit (nPub : Nat) where
  gates     : List (GateOp nPub)
  root      : WireRef nPub
  acyclic   : IsAcyclic gates
  rootValid : root.below gates.length

/-- Evaluate a wire under public assignment `u` and finite auxiliary assignment `z`. -/
def wireVal {nPub nAux : Nat} (u : Fin nPub → Bool) (z : Fin nAux → Bool) :
    WireRef nPub → Bool
  | .pub i => u i
  | .aux j => if h : j < nAux then z ⟨j, h⟩ else false

/-- Evaluate a gate under `(u, z)`. -/
def evalGate {nPub nAux : Nat} (u : Fin nPub → Bool) (z : Fin nAux → Bool) :
    GateOp nPub → Bool
  | .const b => b
  | .copy w  => wireVal u z w
  | .not w   => !(wireVal u z w)
  | .and a b => wireVal u z a && wireVal u z b
  | .or a b  => wireVal u z a || wireVal u z b
  | .xor a b => xor (wireVal u z a) (wireVal u z b)
  | .iff a b => (wireVal u z a) == (wireVal u z b)
  | .imp a b => !(wireVal u z a) || wireVal u z b

/-- Definitional circuit constraints `Defs_c(u, z)`: every auxiliary wire equals its gate. -/
def Defs {nPub : Nat} (c : DefCircuit nPub) (u : Fin nPub → Bool)
    (z : Fin c.gates.length → Bool) : Prop :=
  ∀ k : Fin c.gates.length, z k = evalGate u z (c.gates[k])

private def wireValFn {nPub : Nat} (u : Fin nPub → Bool) (z : Nat → Bool) :
    WireRef nPub → Bool
  | .pub i => u i
  | .aux j => z j

private def evalGateFn {nPub : Nat} (u : Fin nPub → Bool) (z : Nat → Bool) :
    GateOp nPub → Bool
  | .const b => b
  | .copy w  => wireValFn u z w
  | .not w   => !(wireValFn u z w)
  | .and a b => wireValFn u z a && wireValFn u z b
  | .or a b  => wireValFn u z a || wireValFn u z b
  | .xor a b => xor (wireValFn u z a) (wireValFn u z b)
  | .iff a b => (wireValFn u z a) == (wireValFn u z b)
  | .imp a b => !(wireValFn u z a) || wireValFn u z b

private def evalGateFuel {nPub : Nat} (gates : List (GateOp nPub)) (u : Fin nPub → Bool) :
    Nat → Nat → Bool
  | 0, _ => false
  | fuel + 1, k =>
      match gates[k]? with
      | none   => false
      | some g => evalGateFn u (evalGateFuel gates u fuel) g

/-- Deterministic constructive auxiliary extension `z` for circuit `c` at input `u`. -/
def evalAux {nPub : Nat} (c : DefCircuit nPub) (u : Fin nPub → Bool)
    (k : Fin c.gates.length) : Bool :=
  evalGateFuel c.gates u (k.val + 1) k.val

/-- Direct evaluation of an acyclic definitional circuit `c` at public input `u`. -/
def evalCircuit {nPub : Nat} (c : DefCircuit nPub) (u : Fin nPub → Bool) : Bool :=
  wireVal u (evalAux c u) c.root

private theorem wireValFn_congr {nPub : Nat} (u : Fin nPub → Bool) (z₁ z₂ : Nat → Bool)
    (k : Nat) (w : WireRef nPub) (hw : w.below k)
    (hAgree : ∀ j, j < k → z₁ j = z₂ j) :
    wireValFn u z₁ w = wireValFn u z₂ w := by
  cases w with
  | pub i => rfl
  | aux j => exact hAgree j hw

private theorem evalGateFn_congr {nPub : Nat} (u : Fin nPub → Bool) (z₁ z₂ : Nat → Bool)
    (k : Nat) (g : GateOp nPub) (hg : g.depsBelow k)
    (hAgree : ∀ j, j < k → z₁ j = z₂ j) :
    evalGateFn u z₁ g = evalGateFn u z₂ g := by
  cases g with
  | const _ => rfl
  | copy w  => simp [evalGateFn, wireValFn_congr u z₁ z₂ k w hg hAgree]
  | not w   => simp [evalGateFn, wireValFn_congr u z₁ z₂ k w hg hAgree]
  | and a b =>
    simp [evalGateFn, wireValFn_congr u z₁ z₂ k a hg.1 hAgree,
      wireValFn_congr u z₁ z₂ k b hg.2 hAgree]
  | or a b  =>
    simp [evalGateFn, wireValFn_congr u z₁ z₂ k a hg.1 hAgree,
      wireValFn_congr u z₁ z₂ k b hg.2 hAgree]
  | xor a b =>
    simp [evalGateFn, wireValFn_congr u z₁ z₂ k a hg.1 hAgree,
      wireValFn_congr u z₁ z₂ k b hg.2 hAgree]
  | iff a b =>
    simp [evalGateFn, wireValFn_congr u z₁ z₂ k a hg.1 hAgree,
      wireValFn_congr u z₁ z₂ k b hg.2 hAgree]
  | imp a b =>
    simp [evalGateFn, wireValFn_congr u z₁ z₂ k a hg.1 hAgree,
      wireValFn_congr u z₁ z₂ k b hg.2 hAgree]

private theorem evalGateFuel_stable {nPub : Nat} (gates : List (GateOp nPub))
    (hAcyc : IsAcyclic gates) (u : Fin nPub → Bool) :
    ∀ r fuel₁ fuel₂ k,
      (hk : k < gates.length) → k < r → r ≤ fuel₁ → r ≤ fuel₂ →
      evalGateFuel gates u fuel₁ k = evalGateFuel gates u fuel₂ k := by
  intro r
  induction r with
  | zero =>
    intro _ _ _ _ hLt
    omega
  | succ r ih =>
    intro fuel₁ fuel₂ k hk hLt h1 h2
    cases fuel₁ with
    | zero => omega
    | succ f₁ =>
      cases fuel₂ with
      | zero => omega
      | succ f₂ =>
        simp only [evalGateFuel, List.getElem?_eq_getElem hk]
        apply evalGateFn_congr u _ _ k _ (hAcyc k hk)
        intro j hj
        exact ih f₁ f₂ j (Nat.lt_trans hj hk) (by omega) (by omega) (by omega)

private theorem wireVal_eq_wireValFn {nPub nAux : Nat} (u : Fin nPub → Bool)
    (z : Fin nAux → Bool) (k : Nat) (hk : k ≤ nAux) (w : WireRef nPub) (hw : w.below k) :
    wireVal u z w = wireValFn u (fun j => if h : j < nAux then z ⟨j, h⟩ else false) w := by
  cases w with
  | pub i => rfl
  | aux j =>
    have hj : j < nAux := Nat.lt_of_lt_of_le hw hk
    simp [wireVal, wireValFn, hj]

private theorem evalGate_eq_evalGateFn {nPub nAux : Nat} (u : Fin nPub → Bool)
    (z : Fin nAux → Bool) (k : Nat) (hk : k ≤ nAux) (g : GateOp nPub) (hg : g.depsBelow k) :
    evalGate u z g = evalGateFn u (fun j => if h : j < nAux then z ⟨j, h⟩ else false) g := by
  cases g with
  | const _ => rfl
  | copy w  => simp [evalGate, evalGateFn, wireVal_eq_wireValFn u z k hk w hg]
  | not w   => simp [evalGate, evalGateFn, wireVal_eq_wireValFn u z k hk w hg]
  | and a b =>
    simp [evalGate, evalGateFn, wireVal_eq_wireValFn u z k hk a hg.1,
      wireVal_eq_wireValFn u z k hk b hg.2]
  | or a b  =>
    simp [evalGate, evalGateFn, wireVal_eq_wireValFn u z k hk a hg.1,
      wireVal_eq_wireValFn u z k hk b hg.2]
  | xor a b =>
    simp [evalGate, evalGateFn, wireVal_eq_wireValFn u z k hk a hg.1,
      wireVal_eq_wireValFn u z k hk b hg.2]
  | iff a b =>
    simp [evalGate, evalGateFn, wireVal_eq_wireValFn u z k hk a hg.1,
      wireVal_eq_wireValFn u z k hk b hg.2]
  | imp a b =>
    simp [evalGate, evalGateFn, wireVal_eq_wireValFn u z k hk a hg.1,
      wireVal_eq_wireValFn u z k hk b hg.2]

/-- Constructive extension `evalAux c u` satisfies `Defs c u`. -/
theorem evalAux_defs {nPub : Nat} (c : DefCircuit nPub) (u : Fin nPub → Bool) :
    Defs c u (evalAux c u) := by
  intro k
  rw [evalGate_eq_evalGateFn u (evalAux c u) k.val (Nat.le_of_lt k.isLt)
    (c.gates[k]) (c.acyclic k.val k.isLt)]
  have hUnfold : evalAux c u k =
      evalGateFn u (evalGateFuel c.gates u k.val) c.gates[k] := by
    unfold evalAux
    simp only [evalGateFuel, List.getElem?_eq_getElem k.isLt]
    rfl
  rw [hUnfold]
  apply evalGateFn_congr u _ _ k.val (c.gates[k]) (c.acyclic k.val k.isLt)
  intro j hj
  have hjLt : j < c.gates.length := Nat.lt_trans hj k.isLt
  simp only [hjLt, ↓reduceDIte]
  exact evalGateFuel_stable c.gates c.acyclic u (j + 1) k.val (j + 1) j hjLt
    (Nat.lt_succ_self j) hj (Nat.le_refl _)

/-- Uniqueness of the auxiliary extension satisfying `Defs c u`. -/
theorem aux_extension_unique {nPub : Nat} (c : DefCircuit nPub) (u : Fin nPub → Bool)
    (z : Fin c.gates.length → Bool) (hDefs : Defs c u z) :
    z = evalAux c u := by
  funext k
  suffices h : ∀ r (j : Fin c.gates.length), j.val < r → z j = evalAux c u j from
    h (k.val + 1) k (Nat.lt_succ_self _)
  intro r
  induction r with
  | zero =>
    intro j hLt
    omega
  | succ r ih =>
    intro j hLt
    rw [hDefs j, evalAux_defs c u j]
    rw [evalGate_eq_evalGateFn u z j.val (Nat.le_of_lt j.isLt)
        (c.gates[j]) (c.acyclic j.val j.isLt)]
    rw [evalGate_eq_evalGateFn u (evalAux c u) j.val (Nat.le_of_lt j.isLt)
        (c.gates[j]) (c.acyclic j.val j.isLt)]
    apply evalGateFn_congr u _ _ j.val (c.gates[j]) (c.acyclic j.val j.isLt)
    intro m hm
    have hmLt : m < c.gates.length := Nat.lt_trans hm j.isLt
    simp only [hmLt, ↓reduceDIte]
    have hmR : m < r := Nat.lt_of_lt_of_le hm (Nat.le_of_lt_succ hLt)
    exact ih ⟨m, hmLt⟩ hmR

/-- Existence and uniqueness of the auxiliary extension for any acyclic `DefCircuit`. -/
theorem aux_extension_exists_unique {nPub : Nat} (c : DefCircuit nPub) (u : Fin nPub → Bool) :
    ∃ z : Fin c.gates.length → Bool, Defs c u z ∧ ∀ z', Defs c u z' → z' = z :=
  ⟨evalAux c u, evalAux_defs c u, fun z hz => aux_extension_unique c u z hz⟩

/-- Circuit-level observable reflection for any acyclic `DefCircuit`. -/
theorem circuit_reflects_observables {nPub : Nat} (c : DefCircuit nPub)
    (u : Fin nPub → Bool) (b : Bool) :
    evalCircuit c u = b ↔
      ∃ z : Fin c.gates.length → Bool, Defs c u z ∧ wireVal u z c.root = b := by
  constructor
  · intro hEval
    exact ⟨evalAux c u, evalAux_defs c u, hEval⟩
  · rintro ⟨z, hDefs, hRoot⟩
    have hEq := aux_extension_unique c u z hDefs
    unfold evalCircuit
    rw [← hEq]
    exact hRoot

/-- Deterministic definitional lowering state step: builds an acyclic gate list bottom-up. -/
def lowerStep {nPub : Nat} : BoolExpr nPub → List (GateOp nPub) → List (GateOp nPub) × WireRef nPub
  | .const b, acc =>
      (acc ++ [.const b], .aux acc.length)
  | .pubVar i, acc =>
      (acc ++ [.copy (.pub i)], .aux acc.length)
  | .not a, acc =>
      let (acc₁, wa) := lowerStep a acc
      (acc₁ ++ [.not wa], .aux acc₁.length)
  | .and a b, acc =>
      let (acc₁, wa) := lowerStep a acc
      let (acc₂, wb) := lowerStep b acc₁
      (acc₂ ++ [.and wa wb], .aux acc₂.length)
  | .or a b, acc =>
      let (acc₁, wa) := lowerStep a acc
      let (acc₂, wb) := lowerStep b acc₁
      (acc₂ ++ [.or wa wb], .aux acc₂.length)
  | .xor a b, acc =>
      let (acc₁, wa) := lowerStep a acc
      let (acc₂, wb) := lowerStep b acc₁
      (acc₂ ++ [.xor wa wb], .aux acc₂.length)
  | .iff a b, acc =>
      let (acc₁, wa) := lowerStep a acc
      let (acc₂, wb) := lowerStep b acc₁
      (acc₂ ++ [.iff wa wb], .aux acc₂.length)
  | .imp a b, acc =>
      let (acc₁, wa) := lowerStep a acc
      let (acc₂, wb) := lowerStep b acc₁
      (acc₂ ++ [.imp wa wb], .aux acc₂.length)

private theorem wireRef_below_mono {nPub : Nat} {k m : Nat} {w : WireRef nPub}
    (hw : w.below k) (hkm : k ≤ m) : w.below m := by
  cases w with
  | pub _ => trivial
  | aux j => exact Nat.lt_of_lt_of_le hw hkm

private theorem gateOp_depsBelow_mono {nPub : Nat} {k m : Nat} {g : GateOp nPub}
    (hg : g.depsBelow k) (hkm : k ≤ m) : g.depsBelow m := by
  cases g with
  | const _ => trivial
  | copy w  => exact wireRef_below_mono hg hkm
  | not w   => exact wireRef_below_mono hg hkm
  | and a b => exact ⟨wireRef_below_mono hg.1 hkm, wireRef_below_mono hg.2 hkm⟩
  | or a b  => exact ⟨wireRef_below_mono hg.1 hkm, wireRef_below_mono hg.2 hkm⟩
  | xor a b => exact ⟨wireRef_below_mono hg.1 hkm, wireRef_below_mono hg.2 hkm⟩
  | iff a b => exact ⟨wireRef_below_mono hg.1 hkm, wireRef_below_mono hg.2 hkm⟩
  | imp a b => exact ⟨wireRef_below_mono hg.1 hkm, wireRef_below_mono hg.2 hkm⟩

private theorem isAcyclic_append_one {nPub : Nat} {gs : List (GateOp nPub)} {g : GateOp nPub}
    (hA : IsAcyclic gs) (hg : g.depsBelow gs.length) : IsAcyclic (gs ++ [g]) := by
  intro k hk
  rw [List.length_append, List.length_singleton] at hk
  by_cases hLt : k < gs.length
  · rw [List.getElem_append_left hLt]
    exact hA k hLt
  · have hEq : k = gs.length := by omega
    subst hEq
    rw [List.getElem_append_right (Nat.le_refl _)]
    simpa using hg

private theorem lowerStep_wf {nPub : Nat} (e : BoolExpr nPub) (acc : List (GateOp nPub))
    (hA : IsAcyclic acc) :
    ∃ suf, (lowerStep e acc).1 = acc ++ suf ∧
      IsAcyclic (lowerStep e acc).1 ∧
      (lowerStep e acc).2.below (lowerStep e acc).1.length := by
  induction e generalizing acc with
  | const b =>
    refine ⟨[.const b], rfl, isAcyclic_append_one hA trivial, ?_⟩
    simp [lowerStep, WireRef.below]
  | pubVar i =>
    refine ⟨[.copy (.pub i)], rfl, isAcyclic_append_one hA trivial, ?_⟩
    simp [lowerStep, WireRef.below]
  | not a iha =>
    obtain ⟨suf₁, hEq₁, hA₁, hW₁⟩ := iha acc hA
    refine ⟨suf₁ ++ [.not (lowerStep a acc).2], ?_, ?_, ?_⟩
    · simp only [lowerStep]; rw [hEq₁, List.append_assoc]
    · exact isAcyclic_append_one hA₁ hW₁
    · simp [lowerStep, WireRef.below]
  | and a b iha ihb =>
    obtain ⟨suf₁, hEq₁, hA₁, hW₁⟩ := iha acc hA
    obtain ⟨suf₂, hEq₂, hA₂, hW₂⟩ := ihb (lowerStep a acc).1 hA₁
    have hLen : (lowerStep a acc).1.length ≤ (lowerStep b (lowerStep a acc).1).1.length := by
      rw [hEq₂, List.length_append]
      exact Nat.le_add_right _ _
    refine ⟨suf₁ ++ suf₂ ++ [.and (lowerStep a acc).2 (lowerStep b (lowerStep a acc).1).2],
      ?_, ?_, ?_⟩
    · simp only [lowerStep]; rw [hEq₂, hEq₁]; simp only [List.append_assoc]
    · exact isAcyclic_append_one hA₂ ⟨wireRef_below_mono hW₁ hLen, hW₂⟩
    · simp [lowerStep, WireRef.below]
  | or a b iha ihb =>
    obtain ⟨suf₁, hEq₁, hA₁, hW₁⟩ := iha acc hA
    obtain ⟨suf₂, hEq₂, hA₂, hW₂⟩ := ihb (lowerStep a acc).1 hA₁
    have hLen : (lowerStep a acc).1.length ≤ (lowerStep b (lowerStep a acc).1).1.length := by
      rw [hEq₂, List.length_append]
      exact Nat.le_add_right _ _
    refine ⟨suf₁ ++ suf₂ ++ [.or (lowerStep a acc).2 (lowerStep b (lowerStep a acc).1).2],
      ?_, ?_, ?_⟩
    · simp only [lowerStep]; rw [hEq₂, hEq₁]; simp only [List.append_assoc]
    · exact isAcyclic_append_one hA₂ ⟨wireRef_below_mono hW₁ hLen, hW₂⟩
    · simp [lowerStep, WireRef.below]
  | xor a b iha ihb =>
    obtain ⟨suf₁, hEq₁, hA₁, hW₁⟩ := iha acc hA
    obtain ⟨suf₂, hEq₂, hA₂, hW₂⟩ := ihb (lowerStep a acc).1 hA₁
    have hLen : (lowerStep a acc).1.length ≤ (lowerStep b (lowerStep a acc).1).1.length := by
      rw [hEq₂, List.length_append]
      exact Nat.le_add_right _ _
    refine ⟨suf₁ ++ suf₂ ++ [.xor (lowerStep a acc).2 (lowerStep b (lowerStep a acc).1).2],
      ?_, ?_, ?_⟩
    · simp only [lowerStep]; rw [hEq₂, hEq₁]; simp only [List.append_assoc]
    · exact isAcyclic_append_one hA₂ ⟨wireRef_below_mono hW₁ hLen, hW₂⟩
    · simp [lowerStep, WireRef.below]
  | iff a b iha ihb =>
    obtain ⟨suf₁, hEq₁, hA₁, hW₁⟩ := iha acc hA
    obtain ⟨suf₂, hEq₂, hA₂, hW₂⟩ := ihb (lowerStep a acc).1 hA₁
    have hLen : (lowerStep a acc).1.length ≤ (lowerStep b (lowerStep a acc).1).1.length := by
      rw [hEq₂, List.length_append]
      exact Nat.le_add_right _ _
    refine ⟨suf₁ ++ suf₂ ++ [.iff (lowerStep a acc).2 (lowerStep b (lowerStep a acc).1).2],
      ?_, ?_, ?_⟩
    · simp only [lowerStep]; rw [hEq₂, hEq₁]; simp only [List.append_assoc]
    · exact isAcyclic_append_one hA₂ ⟨wireRef_below_mono hW₁ hLen, hW₂⟩
    · simp [lowerStep, WireRef.below]
  | imp a b iha ihb =>
    obtain ⟨suf₁, hEq₁, hA₁, hW₁⟩ := iha acc hA
    obtain ⟨suf₂, hEq₂, hA₂, hW₂⟩ := ihb (lowerStep a acc).1 hA₁
    have hLen : (lowerStep a acc).1.length ≤ (lowerStep b (lowerStep a acc).1).1.length := by
      rw [hEq₂, List.length_append]
      exact Nat.le_add_right _ _
    refine ⟨suf₁ ++ suf₂ ++ [.imp (lowerStep a acc).2 (lowerStep b (lowerStep a acc).1).2],
      ?_, ?_, ?_⟩
    · simp only [lowerStep]; rw [hEq₂, hEq₁]; simp only [List.append_assoc]
    · exact isAcyclic_append_one hA₂ ⟨wireRef_below_mono hW₁ hLen, hW₂⟩
    · simp [lowerStep, WireRef.below]

private theorem isAcyclic_nil {nPub : Nat} : IsAcyclic ([] : List (GateOp nPub)) := by
  intro k hk
  simp at hk

/-- Deterministic definitional lowering from `BoolExpr` to a certified acyclic `DefCircuit`. -/
def lowerExpr {nPub : Nat} (e : BoolExpr nPub) : DefCircuit nPub :=
  let res := lowerStep e []
  have h := lowerStep_wf e [] isAcyclic_nil
  {
    gates     := res.1
    root      := res.2
    acyclic   := h.choose_spec.2.1
    rootValid := h.choose_spec.2.2
  }

private theorem evalGateFuel_prefix {nPub : Nat} (gs₁ gs₂ : List (GateOp nPub))
    (hA : IsAcyclic gs₁) (u : Fin nPub → Bool)
    (hPre : ∃ suf, gs₂ = gs₁ ++ suf) :
    ∀ r fuel₁ fuel₂ k,
      k < gs₁.length → k < r → r ≤ fuel₁ → r ≤ fuel₂ →
      evalGateFuel gs₁ u fuel₁ k = evalGateFuel gs₂ u fuel₂ k := by
  obtain ⟨suf, rfl⟩ := hPre
  intro r
  induction r with
  | zero =>
    intro _ _ _ _ hLt
    omega
  | succ r ih =>
    intro fuel₁ fuel₂ k hk hLt h1 h2
    cases fuel₁ with
    | zero => omega
    | succ f₁ =>
      cases fuel₂ with
      | zero => omega
      | succ f₂ =>
        have hk₂ : k < (gs₁ ++ suf).length := by
          rw [List.length_append]
          omega
        simp only [evalGateFuel, List.getElem?_eq_getElem hk, List.getElem?_eq_getElem hk₂,
          List.getElem_append_left hk]
        apply evalGateFn_congr u _ _ k (gs₁[k]) (hA k hk)
        intro j hj
        exact ih f₁ f₂ j (Nat.lt_trans hj hk) (by omega) (by omega) (by omega)

private theorem eval_append_gate_tail {nPub : Nat} (gs : List (GateOp nPub))
    (g : GateOp nPub) (u : Fin nPub → Bool) :
    wireValFn u (evalGateFuel (gs ++ [g]) u (gs ++ [g]).length) (.aux gs.length) =
      evalGateFn u (evalGateFuel (gs ++ [g]) u gs.length) g := by
  simp only [wireValFn, List.length_append, List.length_singleton, evalGateFuel]
  rw [List.getElem?_append_right (Nat.le_refl _), Nat.sub_self]
  rfl

private theorem eval_lowerStep {nPub : Nat} (e : BoolExpr nPub) (acc : List (GateOp nPub))
    (hA : IsAcyclic acc) (u : Fin nPub → Bool) :
    wireValFn u (evalGateFuel (lowerStep e acc).1 u (lowerStep e acc).1.length)
      (lowerStep e acc).2 = evalExpr u e := by
  induction e generalizing acc with
  | const b =>
    simp [lowerStep, evalExpr, wireValFn, evalGateFuel, evalGateFn]
  | pubVar i =>
    simp [lowerStep, evalExpr, wireValFn, evalGateFuel, evalGateFn]
  | not a iha =>
    obtain ⟨_, _, hA₁, hW₁⟩ := lowerStep_wf a acc hA
    have hStep := iha acc hA
    have hPreFuel :
        wireValFn u (evalGateFuel ((lowerStep a acc).1 ++ [.not (lowerStep a acc).2]) u
          (lowerStep a acc).1.length) (lowerStep a acc).2 = evalExpr u a := by
      cases hW : (lowerStep a acc).2 with
      | pub _ => simpa [wireValFn, hW] using hStep
      | aux j =>
        have hj : j < (lowerStep a acc).1.length := by rw [hW] at hW₁; exact hW₁
        have hSub := evalGateFuel_prefix (lowerStep a acc).1
          ((lowerStep a acc).1 ++ [.not (lowerStep a acc).2]) hA₁ u
          ⟨[.not (lowerStep a acc).2], rfl⟩
          (lowerStep a acc).1.length (lowerStep a acc).1.length
          (lowerStep a acc).1.length j hj hj (Nat.le_refl _) (Nat.le_refl _)
        rw [hW] at hStep hSub
        simp only [wireValFn] at hStep ⊢
        rw [← hStep]
        exact hSub.symm
    simp only [lowerStep, evalExpr]
    rw [eval_append_gate_tail]
    simp only [evalGateFn, hPreFuel]
  | and a b iha ihb | or a b iha ihb | xor a b iha ihb | iff a b iha ihb | imp a b iha ihb =>
    all_goals
      obtain ⟨_, _, hA₁, hW₁⟩ := lowerStep_wf a acc hA
      obtain ⟨suf₂, hEq₂, hA₂, hW₂⟩ := lowerStep_wf b (lowerStep a acc).1 hA₁
      have hStepA := iha acc hA
      have hStepB := ihb (lowerStep a acc).1 hA₁
      have hW₁Pre : ∀ g : GateOp nPub,
          wireValFn u (evalGateFuel ((lowerStep b (lowerStep a acc).1).1 ++ [g]) u
            (lowerStep b (lowerStep a acc).1).1.length) (lowerStep a acc).2 = evalExpr u a := by
        intro g
        cases hW : (lowerStep a acc).2 with
        | pub _ => simpa [wireValFn, hW] using hStepA
        | aux j =>
          rw [hW] at hW₁ hStepA
          simp only [wireValFn] at hStepA ⊢
          rw [← hStepA]
          have hLen : (lowerStep a acc).1.length ≤ (lowerStep b (lowerStep a acc).1).1.length := by
            rw [hEq₂, List.length_append]
            exact Nat.le_add_right _ _
          exact (evalGateFuel_prefix (lowerStep a acc).1
            ((lowerStep b (lowerStep a acc).1).1 ++ [g]) hA₁ u
            ⟨suf₂ ++ [g], by rw [hEq₂, List.append_assoc]⟩
            (lowerStep a acc).1.length (lowerStep a acc).1.length
            (lowerStep b (lowerStep a acc).1).1.length j hW₁ hW₁ (Nat.le_refl _) hLen).symm
      have hW₂Pre : ∀ g : GateOp nPub,
          wireValFn u (evalGateFuel ((lowerStep b (lowerStep a acc).1).1 ++ [g]) u
            (lowerStep b (lowerStep a acc).1).1.length) (lowerStep b (lowerStep a acc).1).2 =
            evalExpr u b := by
        intro g
        cases hW : (lowerStep b (lowerStep a acc).1).2 with
        | pub _ => simpa [wireValFn, hW] using hStepB
        | aux j =>
          rw [hW] at hW₂ hStepB
          simp only [wireValFn] at hStepB ⊢
          rw [← hStepB]
          exact (evalGateFuel_prefix (lowerStep b (lowerStep a acc).1).1
            ((lowerStep b (lowerStep a acc).1).1 ++ [g]) hA₂ u ⟨[g], rfl⟩
            (lowerStep b (lowerStep a acc).1).1.length
            (lowerStep b (lowerStep a acc).1).1.length
            (lowerStep b (lowerStep a acc).1).1.length j hW₂ hW₂
            (Nat.le_refl _) (Nat.le_refl _)).symm
      simp only [lowerStep, evalExpr]
      rw [eval_append_gate_tail]
      simp only [evalGateFn, hW₁Pre, hW₂Pre]

private theorem wireVal_evalAux_eq_wireValFn {nPub : Nat} (c : DefCircuit nPub)
    (u : Fin nPub → Bool) (w : WireRef nPub) (hw : w.below c.gates.length) :
    wireVal u (evalAux c u) w = wireValFn u (evalGateFuel c.gates u c.gates.length) w := by
  cases w with
  | pub i => rfl
  | aux j =>
    have hj : j < c.gates.length := hw
    simp only [wireVal, wireValFn, evalAux, dif_pos hj]
    exact evalGateFuel_stable c.gates c.acyclic u (j + 1) (j + 1) c.gates.length j
      hj (Nat.lt_succ_self j) (Nat.le_refl _) hj

/-- Compiled circuit evaluation coincides with direct Boolean expression evaluation. -/
theorem evalCircuit_lowerExpr {nPub : Nat} (e : BoolExpr nPub) (u : Fin nPub → Bool) :
    evalCircuit (lowerExpr e) u = evalExpr u e := by
  have hStep := eval_lowerStep e [] isAcyclic_nil u
  unfold evalCircuit lowerExpr
  rw [wireVal_evalAux_eq_wireValFn _ u _ (lowerStep_wf e [] isAcyclic_nil).choose_spec.2.2]
  exact hStep

/--
Theorem 5 (`lowering_reflects_observables`):
1. For any deterministically lowered Boolean expression `e` and public input `u`, there exists
   a unique auxiliary extension `z` satisfying `Defs (lowerExpr e) u z`.
2. `evalExpr u e = b ↔ ∃ z, Defs (lowerExpr e) u z ∧ wireVal u z (lowerExpr e).root = b`.
3. The same existence, uniqueness, and observable reflection hold for every acyclic `DefCircuit`.
-/
theorem lowering_reflects_observables {nPub : Nat} (e : BoolExpr nPub)
    (u : Fin nPub → Bool) (b : Bool) :
    (∃ z : Fin (lowerExpr e).gates.length → Bool,
      Defs (lowerExpr e) u z ∧ ∀ z', Defs (lowerExpr e) u z' → z' = z) ∧
    (evalExpr u e = b ↔
      ∃ z : Fin (lowerExpr e).gates.length → Bool,
        Defs (lowerExpr e) u z ∧ wireVal u z (lowerExpr e).root = b) := by
  constructor
  · exact aux_extension_exists_unique (lowerExpr e) u
  · rw [← evalCircuit_lowerExpr e u]
    exact circuit_reflects_observables (lowerExpr e) u b

section TseitinCnfCorrespondence

/-- Signed CNF literal over public inputs or auxiliary wires. -/
structure CnfLit (nPub : Nat) where
  wire : WireRef nPub
  pos  : Bool
  deriving Repr, DecidableEq

/-- Evaluate a literal under `(u, z)`. -/
def evalLit {nPub nAux : Nat} (u : Fin nPub → Bool) (z : Fin nAux → Bool)
    (l : CnfLit nPub) : Bool :=
  (wireVal u z l.wire) == l.pos

/-- Evaluate a CNF clause (disjunction) and CNF formula (conjunction). -/
def evalClause {nPub nAux : Nat} (u : Fin nPub → Bool) (z : Fin nAux → Bool)
    (cl : List (CnfLit nPub)) : Bool :=
  cl.any (evalLit u z)

def evalCnf {nPub nAux : Nat} (u : Fin nPub → Bool) (z : Fin nAux → Bool)
    (cnf : List (List (CnfLit nPub))) : Bool :=
  cnf.all (evalClause u z)

/-- Tseitin CNF equivalence clauses for a single gate `g` defining auxiliary wire `k`. -/
def gateClauses {nPub : Nat} (k : Nat) (g : GateOp nPub) : List (List (CnfLit nPub)) :=
  let zPos : CnfLit nPub := ⟨.aux k, true⟩
  let zNeg : CnfLit nPub := ⟨.aux k, false⟩
  match g with
  | .const true  => [[zPos]]
  | .const false => [[zNeg]]
  | .copy a      => [[zNeg, ⟨a, true⟩], [zPos, ⟨a, false⟩]]
  | .not a       => [[zNeg, ⟨a, false⟩], [zPos, ⟨a, true⟩]]
  | .and a b     => [[zNeg, ⟨a, true⟩], [zNeg, ⟨b, true⟩], [zPos, ⟨a, false⟩, ⟨b, false⟩]]
  | .or a b      => [[zPos, ⟨a, false⟩], [zPos, ⟨b, false⟩], [zNeg, ⟨a, true⟩, ⟨b, true⟩]]
  | .xor a b     =>
      [[zNeg, ⟨a, true⟩, ⟨b, true⟩], [zNeg, ⟨a, false⟩, ⟨b, false⟩],
       [zPos, ⟨a, false⟩, ⟨b, true⟩], [zPos, ⟨a, true⟩, ⟨b, false⟩]]
  | .iff a b     =>
      [[zPos, ⟨a, true⟩, ⟨b, true⟩], [zPos, ⟨a, false⟩, ⟨b, false⟩],
       [zNeg, ⟨a, false⟩, ⟨b, true⟩], [zNeg, ⟨a, true⟩, ⟨b, false⟩]]
  | .imp a b     => [[zPos, ⟨a, true⟩], [zPos, ⟨b, false⟩], [zNeg, ⟨a, false⟩, ⟨b, true⟩]]

/-- Complete Tseitin CNF encoding of an acyclic `DefCircuit`. -/
def circuitToCnf {nPub : Nat} (c : DefCircuit nPub) : List (List (CnfLit nPub)) :=
  (List.range c.gates.length).flatMap (fun k =>
    if hk : k < c.gates.length then gateClauses k (c.gates[k]'hk) else [])

private theorem wireVal_aux_lt {nPub nAux : Nat} (u : Fin nPub → Bool)
    (z : Fin nAux → Bool) (k : Fin nAux) :
    wireVal u z (.aux k.val) = z k := by
  simp [wireVal, k.isLt]

private theorem gateClauses_iff {nPub nAux : Nat} (u : Fin nPub → Bool)
    (z : Fin nAux → Bool) (k : Fin nAux) (g : GateOp nPub) :
    evalCnf u z (gateClauses k.val g) = true ↔ z k = evalGate u z g := by
  cases g with
  | const b =>
    cases b <;> cases hk : z k <;>
      simp [gateClauses, evalCnf, evalClause, evalLit, wireVal_aux_lt, evalGate, hk]
  | copy a =>
    cases hk : z k <;> cases ha : wireVal u z a <;>
      simp [gateClauses, evalCnf, evalClause, evalLit, wireVal_aux_lt, evalGate, hk, ha]
  | not a =>
    cases hk : z k <;> cases ha : wireVal u z a <;>
      simp [gateClauses, evalCnf, evalClause, evalLit, wireVal_aux_lt, evalGate, hk, ha]
  | and a b =>
    cases hk : z k <;> cases ha : wireVal u z a <;> cases hb : wireVal u z b <;>
      simp [gateClauses, evalCnf, evalClause, evalLit, wireVal_aux_lt, evalGate, hk, ha, hb]
  | or a b =>
    cases hk : z k <;> cases ha : wireVal u z a <;> cases hb : wireVal u z b <;>
      simp [gateClauses, evalCnf, evalClause, evalLit, wireVal_aux_lt, evalGate, hk, ha, hb]
  | xor a b =>
    cases hk : z k <;> cases ha : wireVal u z a <;> cases hb : wireVal u z b <;>
      simp [gateClauses, evalCnf, evalClause, evalLit, wireVal_aux_lt, evalGate, hk, ha, hb]
  | iff a b =>
    cases hk : z k <;> cases ha : wireVal u z a <;> cases hb : wireVal u z b <;>
      simp [gateClauses, evalCnf, evalClause, evalLit, wireVal_aux_lt, evalGate, hk, ha, hb]
  | imp a b =>
    cases hk : z k <;> cases ha : wireVal u z a <;> cases hb : wireVal u z b <;>
      simp [gateClauses, evalCnf, evalClause, evalLit, wireVal_aux_lt, evalGate, hk, ha, hb]

/-- Tseitin CNF formula `circuitToCnf c` is satisfied by `(u, z)` iff `Defs c u z`. -/
theorem cnf_reflects_defs {nPub : Nat} (c : DefCircuit nPub) (u : Fin nPub → Bool)
    (z : Fin c.gates.length → Bool) :
    evalCnf u z (circuitToCnf c) = true ↔ Defs c u z := by
  unfold circuitToCnf evalCnf Defs
  simp only [List.all_eq_true, List.mem_flatMap, List.mem_range]
  constructor
  · intro hAll k
    apply (gateClauses_iff u z k (c.gates[k])).mp
    unfold evalCnf
    rw [List.all_eq_true]
    intro cl hcl
    refine hAll cl ⟨k.val, k.isLt, ?_⟩
    simp only [k.isLt, ↓reduceDIte]
    exact hcl
  · intro hDefs cl ⟨k, hk, hcl⟩
    simp only [hk, ↓reduceDIte] at hcl
    have hGate := (gateClauses_iff u z ⟨k, hk⟩ (c.gates[k])).mpr (hDefs ⟨k, hk⟩)
    unfold evalCnf at hGate
    rw [List.all_eq_true] at hGate
    exact hGate cl hcl

end TseitinCnfCorrespondence

section CircuitExamples

private def exImplies : BoolExpr 2 := .imp (.pubVar ⟨0, by decide⟩) (.pubVar ⟨1, by decide⟩)
private def exOrNot   : BoolExpr 2 := .or (.not (.pubVar ⟨0, by decide⟩)) (.pubVar ⟨1, by decide⟩)

/-- Equivalent rewrite check: `a -> b` and `!a || b` agree across all 4 public inputs. -/
theorem lowering_rewrite_equiv :
    ∀ u : Fin 2 → Bool, evalCircuit (lowerExpr exImplies) u = evalCircuit (lowerExpr exOrNot) u := by
  intro u
  rw [evalCircuit_lowerExpr, evalCircuit_lowerExpr]
  cases u ⟨0, by decide⟩ <;> cases u ⟨1, by decide⟩ <;>
    simp [exImplies, exOrNot, evalExpr]

/-- Circuit with an unused auxiliary gate: still has a unique extension matching observable eval. -/
private def unusedAuxCircuit : DefCircuit 1 where
  gates     := [.not (.pub ⟨0, by decide⟩), .copy (.pub ⟨0, by decide⟩)]
  root      := .aux 1
  acyclic   := by
    intro k hk
    match k with
    | 0 => trivial
    | 1 => trivial
  rootValid := by simp [WireRef.below]

theorem unused_aux_check :
    evalCircuit unusedAuxCircuit (fun _ => true) = true ∧
    evalCircuit unusedAuxCircuit (fun _ => false) = false := by
  decide

end CircuitExamples

end LeonardoFormal
