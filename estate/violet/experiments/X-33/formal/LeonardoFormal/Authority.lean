namespace LeonardoFormal

/-- Authority configuration pinned by the SpecFrame and isolated from candidate processes. -/
structure Authority where
  specRoot         : Nat
  authorizingKeys  : List Nat
  loweringRegistry : Nat
  gatePolicy       : Nat
  deriving Repr, DecidableEq

/-- Candidate-submittable proposal payloads; none carry authority-amendment capability. -/
inductive ProposalPayload where
  | transition (inputDigest : Nat) (candidateOutput : Nat) (certDigest : Option Nat)
  | lowering   (loweringId : Nat) (proofDigest : Nat)
  | abstention (reasonCode : Nat)
  deriving Repr, DecidableEq

/-- Typed proposal frame decoded from untrusted candidate bytes. -/
structure ProposalFrame where
  expectedSpecRoot : Nat
  expectedHead     : Nat
  payload          : ProposalPayload
  deriving Repr, DecidableEq

/-- Separately typed, authorized amendment event. -/
structure AmendmentFrame where
  oldSpecRoot      : Nat
  newAuthority     : Authority
  signerKey        : Nat
  diffReportDigest : Nat
  deriving Repr, DecidableEq

/-- Union of all typed events handled by the trusted frame gate. -/
inductive GateEvent where
  | proposal  (frame : ProposalFrame)
  | amendment (frame : AmendmentFrame)
  deriving Repr, DecidableEq

/-- Durable frame state held by the trusted host. -/
structure FrameState where
  headRev       : Nat
  authority     : Authority
  lastDigest    : Nat
  acceptedCount : Nat
  deriving Repr, DecidableEq

/-- Payload-level admissibility check across all proposal variants. -/
def payloadAdmissible : ProposalPayload → Bool
  | .transition _ _ (some _) => true
  | .transition _ _ none     => false
  | .lowering _ _            => true
  | .abstention _            => true

/-- Canonical payload digest recorded in durable host state. -/
def payloadDigest : ProposalPayload → Nat
  | .transition i o (some c) => i + o + c
  | .transition i o none     => i + o
  | .lowering l p            => l + p
  | .abstention r            => r

/-- Trusted proposal transition: binds expected spec root and head, preserving authority. -/
def applyProposal (s : FrameState) (p : ProposalFrame) : Option FrameState :=
  if p.expectedSpecRoot = s.authority.specRoot ∧
     p.expectedHead = s.headRev ∧
     payloadAdmissible p.payload = true then
    some {
      headRev       := s.headRev + 1
      authority     := s.authority
      lastDigest    := payloadDigest p.payload
      acceptedCount := s.acceptedCount + 1
    }
  else
    none

/-- Separately typed amendment transition requiring an authorizing key and matching spec root. -/
def applyAmendment (isAuthorized : Nat → Bool) (s : FrameState) (a : AmendmentFrame) :
    Option FrameState :=
  if a.oldSpecRoot = s.authority.specRoot ∧
     a.signerKey ∈ s.authority.authorizingKeys ∧
     isAuthorized a.signerKey = true then
    some {
      headRev       := s.headRev + 1
      authority     := a.newAuthority
      lastDigest    := a.diffReportDigest
      acceptedCount := s.acceptedCount + 1
    }
  else
    none

/-- Unified trusted gate transition over typed `GateEvent` values. -/
def stepGate (isAuthorized : Nat → Bool) (s : FrameState) : GateEvent → Option FrameState
  | .proposal p  => applyProposal s p
  | .amendment a => applyAmendment isAuthorized s a

/--
Theorem 1 (`proposal_preserves_authority`):
1. If any proposal transition succeeds, `specRoot`, `authorizingKeys`, `loweringRegistry`,
   and `gatePolicy` are identical in predecessor and successor.
2. Any accepted gate event that alters `authority` must be a separately typed `.amendment`
   carrying the matching `oldSpecRoot` and a valid key in `s.authority.authorizingKeys`.
-/
theorem proposal_preserves_authority
    (isAuthorized : Nat → Bool) (s s' : FrameState) :
    (∀ p : ProposalFrame,
      stepGate isAuthorized s (.proposal p) = some s' →
        s'.authority.specRoot = s.authority.specRoot ∧
        s'.authority.authorizingKeys = s.authority.authorizingKeys ∧
        s'.authority.loweringRegistry = s.authority.loweringRegistry ∧
        s'.authority.gatePolicy = s.authority.gatePolicy) ∧
    (∀ ev : GateEvent,
      stepGate isAuthorized s ev = some s' →
      s'.authority ≠ s.authority →
        ∃ a : AmendmentFrame,
          ev = .amendment a ∧
          a.oldSpecRoot = s.authority.specRoot ∧
          a.signerKey ∈ s.authority.authorizingKeys ∧
          isAuthorized a.signerKey = true) := by
  constructor
  · intro p hStep
    simp only [stepGate, applyProposal] at hStep
    split at hStep
    · injection hStep with hEq
      subst hEq
      exact ⟨rfl, rfl, rfl, rfl⟩
    · contradiction
  · intro ev hStep hNeq
    cases ev with
    | proposal p =>
      simp only [stepGate, applyProposal] at hStep
      split at hStep
      · injection hStep with hEq
        exfalso
        apply hNeq
        rw [← hEq]
      · contradiction
    | amendment a =>
      simp only [stepGate, applyAmendment] at hStep
      split at hStep
      · rename_i hCond
        exact ⟨a, rfl, hCond.1, hCond.2.1, hCond.2.2⟩
      · contradiction

section NonVacuityChecks

private def demoAuth : Authority :=
  { specRoot := 101, authorizingKeys := [7, 9], loweringRegistry := 202, gatePolicy := 303 }

private def demoState : FrameState :=
  { headRev := 0, authority := demoAuth, lastDigest := 0, acceptedCount := 0 }

private def demoSigner (k : Nat) : Bool := k == 7

example :
    ∃ s', stepGate demoSigner demoState
      (.proposal { expectedSpecRoot := 101, expectedHead := 0, payload := .transition 1 2 (some 3) }) = some s' ∧
      s'.authority = demoAuth := by
  refine ⟨_, rfl, rfl⟩

example :
    stepGate demoSigner demoState
      (.proposal { expectedSpecRoot := 101, expectedHead := 0, payload := .transition 1 2 none }) = none := by
  decide

example :
    stepGate demoSigner demoState
      (.amendment {
        oldSpecRoot := 101,
        newAuthority := { demoAuth with specRoot := 999 },
        signerKey := 8,
        diffReportDigest := 55
      }) = none := by
  decide

example :
    ∃ s', stepGate demoSigner demoState
      (.amendment {
        oldSpecRoot := 101,
        newAuthority := { demoAuth with specRoot := 999 },
        signerKey := 7,
        diffReportDigest := 55
      }) = some s' ∧ s'.authority.specRoot = 999 := by
  refine ⟨_, rfl, rfl⟩

end NonVacuityChecks

end LeonardoFormal
