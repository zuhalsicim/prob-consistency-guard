> **Archived note:** Active development moved into [vericore v1.1.0](https://github.com/zuhalsicim/vericore) (`vericore-prob` and Frechet-Boole Lean 4 theorems) and [invaria v1.1.0](https://github.com/zuhalsicim/invaria) (`stats.Frechet_prob_bounds` and `invaria.adapters.pymc`).

# prob-consistency-guard

**Catch impossible probability networks that IEEE-754 `f64` silently marks as consistent.** Exact 128-bit rational arithmetic in safe Rust (`#![forbid(unsafe_code)]`), backed by 71 constructive Lean 4 theorems with zero `sorry` and zero `Classical.choice`.

```text
P(A) = 1/2 + 2e-17,  P(B) = 1/2 + 2e-17,  P(A & B) = 0

Naive IEEE-754 f64:        rounds P(A), P(B) down to 0.5  -> CONSISTENT (wrong)
prob-consistency-guard:    P(A & B) in [1/25000000000000000, 0] -> INCONSISTENT (proved)
```

<p align="center">
  <img src="assets/social-preview.png" alt="prob-consistency-guard catching a sub-ULP contradiction missed by IEEE-754 f64" width="100%">
</p>

<p>
  <a href="https://github.com/zuhalsicim/prob-consistency-guard/actions/workflows/ci.yml"><img src="https://github.com/zuhalsicim/prob-consistency-guard/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="lean-toolchain"><img src="https://img.shields.io/badge/Lean-4.36.0-1B6B73.svg" alt="Lean 4.36.0"></a>
  <a href="lean/ProbConsistencyGuard/Verification.lean"><img src="https://img.shields.io/badge/sorry-0-1B6B73.svg" alt="0 sorry"></a>
  <a href="rust/Cargo.toml"><img src="https://img.shields.io/badge/Rust-forbid(unsafe__code)-000000.svg?logo=rust" alt="Safe Rust"></a>
</p>

> **Quick Run (0 external dependencies):** `lake build` (Lean 4 proof kernel) · `cd rust && cargo test && cargo run -- --all` (128-bit exact rational engine + 2,500 random joint-distribution differential fuzzer)

When several probabilistic modules are composed together (for example, epidemiology priors, sensor perception models, and physical regime conservation laws), each module can look valid in isolation while the combined network admits no joint probability distribution. Standard pipelines often hide this failure by assuming independence between variables or by propagating bounds in IEEE-754 `f64`, where rounding errors can either trigger false contradictions or mask small impossibilities.

<p align="center">
  <img src="assets/overview.svg" alt="prob-consistency-guard architecture overview" width="100%">
</p>

`prob-consistency-guard` separates the problem into two layers:

1. A pure Lean 4 proof kernel (`lean/`) that proves soundness of Fréchet-Hoeffding bounds, complement bounds, conditional joint bounds, tight affine Law of Total Probability propagation, monotone interval tightening, and impossibility refutation over finite probability spaces.
2. A `#![forbid(unsafe_code)]` Rust propagator and CLI (`rust/`) backed by checked 128-bit exact rational arithmetic, paired with a differential fuzzer over 2,500 randomized joint distributions and a naive `f64` comparison mode.

## Repository Layout

```text
prob-consistency-guard/
├── lean/
│   ├── lean-toolchain
│   ├── lakefile.toml
│   ├── ProbConsistencyGuard.lean
│   └── ProbConsistencyGuard/
│       ├── Rational.lean        # Exact rational ordering, affine convexity, and closed intervals
│       ├── Distribution.lean    # Finite probability spaces over Fin n and event algebra laws
│       ├── Bounds.lean          # Fréchet-Hoeffding, negation, conditional, total-probability bounds
│       ├── Propagation.lean     # Modular constraint graph, fixed-point sweep, refutation theorem
│       └── Verification.lean    # #print axioms audit across all core theorems
└── rust/
    ├── Cargo.toml               # Zero external crates, #![forbid(unsafe_code)]
    ├── src/
    │   ├── rational.rs          # Checked i128 rational arithmetic and sound outward rounding
    │   ├── model.rs             # Modular graph (Prior, And, Or, Not, Conditional, TotalProbability, LinearBound)
    │   ├── propagator.rs        # Fixed-point propagator, causal conflict witness, naive f64 comparator
    │   ├── scenarios.rs         # Five built-in diagnostic and precision-drift scenarios
    │   ├── lib.rs
    │   └── main.rs              # CLI reporting text and JSON diagnostics
    └── tests/
        └── differential_fuzzer.rs
```

## Lean 4 Proof Kernel

The Lean 4 package (`lean/`) compiles against `leanprover/lean4:v4.36.0` with zero external dependencies (no Mathlib download). Finite probability spaces are modeled as non-negative integer weights on `Fin n` with positive total mass, which represents any finite rational probability distribution exactly after clearing denominators.

Key theorems proved constructively with zero `sorry` and zero `Classical.choice`:

- `Interval.valid_iff_nonempty` and `Interval.empty_no_witness`: an interval `[lo, hi]` admits a rational witness if and only if `lo <= hi`, and an empty interval (`hi < lo`) admits none.
- `Interval.inter_contains` and `Interval.inter_tightens`: interval intersection preserves every shared witness and monotonically shrinks or preserves bounds.
- `FinDist.prob_in_unit`, `FinDist.prob_not_equiv`, `FinDist.prob_inclusion_exclusion`, and `FinDist.prob_total_binary`: exact unit bounds, complement law, inclusion-exclusion, and binary partition law.
- `frechet_and_sound` and `frechet_or_sound`: for any finite probability distribution satisfying marginal intervals `P(A) in I` and `P(B) in J`, `P(A /\ B)` lies in `[max(0, I.lo + J.lo - 1), min(I.hi, J.hi)]` and `P(A \/ B)` lies in `[max(I.lo, J.lo), min(1, I.hi + J.hi)]`.
- `neg_interval_sound`, `back_and_left_sound`, and `back_or_left_sound`: forward complement and backward marginal tightening rules preserve every valid joint probability witness.
- `cond_joint_sound` and `total_prob_affine_sound`: division-free bilinear conditional propagation and exact endpoint evaluation of `c1 * p + c0 * (1 - p)`, which avoids interval dependency bloat between `P(A)` and `1 - P(A)`.
- `naive_independence_pitfall`: constructive 2-outcome witness with `P(A) = 1/2` and `P(B) = 1/2` showing both `P(A /\ B) = 0` and `P(A /\ B) = 1/2` violate the independence estimate `1/4` while both lie inside `frechetAnd [1/2, 1/2] [1/2, 1/2] = [0, 1/2]`.
- `applyConstraint_monotone`, `propagate_monotone`, and `propagate_sound`: iterative constraint sweeps only shrink intervals and preserve every satisfying model `(mu, env)`.
- `inconsistency_refutation_sound`: if iterative propagation from `[0, 1]^k` reaches an empty interval (`hi < lo`) on any node after any number of sweeps, then no finite joint distribution of any size `n` can simultaneously satisfy all constraints in the network.
- `conflicting_conjunction_unsat`: end-to-end certified refutation of a 3-node network (`P(A) in [4/5, 1]`, `P(B) in [4/5, 1]`, `P(A /\ B) in [0, 1/2]`).

Build and audit axioms:

```powershell
cd lean
lake build
```

Observed axiom audit (`ProbConsistencyGuard/Verification.lean`):

- All 22 audited theorems compile with zero warnings and zero `sorry`.
- Every theorem depends only on `{}` (no axioms), `[propext]`, or `[propext, Quot.sound]`, with zero uses of `Classical.choice`.

## Rust Propagator, CLI, and Differential Fuzzer

The Rust crate (`rust/`) uses only the standard library (`std`) and enforces `#![forbid(unsafe_code)]`. Interval endpoints are represented as reduced `i128` rationals with 256-bit cross-product comparisons. On multi-sweep cyclic contractions (`sweep >= 2`), denominators exceeding `10^12` are outward-rounded (`lo` down, `hi` up) via 256-bit division so denominators stay bounded without losing enclosure soundness.

Supported constraints:

- `Prior`: direct marginal interval `P(X) in [lo, hi]`.
- `And` and `Or`: forward Fréchet-Hoeffding bounds plus backward marginal tightening.
- `Not`: bidirectional complement bounds.
- `Conditional`: division-free forward joint bounds and backward condition bounds for `P(B | A) in [c_lo, c_hi]`.
- `TotalProbability`: tight affine forward propagation and backward partition tightening.
- `LinearBound`: exact isolation of each term in `lower <= sum c_i P(X_i) <= upper` after merging duplicate node terms.

Run tests, Clippy, and CLI diagnostics:

```powershell
cd rust
cargo test -- --nocapture
cargo clippy --all-targets -- -D warnings
cargo run -- --all
cargo run -- --json --scenario sensor-fusion-conflict
```

Observed test and diagnostic results:

- Unit tests (`src/rational.rs`): 3 passed (exact decimal/fraction parsing, wide 256-bit comparison, sound outward rounding).
- Differential fuzzer and integration suite (`tests/differential_fuzzer.rs`): 4 passed in 0.44s, including 2,500 randomized finite joint distributions (1,500 over `2^3 = 8` atoms and 1,000 over `2^4 = 16` atoms) with zero false inconsistency alarms and 100% enclosure of every true event probability.
- Clippy (`cargo clippy --all-targets -- -D warnings`): zero warnings under `clippy::pedantic`.

### Built-in CLI Scenarios

1. `clinical-triage`: consistent 5-node epidemiology, diagnostic assay, and biomarker network. Tightens `P(AssayPos)` to `[69/1250, 61/500]` (`0.0552 .. 0.1220`) in 2 sweeps without assuming independence.
2. `sensor-fusion-conflict`: inconsistent 5-node perception and safety network. Certified impossible in 1 sweep on `P(BothClear & SafeTrigger)` with empty interval `[117/200, 11/20]` (`0.585 > 0.55`) and a 6-step causal chain.
3. `physics-conservation-conflict`: inconsistent 4-node regime partition network. Linear probability conservation forces `P(Turbulent) >= 3/10`, which drives `P(HighDrag)` to the empty interval `[13/40, 3/10]` (`0.325 > 0.30`).
4. `f64-false-alarm`: satisfiable disjoint model with `P(A) = 0.1`, `P(B) = 0.2`, `P(A) + P(B) <= 0.3`. Exact rationals report `CONSISTENT`; naive `f64` reports `INCONSISTENT` because `0.3_f64 - 0.1_f64` evaluates below `0.2_f64`.
5. `f64-missed-contradiction`: inconsistent conjunction with `P(A) = P(B) = 1/2 + 2/10^17` and `P(A & B) = 0`. Exact rationals derive the empty interval `[1/25000000000000000, 0]` and report `INCONSISTENT`; naive `f64` rounds both marginals down to `0.5` and silently reports `CONSISTENT`.

## License

MIT. See [LICENSE](LICENSE).

## Related Verification & Scientific Computing Suites

- **Formal Verification (Lean 4 & Safe Rust):** [prob-consistency-guard](https://github.com/zuhalsicim/prob-consistency-guard) · [sql-rewrite-scorecard](https://github.com/zuhalsicim/sql-rewrite-scorecard) ([Interactive SQL 3VL Lab](https://zuhalsicimkaradavut.com/sql-null/)) · [clawvm-lean4-audit](https://github.com/zuhalsicim/clawvm-lean4-audit) · [when-tests-pass](https://github.com/zuhalsicim/when-tests-pass) ([Interactive WASM Mysteries](https://zuhalsicimkaradavut.com/when-tests-pass/)) · [Scientia Finita](https://scientia-finita.github.io)
- **Numerical Reliability & Physics Simulation:** [tunnel-taught](https://github.com/zuhalsicim/tunnel-taught) ([WebGPU Wind Tunnel](https://zuhalsicimkaradavut.com/tunnel-taught/)) · [sciml-precision-audit](https://github.com/zuhalsicim/sciml-precision-audit) · [mixed-precision-stencils](https://github.com/zuhalsicim/mixed-precision-stencils) ([Float32 Microscope](https://zuhalsicimkaradavut.com/float32/)) · [cooling-surrogate](https://github.com/zuhalsicim/cooling-surrogate) · [dynamics-release-gate](https://github.com/zuhalsicim/dynamics-release-gate)
- **Inverse Problems, CompBio & Scientific Imaging:** [differentiable-optics](https://github.com/zuhalsicim/differentiable-optics) · [sparse-tomography-lab](https://github.com/zuhalsicim/sparse-tomography-lab) · [inverse-uq-bench](https://github.com/zuhalsicim/inverse-uq-bench) · [geo-med-vision](https://github.com/zuhalsicim/geo-med-vision) · [esm2-precision-audit](https://github.com/zuhalsicim/esm2-precision-audit)
- **Database Security & Production Verification Gates:** [tenant-guard](https://github.com/zuhalsicim/tenant-guard) · [sim-tools-mcp](https://github.com/zuhalsicim/sim-tools-mcp) · [release-gate](https://github.com/zuhalsicim/release-gate) · [resumable-eval](https://github.com/zuhalsicim/resumable-eval) · [how-many-questions](https://github.com/zuhalsicim/how-many-questions)
