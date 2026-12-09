use crate::model::{Constraint, Model};
use crate::rational::{Interval, Rational};

/// Built-in diagnostic scenario with description and expected exact verdict.
#[derive(Debug, Clone)]
pub struct Scenario {
    pub id: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub expected_consistent: bool,
    pub compare_f64: bool,
    pub model: Model,
}

fn r(s: &str) -> Rational {
    Rational::parse(s).expect("built-in scenario rational literal must be valid")
}

fn iv(lo: &str, hi: &str) -> Interval {
    Interval::new(r(lo), r(hi))
}

/// Scenario 1: Consistent clinical triage pipeline combining prevalence,
/// assay sensitivity/specificity (Law of Total Probability), and a secondary
/// biomarker conjunction without assuming conditional independence.
pub fn clinical_triage() -> Scenario {
    let mut m = Model::new("clinical-triage");
    let disease = m.add_node("P(Disease)", "epidemiology");
    let assay_pos = m.add_node("P(AssayPos)", "diagnostic_assay");
    let true_pos = m.add_node("P(Disease & AssayPos)", "diagnostic_assay");
    let biomarker = m.add_node("P(BiomarkerHigh)", "biomarker_module");
    let both_signals = m.add_node("P(AssayPos & BiomarkerHigh)", "triage_fusion");

    m.add_constraint(Constraint::Prior {
        module: "epidemiology".into(),
        node: disease,
        bounds: iv("0.04", "0.08"),
    });
    m.add_constraint(Constraint::TotalProbability {
        module: "diagnostic_assay".into(),
        partition: disease,
        target: assay_pos,
        given_a: iv("0.90", "0.95"),
        given_not_a: iv("0.02", "0.05"),
    });
    m.add_constraint(Constraint::Conditional {
        module: "diagnostic_assay".into(),
        condition: disease,
        target_and: true_pos,
        bounds: iv("0.90", "0.95"),
    });
    m.add_constraint(Constraint::And {
        module: "diagnostic_assay".into(),
        a: disease,
        b: assay_pos,
        ab: true_pos,
    });
    m.add_constraint(Constraint::Prior {
        module: "biomarker_module".into(),
        node: biomarker,
        bounds: iv("0.10", "0.15"),
    });
    m.add_constraint(Constraint::And {
        module: "triage_fusion".into(),
        a: assay_pos,
        b: biomarker,
        ab: both_signals,
    });

    Scenario {
        id: "clinical-triage",
        title: "Clinical Triage Modular Propagation",
        summary: "Propagates prevalence, sensitivity, specificity, and biomarker intervals without independence assumptions.",
        expected_consistent: true,
        compare_f64: false,
        model: m,
    }
}

/// Scenario 2: Inconsistent composed perception network where every module is
/// locally valid in isolation, but joint composition contradicts Fréchet bounds.
pub fn sensor_fusion_conflict() -> Scenario {
    let mut m = Model::new("sensor-fusion-conflict");
    let lidar_ok = m.add_node("P(LidarClear)", "lidar_perception");
    let radar_ok = m.add_node("P(RadarClear)", "radar_perception");
    let both_ok = m.add_node("P(LidarClear & RadarClear)", "sensor_fusion");
    let safe_trigger = m.add_node("P(SafeTrigger)", "safety_monitor");

    m.add_constraint(Constraint::Prior {
        module: "lidar_perception".into(),
        node: lidar_ok,
        bounds: iv("0.85", "0.95"),
    });
    m.add_constraint(Constraint::Prior {
        module: "radar_perception".into(),
        node: radar_ok,
        bounds: iv("0.80", "0.90"),
    });
    m.add_constraint(Constraint::And {
        module: "sensor_fusion".into(),
        a: lidar_ok,
        b: radar_ok,
        ab: both_ok,
    });
    // Safety monitor assumes P(SafeTrigger | BothClear) in [0.90, 0.95],
    // yet empirical logs bound P(SafeTrigger) <= 0.55.
    // Fréchet forces P(BothClear) >= 0.65, so P(SafeTrigger & BothClear) >= 0.585 > 0.55.
    m.add_constraint(Constraint::Prior {
        module: "safety_monitor".into(),
        node: safe_trigger,
        bounds: iv("0.40", "0.55"),
    });
    let both_and_safe = m.add_node("P(BothClear & SafeTrigger)", "safety_monitor");
    m.add_constraint(Constraint::And {
        module: "safety_monitor".into(),
        a: both_ok,
        b: safe_trigger,
        ab: both_and_safe,
    });
    m.add_constraint(Constraint::Conditional {
        module: "safety_monitor".into(),
        condition: both_ok,
        target_and: both_and_safe,
        bounds: iv("0.90", "0.95"),
    });

    Scenario {
        id: "sensor-fusion-conflict",
        title: "Multi-Sensor Fusion Compositional Contradiction",
        summary: "Each perception and safety module is locally valid, but joint Fréchet and conditional bounds refute existence of any joint distribution.",
        expected_consistent: false,
        compare_f64: false,
        model: m,
    }
}

/// Scenario 3: Inconsistent multi-regime physical partition model where linear
/// probability conservation (`P(Laminar) + P(Transitional) + P(Turbulent) = 1`)
/// catches a mass leak across independently calibrated sub-models.
pub fn physics_conservation_conflict() -> Scenario {
    let mut m = Model::new("physics-conservation-conflict");
    let laminar = m.add_node("P(Laminar)", "regime_prior");
    let transitional = m.add_node("P(Transitional)", "regime_prior");
    let turbulent = m.add_node("P(Turbulent)", "regime_prior");
    let high_drag = m.add_node("P(HighDrag)", "aerodynamic_surrogate");

    m.add_constraint(Constraint::Prior {
        module: "regime_prior".into(),
        node: laminar,
        bounds: iv("0.35", "0.45"),
    });
    m.add_constraint(Constraint::Prior {
        module: "regime_prior".into(),
        node: transitional,
        bounds: iv("0.20", "0.25"),
    });
    // Partition conservation: P(Laminar) + P(Transitional) + P(Turbulent) = 1
    // forces P(Turbulent) in [0.30, 0.45].
    m.add_constraint(Constraint::LinearBound {
        module: "conservation_law".into(),
        terms: vec![
            (Rational::ONE, laminar),
            (Rational::ONE, transitional),
            (Rational::ONE, turbulent),
        ],
        lower: Some(Rational::ONE),
        upper: Some(Rational::ONE),
    });
    // Surrogate predicts HighDrag occurs with probability >= 0.85 given Turbulent,
    // and >= 0.10 given not-Turbulent, forcing P(HighDrag) >= 0.325.
    // Meanwhile wind-tunnel telemetry bounds P(HighDrag) <= 0.30.
    m.add_constraint(Constraint::TotalProbability {
        module: "aerodynamic_surrogate".into(),
        partition: turbulent,
        target: high_drag,
        given_a: iv("0.85", "0.95"),
        given_not_a: iv("0.10", "0.20"),
    });
    m.add_constraint(Constraint::Prior {
        module: "wind_tunnel_telemetry".into(),
        node: high_drag,
        bounds: iv("0.15", "0.30"),
    });

    Scenario {
        id: "physics-conservation-conflict",
        title: "Regime Conservation and Surrogate Contradiction",
        summary: "Partition conservation forces P(Turbulent) >= 0.30, which via affine Total Probability contradicts telemetry P(HighDrag) <= 0.30.",
        expected_consistent: false,
        compare_f64: false,
        model: m,
    }
}

/// Scenario 4a: Satisfiable decimal boundary where naive `f64` triggers a false
/// inconsistency alarm (`0.1_f64 + 0.2_f64 = 0.30000000000000004 > 0.3`).
pub fn f64_false_alarm() -> Scenario {
    let mut m = Model::new("f64-false-alarm");
    let a = m.add_node("P(A)", "sensor_a");
    let b = m.add_node("P(B)", "sensor_b");
    let a_or_b = m.add_node("P(A | B)", "combined");

    m.add_constraint(Constraint::Prior {
        module: "sensor_a".into(),
        node: a,
        bounds: iv("0.1", "0.1"),
    });
    m.add_constraint(Constraint::Prior {
        module: "sensor_b".into(),
        node: b,
        bounds: iv("0.2", "0.2"),
    });
    m.add_constraint(Constraint::Prior {
        module: "combined".into(),
        node: a_or_b,
        bounds: iv("0.3", "0.3"),
    });
    // Disjoint events with P(A)=1/10, P(B)=2/10, P(A)+P(B) <= 3/10.
    // Exact rational: 1/10 + 2/10 = 3/10 <= 3/10 (consistent).
    // Naive f64: upper - other_min = 0.3 - 0.1 = 0.19999999999999998 < 0.2 (false conflict!).
    m.add_constraint(Constraint::LinearBound {
        module: "disjoint_budget".into(),
        terms: vec![(Rational::ONE, a), (Rational::ONE, b)],
        lower: None,
        upper: Some(r("0.3")),
    });
    m.add_constraint(Constraint::Or {
        module: "combined".into(),
        a,
        b,
        a_or_b,
    });

    Scenario {
        id: "f64-false-alarm",
        title: "IEEE-754 f64 False Contradiction on 0.1 + 0.2 <= 0.3",
        summary: "Satisfiable disjoint model where f64 rounding (0.3 - 0.1 < 0.2) raises a false alarm, while exact rational arithmetic proves consistency.",
        expected_consistent: true,
        compare_f64: true,
        model: m,
    }
}

/// Scenario 4b: Genuinely inconsistent sub-ULP boundary where naive `f64`
/// silently misses the contradiction because `1/2 + 2*10^-17` rounds down to `0.5`.
pub fn f64_missed_contradiction() -> Scenario {
    let mut m = Model::new("f64-missed-contradiction");
    let a = m.add_node("P(A)", "channel_alpha");
    let b = m.add_node("P(B)", "channel_beta");
    let ab = m.add_node("P(A & B)", "joint_channel");

    // P(A) = 1/2 + 2/10^17, P(B) = 1/2 + 2/10^17, P(A & B) = 0.
    // Exact rational: Fréchet requires P(A & B) >= 4/10^17 > 0 (certified impossible).
    // Naive f64: 0.5 + 2e-17 rounds down to 0.5 (below half an ULP at 0.5), so f64
    // sees P(A) = 0.5, P(B) = 0.5, P(A & B) = 0.0 and silently declares consistency!
    let ten17: i128 = 100_000_000_000_000_000;
    let half_plus_eps = Rational::new(ten17 / 2 + 2, ten17).unwrap();

    m.add_constraint(Constraint::Prior {
        module: "channel_alpha".into(),
        node: a,
        bounds: Interval::point(half_plus_eps),
    });
    m.add_constraint(Constraint::Prior {
        module: "channel_beta".into(),
        node: b,
        bounds: Interval::point(half_plus_eps),
    });
    m.add_constraint(Constraint::Prior {
        module: "joint_channel".into(),
        node: ab,
        bounds: Interval::point(Rational::ZERO),
    });
    m.add_constraint(Constraint::And {
        module: "joint_channel".into(),
        a,
        b,
        ab,
    });

    Scenario {
        id: "f64-missed-contradiction",
        title: "IEEE-754 f64 Missed Sub-ULP Contradiction",
        summary: "Genuinely inconsistent model where 1/2 + 2e-17 rounds down to 0.5 in f64 and hides the contradiction, while 128-bit exact rationals catch it.",
        expected_consistent: false,
        compare_f64: true,
        model: m,
    }
}

pub fn all_scenarios() -> Vec<Scenario> {
    vec![
        clinical_triage(),
        sensor_fusion_conflict(),
        physics_conservation_conflict(),
        f64_false_alarm(),
        f64_missed_contradiction(),
    ]
}
