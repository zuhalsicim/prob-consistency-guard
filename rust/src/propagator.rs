use std::collections::{BTreeMap, BTreeSet};

use crate::model::{Constraint, Model, NodeId};
use crate::rational::{ArithError, Interval, Rational};

/// Single interval-tightening step recorded during propagation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PropagationStep {
    pub sweep: usize,
    pub constraint_index: usize,
    pub module: String,
    pub rule: &'static str,
    pub target: NodeId,
    pub sources: Vec<NodeId>,
    pub before: Interval,
    pub derived: Interval,
    pub after: Interval,
}

/// Certified impossibility witness when propagation derives an empty interval (`lo > hi`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictWitness {
    pub conflicting_node: NodeId,
    pub conflicting_node_name: String,
    pub empty_interval: Interval,
    pub trigger_step: PropagationStep,
    pub causal_chain: Vec<PropagationStep>,
}

/// Outcome of exact rational constraint propagation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropagationOutcome {
    /// Fixed point (or sweep budget) reached with all intervals non-empty.
    Consistent {
        bounds: Vec<Interval>,
        sweeps: usize,
        converged: bool,
        steps: Vec<PropagationStep>,
    },
    /// Certified impossibility: no joint probability distribution satisfies all modules.
    Inconsistent {
        bounds: Vec<Interval>,
        sweeps: usize,
        witness: Box<ConflictWitness>,
    },
}

/// Naive IEEE-754 `f64` interval for diagnostic comparison against exact rationals.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloatInterval {
    pub lo: f64,
    pub hi: f64,
}

impl FloatInterval {
    pub const UNIT: Self = Self { lo: 0.0, hi: 1.0 };

    pub fn is_empty(self) -> bool {
        self.lo > self.hi
    }

    #[must_use]
    pub fn intersect(self, other: Self) -> Self {
        Self {
            lo: self.lo.max(other.lo),
            hi: self.hi.min(other.hi),
        }
    }
}

/// Result of naive `f64` propagation for drift/precision diagnostics.
#[derive(Debug, Clone, PartialEq)]
pub struct FloatPropagationOutcome {
    pub consistent: bool,
    pub conflicting_node: Option<NodeId>,
    pub bounds: Vec<FloatInterval>,
    pub sweeps: usize,
    pub converged: bool,
}

struct ExactCtx<'a> {
    bounds: &'a mut [Interval],
    steps: &'a mut Vec<PropagationStep>,
    sweep: usize,
    constraint_index: usize,
    module: &'a str,
    changed: bool,
}

/// Denominator ceiling used on iterative sweeps (`sweep >= 2`) to prevent
/// cyclic fixed-point denominator blowup while preserving 100% soundness via
/// outward rational rounding (`lo` rounded down, `hi` rounded up).
const CYCLIC_DEN_CAP: i128 = 1_000_000_000_000;

impl ExactCtx<'_> {
    fn get(&self, id: NodeId) -> Interval {
        self.bounds[id.0]
    }

    fn apply(
        &mut self,
        rule: &'static str,
        target: NodeId,
        sources: Vec<NodeId>,
        derived: Interval,
    ) -> Result<Option<NodeId>, ArithError> {
        let derived_bounded = if self.sweep >= 2
            && (derived.lo.den() > CYCLIC_DEN_CAP || derived.hi.den() > CYCLIC_DEN_CAP)
        {
            Interval::new(
                derived.lo.round_down_to(CYCLIC_DEN_CAP)?,
                derived.hi.round_up_to(CYCLIC_DEN_CAP)?,
            )
        } else {
            derived
        };
        let before = self.bounds[target.0];
        let after = before.intersect(derived_bounded);
        if after != before {
            self.bounds[target.0] = after;
            self.changed = true;
            self.steps.push(PropagationStep {
                sweep: self.sweep,
                constraint_index: self.constraint_index,
                module: self.module.to_string(),
                rule,
                target,
                sources,
                before,
                derived: derived_bounded,
                after,
            });
            if after.is_empty() {
                return Ok(Some(target));
            }
        }
        Ok(None)
    }
}

fn build_causal_chain(steps: &[PropagationStep], conflicting_node: NodeId) -> Vec<PropagationStep> {
    let mut relevant_nodes = BTreeSet::new();
    relevant_nodes.insert(conflicting_node);
    let mut selected_rev = Vec::new();
    for step in steps.iter().rev() {
        if relevant_nodes.contains(&step.target) {
            for &src in &step.sources {
                relevant_nodes.insert(src);
            }
            selected_rev.push(step.clone());
        }
    }
    selected_rev.reverse();
    selected_rev
}

fn apply_and_exact(
    ctx: &mut ExactCtx<'_>,
    a: NodeId,
    b: NodeId,
    ab: NodeId,
) -> Result<Option<NodeId>, ArithError> {
    let ia = ctx.get(a);
    let ib = ctx.get(b);
    let frechet_lo = Rational::ZERO.max(ia.lo.checked_add(ib.lo)?.checked_sub(Rational::ONE)?);
    let frechet_hi = ia.hi.min(ib.hi);
    if let Some(c) = ctx.apply(
        "frechet_and",
        ab,
        vec![a, b],
        Interval::new(frechet_lo, frechet_hi),
    )? {
        return Ok(Some(c));
    }

    let iab = ctx.get(ab);
    let ib = ctx.get(b);
    let a_hi = Rational::ONE.min(iab.hi.checked_add(Rational::ONE.checked_sub(ib.lo)?)?);
    if let Some(c) = ctx.apply("back_and_left", a, vec![ab, b], Interval::new(iab.lo, a_hi))? {
        return Ok(Some(c));
    }

    let iab = ctx.get(ab);
    let ia = ctx.get(a);
    let b_hi = Rational::ONE.min(iab.hi.checked_add(Rational::ONE.checked_sub(ia.lo)?)?);
    ctx.apply("back_and_right", b, vec![ab, a], Interval::new(iab.lo, b_hi))
}

fn apply_or_exact(
    ctx: &mut ExactCtx<'_>,
    a: NodeId,
    b: NodeId,
    a_or_b: NodeId,
) -> Result<Option<NodeId>, ArithError> {
    let ia = ctx.get(a);
    let ib = ctx.get(b);
    let frechet_lo = ia.lo.max(ib.lo);
    let frechet_hi = Rational::ONE.min(ia.hi.checked_add(ib.hi)?);
    if let Some(c) = ctx.apply(
        "frechet_or",
        a_or_b,
        vec![a, b],
        Interval::new(frechet_lo, frechet_hi),
    )? {
        return Ok(Some(c));
    }

    let iaob = ctx.get(a_or_b);
    let ib = ctx.get(b);
    let a_lo = Rational::ZERO.max(iaob.lo.checked_sub(ib.hi)?);
    if let Some(c) = ctx.apply(
        "back_or_left",
        a,
        vec![a_or_b, b],
        Interval::new(a_lo, iaob.hi),
    )? {
        return Ok(Some(c));
    }

    let iaob = ctx.get(a_or_b);
    let ia = ctx.get(a);
    let b_lo = Rational::ZERO.max(iaob.lo.checked_sub(ia.hi)?);
    ctx.apply(
        "back_or_right",
        b,
        vec![a_or_b, a],
        Interval::new(b_lo, iaob.hi),
    )
}

fn apply_total_prob_exact(
    ctx: &mut ExactCtx<'_>,
    partition: NodeId,
    target: NodeId,
    given_a: Interval,
    given_not_a: Interval,
) -> Result<Option<NodeId>, ArithError> {
    let ia = ctx.get(partition);
    let one_minus_alo = Rational::ONE.checked_sub(ia.lo)?;
    let one_minus_ahi = Rational::ONE.checked_sub(ia.hi)?;
    let lo0 = given_a
        .lo
        .checked_mul(ia.lo)?
        .checked_add(given_not_a.lo.checked_mul(one_minus_alo)?)?;
    let lo1 = given_a
        .lo
        .checked_mul(ia.hi)?
        .checked_add(given_not_a.lo.checked_mul(one_minus_ahi)?)?;
    let hi0 = given_a
        .hi
        .checked_mul(ia.lo)?
        .checked_add(given_not_a.hi.checked_mul(one_minus_alo)?)?;
    let hi1 = given_a
        .hi
        .checked_mul(ia.hi)?
        .checked_add(given_not_a.hi.checked_mul(one_minus_ahi)?)?;
    let derived_b = Interval::new(lo0.min(lo1), hi0.max(hi1)).clamp_unit();
    if let Some(c) = ctx.apply(
        "total_prob_affine_forward",
        target,
        vec![partition],
        derived_b,
    )? {
        return Ok(Some(c));
    }

    let ib = ctx.get(target);
    let mut a_lo = Rational::ZERO;
    let mut a_hi = Rational::ONE;

    let d_lo = given_a.lo.checked_sub(given_not_a.lo)?;
    let rhs_hi = ib.hi.checked_sub(given_not_a.lo)?;
    if d_lo.is_positive() {
        a_hi = a_hi.min(rhs_hi.checked_div(d_lo)?);
    } else if d_lo.is_negative() {
        a_lo = a_lo.max(rhs_hi.checked_div(d_lo)?);
    } else if rhs_hi.is_negative() {
        a_lo = Rational::ONE;
        a_hi = Rational::ZERO;
    }

    let d_hi = given_a.hi.checked_sub(given_not_a.hi)?;
    let rhs_lo = ib.lo.checked_sub(given_not_a.hi)?;
    if d_hi.is_positive() {
        a_lo = a_lo.max(rhs_lo.checked_div(d_hi)?);
    } else if d_hi.is_negative() {
        a_hi = a_hi.min(rhs_lo.checked_div(d_hi)?);
    } else if rhs_lo.is_positive() {
        a_lo = Rational::ONE;
        a_hi = Rational::ZERO;
    }

    ctx.apply(
        "total_prob_affine_backward",
        partition,
        vec![target],
        Interval::new(a_lo, a_hi),
    )
}

fn apply_linear_exact(
    ctx: &mut ExactCtx<'_>,
    terms: &[(Rational, NodeId)],
    lower: Option<Rational>,
    upper: Option<Rational>,
) -> Result<Option<NodeId>, ArithError> {
    let mut merged: BTreeMap<NodeId, Rational> = BTreeMap::new();
    for &(coeff, node) in terms {
        let entry = merged.entry(node).or_insert(Rational::ZERO);
        *entry = entry.checked_add(coeff)?;
    }
    let active: Vec<(NodeId, Rational)> =
        merged.into_iter().filter(|(_, c)| !c.is_zero()).collect();
    if active.is_empty() {
        return Ok(None);
    }

    for &(target, cj) in &active {
        let mut other_min = Rational::ZERO;
        let mut other_max = Rational::ZERO;
        let mut sources = Vec::with_capacity(active.len().saturating_sub(1));
        for &(node, ci) in &active {
            if node == target {
                continue;
            }
            sources.push(node);
            let iv = ctx.get(node);
            if ci.is_positive() {
                other_min = other_min.checked_add(ci.checked_mul(iv.lo)?)?;
                other_max = other_max.checked_add(ci.checked_mul(iv.hi)?)?;
            } else {
                other_min = other_min.checked_add(ci.checked_mul(iv.hi)?)?;
                other_max = other_max.checked_add(ci.checked_mul(iv.lo)?)?;
            }
        }

        let mut lo = Rational::ZERO;
        let mut hi = Rational::ONE;
        if let Some(low_bound) = lower {
            let q = low_bound.checked_sub(other_max)?.checked_div(cj)?;
            if cj.is_positive() {
                lo = lo.max(q);
            } else {
                hi = hi.min(q);
            }
        }
        if let Some(up_bound) = upper {
            let q = up_bound.checked_sub(other_min)?.checked_div(cj)?;
            if cj.is_positive() {
                hi = hi.min(q);
            } else {
                lo = lo.max(q);
            }
        }

        if let Some(c) = ctx.apply("linear_bound", target, sources, Interval::new(lo, hi))? {
            return Ok(Some(c));
        }
    }

    Ok(None)
}

fn apply_constraint_exact(
    constraint: &Constraint,
    constraint_index: usize,
    sweep: usize,
    bounds: &mut [Interval],
    steps: &mut Vec<PropagationStep>,
) -> Result<(bool, Option<NodeId>), ArithError> {
    let mut ctx = ExactCtx {
        bounds,
        steps,
        sweep,
        constraint_index,
        module: constraint.module_name(),
        changed: false,
    };

    let conflict = match constraint {
        Constraint::Prior { node, bounds: b, .. } => {
            ctx.apply("prior", *node, Vec::new(), b.clamp_unit())?
        }
        Constraint::And { a, b, ab, .. } => apply_and_exact(&mut ctx, *a, *b, *ab)?,
        Constraint::Or { a, b, a_or_b, .. } => apply_or_exact(&mut ctx, *a, *b, *a_or_b)?,
        Constraint::Not { a, not_a, .. } => {
            let ia = ctx.get(*a);
            let derived_not = Interval::new(
                Rational::ONE.checked_sub(ia.hi)?,
                Rational::ONE.checked_sub(ia.lo)?,
            );
            if let Some(c) = ctx.apply("neg_forward", *not_a, vec![*a], derived_not)? {
                Some(c)
            } else {
                let ina = ctx.get(*not_a);
                let derived_a = Interval::new(
                    Rational::ONE.checked_sub(ina.hi)?,
                    Rational::ONE.checked_sub(ina.lo)?,
                );
                ctx.apply("neg_backward", *a, vec![*not_a], derived_a)?
            }
        }
        Constraint::Conditional {
            condition,
            target_and,
            bounds: c,
            ..
        } => {
            let mut found = None;
            let ia = ctx.get(*condition);
            if !c.lo.is_negative() && !c.hi.is_negative() {
                let derived_ab =
                    Interval::new(c.lo.checked_mul(ia.lo)?, c.hi.checked_mul(ia.hi)?).clamp_unit();
                found = ctx.apply("cond_forward", *target_and, vec![*condition], derived_ab)?;
            }
            if found.is_none() {
                let iab = ctx.get(*target_and);
                let a_lo = if c.hi.is_positive() {
                    iab.lo.checked_div(c.hi)?
                } else {
                    Rational::ZERO
                };
                let a_hi = if c.lo.is_positive() {
                    iab.hi.checked_div(c.lo)?
                } else {
                    Rational::ONE
                };
                let derived_a = Interval::new(a_lo, a_hi).clamp_unit();
                found = ctx.apply("cond_backward", *condition, vec![*target_and], derived_a)?;
            }
            found
        }
        Constraint::TotalProbability {
            partition,
            target,
            given_a,
            given_not_a,
            ..
        } => apply_total_prob_exact(&mut ctx, *partition, *target, *given_a, *given_not_a)?,
        Constraint::LinearBound {
            terms,
            lower,
            upper,
            ..
        } => apply_linear_exact(&mut ctx, terms, *lower, *upper)?,
    };

    Ok((ctx.changed, conflict))
}

/// Run exact rational fixed-point constraint propagation on `model`.
pub fn propagate(model: &Model, max_sweeps: usize) -> Result<PropagationOutcome, ArithError> {
    let mut bounds = vec![Interval::UNIT; model.nodes.len()];
    let mut steps = Vec::new();
    let mut sweeps_run = 0;

    for sweep in 1..=max_sweeps {
        sweeps_run = sweep;
        let mut sweep_changed = false;
        for (idx, constraint) in model.constraints.iter().enumerate() {
            let (changed, conflict) =
                apply_constraint_exact(constraint, idx, sweep, &mut bounds, &mut steps)?;
            if changed {
                sweep_changed = true;
            }
            if let Some(conflicting_node) = conflict {
                let trigger_step = steps
                    .last()
                    .cloned()
                    .expect("conflict implies a recorded tightening step");
                let causal_chain = build_causal_chain(&steps, conflicting_node);
                return Ok(PropagationOutcome::Inconsistent {
                    bounds,
                    sweeps: sweeps_run,
                    witness: Box::new(ConflictWitness {
                        conflicting_node,
                        conflicting_node_name: model.node_name(conflicting_node).to_string(),
                        empty_interval: trigger_step.after,
                        trigger_step,
                        causal_chain,
                    }),
                });
            }
        }
        if !sweep_changed {
            return Ok(PropagationOutcome::Consistent {
                bounds,
                sweeps: sweeps_run,
                converged: true,
                steps,
            });
        }
    }

    Ok(PropagationOutcome::Consistent {
        bounds,
        sweeps: sweeps_run,
        converged: false,
        steps,
    })
}

struct FloatCtx<'a> {
    bounds: &'a mut [FloatInterval],
    changed: bool,
}

impl FloatCtx<'_> {
    fn get(&self, id: NodeId) -> FloatInterval {
        self.bounds[id.0]
    }

    fn apply(&mut self, target: NodeId, derived: FloatInterval) -> Option<NodeId> {
        let before = self.bounds[target.0];
        let after = before.intersect(derived);
        if after.lo.to_bits() != before.lo.to_bits() || after.hi.to_bits() != before.hi.to_bits() {
            self.bounds[target.0] = after;
            self.changed = true;
            if after.is_empty() {
                return Some(target);
            }
        }
        None
    }
}

fn apply_and_f64(ctx: &mut FloatCtx<'_>, a: NodeId, b: NodeId, ab: NodeId) -> Option<NodeId> {
    let ia = ctx.get(a);
    let ib = ctx.get(b);
    if let Some(c) = ctx.apply(
        ab,
        FloatInterval {
            lo: 0.0_f64.max(ia.lo + ib.lo - 1.0),
            hi: ia.hi.min(ib.hi),
        },
    ) {
        return Some(c);
    }
    let iab = ctx.get(ab);
    let ib = ctx.get(b);
    if let Some(c) = ctx.apply(
        a,
        FloatInterval {
            lo: iab.lo,
            hi: 1.0_f64.min(iab.hi + (1.0 - ib.lo)),
        },
    ) {
        return Some(c);
    }
    let iab = ctx.get(ab);
    let ia = ctx.get(a);
    ctx.apply(
        b,
        FloatInterval {
            lo: iab.lo,
            hi: 1.0_f64.min(iab.hi + (1.0 - ia.lo)),
        },
    )
}

fn apply_or_f64(ctx: &mut FloatCtx<'_>, a: NodeId, b: NodeId, a_or_b: NodeId) -> Option<NodeId> {
    let ia = ctx.get(a);
    let ib = ctx.get(b);
    if let Some(c) = ctx.apply(
        a_or_b,
        FloatInterval {
            lo: ia.lo.max(ib.lo),
            hi: 1.0_f64.min(ia.hi + ib.hi),
        },
    ) {
        return Some(c);
    }
    let iaob = ctx.get(a_or_b);
    let ib = ctx.get(b);
    if let Some(c) = ctx.apply(
        a,
        FloatInterval {
            lo: 0.0_f64.max(iaob.lo - ib.hi),
            hi: iaob.hi,
        },
    ) {
        return Some(c);
    }
    let iaob = ctx.get(a_or_b);
    let ia = ctx.get(a);
    ctx.apply(
        b,
        FloatInterval {
            lo: 0.0_f64.max(iaob.lo - ia.hi),
            hi: iaob.hi,
        },
    )
}

fn apply_linear_f64(
    ctx: &mut FloatCtx<'_>,
    terms: &[(Rational, NodeId)],
    lower: Option<Rational>,
    upper: Option<Rational>,
) -> Option<NodeId> {
    let mut merged: BTreeMap<NodeId, f64> = BTreeMap::new();
    for &(coeff, node) in terms {
        *merged.entry(node).or_insert(0.0) += coeff.to_f64();
    }
    let active: Vec<(NodeId, f64)> = merged.into_iter().filter(|(_, c)| *c != 0.0).collect();
    for &(target, cj) in &active {
        let mut other_min = 0.0;
        let mut other_max = 0.0;
        for &(node, ci) in &active {
            if node == target {
                continue;
            }
            let iv = ctx.get(node);
            if ci > 0.0 {
                other_min += ci * iv.lo;
                other_max += ci * iv.hi;
            } else {
                other_min += ci * iv.hi;
                other_max += ci * iv.lo;
            }
        }
        let mut lo = 0.0_f64;
        let mut hi = 1.0_f64;
        if let Some(lb) = lower {
            let q = (lb.to_f64() - other_max) / cj;
            if cj > 0.0 {
                lo = lo.max(q);
            } else {
                hi = hi.min(q);
            }
        }
        if let Some(ub) = upper {
            let q = (ub.to_f64() - other_min) / cj;
            if cj > 0.0 {
                hi = hi.min(q);
            } else {
                lo = lo.max(q);
            }
        }
        if let Some(c) = ctx.apply(target, FloatInterval { lo, hi }) {
            return Some(c);
        }
    }
    None
}

fn apply_constraint_f64(constraint: &Constraint, ctx: &mut FloatCtx<'_>) -> Option<NodeId> {
    match constraint {
        Constraint::Prior { node, bounds: b, .. } => ctx.apply(
            *node,
            FloatInterval {
                lo: b.lo.to_f64().max(0.0),
                hi: b.hi.to_f64().min(1.0),
            },
        ),
        Constraint::And { a, b, ab, .. } => apply_and_f64(ctx, *a, *b, *ab),
        Constraint::Or { a, b, a_or_b, .. } => apply_or_f64(ctx, *a, *b, *a_or_b),
        Constraint::Not { a, not_a, .. } => {
            let ia = ctx.get(*a);
            if let Some(c) = ctx.apply(
                *not_a,
                FloatInterval {
                    lo: 1.0 - ia.hi,
                    hi: 1.0 - ia.lo,
                },
            ) {
                return Some(c);
            }
            let ina = ctx.get(*not_a);
            ctx.apply(
                *a,
                FloatInterval {
                    lo: 1.0 - ina.hi,
                    hi: 1.0 - ina.lo,
                },
            )
        }
        Constraint::Conditional {
            condition,
            target_and,
            bounds: c,
            ..
        } => {
            let clo = c.lo.to_f64();
            let chi = c.hi.to_f64();
            let ia = ctx.get(*condition);
            if let Some(conflict) = ctx.apply(
                *target_and,
                FloatInterval {
                    lo: (clo * ia.lo).max(0.0),
                    hi: (chi * ia.hi).min(1.0),
                },
            ) {
                return Some(conflict);
            }
            let iab = ctx.get(*target_and);
            let alo = if chi > 0.0 { iab.lo / chi } else { 0.0 };
            let ahi = if clo > 0.0 { iab.hi / clo } else { 1.0 };
            ctx.apply(
                *condition,
                FloatInterval {
                    lo: alo.max(0.0),
                    hi: ahi.min(1.0),
                },
            )
        }
        Constraint::TotalProbability {
            partition,
            target,
            given_a,
            given_not_a,
            ..
        } => {
            let ia = ctx.get(*partition);
            let c1lo = given_a.lo.to_f64();
            let c1hi = given_a.hi.to_f64();
            let c0lo = given_not_a.lo.to_f64();
            let c0hi = given_not_a.hi.to_f64();
            let lo0 = c1lo * ia.lo + c0lo * (1.0 - ia.lo);
            let lo1 = c1lo * ia.hi + c0lo * (1.0 - ia.hi);
            let hi0 = c1hi * ia.lo + c0hi * (1.0 - ia.lo);
            let hi1 = c1hi * ia.hi + c0hi * (1.0 - ia.hi);
            ctx.apply(
                *target,
                FloatInterval {
                    lo: lo0.min(lo1).max(0.0),
                    hi: hi0.max(hi1).min(1.0),
                },
            )
        }
        Constraint::LinearBound {
            terms,
            lower,
            upper,
            ..
        } => apply_linear_f64(ctx, terms, *lower, *upper),
    }
}

/// Naive IEEE-754 `f64` propagator mirroring the exact rules without rational arithmetic.
/// Used to diagnose boundary false alarms and missed sub-ULP contradictions.
pub fn propagate_f64(model: &Model, max_sweeps: usize) -> FloatPropagationOutcome {
    let mut bounds = vec![FloatInterval::UNIT; model.nodes.len()];
    let mut sweeps_run = 0;

    for sweep in 1..=max_sweeps {
        sweeps_run = sweep;
        let mut sweep_changed = false;

        for constraint in &model.constraints {
            let mut ctx = FloatCtx {
                bounds: &mut bounds,
                changed: false,
            };
            let conflict = apply_constraint_f64(constraint, &mut ctx);
            if ctx.changed {
                sweep_changed = true;
            }
            if let Some(node) = conflict {
                return FloatPropagationOutcome {
                    consistent: false,
                    conflicting_node: Some(node),
                    bounds,
                    sweeps: sweeps_run,
                    converged: false,
                };
            }
        }

        if !sweep_changed {
            return FloatPropagationOutcome {
                consistent: true,
                conflicting_node: None,
                bounds,
                sweeps: sweeps_run,
                converged: true,
            };
        }
    }

    FloatPropagationOutcome {
        consistent: true,
        conflicting_node: None,
        bounds,
        sweeps: sweeps_run,
        converged: false,
    }
}
