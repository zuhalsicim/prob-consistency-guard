#![forbid(unsafe_code)]

//! Exact-rational probabilistic constraint propagation and modular consistency guard.
//!
//! Mirrors the constructive Lean 4 proof kernel (`lean/ProbConsistencyGuard/`) in
//! safe, zero-dependency Rust backed by checked 128-bit rational arithmetic.

pub mod model;
pub mod propagator;
pub mod rational;
pub mod scenarios;

pub use model::{Constraint, Model, NodeId, NodeSpec};
pub use propagator::{
    propagate, propagate_f64, ConflictWitness, FloatInterval, FloatPropagationOutcome,
    PropagationOutcome, PropagationStep,
};
pub use rational::{ArithError, Interval, Rational};
