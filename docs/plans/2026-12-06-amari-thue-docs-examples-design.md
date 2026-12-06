# Amari 0.25.0 “Thue” documentation and examples design

**Status:** approved by the operator on 2026-12-06  
**Base:** Task 56 merge `c49629cc`  
**Branch:** `feature/rewrite-0.25-docs-examples`

## Purpose

Present the completed rewrite/inverse feature branch under the release codename
**Thue**, honoring Axel Thue and the Thue-system foundations of rewriting. Make
the new functionality discoverable from the repository README, existing
technical guides, and the examples suite without implying that publication has
occurred or that rewrite currently executes in WebAssembly.

## Release identity and documentation

- Use **Amari 0.25.0 — Thue** in the root README, current changelog heading,
  roadmap, and release-facing documentation.
- Refresh the README's 0.24-era opening summary to describe the completed
  rewrite/inverse feature set and link to the crate guide and examples suite.
- Retain the explicit boundary: feature-branch acceptance is complete;
  Katakuri, Borsalino, and provider registry blockers still prevent a shipped
  0.25.0 claim.
- Keep `amari-rewrite/README.md`, `docs/guide/amari-rewrite-inverse.md`, and
  `docs/guide/amari-discovery.md` as the technical authorities. Add navigation
  and cross-links instead of duplicating their detailed contracts.
- Do not rewrite historical evidence or claim that audit/acceptance evidence is
  registry publication evidence.

## Examples suite

Add `/rewrite`, titled **Thue: Inverse Rewriting**, with navigation and home
links. The page presents eight curated, real Rust examples:

1. `symbolic_predecessors`;
2. `backward_bidirectional_search`;
3. `residual_roundtrip`;
4. `automata_grammar`;
5. `preimages`;
6. `completion_guided`;
7. `z3_completion_synthesis`;
8. `hybrid_guidance`.

Each card contains actual Rust source, its exact Cargo command and feature
requirements, and recorded output from that command. Link to the crate README
for the complete example/feature matrix rather than listing every example as a
separate card.

Provide step-through viewers for an inverse-search trace and a residual replay
certificate. Trace data comes from recorded Rust execution and identifies the
source example and command. Every such view carries the disclosure:
**“Recorded Rust execution; the browser is not running `amari-rewrite`.”**

No TypeScript rewrite engine, mocked WASM API, or new `amari-wasm` binding is
introduced. The examples suite remains a presentation layer for real Rust
examples.

## Validation

- Run every showcased Rust example under its documented features and capture
  the output used by the suite.
- Add React tests for navigation, example metadata/commands, trace stepping,
  and the recorded-execution disclosure.
- Run the examples suite's existing npm test and production build checks.
- Run formatting/whitespace checks and stable catalog regeneration only if
  documentation metadata changes require it; no catalog drift is expected.
- Independent review checks content accuracy, output provenance, navigation,
  accessibility, and the absence of live-WASM/publication overclaims.

## Out of scope

Version bumps, release branches, tags, registry publication, workflow dispatch,
new Rust features, TypeScript rewrite semantics, new WASM bindings, and the
0.27.0 WASM decomposition. Aggregate 0.25.0 release gates remain separate.
