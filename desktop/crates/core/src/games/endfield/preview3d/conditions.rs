//! Comparisons of script variables with small numbers, and their combinations.

use std::collections::BTreeMap;

/// Values of script variables by [`identifier`].
pub type Values = BTreeMap<String, i32>;

/// A test of a script. A test this module does not understand stays unknown, also when it is negated:
/// an `else` of it must not turn anything on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Condition {
    Known(bool),
    Unknown,
}
