//! Comparisons of script variables with small numbers, and their combinations.

use std::{collections::BTreeMap, sync::Arc, sync::LazyLock};

use regex::Regex;

/// Values of script variables by [`identifier`].
pub type Values = BTreeMap<String, i32>;

const MAX_LENGTH: usize = 8192;
const MAX_TOKENS: usize = 512;
const MAX_VALUE: f64 = 64.;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Operator {
    Equal,
    NotEqual,
    Greater,
    GreaterEqual,
    Less,
    LessEqual,
}

impl Operator {
    fn parse(token: &str) -> Option<Self> {
        Some(match token {
            "==" => Self::Equal,
            "!=" => Self::NotEqual,
            ">" => Self::Greater,
            ">=" => Self::GreaterEqual,
            "<" => Self::Less,
            "<=" => Self::LessEqual,
            _ => return None,
        })
    }

    fn holds(self, left: i32, right: i32) -> bool {
        match self {
            Self::Equal => left == right,
            Self::NotEqual => left != right,
            Self::Greater => left > right,
            Self::GreaterEqual => left >= right,
            Self::Less => left < right,
            Self::LessEqual => left <= right,
        }
    }
}

/// A test of a script. A test this module does not understand stays unknown, also when it is negated:
/// the `else` of it must not turn anything on.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Condition {
    Known(bool),
    Unknown,
    Not(Arc<Condition>),
    All(Vec<Arc<Condition>>),
    Any(Vec<Arc<Condition>>),
    Compare { operator: Operator, id: Arc<str>, value: i32, name: Arc<str> },
}

/// What a variable is called in the script, without its namespace.
pub fn local_name(variable: &str) -> &str {
    let name = variable.strip_prefix('$').unwrap_or(variable);
    name.rsplit('\\').next().unwrap_or(name)
}

/// The full name of a variable. One without a namespace belongs to `scope`, the script it is in.
pub fn identifier(variable: &str, scope: &str) -> String {
    if variable.starts_with("$\\") {
        variable.to_lowercase()
    } else {
        format!("$\\{scope}\\{}", variable.strip_prefix('$').unwrap_or(variable)).to_lowercase()
    }
}

pub fn is_variable(text: &str) -> bool {
    text.strip_prefix('$').is_some_and(|name| !name.is_empty() && name.chars().all(is_name_character))
}

fn is_name_character(character: char) -> bool {
    character == '\\' || character == '_' || character.is_ascii_alphanumeric() || character >= '\u{80}'
}

pub fn is_lod(name: &str) -> bool {
    name.eq_ignore_ascii_case("lod") || name.eq_ignore_ascii_case("lod_level")
}

pub fn is_outfit(name: &str) -> bool {
    name.eq_ignore_ascii_case("outfit")
}

struct Parser<'a> {
    tokens: Vec<&'a str>,
    next: usize,
    scope: &'a str,
}

impl<'a> Parser<'a> {
    fn accept(&mut self, token: &str) -> bool {
        let found = self.tokens.get(self.next) == Some(&token);
        self.next += usize::from(found);
        found
    }

    fn take(&mut self) -> Option<&'a str> {
        let token = self.tokens.get(self.next).copied();
        self.next += 1;
        token
    }

    fn atom(&mut self) -> Option<Condition> {
        if self.accept("(") {
            let inner = self.expression()?;
            return self.accept(")").then_some(inner);
        }
        if self.accept("!") {
            return Some(Condition::Not(Arc::new(self.atom()?)));
        }
        let token = self.take()?;
        if token == "0" || token == "1" {
            return Some(Condition::Known(token == "1"));
        }
        if !is_variable(token) {
            return None;
        }
        // A variable alone means "not 0".
        let (mut operator, mut value) = (Operator::NotEqual, 0);
        if let Some(found) = self.tokens.get(self.next).and_then(|token| Operator::parse(token)) {
            self.next += 1;
            let sign = if self.accept("-") { -1 } else { 1 };
            let number = self.take()?;
            if !number.starts_with(|first: char| first.is_ascii_digit()) {
                return None;
            }
            let number: f64 = number.parse().ok().filter(|number| *number <= MAX_VALUE)?;
            (operator, value) = (found, sign * number as i32);
        }
        Some(Condition::Compare { operator, id: identifier(token, self.scope).into(), value, name: local_name(token).into() })
    }

    fn terms(&mut self, separator: &str, term: fn(&mut Self) -> Option<Condition>) -> Option<Vec<Arc<Condition>>> {
        let mut terms = vec![Arc::new(term(self)?)];
        while self.accept(separator) {
            terms.push(Arc::new(term(self)?));
        }
        Some(terms)
    }

    fn conjunction(&mut self) -> Option<Condition> {
        Some(single(self.terms("&&", Self::atom)?, Condition::All))
    }

    fn expression(&mut self) -> Option<Condition> {
        Some(single(self.terms("||", Self::conjunction)?, Condition::Any))
    }
}

fn single(mut terms: Vec<Arc<Condition>>, combine: fn(Vec<Arc<Condition>>) -> Condition) -> Condition {
    match terms.len() {
        1 => Arc::unwrap_or_clone(terms.remove(0)),
        _ => combine(terms),
    }
}

/// Reads comparisons of variables with small numbers and their Boolean combinations.
pub fn parse(source: &str, scope: &str) -> Condition {
    static OUTLINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^\$(?:\\[^\s]+\\)?outlinepass\s*&&\s*vb1->stride\s*==\s*[0-9]+$").unwrap());
    static TOKEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\$[\\A-Za-z0-9_\x{80}-\x{10ffff}]+|==|!=|>=|<=|&&|\|\||[0-9]+(?:\.0+)?|\S").unwrap()
    });
    if source.is_empty() || source.len() > MAX_LENGTH {
        return Condition::Unknown;
    }
    // Only the base pass is shown, never the game's outline replay.
    if OUTLINE.is_match(source) {
        return Condition::Known(false);
    }
    let tokens: Vec<_> = TOKEN.find_iter(source).map(|token| token.as_str()).collect();
    if tokens.len() > MAX_TOKENS {
        return Condition::Unknown;
    }
    let mut parser = Parser { tokens, next: 0, scope };
    match parser.expression() {
        Some(condition) if parser.next == parser.tokens.len() => condition,
        _ => Condition::Unknown,
    }
}

/// One open `if`: the condition of the current arm, and the tests of the arms so far.
pub struct Arm {
    pub guard: Arc<Condition>,
    pub test: Arc<Condition>,
    tests: Vec<Arc<Condition>>,
}

/// Takes an `if`, `elif`, `else if`, `else` or `endif` line.
pub fn branch(stack: &mut Vec<Arm>, line: &str, scope: &str) {
    static ELSE_IF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^else\s+if\b").unwrap());
    let line = ELSE_IF.replace(line, "elif");
    let (keyword, source) = line.split_once(char::is_whitespace).unwrap_or((&line, ""));
    if keyword.eq_ignore_ascii_case("endif") {
        stack.pop();
        return;
    }
    let mut tests = if keyword.eq_ignore_ascii_case("if") {
        Vec::new()
    } else {
        stack.pop().map(|arm| arm.tests).unwrap_or_else(|| vec![Arc::new(Condition::Unknown)])
    };
    let test = Arc::new(if keyword.eq_ignore_ascii_case("else") {
        Condition::Known(true)
    } else {
        parse(source.trim_start(), scope)
    });
    let guard = if tests.is_empty() {
        test.clone()
    } else {
        let earlier = Arc::new(Condition::Not(Arc::new(Condition::Any(tests.clone()))));
        Arc::new(Condition::All(vec![earlier, test.clone()]))
    };
    tests.push(test.clone());
    stack.push(Arm { guard, test, tests });
}

impl Condition {
    /// Whether the condition holds, or nothing when that depends on something unknown.
    /// `value` gets the identifier and the local name of a variable.
    pub fn evaluate(&self, value: &impl Fn(&str, &str) -> Option<i32>) -> Option<bool> {
        match self {
            Self::Known(known) => Some(*known),
            Self::Unknown => None,
            Self::Not(inner) => inner.evaluate(value).map(|result| !result),
            Self::All(terms) | Self::Any(terms) => {
                let all = matches!(self, Self::All(_));
                let mut unknown = false;
                for term in terms {
                    match term.evaluate(value) {
                        Some(result) if result != all => return Some(!all),
                        Some(_) => {}
                        None => unknown = true,
                    }
                }
                (!unknown).then_some(all)
            }
            Self::Compare { operator, id, value: right, name } => {
                value(id, name).map(|left| operator.holds(left, *right))
            }
        }
    }

    /// The result when the level of detail alone decides it. Index buffers are often bound once for all
    /// levels, with a separate UV override for `if $lod_level > 0`; ordinary outfit conditions must not
    /// take part in that.
    pub fn by_lod(&self, level: i32) -> Option<bool> {
        match self {
            Self::Known(known) => Some(*known),
            Self::Unknown => None,
            Self::Not(inner) => inner.by_lod(level).map(|result| !result),
            Self::All(terms) | Self::Any(terms) => {
                let results = terms.iter().map(|term| term.by_lod(level)).collect::<Option<Vec<_>>>()?;
                Some(if matches!(self, Self::All(_)) {
                    results.into_iter().all(|result| result)
                } else {
                    results.into_iter().any(|result| result)
                })
            }
            Self::Compare { operator, value, name, .. } => is_lod(name).then(|| operator.holds(level, *value)),
        }
    }

    /// The one value this condition allows for a variable. Several values in an `||` fix none.
    pub fn fixed_value(&self, is_wanted: fn(&str) -> bool) -> Option<i32> {
        match self {
            Self::Compare { operator: Operator::Equal, value, name, .. } if is_wanted(name) => Some(*value),
            Self::All(terms) => terms.iter().find_map(|term| term.fixed_value(is_wanted)),
            _ => None,
        }
    }

    /// Calls `visit` for every comparison in it.
    pub fn comparisons<'a>(&'a self, visit: &mut impl FnMut(&'a Arc<str>, &'a Arc<str>, Operator, i32)) {
        match self {
            Self::Known(_) | Self::Unknown => {}
            Self::Not(inner) => inner.comparisons(visit),
            Self::All(terms) | Self::Any(terms) => terms.iter().for_each(|term| term.comparisons(visit)),
            Self::Compare { operator, id, value, name } => visit(id, name, *operator, *value),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evaluate(source: &str, values: &[(&str, i32)]) -> Option<bool> {
        parse(source, "main.ini").evaluate(&|_, name| values.iter().find(|item| item.0 == name).map(|item| item.1))
    }

    #[test]
    fn a_test_nobody_understands_stays_unknown_when_negated() {
        assert_eq!(evaluate("$a == 1 && ($b || !$c)", &[("a", 1), ("b", 0), ("c", 0)]), Some(true));
        assert_eq!(evaluate("$a >= -1 && $b == 2.0", &[("a", -1), ("b", 2)]), Some(true));
        assert_eq!(evaluate("$a", &[]), None);
        // A known false decides an "and" whatever the rest is.
        assert_eq!(evaluate("$a && $b", &[("a", 0)]), Some(false));
        for source in ["time * 5 > 3", "$a == 65", "$a ==", "($a", "$a $b", ""] {
            assert_eq!(parse(source, ""), Condition::Unknown, "{source}");
        }
        assert_eq!(parse("$outlinepass && vb1->stride == 20", ""), Condition::Known(false));

        let mut stack = Vec::new();
        branch(&mut stack, "if time > 3", "");
        branch(&mut stack, "else", "");
        assert_eq!(stack[0].guard.evaluate(&|_, _| Some(1)), None);
        branch(&mut stack, "ENDIF", "");
        assert!(stack.is_empty());
    }

    #[test]
    fn arms_exclude_the_ones_before_them() {
        let mut stack = Vec::new();
        let holds = |stack: &[Arm], value: i32| stack[0].guard.evaluate(&|_, _| Some(value));
        branch(&mut stack, "if $style == 1", "x");
        branch(&mut stack, "else if $style >= 1", "x");
        assert_eq!([0, 1, 2].map(|value| holds(&stack, value)), [Some(false), Some(false), Some(true)]);
        branch(&mut stack, "else", "x");
        assert_eq!([0, 1, 2].map(|value| holds(&stack, value)), [Some(true), Some(false), Some(false)]);
    }

    #[test]
    fn names_belong_to_their_script_unless_they_say_otherwise() {
        assert_eq!(identifier("$Hat", "Modules/A.efvk"), "$\\modules/a.efvk\\hat");
        assert_eq!(identifier("$\\Shared\\Hat", "a"), "$\\shared\\hat");
        assert_eq!(local_name("$\\Shared\\Hat"), "Hat");
        assert_eq!(parse("$lod_level == 2 && $Outfit == 1", "").fixed_value(is_outfit), Some(1));
        assert_eq!(parse("$outfit == 2 || $outfit == 1", "").fixed_value(is_outfit), None);
        assert_eq!(parse("$lod > 0 && $lod_level < 3", "").by_lod(2), Some(true));
        assert_eq!(parse("$lod > 0 && $hat", "").by_lod(2), None);
    }
}
