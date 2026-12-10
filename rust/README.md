# prob-consistency-guard

Safe, zero-dependency Rust engine (`#![forbid(unsafe_code)]`) for exact-rational probability interval propagation and modular probabilistic consistency verification, paired with constructive Lean 4 soundness and refutation theorems in [`zuhalsicim/prob-consistency-guard`](https://github.com/zuhalsicim/prob-consistency-guard).

## Features

- **Exact 128-bit rational interval bounds:** Eliminates IEEE-754 `f64` rounding drift that causes false inconsistency triggers or hides small probabilistic contradictions.
- **Sound outward denominator bounding:** Uses 256-bit cross-product comparisons and outward-directed rounding (`lo` down, `hi` up) on cyclic multi-sweep contractions.
- **Modular constraint algebra:** Supports `Prior`, `And` / `Or` (Frechet-Hoeffding bounds), `Not`, `Conditional`, `TotalProbability` (tight affine endpoint evaluation), and `LinearBound`.
- **Lean 4 verified rules:** Every propagation and refutation rule is proved constructively in Lean 4.36.0 (`0 sorry`, `0 Classical.choice`).

## CLI & Library Quick Start

```bash
cargo test
cargo run -- --all
cargo run -- --json --scenario sensor-fusion-conflict
```

## License

MIT License. Built by [Zuhal Karadavut](https://zuhalsicimkaradavut.com).
