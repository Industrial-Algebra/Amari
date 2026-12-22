# Amari Rewrite Task 56 Acceptance Implementation Plan (r2)

> **REQUIRED SUB-SKILL:** Use the executing-plans skill to implement this plan task-by-task.

**Goal:** Execute the final 0.25.0 rewrite feature-branch acceptance matrix with a small reproducible test runner and command-backed evidence.

**Architecture:** One Bash runner owns only the 19 package-selected rewrite test invocations. Existing Cargo, discovery, packaging, and version tools remain authoritative; Task 56 adds no protocol parser, workflow redesign, or release automation. Implementation changes are permitted only for a reproduced regression with RED→GREEN evidence.

**Tech Stack:** Bash, Cargo stable 1.100.1, Rust MSRV 1.89.0, existing Rust test suites and repository verifiers.

---

## Scope corrections from the July contract

- Use Rust **1.89.0**, not stale 1.85.0, for MSRV checks.
- Use version **0.24.1**, not 0.24.0, for feature-branch version synchronization.
- Verify the split catalog (`catalog/crates/*.json`, `index.rs`, and `manifest.json`), not removed `catalog/generated.json`.
- Do not run `amari-gpu` runtime tests or `run_all_tests.sh`. The workspace test command excludes `amari-gpu` explicitly and records that exclusion.
- Task 55 established that registry publication is blocked. Package/archive stages are required evidence, not release acceptance; no publication or workflow changes occur here.
- Every command that enables vendored Z3, including MSRV, Clippy, rustdoc, tests, packaging, and timing runs, uses `env -u Z3_SRC_SOURCE_DIR`. An empty override is not equivalent to unset.

### Task 1: Sequential rewrite feature runner

**Files:**
- Create: `scripts/verify-rewrite-features.sh`
- Create: `docs/plans/2026-12-05-amari-rewrite-task56-acceptance.md`

The script's complete feature list is:

```bash
features=(std serialize completion macros neural network holographic-guidance smt)
```

For each feature it emits `--features FEATURE` then
`--no-default-features --features FEATURE`, followed by the blank/default argv,
`--no-default-features`, and `--all-features`: exactly 19 rows. `--print-matrix`
prints those rows, including the blank line. Execution reads every row into an
argv array without `eval`, invokes `cargo +stable test -p amari-rewrite`
sequentially, and prefixes SMT/all-features with `env -u Z3_SRC_SOURCE_DIR`.
`CARGO_TARGET_DIR` defaults to `target/rewrite-features` and may be overridden.
The runner exits immediately with Cargo's status on the first failed row.

**Step 1 — independent exact fixture:** store a temporary expected file with the
19 literal argv rows, including the blank default row. `diff -u` must show no
difference for the real script. Removing `network` from a temporary script copy
must make this same comparison FAIL and produce 17 rows; record that RED result.
Do not use a predicate that succeeds merely because coverage is absent.

**Step 2 — execution controls with a JSON Cargo stub:** prepend a temporary
`cargo` stub to `PATH` that records each argument vector as a JSON array rather
than a space-joined string. Run the real script with `Z3_SRC_SOURCE_DIR`
deliberately set. Assert all 19 invocations in order, the blank default argv,
exact feature spellings and argument boundaries, and that the override is
absent only for SMT/all-features rows. Make the stub fail an early row with
status 42; assert the runner exits 42 and does not invoke later rows. Run
`bash -n` and the exact-fixture comparison as GREEN controls.

**Step 3 — execute:** run the full script once with a fresh shared target under
`/home/elliotthall/tmp`; derive counts from all 71 result lines per
configuration. Expected controls from Task 55 are default 519, no-default 507,
SMT 707×2, all-features 1,077, but drift must be reported rather than forced.

### Task 2: Feature-branch acceptance evidence

**Files:**
- Create: `docs/releases/v0.25.0-rewrite-feature-acceptance.md`
- Modify implementation/tests only if a measured regression requires it.

Run and record exact argv/status/counts for:

1. `cargo +stable fmt --all -- --check` and cumulative `git diff --check`.
2. `cargo +1.89.0 check --workspace` and
   `env -u Z3_SRC_SOURCE_DIR cargo +1.89.0 check -p amari-rewrite --all-features`.
3. Rewrite default/no-default tests, the 19-row runner, and
   `cargo +stable test -p amari-rewrite-macros`.
4. Discovery all-features and no-default-features tests; workspace quiet tests
   with `--exclude amari-gpu --no-fail-fast` and the GPU exclusion named. Broad
   discovery/workspace runs use `--no-fail-fast` so a targeted known-flake rerun
   cannot conceal skipped targets.
5. Warning-denied Clippy for rewrite, rewrite-macros, and discovery with all
   targets/features, using `env -u Z3_SRC_SOURCE_DIR`; warning-denied rustdoc
   for the same packages with `--no-deps`, also with the override unset.
6. Stable catalog regeneration after fmt. After BOTH the first and second runs,
   `git status --porcelain -- amari-discovery/catalog/` must be empty against
   the reviewed tree, including `index.rs` and generated additions/deletions.
   Record generation 46/46, integrity 11/11, and re-derived totals/content hash.
7. Version sync 0.24.1, workflow crates, publish order, binary owner, discovery
   sharding, publish-test scope, and release metadata.
8. The following existing bounded/property targets, with positive execution
   counts for every named target (zero-test success is a failure):
   - relation constraints: rewrite `--all-features --test constraints --test
     relation_contract --test relation_grounding`;
   - residual drift: `--test residual_roundtrip`;
   - inverse replay: `--test inverse_replay --test replay_consistency --test
     replay_bounds`;
   - automata/grammar: `--test tree_automaton --test
     tree_automaton_operations --test regular_tree_grammar`;
   - preimage containment: `--test preimage_one_step --test
     preimage_refinement --test saturation_preimage --test closure_oracle`;
   - worker DTOs/framing: discovery `--all-features --test protocol --test
     probe_worker_protocol --test probe_framing --test schema_contract`;
   - hard boundaries: rewrite `--all-features --test preimage_bounds --test
     replay_allocation --test unification_allocation --test hybrid_allocation`.
   All rewrite rows use `env -u Z3_SRC_SOURCE_DIR`. These are existing bounded
   and property suites used in place of a standalone fuzz campaign; no tracked
   standalone fuzz campaign or new fuzz framework is claimed.
9. All-feature elapsed time, Z3 cold/warm timings with the override unset, and
   discovery release-binary size/hash.
10. Sequential discovery lib/doc/all80 integration targets with
    `--test-threads=1` and an initial **900s timeout per target**. Use
    `--no-fail-fast` for broad lib runs. If #366 occurs, retain the failure,
    rerun the affected lib target, and explicitly complete every remaining
    target rather than treating the rerun as the whole suite. #383 is exactly
    status 124 on isolated `catalog_generation` at 900s, followed by one
    isolated 2400s rerun; retain both outcomes. Run full AI discovery with
    honest nested/top-level accounting.

### Task 3: Mandatory package/archive evidence

Use fresh output/target directories and keep file listing, archive creation,
and extracted build separate:

1. `amari-z3-sys`: manifest-path listing and archive must succeed; extract the
   new archive and run `env -u Z3_SRC_SOURCE_DIR cargo +stable check
   --features vendored` from it. Record file counts, sizes, and elapsed time.
2. `amari-z3`: manifest-path listing must succeed; archive creation is expected
   to stop at registry resolution while `amari-z3-sys` is unpublished. Do not
   treat that blocker as a pass or attempt publication.
3. Rewrite default, neural, SMT, and all-features: run all four package listings
   and all four `cargo package --no-verify` attempts with fresh directories.
   Each archive attempt is expected to stop at Katakuri manifest normalization.
   SMT commands use `env -u Z3_SRC_SOURCE_DIR`.
4. Prior Task 55 results may be cited only as historical provenance. Task 56
   re-runs every affected stage at its own HEAD; no blocker label is carried
   forward without a current command and log.

### Task 4: Review and PR-final

1. Audit the diff: runner, plan, acceptance evidence, and any measured
   regression fixes only. No publish/CI workflow changes, version bump, tag,
   release, workflow dispatch, or publication.
2. Run stable warning-denied static checks, cumulative whitespace, and catalog
   cleanliness after any final edit.
3. Independent review on `gpt-6.2-sol`: matrix execution and failure controls,
   command/evidence agreement, current MSRV/version/split-catalog corrections,
   named exclusions, property-target counts, package stages, and any regression
   fix. Zero P1/P2 required.
4. Run any missing PR-final controls at the converged HEAD, confirm GitHub CI
   green, update the PR with evidence, and hand it to the operator for merge.

## Out of scope

Actual 0.25.0 version bump/release branch, Katakuri/Borsalino/provider
publication, registry restores, tags, npm/crates.io publication, GitHub
releases, workflow dispatches, and Gates A/B. Task 56 feature-branch acceptance
is not a shipped-release claim.
