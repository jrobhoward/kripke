//! What a configuration file says, as parsed.

/// A place in the configuration file: line and column, both from 1, the
/// column counted in characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    /// The line, from 1.
    pub line: u32,
    /// The column, from 1, in characters.
    pub column: u32,
}

/// A name in the file and where it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    /// The name as written: an identifier, or for the left side of a
    /// constant entry an instance path such as `I!J!c`.
    pub text: String,
    /// Where it starts.
    pub pos: Pos,
}

/// A value a configuration can give: TLC accepts integers, strings,
/// booleans, model values and finite sets of these.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CfgValue {
    /// An integer literal. TLC's integers are 32-bit, and a configuration
    /// cannot write a negative one.
    Int(i32),
    /// A string literal, without escape sequences (TLC refuses them).
    Str(String),
    /// `TRUE` or `FALSE`.
    Bool(bool),
    /// Any other identifier: a model value of that name.
    ModelValue(String),
    /// `{v1, v2, ...}`, in the order written.
    Set(Vec<CfgValue>),
}

/// One entry of a `CONSTANT` or `CONSTANTS` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConstantEntry {
    /// `c = v`, `F(a, b) = v`, or `c = [M] v` for a constant of module `M`.
    Value {
        /// The constant or operator, possibly through instances (`I!c`).
        name: Name,
        /// The arguments of an operator definition `F(a, b) = v`; empty for
        /// a constant.
        args: Vec<CfgValue>,
        /// `M` in `c = [M] v`.
        module: Option<Name>,
        /// The value given.
        value: CfgValue,
    },
    /// `c <- d`, or `c <- [M] d` for a definition of module `M`: `c` is
    /// replaced by the definition `d` of the specification.
    Replace {
        /// What is replaced, possibly through instances (`I!c`).
        name: Name,
        /// `M` in `c <- [M] d`.
        module: Option<Name>,
        /// The definition that replaces it.
        with: Name,
    },
}

/// A whole configuration file.
///
/// Single-name entries (`INIT`, `NEXT`, `SPECIFICATION`, `VIEW`,
/// `SYMMETRY`, `ALIAS`, `_PERIODIC`, `_RL_REWARD`, `CHECK_DEADLOCK`) may
/// appear once; the lists collect every occurrence of their keyword in the
/// order written. Whether the names exist, and whether the checker supports
/// an entry, is decided later.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    /// `INIT`.
    pub init: Option<Name>,
    /// `NEXT`.
    pub next: Option<Name>,
    /// `SPECIFICATION`.
    pub specification: Option<Name>,
    /// `VIEW`.
    pub view: Option<Name>,
    /// `SYMMETRY`.
    pub symmetry: Option<Name>,
    /// `ALIAS`.
    pub alias: Option<Name>,
    /// `_PERIODIC` (TLC's experimental periodic check).
    pub periodic: Option<Name>,
    /// `_RL_REWARD` (TLC's experimental reinforcement-learning simulation).
    pub rl_reward: Option<Name>,
    /// `CHECK_DEADLOCK TRUE` or `FALSE`.
    pub check_deadlock: Option<bool>,
    /// `CONSTANT` and `CONSTANTS` entries.
    pub constants: Vec<ConstantEntry>,
    /// `INVARIANT` and `INVARIANTS`.
    pub invariants: Vec<Name>,
    /// `PROPERTY` and `PROPERTIES`.
    pub properties: Vec<Name>,
    /// `CONSTRAINT` and `CONSTRAINTS`.
    pub constraints: Vec<Name>,
    /// `ACTION_CONSTRAINT` and `ACTION_CONSTRAINTS`.
    pub action_constraints: Vec<Name>,
    /// `POSTCONDITION` and `POSTCONDITIONS`.
    pub postconditions: Vec<Name>,
    /// `_POSSIBLE` (TLC's experimental reachability check).
    pub possible: Vec<Name>,
}
