use crate::rational::{Interval, Rational};

/// Identifier of an event variable in a modular probabilistic network.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub usize);

/// Metadata for a probability event node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeSpec {
    pub id: NodeId,
    pub name: String,
    pub module: String,
}

/// Composable probabilistic constraints connecting event nodes across modules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Constraint {
    /// Direct marginal probability interval `P(node) ∈ bounds`.
    Prior {
        module: String,
        node: NodeId,
        bounds: Interval,
    },
    /// Logical conjunction `ab = a ∧ b` enforced via Fréchet-Hoeffding bounds
    /// and backward marginal tightening.
    And {
        module: String,
        a: NodeId,
        b: NodeId,
        ab: NodeId,
    },
    /// Logical disjunction `a_or_b = a ∨ b` enforced via Fréchet-Hoeffding bounds
    /// and backward marginal tightening.
    Or {
        module: String,
        a: NodeId,
        b: NodeId,
        a_or_b: NodeId,
    },
    /// Logical complement `not_a = ¬a`.
    Not {
        module: String,
        a: NodeId,
        not_a: NodeId,
    },
    /// Modular conditional bound `P(B | A) ∈ bounds` represented division-free as
    /// `bounds.lo * P(condition) ≤ P(target_and) ≤ bounds.hi * P(condition)`.
    /// Requires `0 ≤ bounds.lo` and `0 ≤ bounds.hi`.
    Conditional {
        module: String,
        condition: NodeId,
        target_and: NodeId,
        bounds: Interval,
    },
    /// Binary Law of Total Probability partition:
    /// `P(target | partition) ∈ given_a` and `P(target | ¬partition) ∈ given_not_a`.
    /// Uses tight affine endpoint evaluation to avoid interval dependency bloat.
    TotalProbability {
        module: String,
        partition: NodeId,
        target: NodeId,
        given_a: Interval,
        given_not_a: Interval,
    },
    /// General linear probability constraint `lower ≤ Σ c_i * P(node_i) ≤ upper`.
    /// Covers mutual exclusion (`P(A) + P(B) ≤ 1`), partitions (`Σ P(H_i) = 1`),
    /// and conservation budgets.
    LinearBound {
        module: String,
        terms: Vec<(Rational, NodeId)>,
        lower: Option<Rational>,
        upper: Option<Rational>,
    },
}

impl Constraint {
    pub fn module_name(&self) -> &str {
        match self {
            Self::Prior { module, .. }
            | Self::And { module, .. }
            | Self::Or { module, .. }
            | Self::Not { module, .. }
            | Self::Conditional { module, .. }
            | Self::TotalProbability { module, .. }
            | Self::LinearBound { module, .. } => module,
        }
    }

    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::Prior { .. } => "Prior",
            Self::And { .. } => "And",
            Self::Or { .. } => "Or",
            Self::Not { .. } => "Not",
            Self::Conditional { .. } => "Conditional",
            Self::TotalProbability { .. } => "TotalProbability",
            Self::LinearBound { .. } => "LinearBound",
        }
    }
}

/// Composed probabilistic constraint graph.
#[derive(Debug, Clone, Default)]
pub struct Model {
    pub name: String,
    pub nodes: Vec<NodeSpec>,
    pub constraints: Vec<Constraint>,
}

impl Model {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            nodes: Vec::new(),
            constraints: Vec::new(),
        }
    }

    pub fn add_node(&mut self, name: impl Into<String>, module: impl Into<String>) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(NodeSpec {
            id,
            name: name.into(),
            module: module.into(),
        });
        id
    }

    pub fn add_constraint(&mut self, constraint: Constraint) {
        self.constraints.push(constraint);
    }

    pub fn node_name(&self, id: NodeId) -> &str {
        &self.nodes[id.0].name
    }
}
