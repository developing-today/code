//! Schema-as-data for the ID → Bevy projection (design §1.2–§1.3).

use std::collections::BTreeMap;

/// Authority/data class for a predicate (design §1.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataClass {
    /// Journal-owned world state. Only this class is projected here.
    World,
    /// Bevy-owned presentation state; never journaled or projected.
    Presentation,
    /// Process-local Bevy state; never journaled or projected.
    Local,
}

impl DataClass {
    /// Whether predicates in this class are projected from the journal into Bevy.
    #[must_use]
    pub const fn is_projected(self) -> bool {
        matches!(self, Self::World)
    }
}

/// Supported projection rule for a schema component (design §1.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentRule {
    /// Journaled UTF-8 string projected verbatim.
    Name,
    /// Journaled two-element JSON array of numbers projected verbatim.
    Position2,
}

/// Classification and mapping for one predicate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PredicateRule {
    /// Data authority class.
    pub class: DataClass,
    /// Component mapping and value decoding rule.
    pub component: ComponentRule,
}

/// Predicate → component/data class/project rule table.
///
/// Missing entries intentionally have no fallback: projection ignores an
/// unclassified predicate (design §1.2 total, fail-closed classification).
#[derive(Debug, Clone, Default)]
pub struct BridgeSchema {
    rules: BTreeMap<String, PredicateRule>,
}

impl BridgeSchema {
    /// Create an empty schema.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a predicate's explicit authority and projection rule.
    pub fn register(&mut self, predicate: impl Into<String>, rule: PredicateRule) {
        self.rules.insert(predicate.into(), rule);
    }

    /// Look up an explicit classification; `None` means fail closed.
    #[must_use]
    pub fn rule(&self, predicate: &str) -> Option<PredicateRule> {
        self.rules.get(predicate).copied()
    }

    /// Number of explicitly classified predicates in this schema.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rules.len()
    }

    /// Whether this schema has no registered predicate rules.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Whether `predicate` has an explicit classification entry.
    #[must_use]
    pub fn contains(&self, predicate: &str) -> bool {
        self.rules.contains_key(predicate)
    }

    /// Whether `predicate` is explicitly classified as [`DataClass::World`].
    #[must_use]
    pub fn is_world_predicate(&self, predicate: &str) -> bool {
        self.rule(predicate)
            .is_some_and(|rule| rule.class.is_projected())
    }

    /// Registered predicates classified as [`DataClass::World`], in deterministic sorted order.
    #[must_use]
    pub fn world_predicates(&self) -> Vec<&str> {
        self.rules
            .iter()
            .filter_map(|(predicate, rule)| rule.class.is_projected().then_some(predicate.as_str()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{BridgeSchema, ComponentRule, DataClass, PredicateRule};

    #[test]
    fn data_class_projection_flag_matches_world_only() {
        assert!(DataClass::World.is_projected());
        assert!(!DataClass::Presentation.is_projected());
        assert!(!DataClass::Local.is_projected());
    }

    #[test]
    fn schema_queries_report_registered_and_world_predicates() {
        let mut schema = BridgeSchema::new();
        assert!(schema.is_empty());
        assert_eq!(schema.len(), 0);
        assert!(!schema.contains("position"));
        assert!(!schema.is_world_predicate("position"));

        schema.register(
            "position",
            PredicateRule {
                class: DataClass::World,
                component: ComponentRule::Position2,
            },
        );
        schema.register(
            "name",
            PredicateRule {
                class: DataClass::World,
                component: ComponentRule::Name,
            },
        );
        schema.register(
            "ui_label",
            PredicateRule {
                class: DataClass::Presentation,
                component: ComponentRule::Name,
            },
        );

        assert!(!schema.is_empty());
        assert_eq!(schema.len(), 3);
        assert!(schema.contains("ui_label"));
        assert!(schema.is_world_predicate("position"));
        assert!(!schema.is_world_predicate("ui_label"));
        assert_eq!(schema.world_predicates(), vec!["name", "position"]);
    }
}
