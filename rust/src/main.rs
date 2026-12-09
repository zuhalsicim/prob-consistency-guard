#![forbid(unsafe_code)]

use std::env;
use std::fmt::Write as _;
use std::process::ExitCode;

use prob_consistency_guard::propagator::{propagate, propagate_f64, PropagationOutcome};
use prob_consistency_guard::scenarios::{all_scenarios, Scenario};

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn render_text(scenario: &Scenario, max_sweeps: usize) -> Result<(), String> {
    let outcome = propagate(&scenario.model, max_sweeps).map_err(|e| e.to_string())?;
    println!("=== {} ({}) ===", scenario.title, scenario.id);
    println!("{}", scenario.summary);
    match &outcome {
        PropagationOutcome::Consistent {
            bounds,
            sweeps,
            converged,
            steps,
        } => {
            println!(
                "Exact verdict: CONSISTENT (sweeps={sweeps}, converged={converged}, tightening_steps={})",
                steps.len()
            );
            for (node, iv) in scenario.model.nodes.iter().zip(bounds.iter()) {
                println!(
                    "  - {:28} [{}] -> {} ({:.6} .. {:.6})",
                    node.name,
                    node.module,
                    iv,
                    iv.lo.to_f64(),
                    iv.hi.to_f64()
                );
            }
        }
        PropagationOutcome::Inconsistent {
            sweeps, witness, ..
        } => {
            println!(
                "Exact verdict: INCONSISTENT (certified impossibility in {sweeps} sweep(s))"
            );
            println!(
                "  Conflicting node: {} -> empty interval {}",
                witness.conflicting_node_name, witness.empty_interval
            );
            println!(
                "  Causal conflict chain ({} step(s)):",
                witness.causal_chain.len()
            );
            for (idx, step) in witness.causal_chain.iter().enumerate() {
                println!(
                    "    {}. [sweep {}, module={}, rule={}] {}: {} -> {}",
                    idx + 1,
                    step.sweep,
                    step.module,
                    step.rule,
                    scenario.model.node_name(step.target),
                    step.before,
                    step.after
                );
            }
        }
    }

    if scenario.compare_f64 {
        let f64_out = propagate_f64(&scenario.model, max_sweeps);
        let exact_consistent = matches!(outcome, PropagationOutcome::Consistent { .. });
        let f64_label = if f64_out.consistent {
            "CONSISTENT"
        } else {
            "INCONSISTENT"
        };
        let discrepancy = if exact_consistent == f64_out.consistent {
            "MATCH"
        } else {
            "DISCREPANCY"
        };
        println!(
            "Naive f64 verdict: {f64_label} (sweeps={}) -> {discrepancy}",
            f64_out.sweeps
        );
    }
    println!();
    Ok(())
}

fn render_json(scenarios: &[Scenario], max_sweeps: usize) -> Result<String, String> {
    let mut out = String::from("{\n  \"scenarios\": [\n");
    for (s_idx, scenario) in scenarios.iter().enumerate() {
        let outcome = propagate(&scenario.model, max_sweeps).map_err(|e| e.to_string())?;
        let f64_out = if scenario.compare_f64 {
            Some(propagate_f64(&scenario.model, max_sweeps))
        } else {
            None
        };

        out.push_str("    {\n");
        let _ = writeln!(out, "      \"id\": {},", json_escape(scenario.id));
        let _ = writeln!(out, "      \"title\": {},", json_escape(scenario.title));
        match &outcome {
            PropagationOutcome::Consistent {
                bounds,
                sweeps,
                converged,
                steps,
            } => {
                out.push_str("      \"exact_verdict\": \"consistent\",\n");
                let _ = writeln!(out, "      \"sweeps\": {sweeps},");
                let _ = writeln!(out, "      \"converged\": {converged},");
                let _ = writeln!(out, "      \"tightening_steps\": {},", steps.len());
                out.push_str("      \"nodes\": [\n");
                for (n_idx, (node, iv)) in scenario.model.nodes.iter().zip(bounds.iter()).enumerate()
                {
                    let comma = if n_idx + 1 == bounds.len() { "" } else { "," };
                    let _ = writeln!(
                        out,
                        "        {{\"name\": {}, \"module\": {}, \"lo\": {}, \"hi\": {}}}{comma}",
                        json_escape(&node.name),
                        json_escape(&node.module),
                        json_escape(&iv.lo.to_string()),
                        json_escape(&iv.hi.to_string()),
                    );
                }
                out.push_str("      ]");
            }
            PropagationOutcome::Inconsistent {
                sweeps, witness, ..
            } => {
                out.push_str("      \"exact_verdict\": \"inconsistent\",\n");
                let _ = writeln!(out, "      \"sweeps\": {sweeps},");
                let _ = writeln!(
                    out,
                    "      \"conflicting_node\": {},",
                    json_escape(&witness.conflicting_node_name)
                );
                let _ = writeln!(
                    out,
                    "      \"empty_interval\": {{\"lo\": {}, \"hi\": {}}},",
                    json_escape(&witness.empty_interval.lo.to_string()),
                    json_escape(&witness.empty_interval.hi.to_string())
                );
                out.push_str("      \"causal_chain\": [\n");
                for (c_idx, step) in witness.causal_chain.iter().enumerate() {
                    let comma = if c_idx + 1 == witness.causal_chain.len() {
                        ""
                    } else {
                        ","
                    };
                    let _ = writeln!(
                        out,
                        "        {{\"sweep\": {}, \"module\": {}, \"rule\": {}, \"node\": {}, \"after\": {}}}{comma}",
                        step.sweep,
                        json_escape(&step.module),
                        json_escape(step.rule),
                        json_escape(scenario.model.node_name(step.target)),
                        json_escape(&step.after.to_string())
                    );
                }
                out.push_str("      ]");
            }
        }
        if let Some(f64_res) = f64_out {
            let f64_verdict = if f64_res.consistent {
                "consistent"
            } else {
                "inconsistent"
            };
            let _ = write!(
                out,
                ",\n      \"naive_f64_verdict\": {}",
                json_escape(f64_verdict)
            );
        }
        let trailing = if s_idx + 1 == scenarios.len() { "" } else { "," };
        let _ = writeln!(out, "\n    }}{trailing}");
    }
    out.push_str("  ]\n}");
    Ok(out)
}

fn print_usage() {
    println!("prob-consistency-guard: exact-rational modular probability consistency verifier");
    println!();
    println!("Usage:");
    println!("  prob-consistency-guard [--all] [--scenario <id>] [--json] [--list]");
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut json_mode = false;
    let mut selected: Option<String> = None;
    let mut list_only = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--all" => {}
            "--json" => json_mode = true,
            "--list" => list_only = true,
            "--help" | "-h" => {
                print_usage();
                return ExitCode::SUCCESS;
            }
            "--scenario" => {
                if i + 1 >= args.len() {
                    eprintln!("error: --scenario requires an identifier");
                    return ExitCode::FAILURE;
                }
                i += 1;
                selected = Some(args[i].clone());
            }
            other => {
                eprintln!("error: unrecognized argument: {other}");
                print_usage();
                return ExitCode::FAILURE;
            }
        }
        i += 1;
    }

    let scenarios = all_scenarios();
    if list_only {
        for s in &scenarios {
            println!("{:30} {}", s.id, s.title);
        }
        return ExitCode::SUCCESS;
    }

    let filtered: Vec<Scenario> = match selected {
        Some(id) => scenarios.into_iter().filter(|s| s.id == id).collect(),
        None => scenarios,
    };

    if filtered.is_empty() {
        eprintln!("error: no matching scenario found; run with --list to see available scenarios");
        return ExitCode::FAILURE;
    }

    let max_sweeps = 64;
    if json_mode {
        match render_json(&filtered, max_sweeps) {
            Ok(json) => {
                println!("{json}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        }
    } else {
        for scenario in &filtered {
            if let Err(err) = render_text(scenario, max_sweeps) {
                eprintln!("error: {err}");
                return ExitCode::FAILURE;
            }
        }
        ExitCode::SUCCESS
    }
}
