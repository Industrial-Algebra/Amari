# amari-rewrite inverse guide (0.25.0 Thue)

This guide describes the 0.25.0 Thue inverse-rewriting surface of
`amari-rewrite`. Tasks 50–56 are merged and feature-branch acceptance is
complete. The workspace version is 0.25.0 with a dated **2026-12-22 Thue
release candidate**; this document describes source-contract behavior, not a
published release.
`katakuri 0.3.0` and `borsalino-tensor 0.1.0` are resolved from crates.io;
Z3-provider registry blockers remain under the operator's release gates.

For a guided presentation of real Rust source, exact commands, and recorded
traces, see the [Thue examples suite source](../../examples-suite/src/pages/Rewrite.tsx).
The browser page does not execute `amari-rewrite` or claim WebAssembly
bindings.

Every `bash` block below runs from the Amari workspace root against this
checkout. `text` blocks are not runnable as written.

## 1. Predecessors are a relation, not a function

A rewrite rule `lhs -> rhs` is explored backward by `symbolic_predecessors`
through freshening its variables, unifying `rhs` with a target subterm, and
instantiating `lhs`. Two rules with the same right-hand side can give one
target multiple distinct predecessors, so the result is a set/vector, never a
single term:

```rust
use amari_rewrite::inverse::symbolic_predecessors;
use amari_rewrite::relation::RelationLimits;
use amari_rewrite::trs::{Rule, Term, TermSystem};

let system = TermSystem::new(vec![
    Rule::new(Term::constant("a"), Term::constant("b")).unwrap(),
    Rule::new(Term::constant("c"), Term::constant("b")).unwrap(),
]);
let predecessors =
    symbolic_predecessors(&system, &Term::constant("b"), &RelationLimits::default(), 0).unwrap();
let terms: Vec<Term> = predecessors.iter().map(|p| p.term.clone()).collect();
assert_eq!(terms, [Term::constant("a"), Term::constant("c")]);
```

`symbolic_predecessors` enumerates target positions in preorder and rules in
system order. A rule/position pair emits at most one result; non-unifying pairs
emit none. Each result carries provenance (stable rule identity, position,
freshening scope, and authority hashes), constraints, a unifying substitution,
and a resource snapshot.

## 2. Existential holes

A left-hand-side variable absent from the right-hand side is erased by the
forward rule. Backward application does not guess a ground value for it; it
introduces a scoped existential:

```rust
use amari_rewrite::inverse::symbolic_predecessors;
use amari_rewrite::relation::RelationLimits;
use amari_rewrite::trs::{Rule, Term, TermSystem};

let system = TermSystem::new(vec![Rule::new(
    Term::sym("f", [Term::var("X"), Term::var("Y")]),
    Term::sym("g", [Term::var("X")]),
).unwrap()]);
let predecessors = symbolic_predecessors(
    &system,
    &Term::sym("g", [Term::constant("a")]),
    &RelationLimits::default(),
    0,
).unwrap();
assert_eq!(predecessors.len(), 1);            // one symbolic predecessor
assert_eq!(predecessors[0].existentials.len(), 1); // one hole: Y
```

`f(a, Y)` stands for every grounding of `Y` (`f(a, a)`, `f(a, b)`, ...), and
each grounding forwards to `g(a)`. The same name-space discipline reserves
target variables and freshens rule variables, so same-named variables never
capture each other.

## 3. Residual laws and replay certificates

A forward step may erase information. `ReversibleStep::apply` emits a typed
`RewriteResidual` carrying the rule identity, position, erased bindings, and
source/target hashes. `RewriteResidual::replay` validates every field,
reconstructs privately, compares the literal source digest, and returns only on
an exact match. That digest is name-sensitive, unlike an alpha-canonical
relation digest:

```rust
use amari_rewrite::relation::RelationLimits;
use amari_rewrite::reversible::ReversibleStep;
use amari_rewrite::trs::{Rule, Term, TermSystem};
use amari_rewrite::Path;

let rule = Rule::new(
    Term::sym("f", [Term::var("X"), Term::var("Y")]),
    Term::sym("g", [Term::var("X")]),
).unwrap();
let system = TermSystem::new(vec![rule.clone()]);
let source = Term::sym("f", [Term::constant("a"), Term::constant("b")]);
let step = ReversibleStep::apply(
    &system, &source, &rule, &Path::root(), &RelationLimits::default(),
).unwrap();
assert_eq!(step.residual.erased_bindings.len(), 1);
assert_eq!(
    step.residual.replay(&system, &step.target, &RelationLimits::default()).unwrap(),
    source,
);
```

Replay is not a general inverse. After admission and within the replay
budget, a different target, a forged rule identity, or an inconsistent
binding/digest pair is a typed `RewriteError::ResidualMismatch` with no
reconstruction. Admission and resource failures retain their own typed errors.
Consistency is not authentication: a coherent residual from another source
with the same target replays that other source. Trusting the original source requires a trusted
residual or an independently trusted source digest. For search evidence,
`ReplayCertificate::issue` / `verify` binds the query, derivation, config, and
guidance mode. Certificates are issued separately from search outcomes, which
carry derivations rather than certificate references. Verification replays
the derivation. Resource observations are stored and ceiling-checked, but they
are not hash-bound or independently measured runtime telemetry.

## 4. Search outcomes and replay authority

Backward search returns `Witness`, `Exhausted`, `Partial`, `Approximate`, or
`Unsupported`. Bidirectional search returns `Witness`, `Exhausted`, `Partial`,
or `Unsupported`; it has no `Approximate` variant:

- `Witness(derivation)` — a derivation that replays through the original
  system. Pruning may discard candidates and still return a valid replayed
  witness; only a pruned miss cannot certify exhaustion.
- `Exhausted(certified)` — certified finite/exact exhaustion. The type has no
  public constructor, so callers cannot forge it. It is minted only for a
  fully enumerated finite grounding domain, an exact regular-language
  exclusion, or a closed symbolic frontier.
- `Partial(frontier)` — a budget cut with the retained frontier. It never
  proves unreachability.
- `Approximate(evidence)` — explicit beam/top-k pruning dropped a counted
  candidate. It never constructs exhaustion.
- `Unsupported(reason)` — the relation is outside the supported fragment.

`GuidedSearchOutcome` is either `Completed(outcome)` or
`StrategyFailed(failure)`. `Completed` can wrap any of the outcomes above, so a
caller that cares about authority must inspect the inner value; `Completed`
alone does not mean "proved".

```rust
use amari_rewrite::inverse::{
    BackwardExplorer, BackwardSearchOutcome, GuidanceMode, InverseSearchConfig, SearchMode,
};
use amari_rewrite::trs::{Rule, Term, TermSystem};

let system = TermSystem::new(vec![
    Rule::new(Term::constant("a"), Term::constant("b")).unwrap(),
    Rule::new(Term::constant("b"), Term::constant("a")).unwrap(),
]);
let config = InverseSearchConfig::new(
    8, 1_024, 4_096, 4_096, 64, 4_096, 65_536, 100_000, 1 << 20, 1 << 20,
).unwrap();
let outcome = BackwardExplorer::new(&system, config)
    .search(&Term::constant("a"), &Term::constant("z"), SearchMode::BreadthFirst)
    .unwrap();
assert!(matches!(outcome, BackwardSearchOutcome::Exhausted(_)));

let chain = TermSystem::new(vec![Rule::new(
    Term::sym("add", [Term::var("X"), Term::constant("zero")]),
    Term::var("X"),
).unwrap()]);
let shallow = InverseSearchConfig::new(
    1, 1_024, 4_096, 4_096, 64, 4_096, 65_536, 100_000, 1 << 20, 1 << 20,
).unwrap();
let cut = BackwardExplorer::new(&chain, shallow)
    .search(&Term::constant("a"), &Term::constant("z"), SearchMode::BreadthFirst)
    .unwrap();
assert!(matches!(cut, BackwardSearchOutcome::Partial(_)));
```

Bidirectional search keeps separate forward and backward steps and a unifier at
the meeting point. Its full path must replay: forward from the source, then the
backward chain applied forward from the meeting term to the goal.

## 5. Automata, grammar, and the closure matrix

`language` validates a ranked alphabet once, then builds an epsilon-free
nondeterministic bottom-up tree automaton. Storage is canonical, so equality and
ordering do not depend on caller input order. `RegularTreeGrammar` converts
both ways and renders a stable `amari-tree-grammar/v1` text form.

Preimage exactness is a function of the TRS class and operation, from
`language/classify.rs` and ADR 0001:

| TRS class | One step | Reflexive `≤ n` | Saturation |
| --- | --- | --- | --- |
| `Ground` | exact | exact | exact |
| `LinearVariableDisjoint` (left-linear/right-ground) | exact | exact | exact |
| `LeftLinearShared` | exact | exact | approximation only |
| `NonLeftLinear` | approximation only | approximation only | approximation only |

Horizon `0` is the identity for every class. "Exact" means an approved
construction yields a canonical result language with `CertificateAuthority::
Exact`. "Approximation only" means the only approved object is the witnessed
lower bound, issued with `Partial` authority and an absent upper bound. A
one-step construction is exact under the application relation; a finite horizon
is a union of iterations; saturation is exact only for the
left-linear/right-ground classes (`Ground` and `LinearVariableDisjoint`).

## 6. Three-valued membership

`classify_and_query` returns one of three verdicts:

- `Proven(automaton)` — membership is established by an actual witness.
- `Excluded` — the term is definitively outside the concrete preimage. This
  requires either a complete construction for the cell or domain-local
  exclusion: enumeration and direct replay both completed for the queried
  term, so the finite domain checked is sufficient for that answer.
- `Unknown` — everything else: truncated enumeration, insufficient
  domain-local evidence, or no complete construction and no completed direct
  check.

A truncated lower bound never excludes. A construction-limit error is a typed
error; a witnessed lower bound with `upper() == None` is an honest
under-approximation. Approximate saturation replay is capped and never
returns `Excluded`; exact saturation can exclude.

```rust
use amari_rewrite::language::{classify_and_query, MembershipVerdict, PreimageOperation};
```

The runnable `preimages` example contains a complete end-to-end fixture.

## 7. Completion and synthesis evidence

Bounded Knuth–Bendix completion (`completion` feature) returns `Complete` only
after every rule strictly decreases under the supplied LPO precedence, the final
system is left-linear, and local confluence certifies every critical pair. A
bounded stop is `Partial` with the intermediate system and a typed reason; a
fatal precondition failure is `Failed`; limit exhaustion is a typed error, not
a partial success.

Completion-assisted inverse search proposes candidates from the completed
system, but the **original** directed system certifies every witness. A
completed-only candidate is a typed `CandidateRejection::NotAnOriginalPredecessor`,
not a witness. Candidate rejection requires exhausted original replay. A cut
with no verified witness is `Inconclusive`; a replayed witness remains
`VerifiedWitness` even if another candidate was cut or left undecided.

Inverse synthesis promotes a candidate only when every positive example
replays forward, no negative example is reproduced, and residual evidence round
trips. An erasing rule yields a residual schema, never an unchecked reverse
rule.

## 8. Neural, geometric, holographic, and hybrid guidance

All four guidance surfaces consume engine-built candidates and return an
ordering. They never create a transition, prune outside an explicit mode, or
certify completion:

- **Neural** (`neural`): a frozen 64-lane feature schema and a bounded MLP
  ranker. Scores are a function of `(schema, weights, candidate)`; the ranking
  is sorted by `(score, content key)`, so request permutation cannot change it.
- **Geometric** (`network`): an eight-blade descriptor and a graph over
  engine-validated transitions. Node identity is the canonical state digest,
  never embedding equality. An edge records a transition the engine already
  derived.
- **Holographic recall** (`holographic-guidance`): replay-validated traces
  encoded into holographic vectors and ranked by similarity. A `RecallTrace`
  can only be minted by replaying a certificate against the original system.
- **Hybrid** (`neural` and/or `holographic-guidance`): normalizes each lane's
  own preference direction into one lower-is-better fraction before combining
  finite weights. `HybridStrategy::new` starts symbolic-only; attach backends
  explicitly. A missing or failed lane is typed evidence, never a silent zero.

Complete mode changes ordering only; a fully exhausted closure keeps the same
explored set and evidence hash. Explicit pruning belongs to
`GuidanceMode::HeuristicPruning` and reports its dropped count. A pruned miss
yields `Approximate`; a witness that still replays remains a valid `Witness`.

## 9. Solver initialization and evidence (`smt`)

`smt` is non-default and links the vendored `amari-z3`/`amari-z3-sys` provider.
There is one native provider; Cargo rejects a second provider during
dependency resolution through `links = "z3"`. The typed native accessor comes
from the same `amari-z3-sys` provider. There is no host-library fallback or
external solver process on this route. Building it requires CMake and a C++20
toolchain.

Call `Z3RewriteSolver::initialize()` before solving. The first call pins the
frozen profile; later calls recheck it and never reset drift. Exclusive
process-global ownership is a caller obligation: later code must not mutate a
Z3 global. The drift check audits the frozen profile and returns a typed
rejection for a changed value. Cold/warm build
and archive costs are environment-specific evidence, not guarantees. Explicit
`z3-src` overrides are honored when set deliberately; offline Cargo resolution
is not implied.

Evidence is three-valued:

- `unsat` of `axioms AND lhs != rhs` — `Proved`, the only proof.
- `sat` — `Refuted(RefutationSummary)`, sanitized separating evidence rather
  than a raw solver model; never a proof.
- `unknown` — `Unknown(reason)`, never a proof, rejection, or promotion.

Solver evidence attached to completion and synthesis is supporting evidence,
not authority: theory equality never replaces original-system directed replay
and never promotes a synthesis candidate.

## 10. Security and resource boundaries

- Validation and metering are operation-specific, not universal
  pre-allocation guarantees. Checked constructors may allocate collections
  while validating; `Term::sym` only collects arguments without validation.
  Some admission points must measure a caller-built term before rejecting its
  shape.
- Term nodes/depth, constraints, groundings, operations, states, transitions,
  frontier bytes, and trace bytes produce typed errors or typed search cuts at
  their documented check points. Consult each entry point for the work it
  preflights; rejection does not universally precede traversal or allocation.
- Discovery commands and probes are metadata/planning surfaces, not proofs.
  Bounded probe DTOs may echo request-derived terms, rules, reconstructed
  terms, or erased bindings. They do not expose raw solver models or host
  diagnostics; do not log probe output as counts-only or privacy-sanitized.
- `smt` has no discovery probe in 0.25; solver capability remains
  metadata-only and discovery must not claim runtime Z3 execution.

## Running the examples and doctests

```bash
cargo run -p amari-rewrite --no-default-features --example symbolic_predecessors
cargo run -p amari-rewrite --no-default-features --example residual_roundtrip
cargo run -p amari-rewrite --no-default-features --example backward_bidirectional_search
cargo run -p amari-rewrite --no-default-features --example automata_grammar
cargo run -p amari-rewrite --no-default-features --example preimages
cargo run -p amari-rewrite --features macros --example rewrite_macros
cargo run -p amari-rewrite --features completion --example completion_guided
cargo run -p amari-rewrite --features neural --example neural_guidance
cargo run -p amari-rewrite --features smt --example z3_rewrite
cargo run -p amari-rewrite --features smt,completion --example z3_completion_synthesis
cargo run -p amari-rewrite --features network,holographic-guidance --example hybrid_guidance
```

```bash
cargo test -p amari-rewrite --doc
cargo test -p amari-rewrite --no-default-features --doc
cargo test -p amari-rewrite --features smt --doc
```

## Follow-up gates

Task 55 audits publication, packaging, and CI matrices. Task 56 runs the full
feature-branch acceptance matrix and owns the still-stale Rust 1.85 and
`catalog/generated.json` references. Neither is claimed complete by this guide.
