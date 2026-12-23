# amari-rewrite — Thue (0.25.0)

Foundational abstract and term rewriting systems for the Amari library, with a
0.25 inverse-rewriting research surface that is explicit about what each result
authorizes. The release codename honors Axel Thue and the Thue-system
foundations of rewriting.

`amari-rewrite` is a toolkit for building and exploring rewrite systems over
Amari-owned or user-owned data structures. The stable symbolic core is the
default surface; every solver, learned, geometric, and holographic surface is
opt-in behind a non-default feature, and none of them ever creates a rewrite
transition. In 0.25 the symbolic engine remains the only transition generator.

> Release status: Tasks 50–56 are merged and feature-branch acceptance is
> complete. The workspace version is 0.25.0 with a dated **2026-12-22 Thue
> release candidate**; passing source checks is not proof of package
> publication. The Amari Z3 providers remain external registry blockers under
> the operator's release gates.
> `katakuri 0.3.0` and `borsalino-tensor 0.1.0` are resolved from crates.io.

## Minimum supported Rust version

MSRV is **Rust 1.89** (the workspace `rust-version`). The default build is
`no_std`-clean apart from `alloc`; `std` is a default feature but can be turned
off. Examples and integration tests use `std` and are separate crates.

## Stable core (default features)

- `rewritable`: path/subterm traversal for user-owned data
- `ars`: abstract rewrite systems over arbitrary rewritable values
- `trs`: first-order terms, variables, substitutions, matching, and checked
  rewrite rules
- `inverse`: bounded relational predecessor search, symbolic predecessors with
  existential holes, typed backward/bidirectional outcomes, and replay
  certificates
- `relation`: constrained backward clauses, logic-variable namespaces,
  relation limits/resources, and canonical digests
- `reversible`: typed residuals for exact backward replay
- `language`: validated ranked alphabets, bottom-up tree automata, regular tree
  grammars, the ADR 0001 preimage taxonomy, exact/bounded/approximate
  constructions, and three-valued membership
- `analysis`: critical pairs, bounded joinability/local confluence, and LPO
  termination proofs
- `synthesis`: anti-unification, rule inference, specialization, and inverse
  synthesis candidates

## Features

| Feature | Default | What it adds | Optional dependencies | Build cost |
| --- | --- | --- | --- | --- |
| `std` | yes | Standard-library integration | none | none |
| `serialize` | no | Serde for stable DTOs and evidence types | `serde` (no-std, alloc) | small |
| `completion` | no | Bounded Knuth–Bendix completion and completion-assisted inverse search | none | compile-time only |
| `macros` | no | `term!`, `rule!`, `relation!`, `derive(Rewritable)` | `amari-rewrite-macros` | small proc-macro build |
| `neural` | no | Frozen feature schema, MLP candidate ranker, neural guidance | `katakuri` (registry `0.3.0`), `borsalino-tensor` (registry `0.1.0`) | moderate; registry CPU backend |
| `network` | no | Geometric guidance over engine-validated transitions | `amari-network`, `amari-core`; implies `neural` | moderate |
| `holographic-guidance` | no | Replay-validated holographic trace recall | `amari-holographic` | moderate |
| `smt` | no | Vendored-Z3 equivalence, residual, completion, and synthesis evidence | `amari-z3`, `amari-z3-sys` (vendored) | large cold build: CMake + C++20 toolchain |

`network` implies `neural`; there is no separate `hybrid` feature. The hybrid
combination surface compiles whenever at least one of `neural` or
`holographic-guidance` is enabled, and each missing lane is reported as typed
`Missing` evidence rather than a silent zero.

The CPU neural backend is **Katakuri + borsalino-tensor**, resolved from
crates.io as `katakuri 0.3.0` and `borsalino-tensor 0.1.0`. The direct
`katakuri` dependency includes the required optimizer API. Full package
verification now reaches the internal `amari-rewrite-macros` publish-order
dependency rather than an external neural Git dependency.

### Native Z3 provider

`smt` links one provider: the vendored `amari-z3`/`amari-z3-sys` pair built
against the vendored `z3-src` sources. Cargo rejects a second native Z3
provider during dependency resolution (`links = "z3"`), so high-level and
low-level types share one library. The typed native accessor is provided by
the same `amari-z3-sys` package. There is no runtime `PATH` lookup, external
solver process, or host-library fallback on rewrite's selected vendored route.

Call `Z3RewriteSolver::initialize()` before solving. The first call pins the
frozen profile; later calls recheck it and never reset drift. Exclusive
process-global ownership is a caller obligation: after initialization, other
code must not mutate Z3 globals. The drift check audits the frozen profile and
returns a typed rejection for a changed value.

Cold/warm Z3 build and archive timings depend on the machine, CPU count, CMake
generator, and C++ toolchain; they are environment-specific evidence, not a
guarantee. Explicit `z3-src` overrides (for example a system source directory)
are honored when set deliberately; offline Cargo resolution is not implied.

## Examples and exact commands

The [Thue examples suite source](../examples-suite/src/pages/Rewrite.tsx) presents
selected examples with source, exact commands, recorded outputs, and
step-through traces. It is a presentation layer for real Rust execution, not a
TypeScript rewrite engine or a claim of live WebAssembly bindings.

The default/no-default symbolic examples need no optional backend. Every
feature-gated example has a matching `[[example]] required-features` entry, so
a plain `cargo check --examples` never turns an optional backend on.

| Example | Command | Exercises |
| --- | --- | --- |
| `symbolic_simplification` | `cargo run -p amari-rewrite --example symbolic_simplification` | user-owned `Rewritable` enum |
| `peano_trs` | `cargo run -p amari-rewrite --example peano_trs` | checked TRS normalization |
| `inverse_search` | `cargo run -p amari-rewrite --example inverse_search` | legacy bounded predecessor iterator |
| `infer_rule_from_examples` | `cargo run -p amari-rewrite --example infer_rule_from_examples` | anti-unification rule inference |
| `rewrite_macros` | `cargo run -p amari-rewrite --features macros --example rewrite_macros` | `term!`, `rule!`, `relation!`, `derive(Rewritable)` |
| `symbolic_predecessors` | `cargo run -p amari-rewrite --no-default-features --example symbolic_predecessors` | relational predecessors and existential holes |
| `residual_roundtrip` | `cargo run -p amari-rewrite --no-default-features --example residual_roundtrip` | residual replay consistency, not authentication |
| `backward_bidirectional_search` | `cargo run -p amari-rewrite --no-default-features --example backward_bidirectional_search` | witness, certified exhaustion, partial cut |
| `automata_grammar` | `cargo run -p amari-rewrite --no-default-features --example automata_grammar` | tree automata and grammar extraction |
| `preimages` | `cargo run -p amari-rewrite --no-default-features --example preimages` | exact preimage, saturation, lower bound, three-valued membership |
| `completion_guided` | `cargo run -p amari-rewrite --features completion --example completion_guided` | bounded completion and original-system replay |
| `neural_guidance` | `cargo run -p amari-rewrite --features neural --example neural_guidance` | candidate ranking and ordering-only authority |
| `z3_rewrite` | `cargo run -p amari-rewrite --features smt --example z3_rewrite` | equivalence, refutation, residual constraints, explicit unknown handling |
| `z3_completion_synthesis` | `cargo run -p amari-rewrite --features smt,completion --example z3_completion_synthesis` | preservation and synthesis evidence, never authority |
| `hybrid_guidance` | `cargo run -p amari-rewrite --features network,holographic-guidance --example hybrid_guidance` | symbolic + neural + geometric + recall lanes |

The `smt` examples build vendored Z3. They need CMake and a C++20 toolchain.

## Authority vocabulary

Outcomes are values, and each value names exactly what it establishes.

- **Witness** — a derivation that replays through the original directed
  system. It proves reachability, never unreachability.
- **Exhausted** — certified finite/exact exhaustion. It is constructible only
  with a finite grounding domain, an exact regular-language exclusion, or a
  closed symbolic search frontier. A budget cut can never produce it.
- **Partial** — a depth, node, transition, byte, or operation ceiling cut the
  search. It retains a valid frontier and proves nothing negative.
- **Approximate** — explicit beam/top-k pruning dropped a counted candidate.
  It can never construct exhaustion or unreachability.
- **Unsupported** — the requested relation is outside the supported fragment;
  the typed reason is carried rather than silently returning empty.

`BackwardSearchOutcome` has all five variants above. `BidirectionalSearchOutcome`
has `Witness`, `Exhausted`, `Partial`, and `Unsupported`, but no `Approximate`
variant. Pruning can discard candidates and still return a valid replayed
`Witness`; only a pruned miss loses the ability to certify exhaustion.

Preimage certificates carry `CertificateAuthority::Exact` or `Partial`. The
`Partial` variant binds a sound witnessed lower bound and its boundary detail;
the upper bound is absent (`upper() == None`). `PreimageCertificate::is_complete()`
only reports that a result language was bound, so it is **not** an authority
test: a `Partial` lower bound can bind a result too. Use
`certificate().authority()` instead.

Solver evidence is three-valued: `Proved` (`unsat` of the disequality) is the
only supporting proof; `Refuted(RefutationSummary)` is sanitized separating
evidence rather than a raw solver model; and `Unknown(reason)` is never a
proof, never a rejection, and never a promotion.

## Closure matrix

Preimage exactness follows `language/classify.rs` and ADR 0001. "Exact" means
the construction is approved for that class and operation; "approximation"
means only the witnessed lower bound is issued, with `Partial` authority.

| TRS class | One step | Reflexive `≤ n` | Saturation |
| --- | --- | --- | --- |
| `Ground` | exact | exact | exact (`GttSaturation`) |
| `LinearVariableDisjoint` (left-linear/right-ground) | exact | exact | exact (`GttSaturation`) |
| `LeftLinearShared` | exact | exact | approximation only |
| `NonLeftLinear` | approximation only | approximation only | approximation only |

Horizon `0` is the identity for every class and always exact. A one-step
preimage uses the application relation. A finite horizon is a union of
iterations. Saturation is exact only for the left-linear/right-ground classes (`Ground` and `LinearVariableDisjoint`);
its approximation replay is capped, so approximate `Saturation` never returns
`Excluded`; exact saturation can exclude.

## Security and admission boundaries

- Validation and metering are operation-specific, not universal
  pre-allocation guarantees. Checked constructors may allocate collections
  while validating; `Term::sym` only collects arguments without validation.
  Some admission points must measure a caller-built term before rejecting its
  shape.
- Term, depth, node, constraint, operation, state, transition, frontier-byte,
  and trace-byte bounds produce typed errors or typed search cuts at the
  documented check points. Consult each entry point for the work it preflights;
  rejection does not universally precede traversal or allocation.
- Discovery probes are metadata and bounded planning evidence. They are not a
  proof, not a package-publication signal, and they never expose raw solver
  models or host details. The `smt` feature has no discovery probe in 0.25;
  solver capability remains metadata-only.
- Neural, geometric, holographic, and hybrid surfaces are advisory. They order
  engine-built candidates, never synthesize one, and never certify
  completeness. Node identity is the canonical state digest, never an
  embedding value.
- Residual replay validates every field, reconstructs privately, and compares
  the literal source digest. That digest is name-sensitive and distinct from
  an alpha-canonical relation digest. Any mismatch is a typed error with no
  reconstruction.
- Theory equality from a solver never replaces original-system directed replay
  and never promotes a synthesis candidate on its own.

See [`docs/guide/amari-rewrite-inverse.md`](../docs/guide/amari-rewrite-inverse.md)
for the full narrative and [`docs/guide/amari-discovery.md`](../docs/guide/amari-discovery.md)
for discovery/probe usage.

## Quick start: TRS simplification

```rust
use amari_rewrite::{trs::{Rule, Term, TermSystem}, RewriteResult};

fn main() -> RewriteResult<()> {
    let system = TermSystem::new(vec![
        Rule::new(
            Term::sym("add", [Term::constant("0"), Term::var("X")]),
            Term::var("X"),
        )?,
    ]);

    let term = Term::sym("add", [Term::constant("0"), Term::constant("a")]);
    assert_eq!(system.normalize_with_limit(&term, 4)?, Term::constant("a"));
    Ok(())
}
```
