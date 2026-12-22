# Amari 0.25.0 “Thue” Documentation and Examples Implementation Plan

> **REQUIRED SUB-SKILL:** Use the executing-plans skill to implement this plan task-by-task.

**Goal:** Publish a documentation and examples-suite showcase for the completed rewrite/inverse feature branch under the Thue codename without implying registry publication or live WASM support.

**Architecture:** Existing Rust examples and guides remain authoritative. The React suite presents verbatim source excerpts, exact Cargo commands, and recorded outputs/traces from those examples; it does not implement rewrite semantics in TypeScript.

**Tech Stack:** Rust/Cargo stable, Markdown, React 19, TypeScript, Mantine, Vitest, Vite.

---

### Task 1: Capture real example evidence

**Files:**
- Read: `amari-rewrite/Cargo.toml` and the eight selected `amari-rewrite/examples/*.rs`.
- Create: `examples-suite/src/data/rewriteExamples.ts`.
- Evidence: `/home/elliotthall/tmp/thue-examples/`.

1. Derive each example's required features from Cargo metadata, not memory.
2. Run `symbolic_predecessors`, `backward_bidirectional_search`, `residual_roundtrip`, `automata_grammar`, `preimages`, `completion_guided`, `z3_completion_synthesis`, and `hybrid_guidance` with exact `cargo +stable run -p amari-rewrite --example NAME` argv and `env -u Z3_SRC_SOURCE_DIR` for SMT/all-features commands. Save stdout/stderr and status.
3. Export typed metadata containing source path, verbatim source excerpt, exact command, required features, and recorded stdout. Use no fabricated output. Link each card to the full source on `develop`.
4. Export two bounded trace models derived from the captured symbolic-predecessor/backward-search and residual-roundtrip outputs. Every trace records its source command and the disclosure “Recorded Rust execution; the browser is not running `amari-rewrite`.”

### Task 2: Add the Thue examples page with TDD

**Files:**
- Create: `examples-suite/src/pages/Rewrite.tsx`.
- Create: `examples-suite/src/pages/Rewrite.test.tsx`.
- Modify: `examples-suite/src/main.tsx`, `components/Navigation.tsx`, `pages/Home.tsx`, and their existing tests.

1. **RED:** write tests requiring the `/rewrite` route, Thue title, eight example cards, exact commands, source links, recorded-execution disclosure, and previous/next trace controls with disabled boundaries. Add navigation/home expectations before implementation and run them to observe failure.
2. Implement a static `ExampleCard` grid using the typed data, plus an accessible trace viewer with `aria-live` step status and buttons that do no computation beyond selecting a recorded step.
3. Register `/rewrite`, add the navigation item “Thue: Inverse Rewriting,” and add a home card linking to it. Do not add an API-reference/WASM section.
4. **GREEN:** run the focused Vitest files, then the full suite, typecheck, lint, and production build.

### Task 3: Refresh release-facing documentation

**Files:**
- Modify: `README.md`, `CHANGELOG.md`, `docs/roadmap/V0_25_0_TO_V1_0_0_RELEASE_SEQUENCE.md`.
- Modify only for navigation: `amari-rewrite/README.md`, `docs/guide/amari-rewrite-inverse.md`, `docs/README.md`.
- Include the approved design/plan documents already under `docs/plans/`.

1. Use **Amari 0.25.0 — Thue** in current release-facing headings and identify Axel Thue's rewriting connection once, without historical overstatement.
2. Replace the root README's 0.24-era opening summary with the completed rewrite/inverse scope, links to the inverse guide and examples-suite `/rewrite` page, and the explicit feature-branch-complete/publication-blocked boundary.
3. Preserve existing technical authority in the crate README and inverse/discovery guides; add cross-links only. Do not rewrite historical audit results or claim publication.
4. Check all new relative links and `git diff --check`.

### Task 4: Verify, review, and hand off

1. Re-run all eight showcased examples at the final HEAD and confirm the displayed commands/output match the captured evidence.
2. Run full examples-suite `npm run test:run`, `npm run typecheck`, `npm run lint`, and `npm run build`; record counts and address only regressions caused by this change. Dependency provisioning uses `npm ci --legacy-peer-deps` for the pre-existing Mantine peer conflict, followed by an isolated `@testing-library/dom@10.4.1` install under `/home/elliotthall/tmp` with only that package linked into `node_modules`. Do not run a second repository-wide peer install: it previously changed 244 packages. Verify locked versions (Vitest 5.0.5, Vite 8.3.5, Mantine core 9.7.4/hooks 9.8.1) and zero manifest/lockfile diff.
3. Run stable fmt and cumulative whitespace checks. Regenerate the catalog only if catalog-affecting files changed (none are planned).
4. Independent `gpt-6.2-sol` review: codename consistency, documentation accuracy, output provenance, feature commands, trace controls/accessibility, no fake WASM/publication claims, and test adequacy. Zero P1/P2 required.
5. Open one PR to `develop`, confirm GitHub CI, post final evidence, and hand it to the operator for merge.

## Out of scope

Version bump, release branch/tag/publication, new Rust or TypeScript rewrite semantics, WASM bindings, live execution claims, Task 56 repetition, and aggregate 0.25.0 release gates.
