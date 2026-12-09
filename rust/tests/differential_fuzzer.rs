#![forbid(unsafe_code)]

use prob_consistency_guard::model::{Constraint, Model, NodeId};
use prob_consistency_guard::propagator::{propagate, propagate_f64, PropagationOutcome};
use prob_consistency_guard::rational::{Interval, Rational};
use prob_consistency_guard::scenarios::{
    all_scenarios, f64_false_alarm, f64_missed_contradiction,
};

/// Deterministic `SplitMix64` PRNG (zero external crates).
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn gen_range_u64(&mut self, upper_exclusive: u64) -> u64 {
        self.next_u64() % upper_exclusive
    }
}

/// Finite discrete joint distribution over `2^n` boolean atoms.
struct FiniteJoint {
    weights: Vec<i128>,
    total: i128,
}

impl FiniteJoint {
    fn random(rng: &mut SplitMix64, n_vars: usize, sparse: bool) -> Self {
        let num_atoms = 1_usize << n_vars;
        let mut weights = Vec::with_capacity(num_atoms);
        let mut total = 0_i128;
        for _ in 0..num_atoms {
            let w = if sparse && rng.gen_range_u64(3) == 0 {
                0
            } else {
                i128::from(rng.gen_range_u64(25))
            };
            weights.push(w);
            total += w;
        }
        if total == 0 {
            let idx = usize::try_from(rng.gen_range_u64(num_atoms as u64)).unwrap();
            weights[idx] = 1;
            total = 1;
        }
        Self { weights, total }
    }

    fn event_prob(&self, mask_fn: impl Fn(usize) -> bool) -> Rational {
        let mut mass = 0_i128;
        for (atom, &w) in self.weights.iter().enumerate() {
            if mask_fn(atom) {
                mass += w;
            }
        }
        Rational::new(mass, self.total).unwrap()
    }
}

fn slack_interval(rng: &mut SplitMix64, exact: Rational) -> Interval {
    let dl = Rational::new(i128::from(rng.gen_range_u64(11)), 50).unwrap();
    let dh = Rational::new(i128::from(rng.gen_range_u64(11)), 50).unwrap();
    let lo = Rational::ZERO.max(exact.checked_sub(dl).unwrap());
    let hi = Rational::ONE.min(exact.checked_add(dh).unwrap());
    Interval::new(lo, hi)
}

fn cond_interval(rng: &mut SplitMix64, p_cond: Rational, p_joint: Rational) -> Interval {
    if p_cond.is_zero() {
        // When P(A) = 0, any valid [c_lo, c_hi] in [0, 1] satisfies c_lo * 0 <= 0 <= c_hi * 0.
        let a = Rational::new(i128::from(rng.gen_range_u64(11)), 10).unwrap();
        let b = Rational::new(i128::from(rng.gen_range_u64(11)), 10).unwrap();
        Interval::new(a.min(b), a.max(b))
    } else {
        let exact_cond = p_joint.checked_div(p_cond).unwrap();
        slack_interval(rng, exact_cond)
    }
}

fn attach_four_var_constraints(
    rng: &mut SplitMix64,
    dist: &FiniteJoint,
    model: &mut Model,
    base_nodes: &[NodeId],
    true_probs: &mut Vec<Rational>,
) {
    let x2_and_x3 = model.add_node("X2&X3", "conj_34");
    let p_23 = dist.event_prob(|atom| ((atom >> 2) & 1) == 1 && ((atom >> 3) & 1) == 1);
    true_probs.push(p_23);
    model.add_constraint(Constraint::And {
        module: "conj_34".into(),
        a: base_nodes[2],
        b: base_nodes[3],
        ab: x2_and_x3,
    });
    let lin_sum = true_probs[base_nodes[1].0]
        .checked_add(true_probs[base_nodes[3].0])
        .unwrap()
        .checked_sub(p_23)
        .unwrap();
    let slack = Rational::new(i128::from(rng.gen_range_u64(6)), 25).unwrap();
    model.add_constraint(Constraint::LinearBound {
        module: "linear_mod".into(),
        terms: vec![
            (Rational::ONE, base_nodes[1]),
            (Rational::ONE, base_nodes[3]),
            (Rational::from_int(-1), x2_and_x3),
        ],
        lower: Some(lin_sum.checked_sub(slack).unwrap()),
        upper: Some(lin_sum.checked_add(slack).unwrap()),
    });
}

fn assert_sound_enclosure(
    model: &Model,
    true_probs: &[Rational],
    n_vars: usize,
    trial: usize,
) {
    let outcome = propagate(model, 64).expect("exact propagation should not overflow");
    match outcome {
        PropagationOutcome::Consistent { bounds, .. } => {
            assert_eq!(bounds.len(), true_probs.len());
            for (idx, (&iv, &p_true)) in bounds.iter().zip(true_probs.iter()).enumerate() {
                assert!(
                    !iv.is_empty(),
                    "trial {trial}: node {} had empty interval {iv}",
                    model.nodes[idx].name
                );
                assert!(
                    iv.contains(p_true),
                    "trial {trial}: node {} true prob {p_true} outside propagated interval {iv}",
                    model.nodes[idx].name
                );
            }
        }
        PropagationOutcome::Inconsistent { witness, .. } => {
            panic!(
                "SOUNDNESS VIOLATION on satisfiable distribution (n={n_vars}, trial={trial}): \
                 falsely reported inconsistency on node {} with {}",
                witness.conflicting_node_name, witness.empty_interval
            );
        }
    }
}

fn run_random_distribution_trial(rng: &mut SplitMix64, n_vars: usize, trial: usize) {
    let sparse = trial.is_multiple_of(3);
    let dist = FiniteJoint::random(rng, n_vars, sparse);

    let mut model = Model::new(format!("fuzz-n{n_vars}-trial-{trial}"));
    let mut true_probs: Vec<Rational> = Vec::new();
    let mut base_nodes: Vec<NodeId> = Vec::new();

    // Base atomic events X_0 .. X_{n-1}
    for v in 0..n_vars {
        let id = model.add_node(format!("X{v}"), "base");
        let p = dist.event_prob(|atom| ((atom >> v) & 1) == 1);
        base_nodes.push(id);
        true_probs.push(p);
        model.add_constraint(Constraint::Prior {
            module: "priors".into(),
            node: id,
            bounds: slack_interval(rng, p),
        });
    }

    // Negation of X_0
    let not_x0 = model.add_node("!X0", "neg_mod");
    let p_not_x0 = dist.event_prob(|atom| (atom & 1) == 0);
    true_probs.push(p_not_x0);
    model.add_constraint(Constraint::Not {
        module: "neg_mod".into(),
        a: base_nodes[0],
        not_a: not_x0,
    });
    if rng.gen_range_u64(2) == 0 {
        model.add_constraint(Constraint::Prior {
            module: "neg_prior".into(),
            node: not_x0,
            bounds: slack_interval(rng, p_not_x0),
        });
    }

    // Conjunction X_0 & X_1 with conditional P(X_1 | X_0)
    let x0_and_x1 = model.add_node("X0&X1", "conj_mod");
    let p_01 = dist.event_prob(|atom| (atom & 1) == 1 && ((atom >> 1) & 1) == 1);
    true_probs.push(p_01);
    model.add_constraint(Constraint::And {
        module: "conj_mod".into(),
        a: base_nodes[0],
        b: base_nodes[1],
        ab: x0_and_x1,
    });
    let c_1_given_0 = cond_interval(rng, true_probs[base_nodes[0].0], p_01);
    model.add_constraint(Constraint::Conditional {
        module: "cond_mod".into(),
        condition: base_nodes[0],
        target_and: x0_and_x1,
        bounds: c_1_given_0,
    });

    // Disjunction X_1 | X_2
    let x1_or_x2 = model.add_node("X1|X2", "disj_mod");
    let p_1_or_2 = dist.event_prob(|atom| ((atom >> 1) & 1) == 1 || ((atom >> 2) & 1) == 1);
    true_probs.push(p_1_or_2);
    model.add_constraint(Constraint::Or {
        module: "disj_mod".into(),
        a: base_nodes[1],
        b: base_nodes[2],
        a_or_b: x1_or_x2,
    });
    model.add_constraint(Constraint::Prior {
        module: "disj_obs".into(),
        node: x1_or_x2,
        bounds: slack_interval(rng, p_1_or_2),
    });

    // Total probability partition on X_0 -> X_2
    let p_x0_and_x2 = dist.event_prob(|atom| (atom & 1) == 1 && ((atom >> 2) & 1) == 1);
    let p_notx0_and_x2 = dist.event_prob(|atom| (atom & 1) == 0 && ((atom >> 2) & 1) == 1);
    let c_2_given_0 = cond_interval(rng, true_probs[base_nodes[0].0], p_x0_and_x2);
    let c_2_given_not0 = cond_interval(rng, p_not_x0, p_notx0_and_x2);
    model.add_constraint(Constraint::TotalProbability {
        module: "total_prob_mod".into(),
        partition: base_nodes[0],
        target: base_nodes[2],
        given_a: c_2_given_0,
        given_not_a: c_2_given_not0,
    });

    // Exact linear conservation constraint: P(X0) + P(!X0) = 1
    model.add_constraint(Constraint::LinearBound {
        module: "partition_sum".into(),
        terms: vec![(Rational::ONE, base_nodes[0]), (Rational::ONE, not_x0)],
        lower: Some(Rational::ONE),
        upper: Some(Rational::ONE),
    });

    if n_vars >= 4 {
        attach_four_var_constraints(rng, &dist, &mut model, &base_nodes, &mut true_probs);
    }

    assert_sound_enclosure(&model, &true_probs, n_vars, trial);
}

#[test]
fn differential_fuzz_2500_random_joint_distributions_soundness_and_enclosure() {
    let mut rng = SplitMix64::new(0xC0DE_5EED_2026_1209);
    // 1,500 random distributions over 2^3 = 8 atoms
    for trial in 0..1_500 {
        run_random_distribution_trial(&mut rng, 3, trial);
    }
    // 1,000 random distributions over 2^4 = 16 atoms
    for trial in 0..1_000 {
        run_random_distribution_trial(&mut rng, 4, trial);
    }
}

#[test]
fn builtin_scenarios_match_expected_verdicts() {
    for scenario in all_scenarios() {
        let outcome = propagate(&scenario.model, 64).expect("scenario must not overflow");
        match outcome {
            PropagationOutcome::Consistent { .. } => {
                assert!(
                    scenario.expected_consistent,
                    "scenario '{}' expected INCONSISTENT but got CONSISTENT",
                    scenario.id
                );
            }
            PropagationOutcome::Inconsistent { witness, .. } => {
                assert!(
                    !scenario.expected_consistent,
                    "scenario '{}' expected CONSISTENT but got INCONSISTENT on {}",
                    scenario.id,
                    witness.conflicting_node_name
                );
                assert!(
                    !witness.causal_chain.is_empty(),
                    "scenario '{}' must produce a non-empty causal conflict chain",
                    scenario.id
                );
                assert!(witness.empty_interval.is_empty());
            }
        }
    }
}

#[test]
fn naive_f64_precision_drift_diverges_in_both_directions() {
    // 1. Satisfiable model where naive f64 raises a false inconsistency alarm (0.1 + 0.2 <= 0.3).
    let false_alarm = f64_false_alarm();
    let exact_1 = propagate(&false_alarm.model, 64).unwrap();
    let float_1 = propagate_f64(&false_alarm.model, 64);
    assert!(
        matches!(exact_1, PropagationOutcome::Consistent { .. }),
        "exact rational must certify 0.1 + 0.2 <= 0.3 as consistent"
    );
    assert!(
        !float_1.consistent,
        "naive f64 should trigger a false inconsistency alarm on 0.3 - 0.1 < 0.2"
    );

    // 2. Inconsistent model where naive f64 silently misses a sub-ULP contradiction.
    let missed = f64_missed_contradiction();
    let exact_2 = propagate(&missed.model, 64).unwrap();
    let float_2 = propagate_f64(&missed.model, 64);
    assert!(
        matches!(exact_2, PropagationOutcome::Inconsistent { .. }),
        "exact rational must detect the sub-ULP contradiction"
    );
    assert!(
        float_2.consistent,
        "naive f64 should silently miss the 1e-17 contradiction"
    );
}

#[test]
fn detects_contradictions_across_every_constraint_family() {
    // 1. Disjunction contradiction: P(A) >= 0.7, P(A | B) <= 0.6.
    {
        let mut m = Model::new("disj-conflict");
        let a = m.add_node("A", "m1");
        let b = m.add_node("B", "m1");
        let a_or_b = m.add_node("A|B", "m2");
        m.add_constraint(Constraint::Prior {
            module: "m1".into(),
            node: a,
            bounds: Interval::new(Rational::parse("0.7").unwrap(), Rational::ONE),
        });
        m.add_constraint(Constraint::Prior {
            module: "m2".into(),
            node: a_or_b,
            bounds: Interval::new(Rational::ZERO, Rational::parse("0.6").unwrap()),
        });
        m.add_constraint(Constraint::Or {
            module: "m2".into(),
            a,
            b,
            a_or_b,
        });
        assert!(matches!(
            propagate(&m, 16).unwrap(),
            PropagationOutcome::Inconsistent { .. }
        ));
    }

    // 2. Negation contradiction: P(A) >= 0.6 and P(!A) >= 0.5.
    {
        let mut m = Model::new("neg-conflict");
        let a = m.add_node("A", "m1");
        let na = m.add_node("!A", "m2");
        m.add_constraint(Constraint::Prior {
            module: "m1".into(),
            node: a,
            bounds: Interval::new(Rational::parse("0.6").unwrap(), Rational::ONE),
        });
        m.add_constraint(Constraint::Prior {
            module: "m2".into(),
            node: na,
            bounds: Interval::new(Rational::parse("0.5").unwrap(), Rational::ONE),
        });
        m.add_constraint(Constraint::Not {
            module: "m2".into(),
            a,
            not_a: na,
        });
        assert!(matches!(
            propagate(&m, 16).unwrap(),
            PropagationOutcome::Inconsistent { .. }
        ));
    }

    // 3. Naive-independence enclosure mirrors Lean 4 Theorem 20.
    {
        let mut m = Model::new("frechet-half");
        let a = m.add_node("A", "m");
        let b = m.add_node("B", "m");
        let ab = m.add_node("A&B", "m");
        let half = Rational::new(1, 2).unwrap();
        m.add_constraint(Constraint::Prior {
            module: "m".into(),
            node: a,
            bounds: Interval::point(half),
        });
        m.add_constraint(Constraint::Prior {
            module: "m".into(),
            node: b,
            bounds: Interval::point(half),
        });
        m.add_constraint(Constraint::And {
            module: "m".into(),
            a,
            b,
            ab,
        });
        match propagate(&m, 16).unwrap() {
            PropagationOutcome::Consistent { bounds, .. } => {
                assert_eq!(bounds[ab.0], Interval::new(Rational::ZERO, half));
                assert!(bounds[ab.0].contains(Rational::ZERO));
                assert!(bounds[ab.0].contains(half));
            }
            PropagationOutcome::Inconsistent { .. } => panic!("expected consistent"),
        }
    }
}
