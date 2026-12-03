//! Evaluating expressions to values.
//!
//! An expression is evaluated in an environment of bound parameters and a
//! context of variables: the current state, and for an action the next
//! state (possibly still being built, so a primed variable may not have a
//! value yet). Operator arguments are passed by name: an argument that is
//! not constant is bound as a thunk evaluated where it is used, so that
//! `Op(e) == e'` primes `e` as TLA+ says. A `LET` definition without
//! parameters is bound the same way where the `LET` is entered, as TLC
//! binds it to a `LazyValue`. A thunk keeps its value once computed where
//! the value cannot change ([`Model::force`]).
//!
//! Values are made in the arena of the evaluation's frames ([`Frames`]),
//! which lives as long as the values `'v` (DESIGN.md, "Values in
//! arenas").

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::ops::ControlFlow;
use std::ptr;

use bumpalo::collections::Vec as BumpVec;
use kripke_ir::{
    Arg, Bound, BuiltIn, DeclId, DefId, Expr, ExprKind, Level, Loc, OpRef, ParamId, Subst,
};
use std::fmt;

use kripke_value::{
    BOOLEAN, Bump, Fields, FilterTest, Lambda, LambdaBody, LazySet, Pairs, Refused, Symbol, Value,
    ValueError, Values, cardinality, contains_blaming, elements, elements_in_tlc_order,
    for_each_combination, model_type, tlc_cmp, tlc_eq, tlc_eq_blaming, tlc_equals_blaming,
    try_sort,
};

use crate::error::{EvalError, Fail, Raised};
use crate::model::{ConstBinding, Model, Override, Point};
use crate::stdlib::{self, StdOp};

/// What a parameter is bound to.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Binding<'a, 'v> {
    /// A value.
    Value(Value<'v>),
    /// An argument passed by name, or a `LET` definition without
    /// parameters: the expression and the innermost frame of its
    /// environment, in the same [`Frames`].
    Thunk(&'a Expr, u32),
    /// An operator passed as an argument.
    Op(OpRef),
    /// The name of a recursive function inside its own definition.
    FcnDef(DefId),
}

/// What a frame binds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Key {
    /// A parameter or bound variable.
    Param(ParamId),
    /// A `LET` definition without parameters.
    Let(DefId),
    /// The value `@` stands for.
    At,
    /// An instantiated module's constant or variable, under an
    /// `INSTANCE`'s substitution.
    Decl(DeclId),
}

/// A binding and the frame below it (its index plus one, 0 for none):
/// what a split action keeps of the environment it was split in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Link<'a, 'v> {
    pub(crate) key: Key,
    pub(crate) binding: Binding<'a, 'v>,
    pub(crate) next: u32,
}

#[derive(Debug, Clone, Copy)]
struct Frame<'a, 'v> {
    link: Link<'a, 'v>,
    /// A thunk's value once kept ([`Model::force`]).
    kept: Option<Value<'v>>,
}

/// The frames of one evaluation: a successor walk, an invariant, a
/// constant, and the arena its values are made in. A frame is pushed
/// where a name is bound and taken off when the expression it was bound
/// for is evaluated, so a frame costs no allocation of its own, as an
/// `Arc` a frame did (127 million frames on a one-worker run of
/// `DrF_Vac_Leased`). An environment is an index into them; frames above
/// it belong to evaluations nested inside it, which end first.
#[derive(Debug)]
pub(crate) struct Frames<'a, 'v> {
    /// Where values are made.
    pub(crate) arena: &'v Bump,
    /// The frames of the environment the action being walked was split
    /// in, read in place as the first indices: copying them for each
    /// action of each state took a tenth of a `DrR_Vac_Failback` run.
    base: Cell<&'a [Link<'a, 'static>]>,
    /// Values kept for the base's thunks in this walk, by frame index.
    base_kept: RefCell<BumpVec<'v, (usize, Value<'v>)>>,
    /// The frames pushed above the base.
    frames: RefCell<BumpVec<'v, Frame<'a, 'v>>>,
    /// The variables of each `UNCHANGED` being walked, and those it gave
    /// values to, innermost last ([`Model::unchanged`]).
    pub(crate) slots: RefCell<BumpVec<'v, usize>>,
    /// The values of definitions without parameters kept while the state
    /// evaluated stays the same ([`Model::memoizable`]): set for each subset
    /// a large `SUBSET`'s quantifier, filter or `CHOOSE` tests.
    memo: Option<&'v dyn Memo<'v>>,
    /// The values of definitions without parameters kept while an
    /// action's walk goes through a variable's next values (`x' \in S`),
    /// innermost loop's last ([`Frames::begin_loop`]).
    loop_kept: RefCell<BumpVec<'v, ((DefId, bool), Value<'v>)>>,
    /// The innermost such loop, `None` outside one.
    in_loop: Cell<Option<Loop<'v>>>,
}

/// An action's loop over a variable's next values, for
/// [`Frames::loop_kept`]: the state walked from and the next values being
/// given (by address: an evaluation of another state keeps nothing), and
/// which of them were given when it began.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Loop<'v> {
    cur: usize,
    next: usize,
    given: &'v [bool],
}

/// Where [`Frames::end_loop`] goes back to.
#[derive(Debug, Clone, Copy)]
#[must_use]
pub(crate) struct LoopMark<'v> {
    kept: usize,
    outer: Option<Loop<'v>>,
}

/// Values of definitions kept across evaluations of one state, by
/// definition and whether it was evaluated primed.
pub(crate) trait Memo<'v>: fmt::Debug {
    fn get(&self, key: (DefId, bool)) -> Option<Value<'v>>;
    fn put(&self, key: (DefId, bool), value: &Value<'v>);
}

/// A [`Memo`] whose values are copied into an arena that outlives the
/// evaluations reading them (a subset's scratch arena is emptied after it).
#[derive(Debug)]
pub(crate) struct OuterMemo<'o> {
    arena: &'o Bump,
    kept: RefCell<HashMap<(DefId, bool), Value<'o>>>,
}

impl<'o> OuterMemo<'o> {
    pub(crate) fn new(arena: &'o Bump) -> Self {
        Self {
            arena,
            kept: RefCell::new(HashMap::new()),
        }
    }
}

impl<'o: 'v, 'v> Memo<'v> for OuterMemo<'o> {
    fn get(&self, key: (DefId, bool)) -> Option<Value<'v>> {
        self.kept.borrow().get(&key).copied()
    }

    fn put(&self, key: (DefId, bool), value: &Value<'v>) {
        let kept = value.copied(&self.arena, None);
        self.kept.borrow_mut().insert(key, kept);
    }
}

/// The [`Memo`] of an evaluation around a scratch arena, for the one in it.
#[derive(Debug)]
struct ThroughMemo<'o> {
    /// The arena `outer`'s evaluation makes values in.
    arena: &'o Bump,
    outer: &'o dyn Memo<'o>,
}

impl<'o: 'v, 'v> Memo<'v> for ThroughMemo<'o> {
    fn get(&self, key: (DefId, bool)) -> Option<Value<'v>> {
        self.outer.get(key)
    }

    fn put(&self, key: (DefId, bool), value: &Value<'v>) {
        self.outer.put(key, &value.copied(&self.arena, None));
    }
}

impl<'a, 'v> Frames<'a, 'v> {
    /// No frames, values made in `arena`.
    pub(crate) fn new(arena: &'v Bump) -> Self {
        Self {
            arena,
            base: Cell::new(&[]),
            base_kept: RefCell::new(BumpVec::new_in(arena)),
            frames: RefCell::new(BumpVec::with_capacity_in(64, arena)),
            slots: RefCell::new(BumpVec::new_in(arena)),
            memo: None,
            loop_kept: RefCell::new(BumpVec::new_in(arena)),
            in_loop: Cell::new(None),
        }
    }

    /// Begins an action's loop over a variable's next values from state
    /// `cur`, `next` holding those given so far: until
    /// [`Frames::end_loop`], a definition without parameters or effects
    /// keeps its value where it reads only the state and the next values
    /// given before the loop.
    pub(crate) fn begin_loop(&self, cur: &[Value<'v>], next: &[Option<Value<'v>>]) -> LoopMark<'v> {
        let given = self
            .arena
            .alloc_slice_fill_iter(next.iter().map(Option::is_some));
        let outer = self.in_loop.replace(Some(Loop {
            cur: cur.as_ptr().addr(),
            next: next.as_ptr().addr(),
            given,
        }));
        LoopMark {
            kept: self.loop_kept.borrow().len(),
            outer,
        }
    }

    /// Ends the loop `mark` began: what it kept goes.
    pub(crate) fn end_loop(&self, mark: LoopMark<'v>) {
        self.loop_kept.borrow_mut().truncate(mark.kept);
        self.in_loop.set(mark.outer);
    }

    /// No frames, values made in `arena`, definitions' values kept in
    /// `memo` while the state stays the same.
    pub(crate) fn with_memo(arena: &'v Bump, memo: &'v dyn Memo<'v>) -> Self {
        Self {
            memo: Some(memo),
            ..Self::new(arena)
        }
    }

    /// Frames of `links`, as an action was split, read in place, each
    /// thunk without a value: an action's frames serve every state it is
    /// taken from, and a thunk's value is kept only for one.
    pub(crate) fn reset(&self, links: &'a [Link<'a, 'static>]) {
        self.base.set(links);
        self.base_kept.borrow_mut().clear();
        self.frames.borrow_mut().clear();
    }

    /// Frames of `links`, taken from [`Frames::links`] of other frames,
    /// pushed in order onto these, which have none: each keeps its index.
    fn restore(&self, links: &[Link<'a, 'v>]) {
        for &link in links {
            self.push(link);
        }
    }

    /// The frames below `top` in new ones whose values are made in
    /// `scratch`, each at its index, with the values kept so far.
    fn carried<'s>(
        &self,
        top: u32,
        scratch: &'s Bump,
        memo: Option<&'s dyn Memo<'s>>,
    ) -> Frames<'a, 's>
    where
        'v: 's,
    {
        let frames = Frames {
            memo,
            ..Frames::new(scratch)
        };
        for (i, link) in self.links(top).into_iter().enumerate() {
            frames.push(link);
            if let Some(v) = self.kept(i) {
                frames.keep(i, v);
            }
        }
        frames.in_loop.set(self.in_loop.get());
        frames
            .loop_kept
            .borrow_mut()
            .extend(self.loop_kept.borrow().iter().copied());
        frames
    }

    /// Keeps what `inner`, made by [`Frames::carried`] of the frames below
    /// `top`, has kept since, copied into this arena. A value holding a set
    /// filter's predicate cannot leave the arena it was made in.
    fn keep_from(&self, inner: &Frames<'a, '_>, top: u32) {
        for i in 0..top as usize {
            if self.kept(i).is_none()
                && let Some(v) = inner.kept(i)
                && !v.holds_filter()
            {
                self.keep(i, v.copied(&self.arena, None));
            }
        }
        let mut kept = self.loop_kept.borrow_mut();
        let known = kept.len();
        for (key, v) in inner.loop_kept.borrow().iter().skip(known) {
            kept.push((*key, v.copied(&self.arena, None)));
        }
    }

    /// The frames below `top`, as links.
    pub(crate) fn links(&self, top: u32) -> Vec<Link<'a, 'v>> {
        let base: &[Link<'a, 'v>] = self.base.get();
        let frames = self.frames.borrow();
        base.iter()
            .copied()
            .chain(frames.iter().map(|f| f.link))
            .take(top as usize)
            .collect()
    }

    /// The innermost binding of `key` from frame `top - 1` down, and its
    /// frame's index.
    fn lookup(&self, top: u32, key: Key) -> Option<(usize, Binding<'a, 'v>)> {
        let (base, frames) = (self.base.get(), self.frames.borrow());
        let mut at = top as usize;
        while let Some(i) = at.checked_sub(1) {
            let link: Link<'a, 'v> = match base.get(i) {
                Some(link) => *link,
                None => frames.get(i - base.len())?.link,
            };
            if link.key == key {
                return Some((i, link.binding));
            }
            at = link.next as usize;
        }
        None
    }

    /// The value kept for the thunk of frame `i`.
    fn kept(&self, i: usize) -> Option<Value<'v>> {
        let base = self.base.get().len();
        match i.checked_sub(base) {
            None => self
                .base_kept
                .borrow()
                .iter()
                .find(|(j, _)| *j == i)
                .map(|(_, v)| *v),
            Some(j) => self.frames.borrow().get(j).and_then(|f| f.kept),
        }
    }

    /// Keeps `value` for the thunk of frame `i`.
    fn keep(&self, i: usize, value: Value<'v>) {
        let base = self.base.get().len();
        match i.checked_sub(base) {
            None => self.base_kept.borrow_mut().push((i, value)),
            Some(j) => {
                if let Some(f) = self.frames.borrow_mut().get_mut(j)
                    && f.kept.is_none()
                {
                    f.kept = Some(value);
                }
            }
        }
    }

    fn len(&self) -> u32 {
        let len = self.base.get().len() + self.frames.borrow().len();
        u32::try_from(len).unwrap_or(u32::MAX)
    }

    /// Takes off the frames pushed since [`Frames::len`] was `mark`; no
    /// environment of them is used again.
    fn truncate(&self, mark: u32) {
        let above = (mark as usize).saturating_sub(self.base.get().len());
        self.frames.borrow_mut().truncate(above);
    }

    fn push(&self, link: Link<'a, 'v>) -> u32 {
        let mut frames = self.frames.borrow_mut();
        frames.push(Frame { link, kept: None });
        let len = self.base.get().len() + frames.len();
        u32::try_from(len).unwrap_or(u32::MAX)
    }
}

/// The names in scope: the frames and the innermost frame's index plus
/// one, 0 for none.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Env<'f, 'a, 'v> {
    pub(crate) frames: &'f Frames<'a, 'v>,
    pub(crate) top: u32,
}

impl<'f, 'a, 'v> Env<'f, 'a, 'v> {
    pub(crate) fn new(frames: &'f Frames<'a, 'v>, top: u32) -> Self {
        Self { frames, top }
    }

    /// Where values are made.
    pub(crate) fn arena(self) -> &'v Bump {
        self.frames.arena
    }

    fn push(self, key: Key, binding: Binding<'a, 'v>) -> Self {
        let top = self.frames.push(Link {
            key,
            binding,
            next: self.top,
        });
        Self {
            frames: self.frames,
            top,
        }
    }

    pub(crate) fn bind(self, param: ParamId, binding: Binding<'a, 'v>) -> Self {
        self.push(Key::Param(param), binding)
    }

    fn bind_at(self, value: Value<'v>) -> Self {
        self.push(Key::At, Binding::Value(value))
    }

    /// The environment a thunk was made in.
    pub(crate) fn at(self, top: u32) -> Self {
        Self {
            frames: self.frames,
            top,
        }
    }

    /// The innermost binding of `key`, and its frame's index.
    fn lookup(self, key: Key) -> Option<(usize, Binding<'a, 'v>)> {
        self.frames.lookup(self.top, key)
    }

    pub(crate) fn lookup_binding(self, param: ParamId) -> Option<Binding<'a, 'v>> {
        self.lookup(Key::Param(param)).map(|(_, b)| b)
    }

    /// The binding of the `LET` definition `d` without parameters, if the
    /// environment has one ([`Model::bind_lets`]).
    pub(crate) fn lookup_let(self, d: DefId) -> Option<Binding<'a, 'v>> {
        self.lookup(Key::Let(d)).map(|(_, b)| b)
    }

    fn lookup_at(self) -> Option<Value<'v>> {
        match self.lookup(Key::At) {
            Some((_, Binding::Value(v))) => Some(v),
            _ => None,
        }
    }

    /// Where the frames end now, for [`Env::end`].
    pub(crate) fn mark(self) -> u32 {
        self.frames.len()
    }

    /// Takes off the frames pushed since `mark`.
    pub(crate) fn end(self, mark: u32) {
        self.frames.truncate(mark);
    }
}

/// Called with each binding of a quantifier's variables: the environment
/// and the bound values in order; breaks to stop.
pub(crate) type OnBinding<'c, 'f, 'a, 'v, B> =
    dyn FnMut(Env<'f, 'a, 'v>, &[Value<'v>]) -> Result<ControlFlow<B>, Fail> + 'c;

/// A walk over a quantifier's bindings ([`Model::for_each_binding`]).
pub(crate) struct Walk<'w, 'c, 'f, 'a, 'v, B> {
    /// Whether each binding's frames stay after `f`.
    keep: bool,
    /// The values bound so far, in order.
    values: Vec<Value<'v>>,
    f: &'w mut OnBinding<'c, 'f, 'a, 'v, B>,
}

/// The kind of a scalar value, for [`Model::select`]'s fast path: `None`
/// for any other value.
fn scalar_kind(v: &Value<'_>) -> Option<u8> {
    match v {
        Value::Int(_) => Some(0),
        Value::Str(_) => Some(1),
        Value::Bool(_) => Some(2),
        Value::Model { typ, .. } => Some(3 + typ.unwrap_or(0)),
        _ => None,
    }
}

/// The union of two normalized lists of elements, merged: what
/// normalizing the two together gives, the left one's element kept of two
/// equal ones, as the stable sort keeps it. `None` when two elements
/// cannot be compared, or compare equal without being equal, for the
/// caller to normalize them as before and report its error.
fn merged<'v>(xs: &[Value<'v>], ys: &[Value<'v>], arena: &'v Bump) -> Option<&'v [Value<'v>]> {
    let mut out = Values::with_capacity_in(xs.len() + ys.len(), arena);
    let (mut i, mut j) = (0, 0);
    while let (Some(x), Some(y)) = (xs.get(i), ys.get(j)) {
        match tlc_cmp(x, y, arena).ok()? {
            Ordering::Less => {
                out.push(*x);
                i += 1;
            }
            Ordering::Greater => {
                out.push(*y);
                j += 1;
            }
            Ordering::Equal => {
                if !tlc_eq(x, y, arena).ok()? {
                    return None;
                }
                out.push(*x);
                i += 1;
                j += 1;
            }
        }
    }
    out.extend_from_slice(xs.get(i..).unwrap_or_default());
    out.extend_from_slice(ys.get(j..).unwrap_or_default());
    Some(out.into_bump_slice())
}

/// `key`'s place among `sorted` by `tlc_cmp`: `Ok(Ok(i))` found at `i`,
/// `Ok(Err(_))` absent, `Err` a comparison that errs.
fn binary_search<'v>(
    sorted: &[Value<'v>],
    key: &Value<'v>,
    arena: &'v Bump,
) -> Result<Result<usize, usize>, ValueError> {
    let (mut lo, mut hi) = (0, sorted.len());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match tlc_cmp(&sorted[mid], key, arena)? {
            Ordering::Less => lo = mid + 1,
            Ordering::Greater => hi = mid,
            Ordering::Equal => return Ok(Ok(mid)),
        }
    }
    Ok(Err(lo))
}

/// Two scalars of one kind equal.
fn scalar_eq(a: &Value<'_>, b: &Value<'_>) -> bool {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Model { name: x, .. }, Value::Model { name: y, .. }) => x == y,
        _ => false,
    }
}

/// The most operators with parameters, and functions applied lazily, that
/// one evaluation nests: past it the recursion is an error, as TLC's
/// stack overflow is. A debug build's frames are several times larger.
/// What is between two applications (quantifiers, set constructors, `IF`)
/// takes stack the count does not see, so the stack used is checked too
/// ([`StackShare`]).
const MAX_DEPTH: u32 = if cfg!(debug_assertions) {
    1_000
} else {
    10_000
};

/// The stack a thread is taken to have until [`set_thread_stack`] says:
/// Rust's default for the threads it starts.
const DEFAULT_STACK: usize = 2 << 20;

/// How much of its thread's stack one evaluation may use: three quarters
/// of it, the rest left for what runs between two applications and for
/// what was on the stack before the evaluation.
#[derive(Clone, Copy)]
struct StackShare {
    /// Where the stack was at the evaluation's outermost application. The
    /// use is measured from there, not from the thread's start, so that
    /// the same evaluation is refused at the same depth on any thread.
    base: usize,
    /// The bytes an evaluation may use from there.
    budget: usize,
}

thread_local! {
    static DEPTH: Cell<u32> = const { Cell::new(0) };
    static STACK: Cell<StackShare> = const {
        Cell::new(StackShare {
            base: 0,
            budget: DEFAULT_STACK / 4 * 3,
        })
    };
}

/// Where the calling frame is on its thread's stack.
#[inline(always)]
fn stack_place() -> usize {
    let here = 0_u8;
    ptr::from_ref(&here).addr()
}

/// Says that the calling thread's stack is `bytes` long: an evaluation on
/// it then refuses a recursion as an error once it has used three quarters
/// of that, rather than overflowing the stack, which would end the
/// process. A thread that never says is taken to have Rust's default,
/// 2 MB.
pub fn set_thread_stack(bytes: usize) {
    let mut stack = STACK.get();
    stack.budget = bytes / 4 * 3;
    STACK.set(stack);
}

/// One level of [`MAX_DEPTH`], left when dropped.
pub(crate) struct Depth;

impl Depth {
    #[inline]
    pub(crate) fn enter(loc: Option<&Loc>) -> Result<Self, Fail> {
        let here = stack_place();
        let n = DEPTH.get() + 1;
        let mut stack = STACK.get();
        if n == 1 {
            stack.base = here;
            STACK.set(stack);
        }
        if n > MAX_DEPTH || stack.base.abs_diff(here) > stack.budget {
            return Err(Self::too_deep(n, loc));
        }
        DEPTH.set(n);
        Ok(Self)
    }

    /// The error of a recursion `n` applications deep: past the count, or
    /// past the evaluation's share of its thread's stack.
    #[cold]
    #[inline(never)]
    fn too_deep(n: u32, loc: Option<&Loc>) -> Fail {
        let what = if n > MAX_DEPTH {
            format!("operators applied more than {MAX_DEPTH} deep")
        } else {
            "operators applied until most of the stack was used".to_owned()
        };
        EvalError::eval(
            format!(
                "{what}, a recursion that would overflow the stack (TLC overflows its own sooner)"
            ),
            loc,
        )
    }
}

impl Drop for Depth {
    fn drop(&mut self) {
        DEPTH.set(DEPTH.get().saturating_sub(1));
    }
}

/// Whether `e` reads parameter `p`, `LET` definitions in it included.
fn reads_param(e: &Expr, p: ParamId) -> bool {
    let arg = |a: &Arg| match a {
        Arg::Expr(x) => reads_param(x, p),
        Arg::Op { op, .. } => *op == OpRef::Param(p),
    };
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Decimal { .. } | ExprKind::Str(_) => false,
        ExprKind::Apply { op, args, bounds } => {
            *op == OpRef::Param(p)
                || args.iter().any(arg)
                || bounds
                    .iter()
                    .any(|b| b.domain.as_ref().is_some_and(|d| reads_param(d, p)))
        }
        // A `LET`'s definitions are looked at by the caller's spec only
        // through their uses: any `LET` counts as reading `p`.
        ExprKind::Let { .. } => true,
        ExprKind::Label { body, .. } => reads_param(body, p),
        ExprKind::At { base, path } => reads_param(base, p) || reads_param(path, p),
        ExprKind::SubstIn { substs, body } => {
            substs.iter().any(|s| arg(&s.with)) || reads_param(body, p)
        }
    }
}

/// A thunk of `e` in `env`, its value not yet computed.
pub(crate) fn thunk<'a, 'v>(e: &'a Expr, env: Env<'_, 'a, 'v>) -> Binding<'a, 'v> {
    Binding::Thunk(e, env.top)
}

/// The variables of one state: all of them, some (a state being built),
/// or none (a constant expression).
#[derive(Debug, Clone, Copy)]
pub(crate) enum Vars<'s, 'v> {
    Full(&'s [Value<'v>]),
    Partial(&'s [Option<Value<'v>>]),
    Absent,
}

impl<'v> Vars<'_, 'v> {
    fn get(self, slot: usize) -> Option<Value<'v>> {
        match self {
            Self::Full(values) => values.get(slot).copied(),
            Self::Partial(values) => values.get(slot).copied().flatten(),
            Self::Absent => None,
        }
    }
}

/// The states variables are read from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ctx<'s, 'v> {
    pub(crate) cur: Vars<'s, 'v>,
    pub(crate) next: Vars<'s, 'v>,
    /// Inside a prime: variables read the next state.
    pub(crate) primed: bool,
}

impl Ctx<'_, '_> {
    pub(crate) const CONSTANT: Ctx<'static, 'static> = Ctx {
        cur: Vars::Absent,
        next: Vars::Absent,
        primed: false,
    };
}

/// `items` with the one at `i` replaced by `new`, in `arena`.
fn replaced<'v>(arena: &'v Bump, items: &[Value<'v>], i: usize, new: Value<'v>) -> &'v [Value<'v>] {
    arena.alloc_slice_fill_iter(
        items
            .iter()
            .enumerate()
            .map(|(j, v)| if j == i { new } else { *v }),
    )
}

pub(crate) fn arg_expr(arg: &Arg) -> Result<&Expr, Fail> {
    match arg {
        Arg::Expr(e) => Ok(e),
        Arg::Op { loc, .. } => Err(EvalError::unsupported(
            "an operator where a value is expected",
            loc.as_ref(),
        )),
    }
}

impl Model {
    /// Evaluates `e` to a value.
    pub(crate) fn eval<'a, 'v>(
        &'a self,
        e: &'a Expr,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Value<'v>, Fail> {
        let loc = e.loc.as_ref();
        match &e.kind {
            ExprKind::Num(n) => i32::try_from(*n).map(Value::Int).map_err(|_| {
                EvalError::eval(format!("integer {n} is past TLC's 32-bit integers"), loc)
            }),
            ExprKind::Str(s) => Ok(Value::Str(self.literals[s.index()])),
            ExprKind::Decimal { .. } => Err(EvalError::unsupported("real numbers", loc)),
            ExprKind::Label { body, .. } => self.eval(body, env, ctx),
            ExprKind::Let { defs, body } => {
                let mark = env.mark();
                let value = self.eval(body, self.bind_lets(defs, env), ctx);
                env.end(mark);
                value
            }
            ExprKind::At { .. } => env
                .lookup_at()
                .ok_or_else(|| EvalError::eval("@ outside an EXCEPT", loc)),
            ExprKind::SubstIn { substs, body } => {
                let mark = env.mark();
                let value = self.eval(body, Self::substitute(substs, env), ctx);
                env.end(mark);
                value
            }
            ExprKind::Apply { op, args, bounds } => {
                // A constant subexpression evaluated once, as TLC's are.
                if e.level == Some(Level::Constant)
                    && !(args.is_empty() && bounds.is_empty())
                    && let Some(slot) = self.folded.slot(e)
                {
                    if let Some(v) = slot.get() {
                        return Ok(*v);
                    }
                    let v = self.apply(*op, args, bounds, e, env, ctx)?;
                    if !v.holds_filter() {
                        let _ = slot.set(self.keep_value(&v));
                    }
                    return Ok(v);
                }
                self.apply(*op, args, bounds, e, env, ctx)
            }
        }
    }

    pub(crate) fn eval_bool<'a, 'v>(
        &'a self,
        e: &'a Expr,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<bool, Fail> {
        match self.eval(e, env, ctx)? {
            Value::Bool(b) => Ok(b),
            // TLC's words, with the expression's semantic node: a numeral
            // as itself, anything else as its place.
            _ => {
                let node = match (&e.kind, e.loc.as_ref()) {
                    (ExprKind::Num(n), _) => n.to_string(),
                    (_, Some(at)) => at.to_string(),
                    (_, None) => String::new(),
                };
                Err(EvalError::raised(
                    format!("TLC expected a boolean value, but did not find one. {node}"),
                    None,
                    Raised::Evaluator,
                ))
            }
        }
    }

    /// An `IF`'s condition `e`, with TLC's words for one that is no
    /// boolean, placed at the `IF` (`at`) as TLC places it.
    pub(crate) fn condition<'a, 'v>(
        &'a self,
        e: &'a Expr,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        at: Option<&Loc>,
    ) -> Result<bool, Fail> {
        match self.eval(e, env, ctx)? {
            Value::Bool(b) => Ok(b),
            other => Err(EvalError::raised(
                format!(
                    "A non-boolean expression ({}) was used as the condition of an IF.",
                    a_kind(&other)
                ),
                at,
                Raised::EvaluatorAt,
            )),
        }
    }

    /// Operand `i` of the boolean operator `b`, with TLC's words for one
    /// that is no boolean: at the whole expression (`at`) for `~`, `/\\`,
    /// `\\/`, `=>` and `<=>`, and at the item for a list's item.
    #[allow(clippy::too_many_arguments)]
    fn logic_operand<'a, 'v>(
        &'a self,
        b: BuiltIn,
        arg: &'a Arg,
        i: usize,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        at: Option<&Loc>,
    ) -> Result<bool, Fail> {
        let value = self.arg_value(arg, env, ctx)?;
        if let Value::Bool(x) = value {
            return Ok(x);
        }
        let kind = a_kind(&value);
        let side = if i == 0 { "P" } else { "Q" };
        let (message, by) = match b {
            BuiltIn::Not => (
                format!("Attempted to apply the operator ~ to a non-boolean\n({kind})"),
                Raised::EvaluatorAt,
            ),
            BuiltIn::And | BuiltIn::Or | BuiltIn::Implies => {
                let op = match b {
                    BuiltIn::And => "/\\",
                    BuiltIn::Or => "\\/",
                    _ => "=>",
                };
                (
                    format!("Attempted to evaluate an expression of form P {op} Q when {side} was\n{kind}."),
                    Raised::EvaluatorAt,
                )
            }
            BuiltIn::Equiv => (
                "Attempted to evaluate an expression of form P <=> Q when P or Q was not a boolean."
                    .to_owned(),
                Raised::EvaluatorAt,
            ),
            _ => {
                let list = if b == BuiltIn::ConjList {
                    "conjunction"
                } else {
                    "disjunction"
                };
                // TLC prints the item's semantic node: a numeral as
                // itself, anything else as its place.
                let item = arg_expr(arg)?;
                let node = match (&item.kind, item.loc.as_ref()) {
                    (ExprKind::Num(n), _) => n.to_string(),
                    (_, Some(at)) => at.to_string(),
                    (_, None) => value.show(&self.symbols).to_string(),
                };
                (
                    format!(
                        "A non-boolean expression ({kind}) was used as a formula in a {list}.\n{node}"
                    ),
                    Raised::Evaluator,
                )
            }
        };
        Err(EvalError::raised(message, at, by))
    }

    fn arg_bool<'a, 'v>(
        &'a self,
        arg: &'a Arg,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<bool, Fail> {
        self.eval_bool(arg_expr(arg)?, env, ctx)
    }

    /// The body of a quantifier or `CHOOSE` as a boolean, TLC's error for
    /// one that is no boolean naming the whole expression (`at`).
    fn body_bool<'a, 'v>(
        &'a self,
        body: &'a Arg,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        at: Option<&Loc>,
    ) -> Result<bool, Fail> {
        match self.arg_value(body, env, ctx)? {
            Value::Bool(b) => Ok(b),
            _ => Err(EvalError::raised(
                format!(
                    "TLC expected a boolean value, but did not find one. {}",
                    at.map(ToString::to_string).unwrap_or_default()
                ),
                None,
                Raised::Evaluator,
            )),
        }
    }

    /// A set filter's predicate as a boolean, in TLC's words for one that
    /// is no boolean, with its semantic node (a numeral as itself).
    fn filter_bool<'a, 'v>(
        &'a self,
        body: &'a Arg,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<bool, Fail> {
        let value = self.arg_value(body, env, ctx)?;
        if let Value::Bool(b) = value {
            return Ok(b);
        }
        let e = arg_expr(body)?;
        let node = match (&e.kind, e.loc.as_ref()) {
            (ExprKind::Num(n), _) => n.to_string(),
            (_, Some(at)) => at.to_string(),
            (_, None) => String::new(),
        };
        Err(EvalError::raised(
            format!(
                "Attempted to evaluate an expression of form {{x \\in S : P(x)}} when P was {}.\n{node}",
                a_kind(&value)
            ),
            None,
            Raised::Evaluator,
        ))
    }

    pub(crate) fn arg_value<'a, 'v>(
        &'a self,
        arg: &'a Arg,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Value<'v>, Fail> {
        self.eval(arg_expr(arg)?, env, ctx)
    }

    /// The value of variable `slot`, from the state the context reads.
    fn variable<'v>(
        &self,
        slot: usize,
        name: &str,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        let vars = if ctx.primed { ctx.next } else { ctx.cur };
        vars.get(slot).ok_or_else(|| {
            Box::new(EvalError::Unassigned {
                variable: name.to_owned(),
                primed: ctx.primed,
                loc: loc.cloned(),
            })
        })
    }

    /// A thunk's value: kept once computed if the thunk's expression is
    /// constant or state level and is evaluated unprimed in a complete
    /// state. Its value then depends only on its environment and the
    /// current state, which are fixed for the thunk's lifetime. Primed, or
    /// while the initial predicate is still giving the current state its
    /// values, it is evaluated each time.
    pub(crate) fn force<'a, 'v>(
        &'a self,
        body: &'a Expr,
        captured: Env<'_, 'a, 'v>,
        frame: usize,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Value<'v>, Fail> {
        // Kept where the state it may read is whole, or where there is
        // none (an assumption, a constant): not while one is being made.
        let keep = !ctx.primed
            && matches!(ctx.cur, Vars::Full(_) | Vars::Absent)
            && matches!(body.level, Some(Level::Constant | Level::State));
        if keep && let Some(v) = captured.frames.kept(frame) {
            return Ok(v);
        }
        let value = self.eval(body, captured, ctx)?;
        if keep {
            captured.frames.keep(frame, value);
        }
        Ok(value)
    }

    /// `env` with a `LET`'s definitions that have no parameters bound as
    /// thunks, each in the environment of those before it. A definition
    /// whose value cannot be kept (action level, or a recursive function)
    /// is left to [`Model::apply_def`] to evaluate at each use.
    pub(crate) fn bind_lets<'f, 'a, 'v>(
        &'a self,
        defs: &[DefId],
        env: Env<'f, 'a, 'v>,
    ) -> Env<'f, 'a, 'v> {
        let mut out = env;
        for &d in defs {
            let def = self.spec.def(d);
            let recursive = matches!(
                def.body.as_apply(),
                Some((OpRef::BuiltIn(BuiltIn::RecursiveFcnSpec), _, _))
            );
            if def.params.is_empty()
                && !recursive
                && self.plain_def(d)
                && matches!(def.body.level, Some(Level::Constant | Level::State))
            {
                out = out.push(Key::Let(d), thunk(&def.body, out));
            }
        }
        out
    }

    /// Binds an operator's parameters to its arguments: operators as
    /// operators, constant expressions by value, others by name.
    pub(crate) fn bind_args<'f, 'a, 'v>(
        &'a self,
        params: &[ParamId],
        args: &'a [Arg],
        env: Env<'f, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Env<'f, 'a, 'v>, Fail> {
        if params.len() != args.len() {
            return Err(EvalError::eval(
                format!(
                    "operator applied to {} arguments, expects {}",
                    args.len(),
                    params.len()
                ),
                loc,
            ));
        }
        let mut out = env;
        for (&p, a) in params.iter().zip(args) {
            let binding = match a {
                // An operator parameter passed on is bound to the operator
                // it stands for: `G(Op, n - 1)` inside `G`, bound to `Op`
                // itself, would name itself for ever.
                Arg::Op {
                    op: OpRef::Param(q),
                    ..
                } => match env.lookup_binding(*q) {
                    Some(Binding::Op(inner)) => Binding::Op(inner),
                    _ => Binding::Op(OpRef::Param(*q)),
                },
                Arg::Op { op, .. } => Binding::Op(*op),
                // Evaluated now, and kept as a thunk when that fails: TLC
                // passes arguments by name, so an error in one the body
                // never uses is no error (`Pick(1, 1 \div 0)`).
                Arg::Expr(e) if e.level == Some(Level::Constant) => match self.eval(e, env, ctx) {
                    Ok(v) => Binding::Value(v),
                    Err(_) => thunk(e, env),
                },
                Arg::Expr(e) => thunk(e, env),
            };
            out = out.bind(p, binding);
        }
        Ok(out)
    }

    /// `env` with an `INSTANCE`'s substitutions bound: each target to its
    /// expression in `env` (where the instance is), or to its operator.
    /// They hold wherever the instantiated module's definitions reach
    /// the targets from the body evaluated under them, as TLC binds them
    /// in its context.
    pub(crate) fn substitute<'f, 'a, 'v>(
        substs: &'a [Subst],
        env: Env<'f, 'a, 'v>,
    ) -> Env<'f, 'a, 'v> {
        let mut out = env;
        for s in substs {
            let binding = match &s.with {
                Arg::Expr(e) => thunk(e, env),
                Arg::Op { op, .. } => Binding::Op(*op),
            };
            out = out.push(Key::Decl(s.target), binding);
        }
        out
    }

    /// The binding of an instantiated module's constant or variable under
    /// the substitutions in scope, if it has one.
    pub(crate) fn substitution<'a, 'v>(
        &self,
        d: DeclId,
        env: Env<'_, 'a, 'v>,
    ) -> Option<(usize, Binding<'a, 'v>)> {
        if self.substituted.get(d.index()).copied().unwrap_or(false) {
            env.lookup(Key::Decl(d))
        } else {
            None
        }
    }

    /// The definition a declared constant operator stands for: through
    /// the substitutions in scope (`CalculateHash <- CalculateHash` of an
    /// `INSTANCE`), then the configuration's replacement (`<-`).
    pub(crate) fn declared_op(&self, d: DeclId, env: Env<'_, '_, '_>) -> Option<DefId> {
        match self.substitution(d, env) {
            Some((_, Binding::Op(OpRef::Def(def)))) => Some(def),
            Some((_, Binding::Op(OpRef::Decl(other)))) if other != d => {
                self.declared_op(other, env)
            }
            Some(_) => None,
            None => match self.constants.get(d.index())? {
                Some(ConstBinding::Def(def)) => Some(*def),
                _ => None,
            },
        }
    }

    /// The body of a definition to evaluate in place of an application,
    /// unless it is a standard operator or overridden.
    /// Graph `g` (`[node |-> N, edge |-> E]`) of CommunityModules: its
    /// nodes and, by edge, each node a node steps to (an undirected edge
    /// `{a, b}` both ways, a directed one `<<a, b>>` one way).
    fn graph<'v>(
        &self,
        g: Value<'v>,
        undirected: bool,
        arena: &'v Bump,
        loc: Option<&Loc>,
    ) -> Result<Graph<'v>, Fail> {
        let field = |name: &str| -> Result<Value<'v>, Fail> {
            let Value::Record(fields) = g else {
                return Err(EvalError::eval("a graph that is not a record", loc));
            };
            self.symbols
                .get(name)
                .and_then(|s| fields.iter().find(|(f, _)| *f == s).map(|&(_, v)| v))
                .ok_or_else(|| EvalError::eval(format!("a graph without the field {name}"), loc))
        };
        let nodes = self.elements_of(&field("node")?, loc, arena)?;
        let mut steps = Vec::new();
        for e in self.elements_of(&field("edge")?, loc, arena)? {
            match (*e, undirected) {
                (Value::Tuple([a, b]), false) => steps.push((*a, *b)),
                (Value::Set([a, b]), true) => {
                    steps.push((*a, *b));
                    steps.push((*b, *a));
                }
                (Value::Set([a]), true) => steps.push((*a, *a)),
                _ => {}
            }
        }
        Ok(Graph { nodes, steps })
    }

    /// `env` with the variables of one bound bound to `item`: the one
    /// variable, or a tuple pattern's, each to its part.
    pub(crate) fn bind_pattern<'f, 'a, 'v>(
        &'a self,
        bound: &'a Bound,
        item: Value<'v>,
        env: Env<'f, 'a, 'v>,
    ) -> Result<Env<'f, 'a, 'v>, Fail> {
        let loc = bound.domain.as_ref().and_then(|d| d.loc.as_ref());
        match (bound.params.as_slice(), bound.tuple) {
            ([p], false) => Ok(env.bind(*p, Binding::Value(item))),
            (params, true) => {
                let Value::Tuple(parts) = item else {
                    return Err(EvalError::eval(
                        "a tuple pattern over a set of non-tuples",
                        loc,
                    ));
                };
                if parts.len() != params.len() {
                    return Err(EvalError::eval("a tuple pattern of the wrong length", loc));
                }
                let mut inner = env;
                for (&p, &v) in params.iter().zip(parts.iter()) {
                    inner = inner.bind(p, Binding::Value(v));
                }
                Ok(inner)
            }
            _ => Err(EvalError::unsupported(
                "a set filter over several variables",
                loc,
            )),
        }
    }

    /// The predicate of `{bound : body}` as a value's test, with the frames
    /// and states of `env` and `ctx` (a next state given in part too)
    /// copied into the arena.
    fn set_filter<'a, 'v>(
        &'a self,
        bound: &'a Bound,
        body: &'a Arg,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> &'v (dyn FilterTest + 'v)
    where
        'a: 'v,
    {
        let arena = env.arena();
        // A filter of constants reads no state. One that reads a state
        // being built (in `Init` or an action) reads it as it is now: TLC's
        // `SetPredValue` keeps the state itself, which differs only for a
        // variable given a value between the filter's making and its test.
        let constant = matches!(body, Arg::Expr(e) if e.level == Some(Level::Constant))
            && bound
                .domain
                .as_ref()
                .is_some_and(|d| d.level == Some(Level::Constant));
        let (links, top, cur, next, primed) = self.captured(env, ctx, constant);
        arena.alloc(SetFilter {
            model: self,
            bound,
            body,
            links,
            top,
            cur,
            next,
            primed,
        })
    }

    /// The frames and states of `env` and `ctx` copied into the arena, for
    /// a body kept in a value (a set filter's, a function's); no states
    /// when `constant`.
    #[allow(clippy::type_complexity)]
    fn captured<'a, 'v>(
        &'a self,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        constant: bool,
    ) -> (&'v [Link<'a, 'v>], u32, Kept<'v>, Kept<'v>, bool) {
        let arena = env.arena();
        let copy = |vars: Vars<'_, 'v>| match vars {
            _ if constant => Kept::Absent,
            Vars::Full(values) => Kept::Full(arena.alloc_slice_copy(values)),
            Vars::Partial(values) => Kept::Partial(arena.alloc_slice_copy(values)),
            Vars::Absent => Kept::Absent,
        };
        let (cur, next) = (copy(ctx.cur), copy(ctx.next));
        let links = arena.alloc_slice_copy(&env.frames.links(env.top));
        (links, env.top, cur, next, ctx.primed)
    }

    /// `elem \in {x \in S : P}` as TLC's `SetPredValue` tests it, without
    /// making the set: `elem \in S`, then `P` of `elem`. `set` is looked
    /// through labels, `LET`s and definitions (`<<s, t>> \in TC1(R)`);
    /// `None` when it is not such a filter.
    /// A quantifier's bound's elements in TLC's order, with TLC's errors
    /// for a bound (`domain`) whose value is no set, or is `Nat` or `Int`:
    /// each with the value and the bound's semantic node (a numeral as
    /// itself, anything else as its place).
    fn bound_elements<'v>(
        &self,
        set: &Value<'v>,
        domain: Option<&Expr>,
        arena: &'v Bump,
    ) -> Result<&'v [Value<'v>], Fail> {
        let node = || match domain.map(|d| (&d.kind, d.loc.as_ref())) {
            Some((ExprKind::Num(n), _)) => n.to_string(),
            Some((_, Some(at))) => at.to_string(),
            _ => String::new(),
        };
        let shown = || self.show_value(set);
        let message = match set {
            _ if !set.is_set() => format!(
                "TLC encountered a non-enumerable quantifier bound\n{}.\n{}",
                shown(),
                node()
            ),
            Value::Lazy(LazySet::Nat | LazySet::Int) => {
                let name = if matches!(set, Value::Lazy(LazySet::Nat)) {
                    "Nat"
                } else {
                    "Int"
                };
                format!(
                    "TLC encountered the non-enumerable quantifier bound\n{s}\n{n}\n\
                     The set {name} contains infinitely many elements. As a result, TLC cannot evaluate expressions that\n\
                     universally (\\A) or existentially (\\E) quantify over {s}, because this would require checking an\n\
                     infinite number of cases. Note that TLC handles set membership like T \\subseteq {name} for any finite set T.",
                    s = shown(),
                    n = node()
                )
            }
            _ => {
                let loc = domain.and_then(|d| d.loc.as_ref());
                if let Some(e) = self.unlisted(set, loc) {
                    return Err(e);
                }
                return elements_in_tlc_order(set, arena).map_err(|e| EvalError::value(&e, loc));
            }
        };
        Err(EvalError::raised(message, None, Raised::Evaluator))
    }

    /// TLC's error for `elem \\in v` where `v` is no set, in the words of
    /// its value classes; kripke's tuples take a tuple's, functions on
    /// `1..n` among them, which TLC words as functions.
    fn member_of_non_set(&self, elem: &Value<'_>, v: &Value<'_>, loc: Option<&Loc>) -> Fail {
        let (elem_shown, shown) = (self.show_value(elem), self.show_value(v));
        let message = match v {
            Value::Tuple(_) => "Attempted to check set membership in a tuple value.".to_owned(),
            Value::Record(_) => {
                format!("Attempted to check if element:\n{elem_shown}\nis in the record:\n{shown}")
            }
            _ => format!(
                "Attempted to check if the value:\n{elem_shown}\nis an element of the {} {shown}",
                v.kind()
            ),
        };
        EvalError::raised(message, loc, Raised::Evaluator)
    }

    /// Whether `elem` is in `set`, a set: a set kept as a description that
    /// refuses a value of another kind than its elements (it or one inside
    /// it) in the words of TLC's class of that set.
    fn member<'v>(
        &self,
        set: &Value<'v>,
        elem: &Value<'v>,
        loc: Option<&Loc>,
        arena: &'v Bump,
    ) -> Result<bool, Fail> {
        let mut blame = None;
        contains_blaming(set, elem, arena, &mut blame)
            .map_err(|e| self.member_error(&e, blame, loc))
    }

    /// The error of a membership test that failed with `e`, `blame` the
    /// element and set it refused ([`Self::member`]).
    fn member_error(&self, e: &ValueError, blame: Option<Refused<'_>>, loc: Option<&Loc>) -> Fail {
        let message = match (e, blame) {
            (ValueError::NotMember { .. }, Some(Refused::Member(x, s))) => self.refusal(&x, &s),
            (ValueError::Incomparable { .. }, Some(Refused::Equality(a, b))) => {
                self.inequality(&a, &b)
            }
            _ => None,
        };
        match message {
            Some(message) => EvalError::raised(message, loc, Raised::Evaluator),
            None => EvalError::value(e, loc),
        }
    }

    /// `a = b`, TLC's `a.equals(b)` (`strict`, a record against a
    /// function that is no record refused, as `=` and `#` ask it), its
    /// error in the words of the class of the value TLC asks.
    fn equals<'v>(
        &self,
        a: &Value<'v>,
        b: &Value<'v>,
        strict: bool,
        loc: Option<&Loc>,
        arena: &'v Bump,
    ) -> Result<bool, Fail> {
        let mut pair = None;
        let found = if strict {
            tlc_equals_blaming(a, b, arena, &mut pair)
        } else {
            tlc_eq_blaming(a, b, arena, &mut pair)
        };
        found.map_err(|e| {
            // A set TLC lists to compare it and cannot: its words for that.
            if matches!(e, ValueError::Incomparable { .. }) {
                for v in [a, b] {
                    if let Some(listing) = self.unlisted(v, loc) {
                        return listing;
                    }
                    if let Value::Lazy(LazySet::Subset(Value::Int(n))) = v {
                        return EvalError::raised(
                            format!(
                                "Attempted to compute the number of elements in the integer {n}."
                            ),
                            loc,
                            Raised::Evaluator,
                        );
                    }
                }
            }
            let message = match (&e, pair) {
                (ValueError::Incomparable { .. }, Some((x, y))) => self.inequality(&x, &y),
                _ => None,
            };
            match message {
                Some(message) => EvalError::raised(message, loc, Raised::Evaluator),
                None => EvalError::value(&e, loc),
            }
        })
    }

    /// TLC's error for `a.equals(b)` where it does not compare the two, in
    /// the words of `a`'s class; `None` for those kripke does not word so.
    fn inequality(&self, a: &Value<'_>, b: &Value<'_>) -> Option<String> {
        let (x, y) = (self.show_value(a), self.show_value(b));
        Some(match a {
            Value::Int(_) => {
                format!("Attempted to check equality of integer {x} with non-integer:\n{y}")
            }
            Value::Str(_) | Value::Text(_) => {
                format!("Attempted to check equality of string {x} with non-string:\n{y}")
            }
            Value::Bool(_) => {
                format!("Attempted to compare equality of boolean {x} with non-boolean:\n{y}")
            }
            Value::Record(_) => {
                format!("Attempted to check equality of record:\n{x}\nwith non-record\n{y}")
            }
            Value::Tuple(_) | Value::Fcn(_) => {
                format!("Attempted to check equality of the function {x} with the value:\n{y}")
            }
            Value::Set(_) => {
                format!("Attempted to check equality of the set {x} with the value:\n{y}")
            }
            _ => return None,
        })
    }

    /// TLC's error for `x \in s` where `s`, a set kept as a description,
    /// holds no values of `x`'s kind: its class's words (`Nat`, `Int`,
    /// `STRING` and `Seq(S)` are TLC's `UserValue`s, `SUBSET S` its
    /// `SubsetValue`, and so on); `None` for the others.
    fn refusal(&self, x: &Value<'_>, s: &Value<'_>) -> Option<String> {
        let Value::Lazy(lazy) = s else {
            return None;
        };
        let (x, s) = (self.show_value(x), self.show_value(s));
        Some(match lazy {
            LazySet::Nat | LazySet::Int | LazySet::Strings | LazySet::Seq(_) => {
                format!("Attempted to check if the value:\n{x}\nis an element of {s}.")
            }
            LazySet::Subset(_) => {
                format!("Attempted to check if the non-enumerable value\n{x}\nis element of\n{s}")
            }
            LazySet::Functions { .. } => format!(
                "Attempted to check if \n{x}\nwhich is not a TLC function value, is in the set of \
                 functions:\n{s}"
            ),
            LazySet::Records(_) => {
                format!("Attempted to check if non-record\n{x}\nis in the set of records:\n{s}")
            }
            LazySet::Product(_) => {
                format!("Attempted to check if non-tuple\n{x}\nis in the set of tuples:\n{s}")
            }
            _ => return None,
        })
    }

    fn filter_member<'a, 'v>(
        &'a self,
        set: &'a Expr,
        elem: &Value<'v>,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Option<bool>, Fail> {
        let mark = env.mark();
        let found = self.filter_member_in(set, elem, env, ctx);
        env.end(mark);
        found
    }

    fn filter_member_in<'a, 'v>(
        &'a self,
        set: &'a Expr,
        elem: &Value<'v>,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Option<bool>, Fail> {
        let (mut e, mut env) = (set, env);
        for _ in 0..64 {
            match &e.kind {
                ExprKind::Label { body, .. } => e = body,
                ExprKind::Let { defs, body } => {
                    env = self.bind_lets(defs, env);
                    e = body;
                }
                ExprKind::Apply {
                    op: OpRef::Def(d),
                    args,
                    ..
                } if self.plain_def(*d) => {
                    let def = self.spec.def(*d);
                    // A definition computed once (`SortedSeqs`) is kept: its
                    // value is tested, not its filter's domain made again.
                    if def.recursive
                        || def.params.len() != args.len()
                        || (args.is_empty() && self.precomputed[d.index()])
                    {
                        return Ok(None);
                    }
                    env = self.bind_args(&def.params, args, env, ctx, e.loc.as_ref())?;
                    e = &def.body;
                }
                _ => break,
            }
        }
        let ExprKind::Apply {
            op: OpRef::BuiltIn(BuiltIn::SubsetOf),
            args,
            bounds,
        } = &e.kind
        else {
            return Ok(None);
        };
        let ([bound], Some(body)) = (bounds.as_slice(), args.first()) else {
            return Ok(None);
        };
        let Some(domain) = &bound.domain else {
            return Ok(None);
        };
        if bound.params.len() > 1 && !bound.tuple {
            return Ok(None);
        }
        let arena = env.arena();
        let values = self.eval(domain, env, ctx)?;
        let mut blame = None;
        let within = match contains_blaming(&values, elem, arena, &mut blame) {
            Ok(within) => within,
            // TLC's `SetPredValue.member` words an `EvalException` of its
            // domain's test, which `Nat`, `Int`, `STRING` and `Seq(S)` raise
            // (TLC's `UserValue`s), as its own.
            Err(ValueError::NotMember { .. })
                if matches!(
                    blame,
                    Some(Refused::Member(
                        _,
                        Value::Lazy(
                            LazySet::Nat | LazySet::Int | LazySet::Strings | LazySet::Seq(_)
                        )
                    ))
                ) =>
            {
                let predicate = match body {
                    Arg::Expr(p) => p.loc.as_ref().map(ToString::to_string),
                    Arg::Op { .. } => None,
                };
                return Err(EvalError::raised(
                    format!(
                        "Cannot decide if element:\n{}\n is element of:\n{}\nand satisfies the \
                         predicate {}",
                        self.show_value(elem),
                        self.show_value(&values),
                        predicate.unwrap_or_default()
                    ),
                    set.loc.as_ref(),
                    Raised::Evaluator,
                ));
            }
            Err(e) => return Err(self.member_error(&e, blame, domain.loc.as_ref())),
        };
        if !within {
            return Ok(Some(false));
        }
        let inner = self.bind_pattern(bound, *elem, env)?;
        self.arg_bool(body, inner, ctx).map(Some)
    }

    pub(crate) fn plain_def(&self, d: DefId) -> bool {
        self.std_ops[d.index()].is_none() && self.overrides[d.index()].is_none()
    }

    fn apply<'a, 'v>(
        &'a self,
        op: OpRef,
        args: &'a [Arg],
        bounds: &'a [Bound],
        e: &'a Expr,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Value<'v>, Fail> {
        let loc = e.loc.as_ref();
        match op {
            OpRef::BuiltIn(b) => self.builtin(b, args, bounds, e, env, ctx),
            OpRef::Decl(d) => {
                let decl = self.spec.decl(d);
                // In an `ENABLED` walk, a substituted variable's next value
                // is its own once assigned, as TLC.
                if ctx.primed
                    && let Some(g) = self.ghost(d)
                    && let Vars::Partial(next) = ctx.next
                    && let Some(Some(v)) = next.get(g)
                {
                    return Ok(*v);
                }
                match self.substitution(d, env) {
                    Some((frame, Binding::Thunk(body, captured))) if args.is_empty() => {
                        return self.force(body, env.at(captured), frame, ctx);
                    }
                    Some((_, Binding::Value(v))) if args.is_empty() => return Ok(v),
                    Some((_, Binding::Op(op))) => return self.apply_op(op, args, e, env, ctx),
                    Some(_) => {
                        return Err(EvalError::eval(
                            format!("the substitution for {} applied to arguments", decl.name),
                            loc,
                        ));
                    }
                    None => {}
                }
                if let Some(slot) = self.slots[d.index()] {
                    return self.variable(slot, &decl.name, ctx, loc);
                }
                match &self.constants[d.index()] {
                    Some(ConstBinding::Value(v)) if args.is_empty() => Ok(*v),
                    Some(ConstBinding::Def(other)) => {
                        let _depth = Depth::enter(loc)?;
                        self.apply_def(*other, args, env, ctx, loc)
                    }
                    Some(ConstBinding::Table(t)) => self.apply_table(t, args, env, ctx, loc),
                    Some(ConstBinding::Value(_)) => Err(EvalError::eval(
                        format!("constant {} takes no arguments", decl.name),
                        loc,
                    )),
                    None => Err(EvalError::eval(
                        format!("constant {} has no value", decl.name),
                        loc,
                    )),
                }
            }
            OpRef::Param(p) => match env.lookup(Key::Param(p)) {
                Some((_, Binding::Value(v))) if args.is_empty() => Ok(v),
                Some((frame, Binding::Thunk(body, captured))) if args.is_empty() => {
                    self.force(body, env.at(captured), frame, ctx)
                }
                Some((_, Binding::Op(op))) => self.apply_op(op, args, e, env, ctx),
                Some((_, Binding::FcnDef(d))) if args.is_empty() => {
                    self.apply_def(d, &[], env, ctx, loc)
                }
                Some(_) => Err(EvalError::eval("a value applied to arguments", loc)),
                None => Err(EvalError::eval(
                    format!("internal: {} is not bound", self.spec.param(p).name),
                    loc,
                )),
            },
            OpRef::Def(d) => self.apply_def(d, args, env, ctx, loc),
        }
    }

    /// Applies an operator passed as an argument, in expression `e`.
    fn apply_op<'a, 'v>(
        &'a self,
        op: OpRef,
        args: &'a [Arg],
        e: &'a Expr,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Value<'v>, Fail> {
        let loc = e.loc.as_ref();
        match op {
            OpRef::Def(d) => self.apply_def(d, args, env, ctx, loc),
            OpRef::Param(p) => match env.lookup_binding(p) {
                Some(Binding::Op(inner)) => self.apply_op(inner, args, e, env, ctx),
                _ => Err(EvalError::unsupported("this operator argument", loc)),
            },
            // `ReduceSet(\intersect, S, base)`: as if written in its place.
            OpRef::BuiltIn(b) => self.builtin(b, args, &[], e, env, ctx),
            OpRef::Decl(d) => match self.declared_op(d, env) {
                Some(def) => self.apply_def(def, args, env, ctx, loc),
                None => Err(EvalError::unsupported(
                    "a declared operator without a replacement as an argument",
                    loc,
                )),
            },
        }
    }

    /// Applies an operator passed as an argument to values.
    pub(crate) fn apply_op_values<'a, 'v>(
        &'a self,
        op: OpRef,
        values: &[Value<'v>],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        let OpRef::Def(d) = op else {
            return match op {
                OpRef::Param(p) => match env.lookup_binding(p) {
                    Some(Binding::Op(inner)) => self.apply_op_values(inner, values, env, ctx, loc),
                    _ => Err(EvalError::unsupported("this operator argument", loc)),
                },
                OpRef::BuiltIn(b) => self
                    .builtin_values(b, values, loc, env.arena())
                    .unwrap_or_else(|| {
                        Err(EvalError::unsupported(
                            format!("{} as an argument", b.sany_name()),
                            loc,
                        ))
                    }),
                _ => Err(EvalError::unsupported(
                    "a declared operator as an argument",
                    loc,
                )),
            };
        };
        let def = self.spec.def(d);
        if let Some(Override::Def(other)) = self.overrides[d.index()] {
            return self.apply_op_values(OpRef::Def(other), values, env, ctx, loc);
        }
        // A standard module's operator passed by name (`FoldSet(+, 0, S)`):
        // those that take their arguments' values.
        if let (Some(op), None) = (self.std_ops[d.index()], &self.overrides[d.index()]) {
            let print = &mut |vs: &[Value<'v>]| {
                let shown: Vec<String> = vs.iter().map(|v| self.show_value(v)).collect();
                crate::output::print(&shown.join("  "));
            };
            return match stdlib::apply(op, values, env.arena(), print, &|v| self.show_value(v)) {
                Err(crate::error::StdError::NeedsEvaluator) => Err(EvalError::unsupported(
                    format!("{} as an argument", def.name),
                    loc,
                )),
                other => other.map_err(|e| EvalError::std(e, loc)),
            };
        }
        if !self.plain_def(d) || def.params.len() != values.len() {
            return Err(EvalError::unsupported("this operator as an argument", loc));
        }
        let mark = env.mark();
        let mut inner = env;
        for (&p, &v) in def.params.iter().zip(values) {
            inner = inner.bind(p, Binding::Value(v));
        }
        let value = self.eval(&def.body, inner, ctx);
        env.end(mark);
        value
    }

    /// An operator given point by point in the configuration (`F(a) = v`)
    /// applied: the value of the point whose arguments equal `args`', in
    /// TLC's words when there is none.
    fn apply_table<'a, 'v>(
        &'a self,
        table: &[Point],
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        let mut values = Vec::with_capacity(args.len());
        for a in args {
            values.push(self.arg_value(a, env, ctx)?);
        }
        let arena = env.arena();
        'points: for (at, v) in table {
            if at.len() != values.len() {
                continue;
            }
            for (a, b) in at.iter().zip(&values) {
                if !tlc_eq(a, b, arena).map_err(|e| EvalError::value(&e, loc))? {
                    continue 'points;
                }
            }
            return Ok(*v);
        }
        let points: Vec<String> = table
            .iter()
            .map(|(at, v)| {
                let shown: Vec<String> = at.iter().chain([v]).map(|x| self.show_value(x)).collect();
                format!("<{}>", shown.join(", "))
            })
            .collect();
        let shown: Vec<String> = values.iter().map(|x| self.show_value(x)).collect();
        Err(EvalError::raised(
            format!(
                "Attempted to apply operator:\n{{ {}}}\nto arguments ({}), which is undefined.",
                points.join(", "),
                shown.join(", ")
            ),
            loc,
            Raised::Evaluator,
        ))
    }

    pub(crate) fn apply_def<'a, 'v>(
        &'a self,
        d: DefId,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        if let Some(o) = &self.overrides[d.index()] {
            return match o {
                Override::Value(v) if args.is_empty() => Ok(*v),
                Override::Value(_) => Err(EvalError::eval(
                    "an overridden definition applied to arguments",
                    loc,
                )),
                Override::Table(t) => self.apply_table(t, args, env, ctx, loc),
                // Counted: a replacement may name what it replaces
                // (`vars <- MCVars`, `MCVars == <<vars, z>>`), which no
                // `RECURSIVE` statement declares.
                Override::Def(other) => {
                    let _depth = Depth::enter(loc)?;
                    self.apply_def(*other, args, env, ctx, loc)
                }
            };
        }
        if let Some(op) = self.std_ops[d.index()] {
            return self.apply_std(op, d, args, env, ctx, loc);
        }
        if args.is_empty()
            && self.let_defs[d.index()]
            && let Some((frame, Binding::Thunk(body, captured))) = env.lookup(Key::Let(d))
        {
            return self.force(body, env.at(captured), frame, ctx);
        }
        let def = self.spec.def(d);
        let cacheable = args.is_empty() && self.precomputed[d.index()];
        if cacheable && let Some(v) = self.cache[d.index()].get() {
            return Ok(*v);
        }
        // Within a subset loop, where the state does not change, a
        // definition without parameters or effects evaluated once.
        let memo = env
            .frames
            .memo
            .filter(|_| args.is_empty() && self.memoizable[d.index()] && !crate::tlc::in_enabled());
        let key = (d, ctx.primed);
        if let Some(m) = memo
            && let Some(v) = m.get(key)
        {
            return Ok(v);
        }
        let in_loop = memo.is_none()
            && args.is_empty()
            && self.memoizable[d.index()]
            && self.loop_keeps(d, env.frames, ctx);
        if in_loop
            && let Some(v) = env
                .frames
                .loop_kept
                .borrow()
                .iter()
                .find_map(|(k, v)| (*k == key).then_some(*v))
        {
            return Ok(v);
        }
        // A definition without parameters recurses only when declared
        // `RECURSIVE` (`RECURSIVE F` then `F == F + 1`): any cycle of
        // definitions passes through one that is, or one with parameters.
        let _depth = if def.params.is_empty() && !def.recursive {
            None
        } else {
            Some(Depth::enter(loc)?)
        };
        let mark = env.mark();
        let value = self
            .bind_args(&def.params, args, env, ctx, loc)
            .and_then(|inner| self.eval_def_body(d, inner, ctx));
        env.end(mark);
        let value = value?;
        // A set filter's predicate lives in the arena it was made in: a
        // value holding one is evaluated at each use, not kept.
        if cacheable && !value.holds_filter() {
            let _ = self.cache[d.index()].set(self.keep_value(&value));
        }
        if let Some(m) = memo
            && !value.holds_filter()
        {
            m.put(key, &value);
        }
        if in_loop && !value.holds_filter() {
            env.frames.loop_kept.borrow_mut().push((key, value));
        }
        Ok(value)
    }

    /// Whether definition `d` (memoizable) keeps its value in the action's
    /// loop over a variable's next values `frames` is in: evaluated from
    /// the loop's state and next values, reading only the state (unprimed,
    /// no prime inside) or next values given before the loop.
    fn loop_keeps(&self, d: DefId, frames: &Frames<'_, '_>, ctx: Ctx<'_, '_>) -> bool {
        let Some(l) = frames.in_loop.get() else {
            return false;
        };
        let (Vars::Full(cur), Vars::Partial(next)) = (ctx.cur, ctx.next) else {
            return false;
        };
        if cur.as_ptr().addr() != l.cur
            || next.as_ptr().addr() != l.next
            || crate::tlc::in_enabled()
        {
            return false;
        }
        let Some(reads) = &self.reads[d.index()] else {
            return false;
        };
        (!ctx.primed && !self.primes[d.index()])
            || reads.iter().all(|&s| l.given.get(s) == Some(&true))
    }

    /// A definition's body; a function definition `f[x \in S] == e` binds
    /// its own name for the recursive applications inside.
    fn eval_def_body<'a, 'v>(
        &'a self,
        d: DefId,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Value<'v>, Fail> {
        let body = &self.spec.def(d).body;
        if let Some((OpRef::BuiltIn(BuiltIn::RecursiveFcnSpec), [body_arg], bounds)) =
            body.as_apply()
            && let Some((name, rest)) = bounds.split_first()
            && let [p] = name.params.as_slice()
        {
            let inner = env.bind(*p, Binding::FcnDef(d));
            return self.function_or_lambda(rest, body_arg, inner, ctx);
        }
        self.eval(body, env, ctx)
    }

    /// TLC draws at random; kripke from `set`, `extra` and the seed, so
    /// that every worker and every evaluation chooses alike.
    fn draw<'v>(
        &self,
        set: &Value<'v>,
        extra: u64,
        arena: &'v Bump,
        loc: Option<&Loc>,
    ) -> Result<u64, Fail> {
        let mut bytes = Vec::new();
        kripke_value::encode(set, &self.symbols, arena, &mut bytes)
            .map_err(|e| EvalError::value(&e, loc))?;
        let mut h = 0xcbf2_9ce4_8422_2325u64 ^ crate::tlc::run().seed ^ extra;
        for b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        Ok(h)
    }

    fn apply_std<'a, 'v>(
        &'a self,
        op: StdOp,
        d: DefId,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        match op {
            StdOp::Unsupported => {
                // The module it is written in: a standard module's, or
                // where its body is (a CommunityModules one).
                let def = self.spec.def(d);
                let module = self.spec.standard_module(d).unwrap_or_else(|| {
                    def.body
                        .loc
                        .as_ref()
                        .map_or(self.spec.module(def.module).name.as_str(), |l| &*l.module)
                });
                let name = def.name.rsplit('!').next().unwrap_or(&def.name);
                Err(EvalError::unsupported(
                    format!("{name} of module {module}"),
                    loc,
                ))
            }
            StdOp::AreConnectedIn(_) | StdOp::SimplePath(_) | StdOp::ConnectedComponents => {
                self.std_graphs(op, args, env, ctx, loc)
            }
            StdOp::ToString
            | StdOp::Len
            | StdOp::Tail
            | StdOp::SubSeq
            | StdOp::Concat
            | StdOp::SelectSeq
            | StdOp::SortSeq => self.std_sequences(op, args, env, ctx, loc),
            StdOp::TlcGet | StdOp::TlcSet | StdOp::Assert | StdOp::AssertError => {
                self.std_tlc(op, args, env, ctx, loc)
            }
            StdOp::ModelValue => self.model_value(args, env, ctx, loc),
            StdOp::RandomElement | StdOp::RandomSubset => self.std_random(op, args, env, ctx, loc),
            StdOp::IoEnv | StdOp::JsonDeserialize(_) => self.std_io(op, args, env, ctx, loc),
            StdOp::ReplaceSubSeq(all) => self.replace_subseq(all, d, args, env, ctx, loc),
            StdOp::CausalOrder => self.causal_order(args, env, ctx, loc),
            StdOp::Community(op) => self.std_community(op, args, env, ctx, loc),
            _ => self.std_values(op, args, env, ctx, loc),
        }
    }

    /// CommunityModules' graph operators (`Graphs`, `UndirectedGraphs`).
    fn std_graphs<'a, 'v>(
        &'a self,
        op: StdOp,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        let fail = |m: String| EvalError::eval(m, loc);
        match op {
            StdOp::AreConnectedIn(undirected) => {
                let [m, n, g] = args else {
                    return Err(fail("AreConnectedIn takes three arguments".to_owned()));
                };
                let (m, n, g) = (
                    self.arg_value(m, env, ctx)?,
                    self.arg_value(n, env, ctx)?,
                    self.arg_value(g, env, ctx)?,
                );
                let graph = self.graph(g, undirected, env.arena(), loc)?;
                graph
                    .connected(m, n, env.arena())
                    .map(Value::Bool)
                    .map_err(|e| EvalError::value(&e, loc))
            }
            StdOp::SimplePath(_) | StdOp::ConnectedComponents => {
                let [g] = args else {
                    return Err(fail("expected one argument".to_owned()));
                };
                let g = self.arg_value(g, env, ctx)?;
                let arena = env.arena();
                let graph = self.graph(g, !matches!(op, StdOp::SimplePath(false)), arena, loc)?;
                let found = match op {
                    StdOp::ConnectedComponents => graph.components(arena),
                    _ => graph.simple_paths(arena),
                };
                let items = found.map_err(|e| EvalError::value(&e, loc))?;
                self.set_of(Values::from_iter_in(items, arena), loc)
            }
            _ => Err(fail(format!(
                "internal: {op:?} is not among std_graphs's operators"
            ))),
        }
    }

    /// `ToString`, and the sequence operators that take strings or operators (`Len`, `Tail`, `SubSeq`, `\\o`, `SelectSeq`, `SortSeq`).
    fn std_sequences<'a, 'v>(
        &'a self,
        op: StdOp,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        let fail = |m: String| EvalError::eval(m, loc);
        match op {
            // A string made during the search ([`Value::text`]): of a value
            // as TLC prints it, or of two strings joined.
            StdOp::ToString => {
                let [a] = args else {
                    return Err(fail("ToString takes one argument".to_owned()));
                };
                let value = self.arg_value(a, env, ctx)?;
                value.printable().map_err(|e| EvalError::value(&e, loc))?;
                let shown = value.show(&self.symbols).to_string();
                Ok(Value::text(&shown, &self.symbols, env.arena()))
            }
            // `Len`, `Tail` and `SubSeq` of a string, which TLC takes as
            // the sequence of its characters.
            StdOp::Len | StdOp::Tail | StdOp::SubSeq => {
                let values = args
                    .iter()
                    .map(|a| self.arg_value(a, env, ctx))
                    .collect::<Result<Vec<_>, _>>()?;
                let Some(text) = values.first().and_then(|v| v.as_text(&self.symbols)) else {
                    return stdlib::apply(op, &values, env.arena(), &mut |_| {}, &|v| {
                        self.show_value(v)
                    })
                    .map_err(|e| EvalError::std(e, loc));
                };
                let chars: Vec<char> = text.chars().collect();
                let int = |i: usize| match values.get(i) {
                    Some(Value::Int(n)) => Ok(*n),
                    _ => Err(fail("SubSeq takes integer bounds".to_owned())),
                };
                let made = |cs: &[char]| {
                    Value::text(&cs.iter().collect::<String>(), &self.symbols, env.arena())
                };
                match op {
                    StdOp::Len => i32::try_from(chars.len())
                        .map(Value::Int)
                        .map_err(|_| fail("Len of a string past TLC's integers".to_owned())),
                    StdOp::Tail if chars.is_empty() => {
                        Err(fail("Tail of the empty string".to_owned()))
                    }
                    StdOp::Tail => Ok(made(&chars[1..])),
                    _ => {
                        let (m, n) = (int(1)?, int(2)?);
                        if m > n {
                            return Ok(made(&[]));
                        }
                        let len = i64::try_from(chars.len()).unwrap_or(i64::MAX);
                        if m < 1 || i64::from(n) > len {
                            return Err(fail(format!(
                                "SubSeq({m}, {n}) of a string of length {len}"
                            )));
                        }
                        let (lo, hi) = (
                            usize::try_from(m - 1).unwrap_or(0),
                            usize::try_from(n).unwrap_or(0),
                        );
                        Ok(made(&chars[lo..hi]))
                    }
                }
            }
            StdOp::Concat => {
                let [x, y] = args else {
                    return Err(fail("\\o takes two arguments".to_owned()));
                };
                let (x, y) = (self.arg_value(x, env, ctx)?, self.arg_value(y, env, ctx)?);
                match (x.as_text(&self.symbols), y.as_text(&self.symbols)) {
                    (Some(a), Some(b)) => {
                        Ok(Value::text(&format!("{a}{b}"), &self.symbols, env.arena()))
                    }
                    _ => stdlib::apply(op, &[x, y], env.arena(), &mut |_| {}, &|v| {
                        self.show_value(v)
                    })
                    .map_err(|e| EvalError::std(e, loc)),
                }
            }
            StdOp::SelectSeq | StdOp::SortSeq => {
                let [s, Arg::Op { op: test, .. }] = args else {
                    return Err(fail("expected a sequence and an operator".to_owned()));
                };
                let seq = self.arg_value(s, env, ctx)?;
                let Some(items) = seq.as_seq() else {
                    // TLC's words, `SortSeq`'s asking for a natural number.
                    let (name, what) = if op == StdOp::SelectSeq {
                        ("SelectSeq", "sequence")
                    } else {
                        ("SortSeq", "natural number")
                    };
                    return Err(fail(format!(
                        "The first argument of {name} should be a {what}, but instead it is:\n{}",
                        self.show_value(&seq)
                    )));
                };
                // TLC's words for `SelectSeq`'s operator giving no boolean,
                // with the value it gave.
                let truth = |v: Value<'v>| -> Result<bool, Fail> {
                    match v {
                        Value::Bool(b) => Ok(b),
                        _ if op == StdOp::SelectSeq => Err(fail(format!(
                            "The second argument of SelectSeq should be a operator, but instead \
                             it is:\n{}",
                            self.show_value(&v)
                        ))),
                        _ => Err(fail("the operator did not give a boolean".to_owned())),
                    }
                };
                let arena = env.arena();
                if op == StdOp::SelectSeq {
                    let mut kept = Values::new_in(arena);
                    for &item in items {
                        if truth(self.apply_op_values(*test, &[item], env, ctx, loc)?)? {
                            kept.push(item);
                        }
                    }
                    Ok(Value::tuple(kept))
                } else {
                    let mut sorted = Values::from_iter_in(items.iter().copied(), arena);
                    try_sort(&mut sorted, |&a, &b| -> Result<Ordering, Fail> {
                        if truth(self.apply_op_values(*test, &[a, b], env, ctx, loc)?)? {
                            Ok(Ordering::Less)
                        } else if truth(self.apply_op_values(*test, &[b, a], env, ctx, loc)?)? {
                            Ok(Ordering::Greater)
                        } else {
                            Ok(Ordering::Equal)
                        }
                    })?;
                    Ok(Value::tuple(sorted))
                }
            }
            _ => Err(fail(format!(
                "internal: {op:?} is not among std_sequences's operators"
            ))),
        }
    }

    /// TLC's own operators that read or change the run: `TLCGet`, `TLCSet`, `Assert`.
    fn std_tlc<'a, 'v>(
        &'a self,
        op: StdOp,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        let fail = |m: String| EvalError::eval(m, loc);
        match op {
            StdOp::TlcGet => {
                let [k] = args else {
                    return Err(fail("TLCGet takes one argument".to_owned()));
                };
                match self.arg_value(k, env, ctx)? {
                    // Primed, the level of the successor being made, as
                    // TLC reads it from the next state: one more.
                    Value::Str(s) if self.symbols.text(s) == "level" => {
                        i32::try_from(crate::tlc::level() + u64::from(ctx.primed))
                            .map(Value::Int)
                            .map_err(|_| fail("TLCGet(\"level\") past TLC's integers".to_owned()))
                    }
                    Value::Str(s) if self.symbols.text(s) == "config" => {
                        self.tlc_config(env.arena(), loc)
                    }
                    Value::Str(s) if self.symbols.text(s) == "revision" => {
                        self.tlc_revision(env.arena(), loc)
                    }
                    Value::Str(s) if self.symbols.text(s) == "stats" => {
                        self.tlc_stats(env.arena(), loc)
                    }
                    Value::Str(s)
                        if matches!(
                            self.symbols.text(s),
                            "diameter" | "generated" | "distinct" | "queue" | "duration"
                        ) =>
                    {
                        let st = crate::tlc::stats();
                        let n = match self.symbols.text(s) {
                            "diameter" => st.diameter,
                            "generated" => st.generated,
                            "distinct" => st.distinct,
                            "queue" => st.queue,
                            _ => crate::tlc::duration(),
                        };
                        Ok(Value::Int(i32::try_from(n).unwrap_or(i32::MAX)))
                    }
                    // A Java system property: TLC's value, or the key itself
                    // when unset. `\cdot` is always there, as TLC with
                    // `-Dtlc2.tool.impl.Tool.cdot=true`.
                    Value::Str(s) if self.symbols.text(s).starts_with("-D") => {
                        let key = self.symbols.text(s);
                        match (key, self.symbols.get("true")) {
                            ("-Dtlc2.tool.impl.Tool.cdot", Some(t)) => Ok(Value::Str(t)),
                            _ => Ok(Value::Str(s)),
                        }
                    }
                    // TLC's override fails, which it reports as a Java
                    // exception (exit 75 in the next-state action).
                    Value::Int(i) => crate::tlc::register(i).ok_or_else(|| {
                        EvalError::raised(
                            format!("TLCGet({i}) was undefined."),
                            loc,
                            Raised::Evaluator,
                        )
                    }),
                    other => Err(EvalError::unsupported(
                        format!("TLCGet({})", other.show(&self.symbols)),
                        loc,
                    )),
                }
            }
            StdOp::TlcSet => {
                let [k, v] = args else {
                    return Err(fail("TLCSet takes two arguments".to_owned()));
                };
                match self.arg_value(k, env, ctx)? {
                    Value::Int(i) if i >= 0 => {
                        let value = self.arg_value(v, env, ctx)?;
                        crate::tlc::set_register(i, self.keep_value(&value));
                        Ok(Value::TRUE)
                    }
                    // `TLCSet("exit", b)`: with `b` true, the search stops
                    // after the state being expanded.
                    Value::Str(s) if self.symbols.text(s) == "exit" => {
                        match self.arg_value(v, env, ctx)? {
                            Value::Bool(true) => crate::tlc::request_exit(),
                            Value::Bool(false) => {}
                            other => {
                                return Err(fail(format!(
                                    "TLCSet(\"exit\", ...) of {}, not a boolean",
                                    other.show(&self.symbols)
                                )));
                            }
                        }
                        Ok(Value::TRUE)
                    }
                    // TLC's registers are numbered from 0, and named
                    // ones other than "exit" are not TLC 2026.02.28's.
                    other => Err(fail(format!(
                        "The first argument of TLCSet should be a nonnegative integer, but instead it is:\n{}",
                        self.show_value(&other)
                    ))),
                }
            }
            StdOp::Assert => {
                let [c, m] = args else {
                    return Err(fail("Assert takes two arguments".to_owned()));
                };
                // TLC's override: anything but TRUE fails the assertion,
                // a value that is no boolean too.
                if matches!(self.arg_value(c, env, ctx)?, Value::Bool(true)) {
                    Ok(Value::TRUE)
                } else {
                    let message = self.arg_value(m, env, ctx)?;
                    Err(Box::new(EvalError::AssertFailed {
                        shown: self.show_value(&message),
                    }))
                }
            }
            StdOp::AssertError => self.assert_error(args, env, ctx, loc),
            _ => Err(fail(format!(
                "internal: {op:?} is not among std_tlc's operators"
            ))),
        }
    }

    /// TLCExt's `TLCModelValue(str)`, as TLC's override makes it: the model
    /// value named `str`, typed as a configuration's of that name. Of a
    /// string made during evaluation, which has no symbol, refused.
    fn model_value<'a, 'v>(
        &'a self,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        let [name] = args else {
            return Err(EvalError::eval("TLCModelValue takes one argument", loc));
        };
        match self.arg_value(name, env, ctx)? {
            Value::Str(s) => Ok(Value::Model {
                name: s,
                typ: model_type(self.symbols.text(s)),
            }),
            other => Err(EvalError::unsupported(
                format!("TLCModelValue of {}", self.show_value(&other)),
                loc,
            )),
        }
    }

    /// SequencesExt's `ReplaceAllSubSeqs(r, s, t)` (`all`) and
    /// `ReplaceFirstSubSeq(r, s, t)` as TLC's overrides compute them: of
    /// three strings, `s` in `t` replaced by `r` (every occurrence from
    /// the left, or the first), an empty `s` putting `r` before each
    /// character (or before `t`); of anything else, the definition `d`.
    fn replace_subseq<'a, 'v>(
        &'a self,
        all: bool,
        d: DefId,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        let values = args
            .iter()
            .map(|a| self.arg_value(a, env, ctx))
            .collect::<Result<Vec<_>, _>>()?;
        let texts: Vec<&str> = values
            .iter()
            .filter_map(|v| v.as_text(&self.symbols))
            .collect();
        if let [r, s, t] = texts.as_slice() {
            let out = match (all, s.is_empty()) {
                (true, true) => {
                    let mut out = String::from(*r);
                    for (i, c) in t.chars().enumerate() {
                        if i != 0 {
                            out.push_str(r);
                        }
                        out.push(c);
                    }
                    out
                }
                (false, true) => format!("{r}{t}"),
                (true, false) => t.replace(s, r),
                (false, false) => t.replacen(s, r, 1),
            };
            return Ok(Value::text(&out, &self.symbols, env.arena()));
        }
        // TLC's override gives way to the definition.
        let def = self.spec.def(d);
        let mark = env.mark();
        let value = self
            .bind_args(&def.params, args, env, ctx, loc)
            .and_then(|inner| self.eval_def_body(d, inner, ctx));
        env.end(mark);
        value
    }

    /// TLCExt's `AssertError(err, exp)` as TLC's override decides it:
    /// `exp` evaluated, TRUE if that fails with the message `err` (a string
    /// written out), FALSE if it gives a value. Where it fails with another
    /// message the answer is refused, since kripke's messages are not all
    /// TLC's words and TLC's might be `err`; so is a construct kripke
    /// refuses.
    fn assert_error<'a, 'v>(
        &'a self,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        let [err, exp] = args else {
            return Err(EvalError::eval("AssertError takes two arguments", loc));
        };
        let expected = match err {
            Arg::Expr(Expr {
                kind: ExprKind::Str(s),
                ..
            }) => self.spec.string(*s),
            Arg::Expr(e) => {
                return Err(EvalError::eval(
                    format!(
                        "In computing AssertError, a non-string expression ({}) was used as the err of an AssertError(err, exp).",
                        self.spec.show(e)
                    ),
                    loc,
                ));
            }
            Arg::Op { .. } => {
                return Err(EvalError::eval("AssertError's err is an operator", loc));
            }
        };
        let failed = match self.arg_value(exp, env, ctx) {
            Ok(_) => return Ok(Value::FALSE),
            Err(e) => e,
        };
        let message = match &*failed {
            _ if EvalError::is_found(&failed) => return Err(failed),
            EvalError::Unsupported { .. } | EvalError::Config(_) => return Err(failed),
            // TLC's message: its evaluator's ends in the place.
            EvalError::Eval {
                message,
                loc: Some(l),
                by: Raised::EvaluatorAt,
            } => format!("{message}\n{l}"),
            EvalError::Eval { message, .. } => message.clone(),
            other => other.to_string(),
        };
        if message == expected {
            Ok(Value::TRUE)
        } else {
            Err(EvalError::unsupported(
                format!(
                    "AssertError of an expression that fails with kripke's message {message:?}, not {expected:?}, which TLC's may be"
                ),
                loc,
            ))
        }
    }

    /// `RandomElement` and Randomization's `RandomSubset`.
    fn std_random<'a, 'v>(
        &'a self,
        op: StdOp,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        let fail = |m: String| EvalError::eval(m, loc);
        match op {
            StdOp::RandomElement => {
                let [s] = args else {
                    return Err(fail("RandomElement takes one argument".to_owned()));
                };
                let set = self.arg_value(s, env, ctx)?;
                let items = self.elements_of(&set, loc, env.arena())?;
                if items.is_empty() {
                    return Err(fail("RandomElement of the empty set".to_owned()));
                }
                let h = self.draw(&set, 0, env.arena(), loc)?;
                let i = usize::try_from(h % items.len() as u64).unwrap_or(0);
                Ok(items[i])
            }
            // `RandomSubset(k, S)`: `k` elements of `S`, all of them when
            // it has no more, as TLC; drawn as `RandomElement` draws, a
            // partial shuffle from the draw.
            StdOp::RandomSubset => {
                let [k, s] = args else {
                    return Err(fail("RandomSubset takes two arguments".to_owned()));
                };
                let Value::Int(k) = self.arg_value(k, env, ctx)? else {
                    return Err(fail(
                        "the first argument of RandomSubset must be a number".to_owned(),
                    ));
                };
                let set = self.arg_value(s, env, ctx)?;
                let items = self.elements_of(&set, loc, env.arena())?;
                let k = usize::try_from(k)
                    .map_err(|_| fail(format!("RandomSubset of {k} elements")))?
                    .min(items.len());
                let mut h = self.draw(&set, k as u64, env.arena(), loc)?;
                let mut order: Vec<usize> = (0..items.len()).collect();
                for i in 0..k {
                    h = h.wrapping_add(0x9e37_79b9_7f4a_7c15);
                    let mut z = h;
                    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
                    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
                    z ^= z >> 31;
                    let j = i + usize::try_from(z % (items.len() - i) as u64).unwrap_or(0);
                    order.swap(i, j);
                }
                let chosen =
                    Values::from_iter_in(order[..k].iter().map(|&i| items[i]), env.arena());
                self.set_of(chosen, loc)
            }
            _ => Err(fail(format!(
                "internal: {op:?} is not among std_random's operators"
            ))),
        }
    }

    /// VectorClocks' `CausalOrder(log, clock, node, domain)`, as TLC's Java
    /// override orders the log (`vclock`): each line's node and clock
    /// evaluated, the nodes visited in the order TLC's hash codes give them
    /// under the run's `-fp`.
    fn causal_order<'a, 'v>(
        &'a self,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        let fail = |m: String| EvalError::eval(m, loc);
        let [
            log,
            Arg::Op { op: clock, .. },
            Arg::Op { op: node, .. },
            Arg::Op { op: domain, .. },
        ] = args
        else {
            return Err(fail(
                "CausalOrder takes a sequence and three operators".to_owned(),
            ));
        };
        let arena = env.arena();
        let log = self.arg_value(log, env, ctx)?;
        let Some(items) = log.as_seq() else {
            return Err(fail(format!(
                "The first argument of CausalOrder must be a sequence, but instead it is\n{}",
                self.show_value(&log)
            )));
        };
        let hasher = crate::vclock::Fp64::new(crate::tlc::run().fp);
        let key = |v: &Value<'v>| -> Result<crate::vclock::Key<'_>, Fail> {
            match v {
                Value::Bool(b) => Ok(crate::vclock::Key::Bool(*b)),
                Value::Int(n) => Ok(crate::vclock::Key::Int(*n)),
                _ => v.as_text(&self.symbols).map(crate::vclock::Key::Str).ok_or_else(|| {
                    EvalError::unsupported(
                        format!(
                            "CausalOrder with a node identifier that is not a string, an integer or a boolean: {}",
                            self.show_value(v)
                        ),
                        loc,
                    )
                }),
            }
        };
        let time = |v: Value<'v>| match v {
            Value::Int(n) => Ok(n),
            other => Err(fail(format!(
                "CausalOrder: a vector clock's value is not an integer: {}",
                self.show_value(&other)
            ))),
        };
        // The nodes in the order their first line comes, with their hash
        // codes, as the override's map is filled.
        let mut nodes: Vec<(Value<'v>, i32)> = Vec::new();
        let find =
            |nodes: &[(Value<'v>, i32)], v: &Value<'v>, h: i32| -> Result<Option<usize>, Fail> {
                for (i, (n, nh)) in nodes.iter().enumerate() {
                    if *nh == h && tlc_eq(n, v, arena).map_err(|e| EvalError::value(&e, loc))? {
                        return Ok(Some(i));
                    }
                }
                Ok(None)
            };
        let mut parts = Vec::with_capacity(items.len());
        for &item in items {
            let id = self.apply_op_values(*node, &[item], env, ctx, loc)?;
            let vc = self.apply_op_values(*clock, &[item], env, ctx, loc)?;
            let own = time(self.select(&vc, &id, loc, arena)?)?;
            let hosts = self.apply_op_values(*domain, &[vc], env, ctx, loc)?;
            let hosts = elements(&hosts, arena).map_err(|e| EvalError::value(&e, loc))?;
            let h = hasher.hash_code(key(&id)?);
            let n = match find(&nodes, &id, h)? {
                Some(n) => n,
                None => {
                    nodes.push((id, h));
                    nodes.len() - 1
                }
            };
            let mut seen = Vec::with_capacity(hosts.len());
            for host in hosts {
                seen.push((*host, time(self.select(&vc, host, loc, arena)?)?));
            }
            parts.push((n, own, seen));
        }
        let mut lines = Vec::with_capacity(parts.len());
        for (node, own, seen) in parts {
            let mut clock = Vec::with_capacity(seen.len());
            for (host, t) in seen {
                let other = match key(&host) {
                    Ok(k) => find(&nodes, &host, hasher.hash_code(k))?,
                    Err(_) => None,
                };
                clock.push((other, t));
            }
            lines.push(crate::vclock::Line {
                node,
                time: own,
                clock,
            });
        }
        let hashes: Vec<i32> = nodes.iter().map(|&(_, h)| h).collect();
        let Some(order) = crate::vclock::hash_map_order(&hashes) else {
            return Err(EvalError::unsupported(
                "CausalOrder with more than eight node identifiers of one hash bucket",
                loc,
            ));
        };
        let sorted = crate::vclock::causal_order(&lines, nodes.len(), &order).map_err(|e| {
            let (line, what) = match e {
                crate::vclock::OrderError::UnknownNode { line } => {
                    (line, "names a node that has no line in the log".to_owned())
                }
                crate::vclock::OrderError::MissingEvent { line, node, time } => (
                    line,
                    format!(
                        "says node {} reached {time}, which the log has no line for",
                        self.show_value(&nodes[node].0)
                    ),
                ),
            };
            fail(format!(
                "CausalOrder: the vector clock of line {} of the log {what}",
                line + 1
            ))
        })?;
        Ok(Value::tuple(Values::from_iter_in(
            sorted.into_iter().map(|i| items[i]),
            arena,
        )))
    }

    /// What reads the process's environment or files: IOUtils' `IOEnv`, Json's readers.
    fn std_io<'a, 'v>(
        &'a self,
        op: StdOp,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        let fail = |m: String| EvalError::eval(m, loc);
        match op {
            // `IOEnv`: each environment variable's name to its value, both
            // strings, as TLC's IOUtils gives them.
            StdOp::IoEnv => {
                let arena = env.arena();
                let mut pairs = Pairs::new_in(arena);
                for (name, value) in std::env::vars_os() {
                    let (Some(name), Some(value)) = (name.to_str(), value.to_str()) else {
                        continue;
                    };
                    pairs.push((
                        Value::text(name, &self.symbols, arena),
                        Value::text(value, &self.symbols, arena),
                    ));
                }
                Value::function(pairs).map_err(|e| EvalError::value(&e, loc))
            }
            // `JsonDeserialize(file)` and `ndJsonDeserialize(file)`: the
            // file, relative to the working directory as TLC reads it,
            // as a value (`json`).
            StdOp::JsonDeserialize(lines) => {
                let [f] = args else {
                    return Err(fail("JsonDeserialize takes one argument".to_owned()));
                };
                let name = self.arg_value(f, env, ctx)?;
                let Some(path) = name.as_text(&self.symbols) else {
                    return Err(fail(
                        "the argument of JsonDeserialize must be a string".to_owned(),
                    ));
                };
                let text = std::fs::read_to_string(path).map_err(|e| {
                    let kind = e.to_string();
                    let kind = kind.split(" (os error").next().unwrap_or(&kind);
                    fail(format!("{path} ({kind})"))
                })?;
                crate::json::read(&text, lines, &self.symbols, env.arena()).map_err(fail)
            }
            _ => Err(fail(format!(
                "internal: {op:?} is not among std_io's operators"
            ))),
        }
    }

    /// The operators of `stdlib` that take their arguments' values.
    fn std_values<'a, 'v>(
        &'a self,
        op: StdOp,
        args: &'a [Arg],
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Value<'v>, Fail> {
        let arena = env.arena();
        // `Print(a, b)` prints both, two spaces apart, as TLC.
        let print = &mut |vs: &[Value<'v>]| {
            let shown: Vec<String> = vs.iter().map(|v| self.show_value(v)).collect();
            crate::output::print(&shown.join("  "));
        };
        let show = &|v: &Value<'v>| self.show_value(v);
        let v = |a| self.arg_value(a, env, ctx);
        // Most operators take one to three arguments: on the stack,
        // not collected into a vector.
        match args {
            [] => stdlib::apply(op, &[], arena, print, show),
            [a] => stdlib::apply(op, &[v(a)?], arena, print, show),
            [a, b] => stdlib::apply(op, &[v(a)?, v(b)?], arena, print, show),
            [a, b, c] => stdlib::apply(op, &[v(a)?, v(b)?, v(c)?], arena, print, show),
            _ => {
                let values = args.iter().map(v).collect::<Result<Vec<_>, _>>()?;
                stdlib::apply(op, &values, arena, print, show)
            }
        }
        .map_err(|e| EvalError::std(e, loc))
    }

    /// Calls `f` with each binding of `bounds`' variables to elements of
    /// their domains, in TLC's order (the first bound outermost), and the
    /// bound values in that order, until `f` breaks. Every domain is
    /// evaluated first, in `env`, as TLC's `Tool.contexts` does: a domain
    /// cannot name a variable bound beside it (SANY refuses it). Each
    /// binding's frames are taken off after `f`, unless `keep`.
    pub(crate) fn for_each_binding<'f, 'a, 'v, B>(
        &'a self,
        bounds: &'a [Bound],
        env: Env<'f, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        keep: bool,
        f: &mut OnBinding<'_, 'f, 'a, 'v, B>,
    ) -> Result<ControlFlow<B>, Fail> {
        let mut domains = Vec::with_capacity(bounds.len());
        for b in bounds {
            let Some(domain) = &b.domain else {
                return Err(EvalError::unsupported(
                    "an unbounded quantifier or CHOOSE",
                    None,
                ));
            };
            domains.push(self.eval(domain, env, ctx)?);
        }
        let mut lists = Vec::with_capacity(bounds.len());
        for (b, set) in bounds.iter().zip(&domains) {
            lists.push(self.bound_elements(set, b.domain.as_ref(), env.arena())?);
        }
        let mut walk = Walk {
            keep,
            values: Vec::new(),
            f,
        };
        self.bind_bounds(bounds, &lists, env, &mut walk)
    }

    fn bind_bounds<'f, 'a, 'v, B>(
        &'a self,
        bounds: &'a [Bound],
        lists: &[&'v [Value<'v>]],
        env: Env<'f, 'a, 'v>,
        walk: &mut Walk<'_, '_, 'f, 'a, 'v, B>,
    ) -> Result<ControlFlow<B>, Fail> {
        let (Some((b, rest)), Some((items, more))) = (bounds.split_first(), lists.split_first())
        else {
            return (walk.f)(env, &walk.values);
        };
        if !b.tuple {
            return self.bind_params(&b.params, items, rest, more, env, walk);
        }
        let loc = b.domain.as_ref().and_then(|d| d.loc.as_ref());
        let mark = env.mark();
        for item in items.iter() {
            let Value::Tuple(parts) = *item else {
                return Err(EvalError::eval(
                    "a tuple pattern over a set of non-tuples",
                    loc,
                ));
            };
            if parts.len() != b.params.len() {
                return Err(EvalError::eval("a tuple pattern of the wrong length", loc));
            }
            let mut inner = env;
            for (&p, &v) in b.params.iter().zip(parts.iter()) {
                inner = inner.bind(p, Binding::Value(v));
                walk.values.push(v);
            }
            let flow = self.bind_bounds(rest, more, inner, walk);
            walk.values.truncate(walk.values.len() - parts.len());
            if !walk.keep {
                env.end(mark);
            }
            if let ControlFlow::Break(x) = flow? {
                return Ok(ControlFlow::Break(x));
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    /// The variables `params` of one bound, each over `items`, the first
    /// outermost; then the bounds after it.
    fn bind_params<'f, 'a, 'v, B>(
        &'a self,
        params: &[ParamId],
        items: &[Value<'v>],
        bounds: &'a [Bound],
        lists: &[&'v [Value<'v>]],
        env: Env<'f, 'a, 'v>,
        walk: &mut Walk<'_, '_, 'f, 'a, 'v, B>,
    ) -> Result<ControlFlow<B>, Fail> {
        let Some((&p, ps)) = params.split_first() else {
            return self.bind_bounds(bounds, lists, env, walk);
        };
        let mark = env.mark();
        for &v in items {
            let inner = env.bind(p, Binding::Value(v));
            walk.values.push(v);
            let flow = self.bind_params(ps, items, bounds, lists, inner, walk);
            walk.values.pop();
            if !walk.keep {
                env.end(mark);
            }
            if let ControlFlow::Break(x) = flow? {
                return Ok(ControlFlow::Break(x));
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    /// Every binding of `bounds`' variables, as [`Model::for_each_binding`],
    /// collected as environments, their frames kept.
    pub(crate) fn bindings<'f, 'a, 'v>(
        &'a self,
        bounds: &'a [Bound],
        env: Env<'f, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Vec<Env<'f, 'a, 'v>>, Fail> {
        let mut envs = Vec::new();
        let _: ControlFlow<()> =
            self.for_each_binding(bounds, env, ctx, true, &mut |inner, _| {
                envs.push(inner);
                Ok(ControlFlow::Continue(()))
            })?;
        Ok(envs)
    }

    /// Each binding of `bounds`' variables, the first varying fastest, as
    /// TLC's `ContextEnumerator` gives an action's or the initial
    /// predicate's `\E n, m \in S` (`<<2, 1>>` before `<<1, 2>>`); a tuple
    /// pattern is one variable. Kept in the frames, as [`Model::bindings`].
    pub(crate) fn bindings_first_fastest<'f, 'a, 'v>(
        &'a self,
        bounds: &'a [Bound],
        env: Env<'f, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Vec<Env<'f, 'a, 'v>>, Fail> {
        // Each variable, or tuple pattern, with its domain's elements.
        let mut dims: Vec<(&'a Bound, Option<ParamId>, &'v [Value<'v>])> = Vec::new();
        for b in bounds {
            let Some(domain) = &b.domain else {
                return Err(EvalError::unsupported(
                    "an unbounded quantifier or CHOOSE",
                    None,
                ));
            };
            let set = self.eval(domain, env, ctx)?;
            let items = elements_in_tlc_order(&set, env.arena())
                .map_err(|e| EvalError::value(&e, domain.loc.as_ref()))?;
            if b.tuple {
                dims.push((b, None, items));
            } else {
                dims.extend(b.params.iter().map(|&p| (b, Some(p), items)));
            }
        }
        let mut envs = Vec::new();
        if dims.iter().any(|(_, _, items)| items.is_empty()) {
            return Ok(envs);
        }
        let mut at = vec![0usize; dims.len()];
        loop {
            let mut inner = env;
            for (&(b, param, items), &i) in dims.iter().zip(&at) {
                let item = items[i];
                match param {
                    Some(p) => inner = inner.bind(p, Binding::Value(item)),
                    None => {
                        let loc = b.domain.as_ref().and_then(|d| d.loc.as_ref());
                        let Value::Tuple(parts) = item else {
                            return Err(EvalError::eval(
                                "a tuple pattern over a set of non-tuples",
                                loc,
                            ));
                        };
                        if parts.len() != b.params.len() {
                            return Err(EvalError::eval(
                                "a tuple pattern of the wrong length",
                                loc,
                            ));
                        }
                        for (&p, &v) in b.params.iter().zip(parts.iter()) {
                            inner = inner.bind(p, Binding::Value(v));
                        }
                    }
                }
            }
            envs.push(inner);
            // The odometer, its first wheel fastest.
            let mut d = 0;
            loop {
                if d == dims.len() {
                    return Ok(envs);
                }
                at[d] += 1;
                if at[d] < dims[d].2.len() {
                    break;
                }
                at[d] = 0;
                d += 1;
            }
        }
    }

    /// `[bounds |-> body]`: the function made, or, over a set that cannot
    /// be listed, kept as its body ([`Value::Lambda`]), as TLC's
    /// `FcnLambdaValue`. Its domains are tried as listed first, so that a
    /// function over listed sets costs nothing more.
    fn function_or_lambda<'a, 'v>(
        &'a self,
        bounds: &'a [Bound],
        body: &'a Arg,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Value<'v>, Fail> {
        match self.function(bounds, arg_expr(body)?, env, ctx) {
            Ok(v) => Ok(v),
            Err(e) => match self.lambda(bounds, body, env, ctx)? {
                Some(l) => Ok(l),
                None => Err(e),
            },
        }
    }

    /// `[bounds |-> body]` kept as its body, with the frames and states of
    /// `env` and `ctx`; `None` when every domain can be listed, or a bound
    /// has no domain.
    fn lambda<'a, 'v>(
        &'a self,
        bounds: &'a [Bound],
        body: &'a Arg,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Option<Value<'v>>, Fail> {
        let arena = env.arena();
        let mut domains = Vec::with_capacity(bounds.len());
        let mut listable = true;
        for bound in bounds {
            let Some(domain) = &bound.domain else {
                return Ok(None);
            };
            let set = self.eval(domain, env, ctx)?;
            if cardinality(&set).is_err() {
                listable = false;
            }
            domains.push(set);
        }
        if listable || bounds.is_empty() {
            return Ok(None);
        }
        // Its domain: the set, or the product of each variable's.
        let mut parts = Vec::new();
        for (bound, set) in bounds.iter().zip(&domains) {
            let n = if bound.tuple { 1 } else { bound.params.len() };
            parts.extend(std::iter::repeat_n(*set, n));
        }
        let domain = match parts.as_slice() {
            [one] => *one,
            _ => Value::lazy(LazySet::Product(arena.alloc_slice_copy(&parts)), arena),
        };
        // As TLC prints it: each bound by its first variable (a tuple's
        // whole, its set in parentheses), then where the body is written.
        let name = |p: &ParamId| self.spec.param(*p).name.as_str();
        let shown_bounds: Vec<String> = bounds
            .iter()
            .zip(&domains)
            .map(|(b, set)| {
                let set = self.show_value(set);
                if b.tuple {
                    let names: Vec<&str> = b.params.iter().map(name).collect();
                    format!("<<{}>> \\in ({set})", names.join(", "))
                } else {
                    format!("{} \\in {set}", b.params.first().map_or("", name))
                }
            })
            .collect();
        let at = arg_expr(body)?
            .loc
            .as_ref()
            .map_or_else(String::new, |l| format!(" {l}"));
        let shown = format!("[{} |-> <expression{at}>]", shown_bounds.join(", "));
        let (links, top, cur, next, primed) = self.captured(env, ctx, false);
        let body = arena.alloc(FcnBody {
            model: self,
            bounds,
            body,
            links,
            top,
            cur,
            next,
            primed,
        });
        Ok(Some(Value::Lambda(arena.alloc(Lambda {
            domain,
            excepts: &[],
            shown: arena.alloc_str(&shown),
            body,
        }))))
    }

    /// `[x \in S, y \in T |-> body]`, materialized.
    fn function<'a, 'v>(
        &'a self,
        bounds: &'a [Bound],
        body: &'a Expr,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Value<'v>, Fail> {
        let arena = env.arena();
        let mut pairs = Pairs::new_in(arena);
        // An argument is the element of each bound's set, one for a tuple
        // pattern whatever its length (`[<<y>> \in S |-> e]` is a function
        // on `S`, whose elements are tuples of one, not on their
        // components), and a tuple of them when there are several.
        let patterned = bounds.iter().any(|b| b.tuple);
        let _: ControlFlow<()> =
            self.for_each_binding(bounds, env, ctx, false, &mut |inner, values| {
                let key = if patterned {
                    let mut parts = Vec::with_capacity(bounds.len());
                    let mut rest = values;
                    for b in bounds {
                        let (own, after) = rest.split_at(b.params.len().min(rest.len()));
                        if b.tuple {
                            parts.push(Value::Tuple(arena.alloc_slice_copy(own)));
                        } else {
                            parts.extend_from_slice(own);
                        }
                        rest = after;
                    }
                    match parts.as_slice() {
                        [one] => *one,
                        _ => Value::Tuple(arena.alloc_slice_copy(&parts)),
                    }
                } else {
                    match values {
                        [one] => *one,
                        _ => Value::Tuple(arena.alloc_slice_copy(values)),
                    }
                };
                pairs.push((key, self.eval(body, inner, ctx)?));
                Ok(ControlFlow::Continue(()))
            })?;
        // The keys come in TLC's order without duplicates: each domain's
        // elements are normalized, and the keys of several variables are
        // tuples in nested order, which is lexicographic, TLC's order on
        // tuples of one length. No sort is needed.
        Ok(Value::function_sorted(&pairs, arena))
    }

    /// `f[arg]` for a function value; `arena` for comparing arguments.
    pub(crate) fn select<'v>(
        &self,
        f: &Value<'v>,
        arg: &Value<'v>,
        loc: Option<&Loc>,
        arena: &'v Bump,
    ) -> Result<Value<'v>, Fail> {
        let missing = || {
            let (message, by) = match (f, arg) {
                // TLC's message for a record's missing field, with its
                // place.
                (Value::Record(_), Value::Str(field)) => (
                    format!(
                        "Attempted to select nonexistent field \"{}\" from the record\n{}",
                        self.symbols.text(*field),
                        self.show_value(f)
                    ),
                    Raised::EvaluatorAt,
                ),
                _ => (
                    format!(
                        "Attempted to apply function:\n{}\nto argument {}, which is not in the domain of the function.",
                        self.show_value(f),
                        self.show_value(arg)
                    ),
                    Raised::Evaluator,
                ),
            };
            EvalError::raised(message, loc, by)
        };
        match (*f, *arg) {
            (Value::Tuple(items), Value::Int(i)) => usize::try_from(i)
                .ok()
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| items.get(i))
                .copied()
                .ok_or_else(missing),
            (Value::Record(fields), Value::Str(s)) => fields
                .iter()
                .find(|(name, _)| *name == s)
                .map(|(_, v)| *v)
                .ok_or_else(missing),
            // A domain of consecutive integers, indexed: the key found is
            // checked to be the argument, else the domain is scanned below.
            (Value::Fcn(fcn), Value::Int(i))
                if let (Some(Value::Int(lo)), Some(Value::Int(hi))) =
                    (fcn.domain.first(), fcn.domain.last())
                    && i64::from(*hi) - i64::from(*lo) + 1 == fcn.domain.len() as i64
                    && let Ok(k) = usize::try_from(i64::from(i) - i64::from(*lo))
                    && matches!(fcn.domain.get(k), Some(Value::Int(n)) if *n == i) =>
            {
                usize::try_from(i64::from(i) - i64::from(*lo))
                    .ok()
                    .and_then(|k| fcn.values.get(k))
                    .copied()
                    .ok_or_else(missing)
            }
            // Each key against the argument: a scalar of the argument's
            // kind compared as it is, any other through `tlc_eq` (an
            // integer against a string is TLC's error).
            (Value::Fcn(fcn), _) => {
                let kind = scalar_kind(arg);
                // A larger domain of compound keys, kept sorted in TLC's
                // order: searched by halves, or scanned when a comparison
                // errs (keys of several kinds).
                if kind.is_none()
                    && fcn.domain.len() > 8
                    && let Ok(Ok(i)) = binary_search(fcn.domain, arg, arena)
                {
                    return fcn.values.get(i).copied().ok_or_else(missing);
                }
                for (k, v) in fcn.domain.iter().zip(fcn.values.iter()) {
                    let equal = if kind.is_some() && scalar_kind(k) == kind {
                        scalar_eq(k, arg)
                    } else {
                        self.equals(k, arg, false, loc, arena)?
                    };
                    if equal {
                        return Ok(*v);
                    }
                }
                Err(missing())
            }
            // The points `EXCEPT` gave it, then its body, which checks the
            // argument is in its domain.
            (Value::Lambda(l), _) => {
                for (k, v) in l.excepts {
                    if tlc_eq(k, arg, arena).map_err(|e| EvalError::value(&e, loc))? {
                        return Ok(*v);
                    }
                }
                l.body
                    .apply(arg, arena)
                    .map_err(|e| EvalError::value(&e, loc))
            }
            _ if f.is_function() => Err(missing()),
            _ => Err(EvalError::raised(
                format!("A non-function ({}) was applied as a function.", a_kind(f)),
                loc,
                Raised::EvaluatorAt,
            )),
        }
    }

    /// The value `e` names inside the state the context reads: a
    /// variable, or `f[x]` or `r.h` of such a value, read in place rather
    /// than evaluated as an application. `None` for any other expression,
    /// or a variable without a value yet (evaluated then as usual, with
    /// its error), before anything of `e` is evaluated.
    fn place<'a, 'v>(
        &'a self,
        e: &'a Expr,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Option<Value<'v>>, Fail> {
        let loc = e.loc.as_ref();
        match e.as_apply() {
            Some((OpRef::Decl(d), [], _)) => Ok(self.slots[d.index()].and_then(|slot| {
                let vars = if ctx.primed { ctx.next } else { ctx.cur };
                vars.get(slot)
            })),
            Some((OpRef::BuiltIn(BuiltIn::FcnApply), [Arg::Expr(f), Arg::Expr(x)], _)) => {
                let Some(function) = self.place(f, env, ctx)? else {
                    return Ok(None);
                };
                let argument = self.eval(x, env, ctx)?;
                self.select(&function, &argument, loc, env.arena())
                    .map(Some)
            }
            Some((OpRef::BuiltIn(BuiltIn::RcdSelect), [Arg::Expr(r), name], _)) => {
                let Some(record) = self.place(r, env, ctx)? else {
                    return Ok(None);
                };
                let field = Value::Str(self.field(name, loc)?);
                self.select(&record, &field, loc, env.arena()).map(Some)
            }
            _ => Ok(None),
        }
    }

    /// `f` with the value at `path` replaced by `update(old)`; an argument
    /// outside the domain leaves `f` as it is, as in TLC, with TLC's warning
    /// naming the place of the function's expression (`base`).
    fn except<'v>(
        &self,
        f: &Value<'v>,
        path: &[Value<'v>],
        update: &mut dyn FnMut(Value<'v>) -> Result<Value<'v>, Fail>,
        (loc, base): (Option<&Loc>, Option<&Loc>),
        arena: &'v Bump,
    ) -> Result<Value<'v>, Fail> {
        let missing = || {
            if let Some(at) = base {
                crate::output::warning(&format!(
                    "The EXCEPT was applied to non-existing fields of the value at\n{at}"
                ));
            }
        };
        let Some((key, rest)) = path.split_first() else {
            return update(*f);
        };
        // Each representation is updated in place: the domain does not
        // change, so nothing is sorted again.
        let position = |keys: &mut dyn Iterator<Item = Value<'v>>| -> Result<Option<usize>, Fail> {
            for (i, k) in keys.enumerate() {
                if tlc_eq(&k, key, arena).map_err(|e| EvalError::value(&e, loc))? {
                    return Ok(Some(i));
                }
            }
            Ok(None)
        };
        match *f {
            // A function over a set that cannot be listed: the point added
            // to its `EXCEPT`s, if the argument is in its domain.
            Value::Lambda(l) => {
                if !self.member(&l.domain, key, loc, arena)? {
                    missing();
                    return Ok(*f);
                }
                let old = self.select(f, key, loc, arena)?;
                let new = self.except(&old, rest, update, (loc, base), arena)?;
                let mut excepts = BumpVec::with_capacity_in(l.excepts.len() + 1, arena);
                excepts.push((*key, new));
                excepts.extend_from_slice(l.excepts);
                Ok(Value::Lambda(arena.alloc(Lambda {
                    excepts: excepts.into_bump_slice(),
                    ..*l
                })))
            }
            // A key of another kind is an error, as TLC's `TupleValue.select`
            // and `RecordValue.select`. Not for the empty tuple, which kripke
            // holds for the empty function too, where TLC only warns.
            Value::Tuple(items) if !items.is_empty() && !matches!(key, Value::Int(_)) => {
                Err(EvalError::raised(
                    format!(
                        "Attempted to access tuple at a non integral index: {}",
                        self.show_value(key)
                    ),
                    loc,
                    Raised::Evaluator,
                ))
            }
            Value::Record(_) if key.kind() != "string" => Err(EvalError::raised(
                format!(
                    "Attempted to access record by a non-string argument: {}",
                    self.show_value(key)
                ),
                loc,
                Raised::Evaluator,
            )),
            Value::Tuple(items) => {
                let Some(i) = position(
                    &mut (1..=items.len())
                        .map(|i| Value::Int(i32::try_from(i).unwrap_or(i32::MAX))),
                )?
                else {
                    missing();
                    return Ok(*f);
                };
                let new = self.except(&items[i], rest, update, (loc, base), arena)?;
                Ok(Value::Tuple(replaced(arena, items, i, new)))
            }
            Value::Record(fields) => {
                let Some(i) = position(&mut fields.iter().map(|(n, _)| Value::Str(*n)))? else {
                    missing();
                    return Ok(*f);
                };
                let new = self.except(&fields[i].1, rest, update, (loc, base), arena)?;
                Ok(Value::Record(
                    arena.alloc_slice_fill_iter(
                        fields
                            .iter()
                            .enumerate()
                            .map(|(j, &(name, v))| (name, if j == i { new } else { v })),
                    ),
                ))
            }
            Value::Fcn(fcn) => {
                let Some(i) = position(&mut fcn.domain.iter().copied())? else {
                    missing();
                    return Ok(*f);
                };
                let new = self.except(&fcn.values[i], rest, update, (loc, base), arena)?;
                Ok(Value::Fcn(arena.alloc(kripke_value::Fcn {
                    domain: fcn.domain,
                    values: replaced(arena, fcn.values, i, new),
                })))
            }
            _ => Err(EvalError::raised(
                format!(
                    "Attempted to apply EXCEPT construct to the value {}.",
                    self.show_value(f)
                ),
                loc,
                Raised::Evaluator,
            )),
        }
    }

    /// The `$Pair`'s two operands.
    fn pair<'a>(arg: &'a Arg, loc: Option<&Loc>) -> Result<(&'a Arg, &'a Arg), Fail> {
        match arg_expr(arg)?.as_apply() {
            Some((OpRef::BuiltIn(BuiltIn::Pair), [a, b], _)) => Ok((a, b)),
            _ => Err(EvalError::eval("internal: expected a $Pair", loc)),
        }
    }

    fn field(&self, arg: &Arg, loc: Option<&Loc>) -> Result<Symbol, Fail> {
        match &arg_expr(arg)?.kind {
            ExprKind::Str(s) => Ok(self.literals[s.index()]),
            _ => Err(EvalError::eval("internal: expected a field name", loc)),
        }
    }

    /// `f[arg]` where `f` is a function definition: its body at `arg`,
    /// without building the whole function (whose domain may be
    /// infinite, as `Seq(S)`'s is); with `then`, that body applied to it
    /// as well (`f[arg][then]`), without building it either.
    fn apply_fcn_def<'a, 'v>(
        &'a self,
        d: DefId,
        arg: Value<'v>,
        then: Option<Value<'v>>,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Option<Value<'v>>, Fail> {
        let body = &self.spec.def(d).body;
        let Some((
            OpRef::BuiltIn(
                b @ (BuiltIn::RecursiveFcnSpec
                | BuiltIn::NonRecursiveFcnSpec
                | BuiltIn::FcnConstructor),
            ),
            [body_arg],
            bounds,
        )) = body.as_apply()
        else {
            return Ok(None);
        };
        let (name, bounds) = match (b, bounds.split_first()) {
            (BuiltIn::RecursiveFcnSpec, Some((name, rest))) if name.params.len() == 1 => {
                (Some(name.params[0]), rest)
            }
            (BuiltIn::NonRecursiveFcnSpec | BuiltIn::FcnConstructor, _) => (None, bounds),
            _ => return Ok(None),
        };
        // `Double == [n \in Nat |-> 2 * n]`: applied without being made,
        // as TLC's `FcnLambdaValue`, when a domain cannot be listed; over
        // ones that can, made (and kept) as before. So is `f[x \in S] == e`
        // of constants (`GetDirection[c, d \in Floor]`), computed once as
        // TLC computes it rather than its body evaluated at each use.
        if b == BuiltIn::FcnConstructor
            || (b == BuiltIn::NonRecursiveFcnSpec && self.precomputed[d.index()])
        {
            // Made and kept already: applied as kept.
            if self.cache[d.index()].get().is_some() {
                return Ok(None);
            }
            let mut listable = true;
            for bound in bounds {
                let Some(domain) = &bound.domain else {
                    return Ok(None);
                };
                if cardinality(&self.eval(domain, env, ctx)?).is_err() {
                    listable = false;
                }
            }
            if listable {
                return Ok(None);
            }
        }
        let recursion = name.map(|n| (n, d));
        self.apply_lambda(
            bounds,
            body_arg,
            recursion,
            &self.spec.def(d).name,
            (arg, then),
            env,
            ctx,
            loc,
        )
    }

    /// `[x \in S |-> e][a]` with `S` one that cannot be listed, or any
    /// `S` when `always`: applied without making the function, as a
    /// definition is ([`Model::apply_fcn_def`]) and as TLC applies its
    /// `FcnLambdaValue`.
    fn apply_fcn_constructor<'a, 'v>(
        &'a self,
        f: &'a Expr,
        arg: Value<'v>,
        always: bool,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Option<Value<'v>>, Fail> {
        let Some((OpRef::BuiltIn(BuiltIn::FcnConstructor), [body_arg], bounds)) = f.as_apply()
        else {
            return Ok(None);
        };
        let mut listable = true;
        for bound in bounds {
            let Some(domain) = &bound.domain else {
                return Ok(None);
            };
            if cardinality(&self.eval(domain, env, ctx)?).is_err() {
                listable = false;
            }
        }
        if listable && !always {
            return Ok(None);
        }
        self.apply_lambda(
            bounds,
            body_arg,
            None,
            "the function",
            (arg, None),
            env,
            ctx,
            loc,
        )
    }

    /// A function's body at `arg`, each bound variable bound to its part
    /// of `arg` after checking it is in its domain; `recursion` binds the
    /// function's own name, for a recursive definition. With `then`, the
    /// body is applied to it too, a function constructor without being
    /// made (`trcl[n-1][x, y]`, as TLC's `FcnLambdaValue` is applied).
    /// `None` when the bounds or `arg` are not of a form applied this way.
    #[allow(clippy::too_many_arguments)]
    fn apply_lambda<'a, 'v>(
        &'a self,
        bounds: &'a [Bound],
        body_arg: &'a Arg,
        recursion: Option<(ParamId, DefId)>,
        label: &str,
        (arg, then): (Value<'v>, Option<Value<'v>>),
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        loc: Option<&Loc>,
    ) -> Result<Option<Value<'v>>, Fail> {
        // Each variable with its domain: `f[n \in Nat, v \in S]` is applied
        // to a pair, each part in its own domain.
        // A tuple pattern (`<<k, l>> \in S`) takes one part, an element
        // of its set, whose components its names are.
        let mut vars: Vec<(&[ParamId], bool, &Expr)> = Vec::new();
        for bound in bounds {
            let Some(domain) = &bound.domain else {
                return Ok(None);
            };
            if bound.tuple {
                vars.push((&bound.params, true, domain));
            } else {
                vars.extend(
                    bound
                        .params
                        .iter()
                        .map(|p| (std::slice::from_ref(p), false, domain)),
                );
            }
        }
        let parts: Vec<Value<'v>> = match (vars.len(), arg) {
            (0, _) => return Ok(None),
            (1, _) => vec![arg],
            (n, Value::Tuple(items)) if items.len() == n => items.to_vec(),
            _ => return Ok(None),
        };
        let _depth = Depth::enter(loc)?;
        let mark = env.mark();
        let mut inner = match recursion {
            Some((name, d)) => env.bind(name, Binding::FcnDef(d)),
            None => env,
        };
        let value = (|| {
            for (&(names, pattern, domain), &part) in vars.iter().zip(&parts) {
                let set = self.eval(domain, inner, ctx)?;
                let outside = || {
                    EvalError::raised(
                        format!(
                            "attempted to apply {label} to {}, which is not in its domain",
                            arg.show(&self.symbols)
                        ),
                        loc,
                        Raised::Evaluator,
                    )
                };
                if !self.member(&set, &part, loc, env.arena())? {
                    return Err(outside());
                }
                match (pattern, part, names) {
                    (true, Value::Tuple(items), _) if items.len() == names.len() => {
                        for (&p, &item) in names.iter().zip(items) {
                            inner = inner.bind(p, Binding::Value(item));
                        }
                    }
                    (false, _, &[p]) => inner = inner.bind(p, Binding::Value(part)),
                    _ => return Err(outside()),
                }
            }
            let body = arg_expr(body_arg)?;
            let Some(next) = then else {
                return self.eval(body, inner, ctx);
            };
            if let Some(v) = self.apply_fcn_constructor(body, next, true, inner, ctx, loc)? {
                return Ok(v);
            }
            let f = self.eval(body, inner, ctx)?;
            self.select(&f, &next, loc, env.arena())
        })();
        env.end(mark);
        value.map(Some)
    }

    /// The function definition an expression names, if it is one applied
    /// with `[ ]`: `Sum` in `Sum[s]`.
    fn fcn_def_of(&self, e: &Expr, env: Env<'_, '_, '_>) -> Option<DefId> {
        match e.as_apply()? {
            (OpRef::Def(d), [], _) if self.plain_def(d) && self.spec.def(d).params.is_empty() => {
                Some(d)
            }
            (OpRef::Param(p), [], _) => match env.lookup_binding(p)? {
                Binding::FcnDef(d) => Some(d),
                _ => None,
            },
            _ => None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn quantifier<'a, 'v>(
        &'a self,
        bounds: &'a [Bound],
        body: &'a Arg,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        exists: bool,
        at: Option<&Loc>,
    ) -> Result<bool, Fail> {
        let mut decide = |inner: Env<'_, 'a, 'v>, _: &[Value<'v>]| {
            Ok(if self.body_bool(body, inner, ctx, at)? == exists {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            })
        };
        // One variable: its set evaluated once, and gone through a subset at
        // a time when it is a `SUBSET` (or a filter of one) too large to
        // list cheaply.
        let found = if let [b] = bounds
            && !b.tuple
            && let [p] = b.params.as_slice()
            && let Some(domain) = &b.domain
        {
            let set = self.eval(domain, env, ctx)?;
            if let Some(found) = self.quantifier_over_subsets(*p, &set, body, env, ctx, exists)? {
                return Ok(found);
            }
            let items = self.bound_elements(&set, Some(domain), env.arena())?;
            return self.quantifier_over(*p, items, body, env, ctx, exists, at);
        } else {
            self.for_each_binding(bounds, env, ctx, false, &mut decide)?
        };
        Ok(if found.is_break() { exists } else { !exists })
    }

    /// The quantifier of one variable `p` over `items`. What its body makes
    /// stays in the arena until the evaluation ends, so once that has grown
    /// by `SCRATCH_AFTER` the rest goes on in arenas of their own.
    #[allow(clippy::too_many_arguments)]
    fn quantifier_over<'a, 'v>(
        &'a self,
        p: ParamId,
        items: &[Value<'v>],
        body: &'a Arg,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        exists: bool,
        at: Option<&Loc>,
    ) -> Result<bool, Fail> {
        let arena = env.arena();
        let limit = arena.allocated_bytes() + SCRATCH_AFTER;
        let mark = env.mark();
        for (i, &v) in items.iter().enumerate() {
            let held = self.body_bool(body, env.bind(p, Binding::Value(v)), ctx, at);
            env.end(mark);
            if held? == exists {
                return Ok(exists);
            }
            if arena.allocated_bytes() > limit {
                return self.quantifier_in_scratch(p, &items[i + 1..], body, env, ctx, exists, at);
            }
        }
        Ok(!exists)
    }

    /// [`Model::quantifier_over`] in scratch arenas, each dropped once
    /// `SCRATCH_AFTER` is made in it. The values the environment's thunks
    /// and definitions keep go into each and those kept in it come back, so
    /// that nothing is evaluated more often than in one arena.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn quantifier_in_scratch<'a, 'v>(
        &'a self,
        p: ParamId,
        mut items: &[Value<'v>],
        body: &'a Arg,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        exists: bool,
        at: Option<&Loc>,
    ) -> Result<bool, Fail> {
        let memo = env.frames.memo.map(|outer| ThroughMemo {
            arena: env.arena(),
            outer,
        });
        while !items.is_empty() {
            let scratch = Bump::new();
            let memo = memo.as_ref().map(|m| m as &dyn Memo<'_>);
            let frames = env.frames.carried(env.top, &scratch, memo);
            let inner = Env::new(&frames, env.top);
            let mark = inner.mark();
            while let Some((&v, rest)) = items.split_first() {
                items = rest;
                let held = self.body_bool(body, inner.bind(p, Binding::Value(v)), ctx, at);
                inner.end(mark);
                if held? == exists {
                    return Ok(exists);
                }
                if scratch.allocated_bytes() > SCRATCH_AFTER {
                    break;
                }
            }
            env.frames.keep_from(&frames, env.top);
        }
        Ok(!exists)
    }

    /// `body` with `p` bound to the subset of `base` at indices `idx`, in
    /// frames of `links` made in `scratch`; `None` when `test` (a set
    /// filter's predicate) leaves the subset out.
    #[allow(clippy::too_many_arguments)]
    fn subset_holds<'a, 'v, 's>(
        &'a self,
        links: &[Link<'a, 'v>],
        top: u32,
        scratch: &'s Bump,
        p: ParamId,
        base: &[Value<'v>],
        idx: &[usize],
        test: Option<&(dyn FilterTest + 'v)>,
        body: &'a Arg,
        ctx: Ctx<'_, 'v>,
        memo: &'s dyn Memo<'s>,
    ) -> Result<Option<bool>, Fail>
    where
        'v: 's,
        'a: 's,
    {
        let frames = Frames::with_memo(scratch, memo);
        frames.restore(links);
        let inner = Env::new(&frames, top);
        let subset = Value::Set(scratch.alloc_slice_fill_iter(idx.iter().map(|&i| base[i])));
        if let Some(test) = test
            && !test
                .holds(&subset, scratch)
                .map_err(|e| EvalError::value(&e, None))?
        {
            return Ok(None);
        }
        self.arg_bool(body, inner.bind(p, Binding::Value(subset)), ctx)
            .map(Some)
    }

    /// `CHOOSE p \in set : body` when `set` is `SUBSET S`, or a filter of
    /// one, of more than 2^`SUBSETS_LISTED` subsets: the first subset in
    /// TLC's order whose body holds, each tested in a scratch arena emptied
    /// after it and only the one chosen made in the arena; `Some(None)` when
    /// none holds. `None` for any other set.
    fn choose_subset<'a, 'v>(
        &'a self,
        p: ParamId,
        set: &Value<'v>,
        body: &'a Arg,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Option<Option<Value<'v>>>, Fail> {
        let (base, test) = match set {
            Value::Lazy(LazySet::Subset(base)) => (*base, None),
            Value::Lazy(LazySet::Filter {
                domain: Value::Lazy(LazySet::Subset(base)),
                test,
            }) => (*base, Some(*test)),
            _ => return Ok(None),
        };
        let arena = env.arena();
        let Ok(base) = elements(&base, arena) else {
            return Ok(None);
        };
        if base.len() <= SUBSETS_LISTED || base.len() >= 64 {
            return Ok(None);
        }
        let links = env.frames.links(env.top);
        let memo = OuterMemo::new(env.arena());
        let mut scratch = Bump::new();
        let mut outcome: Result<Option<Value<'v>>, Fail> = Ok(None);
        let _ = for_each_combination(base.len(), &mut |idx| {
            let held = self.subset_holds(
                &links, env.top, &scratch, p, base, idx, test, body, ctx, &memo,
            );
            scratch.reset();
            match held {
                Ok(Some(true)) => {
                    outcome = Ok(Some(Value::Set(
                        arena.alloc_slice_fill_iter(idx.iter().map(|&i| base[i])),
                    )));
                    ControlFlow::Break(())
                }
                Ok(_) => ControlFlow::Continue(()),
                Err(e) => {
                    outcome = Err(e);
                    ControlFlow::Break(())
                }
            }
        });
        outcome.map(Some)
    }

    /// `{p \in set : body}` when `set` is `SUBSET S` of more than
    /// 2^`SUBSETS_LISTED` subsets: each subset made and tested in a scratch
    /// arena emptied after it, in TLC's order, and only those that pass
    /// made in the arena, so that what testing the others makes does not
    /// stay. `None` for any other set or bound.
    /// `{E \in SUBSET T : \A e \in E : Q}`, `Q` reading `E` only through
    /// `e`: `SUBSET {e \in T : Q}`, the same set, its subsets in the same
    /// order (by size, then by their elements' places in `T`), without going
    /// through all of `SUBSET T` (tlaplus/Examples' `SpanTreeTest5Nodes`,
    /// `SUBSET (SUBSET Nodes)`, 2^32 subsets of which 1,024 are kept).
    fn subsets_of_kept<'a, 'v>(
        &'a self,
        bound: &'a Bound,
        set: &Value<'v>,
        body: &'a Arg,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Option<Value<'v>>, Fail> {
        let (Value::Lazy(LazySet::Subset(base)), false, [p], Arg::Expr(body)) =
            (set, bound.tuple, bound.params.as_slice(), body)
        else {
            return Ok(None);
        };
        let Some((OpRef::BuiltIn(BuiltIn::BoundedForall), [Arg::Expr(q)], [inner])) =
            body.as_apply()
        else {
            return Ok(None);
        };
        let (false, [_], Some(domain)) = (inner.tuple, inner.params.as_slice(), &inner.domain)
        else {
            return Ok(None);
        };
        if !matches!(domain.as_apply(), Some((OpRef::Param(d), [], _)) if d == *p)
            || reads_param(q, *p)
        {
            return Ok(None);
        }
        let arena = env.arena();
        let Ok(items) = elements(base, arena) else {
            return Ok(None);
        };
        let mut kept = Values::new_in(arena);
        for &item in items {
            let mark = env.mark();
            let held = self
                .bind_pattern(inner, item, env)
                .and_then(|inside| self.eval_bool(q, inside, ctx));
            env.end(mark);
            if held? {
                kept.push(item);
            }
        }
        // Its elements in `T`'s order, which is TLC's: a set as it is.
        let kept = Value::Set(arena.alloc_slice_copy(&kept));
        Ok(Some(Value::lazy(LazySet::Subset(kept), arena)))
    }

    fn filter_subsets<'a, 'v>(
        &'a self,
        bound: &'a Bound,
        set: &Value<'v>,
        body: &'a Arg,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Option<Value<'v>>, Fail> {
        let (Value::Lazy(LazySet::Subset(base)), false, [p]) =
            (set, bound.tuple, bound.params.as_slice())
        else {
            return Ok(None);
        };
        let arena = env.arena();
        let Ok(base) = elements(base, arena) else {
            return Ok(None);
        };
        if base.len() <= SUBSETS_LISTED || base.len() >= 64 {
            return Ok(None);
        }
        let links = env.frames.links(env.top);
        let memo = OuterMemo::new(env.arena());
        let mut scratch = Bump::new();
        let mut kept = Values::new_in(arena);
        let mut failed = None;
        let _ = for_each_combination(base.len(), &mut |idx| {
            let held = self.subset_holds(
                &links, env.top, &scratch, *p, base, idx, None, body, ctx, &memo,
            );
            scratch.reset();
            match held {
                Ok(Some(true)) => {
                    // Its elements are the base's, already in the arena.
                    kept.push(Value::Set(
                        arena.alloc_slice_fill_iter(idx.iter().map(|&i| base[i])),
                    ));
                    ControlFlow::Continue(())
                }
                Ok(_) => ControlFlow::Continue(()),
                Err(e) => {
                    failed = Some(e);
                    ControlFlow::Break(())
                }
            }
        });
        if let Some(e) = failed {
            return Err(e);
        }
        // Subsets in TLC's order of sets: a normalized set as they are.
        Ok(Some(Value::Set(kept.into_bump_slice())))
    }

    /// `\E p \in set : body` (`\A` unless `exists`) when `set` is
    /// `SUBSET S`, or a filter of one, of more than 2^`SUBSETS_LISTED`
    /// subsets: each subset made, filtered and its body evaluated in a
    /// scratch arena emptied after it, in TLC's order of the set, so that
    /// nothing of a subset outlives it but the truth of the body. `None`
    /// for any other set.
    #[allow(clippy::too_many_arguments)]
    fn quantifier_over_subsets<'a, 'v>(
        &'a self,
        p: ParamId,
        set: &Value<'v>,
        body: &'a Arg,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
        exists: bool,
    ) -> Result<Option<bool>, Fail> {
        let (base, test) = match set {
            Value::Lazy(LazySet::Subset(base)) => (*base, None),
            Value::Lazy(LazySet::Filter {
                domain: Value::Lazy(LazySet::Subset(base)),
                test,
            }) => (*base, Some(*test)),
            _ => return Ok(None),
        };
        let Ok(base) = elements(&base, env.arena()) else {
            return Ok(None);
        };
        if base.len() <= SUBSETS_LISTED || base.len() >= 64 {
            return Ok(None);
        }
        let links = env.frames.links(env.top);
        let memo = OuterMemo::new(env.arena());
        let mut scratch = Bump::new();
        let mut failed = None;
        let found = for_each_combination(base.len(), &mut |idx| {
            let decided = self.subset_holds(
                &links, env.top, &scratch, p, base, idx, test, body, ctx, &memo,
            );
            scratch.reset();
            match decided {
                // A subset the filter leaves out decides nothing.
                Ok(None) => ControlFlow::Continue(()),
                Ok(Some(b)) if b == exists => ControlFlow::Break(()),
                Ok(Some(_)) => ControlFlow::Continue(()),
                Err(e) => {
                    failed = Some(e);
                    ControlFlow::Break(())
                }
            }
        });
        if let Some(e) = failed {
            return Err(e);
        }
        Ok(Some(if found.is_break() { exists } else { !exists }))
    }

    fn set_of<'v>(&self, items: Values<'v>, loc: Option<&Loc>) -> Result<Value<'v>, Fail> {
        Value::set(items).map_err(|e| EvalError::value(&e, loc))
    }

    /// `TLCGet("config")`: TLC's record of how the run checks, its
    /// fields those TLC gives (`mode`, `deadlock`, `worker`, `seed`; a
    /// simulation's `depth`, `traces`, `aril`, `sched` too). A field whose
    /// name, or whose string value, the specification never writes is left
    /// out: kripke's strings are those of the specification, and it could
    /// not read that field or compare that value.
    fn tlc_config<'v>(&self, arena: &'v Bump, loc: Option<&Loc>) -> Result<Value<'v>, Fail> {
        let run = crate::tlc::run();
        let text = |t: &str| self.symbols.get(t).map(Value::Str);
        let int = |n: u64| Some(Value::Int(i32::try_from(n).unwrap_or(i32::MAX)));
        let mut wanted: Vec<(&str, Option<Value<'v>>)> = vec![
            ("deadlock", Some(Value::Bool(run.deadlock))),
            ("worker", int(run.workers)),
            ("seed", text(&run.seed.to_string())),
        ];
        match run.simulate {
            None => wanted.push(("mode", text("bfs"))),
            Some((depth, traces)) => wanted.extend([
                ("mode", text("simulate")),
                ("depth", int(depth)),
                ("traces", int(traces)),
                ("aril", text(&run.aril.to_string())),
                ("sched", text("random")),
            ]),
        }
        let mut fields = Fields::with_capacity_in(wanted.len(), arena);
        for (name, value) in wanted {
            if let (Some(name), Some(value)) = (self.symbols.get(name), value) {
                fields.push((name, value));
            }
        }
        Value::record(fields).map_err(|e| EvalError::value(&e, loc))
    }

    /// `TLCGet("revision")`: the record of the TLC release whose answers
    /// kripke gives (2026.02.28), so that a specification's check of TLC's
    /// version (`TLCGet("revision").timestamp >= ...`) holds where kripke
    /// has what it asks for. Fields whose names the specification never
    /// writes are left out, as for `"config"`.
    fn tlc_revision<'v>(&self, arena: &'v Bump, loc: Option<&Loc>) -> Result<Value<'v>, Fail> {
        let wanted = [
            ("timestamp", Value::Int(1_772_241_356)),
            (
                "date",
                Value::text("2026-02-28T01:15:56.452Z", &self.symbols, arena),
            ),
            ("count", Value::Int(8816)),
            ("tag", Value::text("b9e4b69", &self.symbols, arena)),
        ];
        let mut fields = Fields::with_capacity_in(wanted.len(), arena);
        for (name, v) in wanted {
            if let Some(name) = self.symbols.get(name) {
                fields.push((name, v));
            }
        }
        Value::record(fields).map_err(|e| EvalError::value(&e, loc))
    }

    /// `TLCGet("stats")`: TLC's record of the search's counts (`queue`,
    /// `distinct`, `initial`, `generated`, `diameter`, `duration`,
    /// `worker`), the fields the specification names.
    fn tlc_stats<'v>(&self, arena: &'v Bump, loc: Option<&Loc>) -> Result<Value<'v>, Fail> {
        let st = crate::tlc::stats();
        let int = |n: u64| Value::Int(i32::try_from(n).unwrap_or(i32::MAX));
        // `worker` is the number of the worker evaluating: kripke's
        // results are one worker's, and TLC's postcondition is evaluated
        // by none, so 0. A simulation's record has its own fields, those
        // TLC does not count -1, and the actions taken, which TLC counts
        // only when asked to (empty records, as TLC gives them after the
        // simulation), with the last behavior's number, the traces made.
        let simulating = crate::tlc::run().simulate.is_some();
        let named = |wanted: &[(&str, Value<'v>)]| {
            let mut fields = Fields::with_capacity_in(wanted.len(), arena);
            for &(name, v) in wanted {
                if let Some(name) = self.symbols.get(name) {
                    fields.push((name, v));
                }
            }
            Value::record(fields).map_err(|e| EvalError::value(&e, loc))
        };
        let (no_actions, behavior) = if simulating {
            let none = Value::EMPTY_RECORD;
            let behavior = named(&[("id", int(st.traces)), ("actions", none)])?;
            (none, behavior)
        } else {
            (Value::Bool(false), Value::Bool(false))
        };
        let wanted: &[(&str, Value<'v>)] = if simulating {
            &[
                ("traces", int(st.traces)),
                ("behavior", behavior),
                ("worker", int(0)),
                ("actions", no_actions),
                ("duration", int(crate::tlc::duration())),
                ("generated", int(st.generated)),
                ("distinct", Value::Int(-1)),
                ("retries", Value::Int(-1)),
                ("distinctvalues", Value::Int(-1)),
                ("levelmean", int(st.level_mean)),
                ("levelvariance", int(st.level_variance)),
            ]
        } else {
            &[
                ("queue", int(st.queue)),
                ("distinct", int(st.distinct)),
                ("initial", int(st.initial)),
                ("generated", int(st.generated)),
                ("diameter", int(st.diameter)),
                ("duration", int(crate::tlc::duration())),
                ("worker", int(0)),
            ]
        };
        named(wanted)
    }

    fn elements_of<'v>(
        &self,
        set: &Value<'v>,
        loc: Option<&Loc>,
        arena: &'v Bump,
    ) -> Result<&'v [Value<'v>], Fail> {
        if let Some(e) = self.unlisted(set, loc) {
            return Err(e);
        }
        elements(set, arena).map_err(|e| EvalError::value(&e, loc))
    }

    /// TLC's error for listing a union, a difference or a filter of sets
    /// it cannot list (its `SetCupValue`, `SetDiffValue` and
    /// `SetPredValue`): an operand that is no set, or one of its special
    /// sets (`Nat`, `Int`, `STRING`, `Seq(S)`), named as TLC holds them.
    fn unlisted(&self, set: &Value<'_>, loc: Option<&Loc>) -> Option<Fail> {
        let unlistable = |v: &Value<'_>| {
            !v.is_set()
                || matches!(
                    v,
                    Value::Lazy(LazySet::Nat | LazySet::Int | LazySet::Strings | LazySet::Seq(_))
                )
        };
        let Value::Lazy(lazy) = set else {
            return None;
        };
        let message = match lazy {
            LazySet::Cup(a, b) if unlistable(a) || unlistable(b) => format!(
                "Attempted to enumerate S \\cup T when S:\n{}\nand T:\n{}\nare not both enumerable",
                self.show_value(a),
                self.show_value(b)
            ),
            LazySet::Diff(a, _) if unlistable(a) => format!(
                "Attempted to enumerate S \\ T when S:\n{}\nis not enumerable.",
                self.show_value(a)
            ),
            LazySet::Filter { domain, .. } if unlistable(domain) => format!(
                "Attempted to enumerate {{ x \\in S : p(x) }} when S:\n{}\nis not enumerable",
                self.show_value(domain)
            ),
            _ => return None,
        };
        Some(EvalError::raised(message, loc, Raised::Evaluator))
    }

    /// A built-in operator's value: the common ones here, each a few
    /// calls, the rest in [`Model::builtin_rest`].
    /// `a \cup s`, `a \cap s` or `a \ s`, made as TLC's `Tool` and its
    /// `Reducible` sets make them, since which operand's membership is
    /// tested first decides whether a test across kinds is an error
    /// (`"a" \in Nat \cup {"a"}` holds, `"a" \in Nat \cup {"b"}` fails).
    /// With a description (`Nat`, `[D -> R]`) and a finite set: the union
    /// is a description testing the finite set first (the description
    /// alone when the finite set is empty), the intersection the finite
    /// set's elements in the description, the difference of a finite set
    /// its elements outside the description; the difference of a
    /// description, and any operation on two, a description, whose
    /// membership is decided without listing it, as TLC's `SetCupValue`,
    /// `SetCapValue` and `SetDiffValue`.
    fn set_op<'v>(
        &self,
        b: BuiltIn,
        a: Value<'v>,
        s: Value<'v>,
        loc: Option<&Loc>,
        arena: &'v Bump,
    ) -> Result<Value<'v>, Fail> {
        let finite = |v: &Value<'v>| match *v {
            Value::Set(items) => Some(items.is_empty()),
            Value::Interval(lo, hi) => Some(lo > hi),
            _ => None,
        };
        // TLC's `SetEnumValue.cup` and `IntervalValue.cup`: an empty left
        // operand gives the right one as it is (`{} \cup 0..3` is the
        // interval, which prints as one).
        if b == BuiltIn::Cup && finite(&a) == Some(true) {
            return Ok(s);
        }
        // An operand that is no set: TLC's `Reducible` operand (a listed
        // set or an interval) makes the result, a union lazily (`1 \in {1}
        // \cup 3` holds), an intersection or difference testing each of
        // its elements in the other (an error but for an empty set); with
        // none, a description, failing only when used.
        if !a.is_set() || !s.is_set() {
            let tested = |first: Value<'v>, other: Value<'v>| -> Result<Value<'v>, Fail> {
                match self.elements_of(&first, loc, arena)?.first() {
                    Some(x) => Err(self.member_of_non_set(x, &other, loc)),
                    None => Ok(first),
                }
            };
            let lazy = match (b, finite(&a).is_some(), finite(&s).is_some()) {
                (BuiltIn::Cup, true, _) => LazySet::Cup(a, s),
                (BuiltIn::Cup, false, true) if finite(&s) == Some(true) => return Ok(a),
                (BuiltIn::Cup, false, true) => LazySet::Cup(s, a),
                (BuiltIn::Cup, false, false) => LazySet::Cup(a, s),
                (BuiltIn::Cap, true, _) => return tested(a, s),
                (BuiltIn::Cap, false, true) => return tested(s, a),
                (BuiltIn::Cap, false, false) => LazySet::Cap(a, s),
                (_, true, _) => return tested(a, s),
                _ => LazySet::Diff(a, s),
            };
            return Ok(Value::lazy(lazy, arena));
        }
        if !matches!(a, Value::Lazy(_)) && !matches!(s, Value::Lazy(_)) {
            return self.set_listed(b, a, s, loc, arena);
        }
        // TLC's `Reducible.cup`, `cap` and `diff` of the finite operand
        // (the left one first), or a description of the two.
        let set = match (b, finite(&a), finite(&s)) {
            (BuiltIn::Cup, Some(true), _) => return Ok(s),
            (BuiltIn::Cup, _, Some(true)) => return Ok(a),
            (BuiltIn::Cup, None, Some(false)) => LazySet::Cup(s, a),
            (BuiltIn::Cup, ..) => LazySet::Cup(a, s),
            (_, Some(_), _) => return self.set_listed(b, a, s, loc, arena),
            (BuiltIn::Cap, None, Some(_)) => return self.set_listed(b, s, a, loc, arena),
            (BuiltIn::Cap, None, None) => LazySet::Cap(a, s),
            _ => LazySet::Diff(a, s),
        };
        Ok(Value::lazy(set, arena))
    }

    /// `a \cup s`, `a \cap s` or `a \ s` listed: the elements of `a` (and
    /// of `s` for the union), or those `s` holds or does not hold.
    fn set_listed<'v>(
        &self,
        b: BuiltIn,
        a: Value<'v>,
        s: Value<'v>,
        loc: Option<&Loc>,
        arena: &'v Bump,
    ) -> Result<Value<'v>, Fail> {
        let left = self.elements_of(&a, loc, arena)?;
        let mut out = Values::new_in(arena);
        if b == BuiltIn::Cup {
            let right = self.elements_of(&s, loc, arena)?;
            if let Some(merged) = merged(left, right, arena) {
                return Ok(Value::Set(merged));
            }
            out.reserve(left.len() + right.len());
            out.extend_from_slice(left);
            out.extend_from_slice(right);
            return self.set_of(out, loc);
        }
        for &x in left {
            let inside = self.member(&s, &x, loc, arena)?;
            if inside == (b == BuiltIn::Cap) {
                out.push(x);
            }
        }
        // Some of a normalized set's elements, in its order: a set as
        // they are, as a filter's.
        Ok(Value::Set(out.into_bump_slice()))
    }

    /// A built-in operator passed as an argument, applied to values: the
    /// set operators, equality and the boolean ones; `None` for another.
    fn builtin_values<'v>(
        &self,
        b: BuiltIn,
        values: &[Value<'v>],
        loc: Option<&Loc>,
        arena: &'v Bump,
    ) -> Option<Result<Value<'v>, Fail>> {
        let truth = |v: &Value<'v>| match v {
            Value::Bool(x) => Ok(*x),
            _ => Err(EvalError::eval("expected a boolean", loc)),
        };
        Some(match (b, values) {
            (BuiltIn::Cup | BuiltIn::Cap | BuiltIn::SetMinus, [a, s]) => {
                self.set_op(b, *a, *s, loc, arena)
            }
            (BuiltIn::Eq, [a, s]) => self.equals(a, s, false, loc, arena).map(Value::Bool),
            (BuiltIn::Neq, [a, s]) => self
                .equals(a, s, false, loc, arena)
                .map(|x| Value::Bool(!x)),
            (BuiltIn::In, [a, s]) => self.member(s, a, loc, arena).map(Value::Bool),
            (BuiltIn::NotIn, [a, s]) => self.member(s, a, loc, arena).map(|x| Value::Bool(!x)),
            (BuiltIn::And, [a, s]) => truth(a).and_then(|x| Ok(Value::Bool(x && truth(s)?))),
            (BuiltIn::Or, [a, s]) => truth(a).and_then(|x| Ok(Value::Bool(x || truth(s)?))),
            (BuiltIn::Implies, [a, s]) => truth(a).and_then(|x| Ok(Value::Bool(!x || truth(s)?))),
            (BuiltIn::Equiv, [a, s]) => truth(a).and_then(|x| Ok(Value::Bool(x == truth(s)?))),
            (BuiltIn::Not, [a]) => truth(a).map(|x| Value::Bool(!x)),
            _ => return None,
        })
    }

    fn builtin<'a, 'v>(
        &'a self,
        b: BuiltIn,
        args: &'a [Arg],
        bounds: &'a [Bound],
        e: &'a Expr,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Value<'v>, Fail> {
        let loc = e.loc.as_ref();
        let operand = |i: usize| {
            args.get(i)
                .ok_or_else(|| EvalError::eval("internal: missing operand", loc))
        };
        let arena = env.arena();
        let value = |i: usize| self.arg_value(operand(i)?, env, ctx);
        match b {
            BuiltIn::True => Ok(Value::TRUE),
            BuiltIn::False => Ok(Value::FALSE),
            BuiltIn::Not => Ok(Value::Bool(!self.logic_operand(
                b,
                operand(0)?,
                0,
                env,
                ctx,
                loc,
            )?)),
            BuiltIn::And | BuiltIn::ConjList => {
                for (i, a) in args.iter().enumerate() {
                    if !self.logic_operand(b, a, i, env, ctx, loc)? {
                        return Ok(Value::FALSE);
                    }
                }
                Ok(Value::TRUE)
            }
            BuiltIn::Or | BuiltIn::DisjList => {
                for (i, a) in args.iter().enumerate() {
                    if self.logic_operand(b, a, i, env, ctx, loc)? {
                        return Ok(Value::TRUE);
                    }
                }
                Ok(Value::FALSE)
            }
            BuiltIn::Implies => Ok(Value::Bool(
                !self.logic_operand(b, operand(0)?, 0, env, ctx, loc)?
                    || self.logic_operand(b, operand(1)?, 1, env, ctx, loc)?,
            )),
            // SANY's wrapper around a theorem's or assumption's statement
            // used as an expression (`QuorumNonEmpty!:`): its operand.
            BuiltIn::Nop => value(0),
            BuiltIn::Eq => Ok(Value::Bool(self.equals(
                &value(0)?,
                &value(1)?,
                true,
                loc,
                arena,
            )?)),
            BuiltIn::Neq => Ok(Value::Bool(!self.equals(
                &value(0)?,
                &value(1)?,
                true,
                loc,
                arena,
            )?)),
            BuiltIn::In | BuiltIn::NotIn => {
                let elem = value(0)?;
                let set = args
                    .get(1)
                    .ok_or_else(|| EvalError::eval("internal: missing operand", loc))?;
                let found = match self.filter_member(arg_expr(set)?, &elem, env, ctx)? {
                    Some(found) => found,
                    None => {
                        let set = value(1)?;
                        if !set.is_set() {
                            return Err(self.member_of_non_set(&elem, &set, loc));
                        }
                        self.member(&set, &elem, loc, arena)?
                    }
                };
                Ok(Value::Bool(found == (b == BuiltIn::In)))
            }
            BuiltIn::IfThenElse => {
                if self.condition(arg_expr(operand(0)?)?, env, ctx, loc)? {
                    value(1)
                } else {
                    value(2)
                }
            }
            BuiltIn::RcdSelect => {
                if let Some(v) = self.place(e, env, ctx)? {
                    return Ok(v);
                }
                let record = value(0)?;
                let field = Value::Str(self.field(operand(1)?, loc)?);
                self.select(&record, &field, loc, arena)
            }
            BuiltIn::FcnApply => {
                if let Some(v) = self.place(e, env, ctx)? {
                    return Ok(v);
                }
                let f = operand(0)?;
                let argument = value(1)?;
                if let Some(d) = self.fcn_def_of(arg_expr(f)?, env)
                    && let Some(v) = self.apply_fcn_def(d, argument, None, env, ctx, loc)?
                {
                    return Ok(v);
                }
                // `g[a][argument]`, `g` a function definition whose value at
                // `a` is a function written out: neither made (TLC's
                // `FcnLambdaValue`; Relation's `TransitiveClosure` applies
                // `trcl[n-1]` three times for each pair).
                if let Some((OpRef::BuiltIn(BuiltIn::FcnApply), [Arg::Expr(g), Arg::Expr(a)], _)) =
                    arg_expr(f)?.as_apply()
                    && let Some(d) = self.fcn_def_of(g, env)
                {
                    let at = self.eval(a, env, ctx)?;
                    if let Some(v) = self.apply_fcn_def(d, at, Some(argument), env, ctx, loc)? {
                        return Ok(v);
                    }
                }
                if let Some(v) =
                    self.apply_fcn_constructor(arg_expr(f)?, argument, false, env, ctx, loc)?
                {
                    return Ok(v);
                }
                self.select(&value(0)?, &argument, loc, arena)
            }
            _ => self.builtin_rest(b, args, bounds, e, env, ctx),
        }
    }

    /// The built-in operators [`Model::builtin`] leaves: kept out of it,
    /// so that the frame of every `/\\`, `=` or `f[x]` evaluated is not
    /// this one's (over 4 KB with all of them in one function).
    #[allow(clippy::too_many_lines)]
    #[inline(never)]
    fn builtin_rest<'a, 'v>(
        &'a self,
        b: BuiltIn,
        args: &'a [Arg],
        bounds: &'a [Bound],
        e: &'a Expr,
        env: Env<'_, 'a, 'v>,
        ctx: Ctx<'_, 'v>,
    ) -> Result<Value<'v>, Fail> {
        let loc = e.loc.as_ref();
        let arena = env.arena();
        let value = |i: usize| -> Result<Value<'v>, Fail> {
            let a = args
                .get(i)
                .ok_or_else(|| EvalError::eval("internal: missing operand", loc))?;
            self.arg_value(a, env, ctx)
        };
        let vexp = |r: Result<bool, kripke_value::ValueError>| {
            r.map(Value::Bool).map_err(|e| EvalError::value(&e, loc))
        };
        Ok(match b {
            BuiltIn::Boolean => BOOLEAN,
            BuiltIn::String => Value::lazy(LazySet::Strings, arena),
            BuiltIn::Equiv => {
                let operand = |i: usize| {
                    args.get(i)
                        .ok_or_else(|| EvalError::eval("internal: missing operand", loc))
                };
                Value::Bool(
                    self.logic_operand(b, operand(0)?, 0, env, ctx, loc)?
                        == self.logic_operand(b, operand(1)?, 1, env, ctx, loc)?,
                )
            }
            BuiltIn::SubsetEq => {
                let (a, s) = (value(0)?, value(1)?);
                for x in self.elements_of(&a, loc, arena)? {
                    // TLC tests each element's membership in `s`: an error
                    // where `s` is no set, but for an empty `a`.
                    if !s.is_set() {
                        return Err(self.member_of_non_set(x, &s, loc));
                    }
                    if !self.member(&s, x, loc, arena)? {
                        return Ok(Value::FALSE);
                    }
                }
                Value::TRUE
            }
            BuiltIn::Cup | BuiltIn::Cap | BuiltIn::SetMinus => {
                self.set_op(b, value(0)?, value(1)?, loc, arena)?
            }
            BuiltIn::Union => {
                let s = value(0)?;
                // A set of it a description (`UNION {[D -> R]}`): a
                // description, as TLC's `UnionValue`, whose membership is
                // decided set by set rather than by listing every element.
                if self
                    .elements_of(&s, loc, arena)?
                    .iter()
                    .any(|x| matches!(x, Value::Lazy(_)))
                {
                    return Ok(Value::lazy(LazySet::Union(s), arena));
                }
                let mut out = Values::new_in(arena);
                for inner in self.elements_of(&s, loc, arena)? {
                    out.extend_from_slice(self.elements_of(inner, loc, arena)?);
                }
                self.set_of(out, loc)?
            }
            BuiltIn::Subset => Value::lazy(LazySet::Subset(value(0)?), arena),
            BuiltIn::Domain => {
                let f = value(0)?;
                match &f {
                    Value::Lambda(l) => l.domain,
                    Value::Tuple(items) => {
                        Value::Interval(1, i32::try_from(items.len()).unwrap_or(i32::MAX))
                    }
                    _ => {
                        let pairs = f.pairs().ok_or_else(|| {
                            EvalError::raised(
                                format!(
                                    "Attempted to apply the operator DOMAIN to a non-function\n({})",
                                    a_kind(&f)
                                ),
                                loc,
                                Raised::EvaluatorAt,
                            )
                        })?;
                        self.set_of(Values::from_iter_in(pairs.map(|(k, _)| k), arena), loc)?
                    }
                }
            }
            BuiltIn::Prime => {
                if ctx.primed {
                    return Err(EvalError::eval("a prime inside a prime", loc));
                }
                let a = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing operand", loc))?;
                self.arg_value(
                    a,
                    env,
                    Ctx {
                        primed: true,
                        ..ctx
                    },
                )?
            }
            BuiltIn::Unchanged => {
                let a = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing operand", loc))?;
                let now = self.arg_value(a, env, ctx)?;
                let then = self.arg_value(
                    a,
                    env,
                    Ctx {
                        primed: true,
                        ..ctx
                    },
                )?;
                vexp(tlc_eq(&now, &then, arena))?
            }
            BuiltIn::SquareAct | BuiltIn::AngleAct => {
                // As TLC's evaluator: its words for an `A` that is no
                // boolean, and `e` left unevaluated when `A` decides.
                let square = b == BuiltIn::SquareAct;
                let action = match value(0)? {
                    Value::Bool(x) => x,
                    _ => {
                        let form = if square { "[A]_e" } else { "<A>_e" };
                        return Err(EvalError::raised(
                            format!(
                                "Attempted to evaluate an expression of form {form}, but A was not a boolean."
                            ),
                            loc,
                            Raised::EvaluatorAt,
                        ));
                    }
                };
                if action == square {
                    return Ok(Value::Bool(action));
                }
                let a = args
                    .get(1)
                    .ok_or_else(|| EvalError::eval("internal: missing operand", loc))?;
                let now = self.arg_value(a, env, ctx)?;
                let then = self.arg_value(
                    a,
                    env,
                    Ctx {
                        primed: true,
                        ..ctx
                    },
                )?;
                let unchanged =
                    tlc_eq(&now, &then, arena).map_err(|e| EvalError::value(&e, loc))?;
                // `A` FALSE under `[A]_e`, TRUE under `<A>_e`.
                Value::Bool(if square { unchanged } else { !unchanged })
            }
            BuiltIn::BoundedExists | BuiltIn::BoundedForall => {
                let body = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing body", loc))?;
                Value::Bool(self.quantifier(
                    bounds,
                    body,
                    env,
                    ctx,
                    b == BuiltIn::BoundedExists,
                    loc,
                )?)
            }
            BuiltIn::BoundedChoose => {
                let body = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing body", loc))?;
                let [bound] = bounds else {
                    return Err(EvalError::unsupported("CHOOSE over several bounds", loc));
                };
                let mut pick = |inner: Env<'_, 'a, 'v>, values: &[Value<'v>]| {
                    Ok(if self.body_bool(body, inner, ctx, loc)? {
                        ControlFlow::Break(if bound.tuple {
                            Value::Tuple(arena.alloc_slice_copy(values))
                        } else {
                            values.first().copied().unwrap_or(Value::FALSE)
                        })
                    } else {
                        ControlFlow::Continue(())
                    })
                };
                // One variable: its set evaluated once, and gone through a
                // subset at a time when it is a large `SUBSET`.
                let chosen = if let (false, [p], Some(domain)) =
                    (bound.tuple, bound.params.as_slice(), &bound.domain)
                {
                    let set = self.eval(domain, env, ctx)?;
                    match self.choose_subset(*p, &set, body, env, ctx)? {
                        Some(Some(v)) => return Ok(v),
                        Some(None) => ControlFlow::Continue(()),
                        None => {
                            // A set TLC cannot list, or a value that is no
                            // set, in its words for `CHOOSE`.
                            if let Some(e) = self.unlisted(&set, domain.loc.as_ref()) {
                                return Err(e);
                            }
                            let listed = if set.is_set() {
                                match elements_in_tlc_order(&set, arena) {
                                    Ok(items) => Some(items),
                                    Err(ValueError::Infinite(_)) => None,
                                    Err(e) => {
                                        return Err(EvalError::value(&e, domain.loc.as_ref()));
                                    }
                                }
                            } else {
                                None
                            };
                            let Some(items) = listed else {
                                return Err(EvalError::raised(
                                    "Attempted to compute the value of an expression of\nform CHOOSE x \\in S: P, but S was not enumerable.",
                                    loc,
                                    Raised::EvaluatorAt,
                                ));
                            };
                            let mut walk = Walk {
                                keep: false,
                                values: Vec::new(),
                                f: &mut pick,
                            };
                            self.bind_bounds(bounds, &[items], env, &mut walk)?
                        }
                    }
                } else {
                    self.for_each_binding(bounds, env, ctx, false, &mut pick)?
                };
                if let ControlFlow::Break(v) = chosen {
                    return Ok(v);
                }
                return Err(EvalError::raised(
                    "Attempted to compute the value of an expression of form\nCHOOSE x \\in S: P, but no element of S satisfied P.",
                    loc,
                    Raised::EvaluatorAt,
                ));
            }
            BuiltIn::SetOfAll => {
                let body = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing body", loc))?;
                let mut out = Values::new_in(arena);
                let _: ControlFlow<()> =
                    self.for_each_binding(bounds, env, ctx, false, &mut |inner, _| {
                        out.push(self.arg_value(body, inner, ctx)?);
                        Ok(ControlFlow::Continue(()))
                    })?;
                self.set_of(out, loc)?
            }
            BuiltIn::SubsetOf => {
                let body = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing body", loc))?;
                let [bound] = bounds else {
                    return Err(EvalError::unsupported(
                        "a set filter over several bounds",
                        loc,
                    ));
                };
                let Some(domain) = &bound.domain else {
                    return Err(EvalError::unsupported("an unbounded set filter", loc));
                };
                let set = self.eval(domain, env, ctx)?;
                // Over a set that cannot be listed (`Nat`, `Seq(S)`, one
                // too large), a description, as TLC's `SetPredValue`,
                // tested without listing it. Over one that can, listed now:
                // a description would be listed again at each use, where
                // TLC's keeps its elements once listed.
                if let Some(subsets) = self.subsets_of_kept(bound, &set, body, env, ctx)? {
                    return Ok(subsets);
                }
                // Over a value that is no set too: TLC fails only where the
                // filter is listed or tested (`{} \subseteq {v \in TRUE : v}`
                // holds).
                if !set.is_set() || matches!(set, Value::Lazy(_)) && cardinality(&set).is_err() {
                    let test = self.set_filter(bound, body, env, ctx);
                    return Ok(Value::lazy(LazySet::Filter { domain: set, test }, arena));
                }
                if let Some(kept) = self.filter_subsets(bound, &set, body, env, ctx)? {
                    return Ok(kept);
                }
                // Each element whose binding satisfies the predicate: a
                // tuple pattern's elements are the tuples bound.
                let mut out = Values::new_in(arena);
                for &item in self.elements_of(&set, domain.loc.as_ref(), arena)? {
                    let mark = env.mark();
                    let held = self
                        .bind_pattern(bound, item, env)
                        .and_then(|inner| self.filter_bool(body, inner, ctx));
                    env.end(mark);
                    if held? {
                        out.push(item);
                    }
                }
                // Some of a normalized set's elements, in its order: a
                // set as they are.
                Value::Set(out.into_bump_slice())
            }
            BuiltIn::SetEnumerate => {
                let mut items = Values::with_capacity_in(args.len(), arena);
                for i in 0..args.len() {
                    items.push(value(i)?);
                }
                self.set_of(items, loc)?
            }
            BuiltIn::Tuple | BuiltIn::CartesianProd => {
                let mut items = Values::with_capacity_in(args.len(), arena);
                for i in 0..args.len() {
                    items.push(value(i)?);
                }
                if b == BuiltIn::Tuple {
                    Value::tuple(items)
                } else {
                    Value::lazy(LazySet::Product(items.into_bump_slice()), arena)
                }
            }
            BuiltIn::SetOfFcns => Value::lazy(
                LazySet::Functions {
                    domain: value(0)?,
                    range: value(1)?,
                },
                arena,
            ),
            BuiltIn::RcdConstructor | BuiltIn::SetOfRcds => {
                let mut fields = Fields::with_capacity_in(args.len(), arena);
                for a in args {
                    let (name, v) = Self::pair(a, loc)?;
                    fields.push((self.field(name, loc)?, self.arg_value(v, env, ctx)?));
                }
                if b == BuiltIn::RcdConstructor {
                    Value::record(fields).map_err(|e| EvalError::value(&e, loc))?
                } else {
                    fields.sort_by_key(|(n, _)| *n);
                    Value::lazy(LazySet::Records(fields.into_bump_slice()), arena)
                }
            }
            BuiltIn::FcnConstructor | BuiltIn::NonRecursiveFcnSpec => {
                let body = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing body", loc))?;
                self.function_or_lambda(bounds, body, env, ctx)?
            }
            BuiltIn::RecursiveFcnSpec => {
                return Err(EvalError::unsupported(
                    "a recursive function outside its definition",
                    loc,
                ));
            }
            BuiltIn::Case => {
                let mut other = None;
                for a in args {
                    let (guard, v) = Self::pair(a, loc)?;
                    if matches!(&arg_expr(guard)?.kind, ExprKind::Str(s) if self.spec.string(*s) == "$Other")
                    {
                        other = Some(v);
                        continue;
                    }
                    if self.arg_bool(guard, env, ctx)? {
                        return self.arg_value(v, env, ctx);
                    }
                }
                match other {
                    Some(v) => self.arg_value(v, env, ctx)?,
                    None => {
                        return Err(EvalError::raised(
                            "Attempted to evaluate a CASE with no conditions true.",
                            loc,
                            Raised::EvaluatorAt,
                        ));
                    }
                }
            }
            BuiltIn::Except => {
                let mut f = value(0)?;
                // TLC's warning names the place of the function's expression.
                let base = args
                    .first()
                    .and_then(|a| arg_expr(a).ok())
                    .and_then(|e| e.loc.as_ref());
                for update in &args[1..] {
                    let (path, new) = Self::pair(update, loc)?;
                    let steps = match arg_expr(path)?.as_apply() {
                        Some((OpRef::BuiltIn(BuiltIn::Seq), steps, _)) => steps,
                        _ => return Err(EvalError::eval("internal: expected an EXCEPT path", loc)),
                    };
                    let keys = steps
                        .iter()
                        .map(|s| self.arg_value(s, env, ctx))
                        .collect::<Result<Vec<_>, _>>()?;
                    let new = arg_expr(new)?;
                    f = self.except(
                        &f,
                        &keys,
                        &mut |old| {
                            let mark = env.mark();
                            let value = self.eval(new, env.bind_at(old), ctx);
                            env.end(mark);
                            value
                        },
                        (loc, base),
                        arena,
                    )?;
                }
                f
            }
            BuiltIn::Enabled => {
                let a = args
                    .first()
                    .ok_or_else(|| EvalError::eval("internal: missing operand", loc))?;
                // The state it is of: the current one, or, in an initial
                // predicate, the one being made once every variable has
                // its value (`Init /\ ENABLED Next` as a specification).
                let cur: &[Value<'v>] = match ctx.cur {
                    Vars::Full(cur) => cur,
                    Vars::Partial(values) => {
                        let all: Option<Vec<Value<'v>>> =
                            values.iter().take(self.variables.len()).copied().collect();
                        match all {
                            Some(all) if all.len() == self.variables.len() => {
                                arena.alloc_slice_copy(&all)
                            }
                            _ => {
                                return Err(EvalError::eval(
                                    "ENABLED outside a complete state",
                                    loc,
                                ));
                            }
                        }
                    }
                    Vars::Absent => {
                        return Err(EvalError::eval("ENABLED outside a complete state", loc));
                    }
                };
                Value::Bool(self.enabled(arg_expr(a)?, env, cur)?)
            }
            // As TLC: an error of the specification, not a refusal.
            // TLC's evaluator's error, its place on the last line (exit 75
            // in the next-state action, TLC 2026.02.28).
            BuiltIn::UnboundedChoose => {
                return Err(EvalError::raised(
                    "TLC attempted to evaluate an unbounded CHOOSE.\nMake sure that the expression \
                     is of form CHOOSE x \\in S: P(x).",
                    loc,
                    Raised::EvaluatorAt,
                ));
            }
            // A temporal formula where a value is wanted: TLC's error, with
            // its name for the operator.
            BuiltIn::Always
            | BuiltIn::Eventually
            | BuiltIn::LeadsTo
            | BuiltIn::PlusArrow
            | BuiltIn::WeakFair
            | BuiltIn::StrongFair
            | BuiltIn::TemporalExists
            | BuiltIn::TemporalForall => {
                let form = match b {
                    BuiltIn::Always => "[]A",
                    BuiltIn::Eventually => "<>A",
                    BuiltIn::LeadsTo => "a ~> b",
                    BuiltIn::PlusArrow => "a -+-> formula",
                    BuiltIn::WeakFair => "WF",
                    BuiltIn::StrongFair => "SF",
                    BuiltIn::TemporalExists => "\\EE",
                    _ => "\\AA",
                };
                return Err(EvalError::raised(
                    format!(
                        "TLC encountered a temporal formula ({form}) when evaluating a predicate or action."
                    ),
                    loc,
                    Raised::EvaluatorAt,
                ));
            }
            other => {
                return Err(EvalError::unsupported(
                    format!(
                        "{} in an expression evaluated to a value",
                        other.sany_name()
                    ),
                    loc,
                ));
            }
        })
    }
}

/// A quantifier over a `SUBSET` of more elements than this goes through
/// its subsets one at a time in a scratch arena
/// ([`Model::quantifier_over_subsets`]); smaller ones are listed.
const SUBSETS_LISTED: usize = 6;

/// How much a quantifier's body may add to its arena, in bytes, before the
/// rest is evaluated in scratch arenas, each dropped at this size.
const SCRATCH_AFTER: usize = 1 << 20;

/// A set filter's predicate kept as a value's test ([`LazySet::Filter`]):
/// the frames and states it was written in, copied into the arena it
/// was made in, where each test is evaluated.
struct SetFilter<'a, 'v> {
    model: &'a Model,
    bound: &'a Bound,
    body: &'a Arg,
    links: &'v [Link<'a, 'v>],
    top: u32,
    cur: Kept<'v>,
    next: Kept<'v>,
    primed: bool,
}

/// A state as a set filter read it when made: whole, being built, or none.
#[derive(Clone, Copy)]
enum Kept<'v> {
    Full(&'v [Value<'v>]),
    Partial(&'v [Option<Value<'v>>]),
    Absent,
}

impl<'v> Kept<'v> {
    fn vars(self) -> Vars<'v, 'v> {
        match self {
            Self::Full(values) => Vars::Full(values),
            Self::Partial(values) => Vars::Partial(values),
            Self::Absent => Vars::Absent,
        }
    }
}

impl fmt::Debug for SetFilter<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SetFilter")
    }
}

impl<'a: 'v, 'v> FilterTest for SetFilter<'a, 'v> {
    fn holds<'x>(&self, element: &Value<'x>, arena: &'x Bump) -> Result<bool, ValueError>
    where
        Self: 'x,
    {
        let item = *element;
        let frames = Frames::new(arena);
        frames.restore(self.links);
        let env = Env::new(&frames, self.top);
        let ctx = Ctx {
            cur: self.cur.vars(),
            next: self.next.vars(),
            primed: self.primed,
        };
        self.model
            .bind_pattern(self.bound, item, env)
            .and_then(|inner| self.model.arg_bool(self.body, inner, ctx))
            .map_err(|e| ValueError::Filter(e.to_string()))
    }
}

/// A function's body kept as a value's ([`Value::Lambda`]): its bounds
/// and body, with the frames and states it was written in, copied into the
/// arena it was made in, where each application is evaluated.
struct FcnBody<'a, 'v> {
    model: &'a Model,
    bounds: &'a [Bound],
    body: &'a Arg,
    links: &'v [Link<'a, 'v>],
    top: u32,
    cur: Kept<'v>,
    next: Kept<'v>,
    primed: bool,
}

impl fmt::Debug for FcnBody<'_, '_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FcnBody")
    }
}

impl<'a: 'v, 'v> LambdaBody for FcnBody<'a, 'v> {
    fn apply<'x>(&self, arg: &Value<'x>, arena: &'x Bump) -> Result<Value<'x>, ValueError>
    where
        Self: 'x,
    {
        let frames = Frames::new(arena);
        frames.restore(self.links);
        let env = Env::new(&frames, self.top);
        let ctx = Ctx {
            cur: self.cur.vars(),
            next: self.next.vars(),
            primed: self.primed,
        };
        self.model
            .apply_lambda(
                self.bounds,
                self.body,
                None,
                "the function",
                (*arg, None),
                env,
                ctx,
                None,
            )
            .and_then(|v| {
                v.ok_or_else(|| EvalError::eval("internal: a function's bounds changed", None))
            })
            .map_err(|e| ValueError::Filter(e.to_string()))
    }
}

/// A graph of CommunityModules' `Graphs` or `UndirectedGraphs`, for the
/// operators TLC implements in Java: its nodes, and each step along an
/// edge.
struct Graph<'v> {
    nodes: &'v [Value<'v>],
    steps: Vec<(Value<'v>, Value<'v>)>,
}

impl<'v> Graph<'v> {
    fn has(&self, v: &Value<'v>, arena: &'v Bump) -> Result<bool, ValueError> {
        for n in self.nodes {
            if tlc_eq(n, v, arena)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The nodes one step from `v`.
    fn next(&self, v: &Value<'v>, arena: &'v Bump) -> Result<Vec<Value<'v>>, ValueError> {
        let mut out = Vec::new();
        for (a, b) in &self.steps {
            if tlc_eq(a, v, arena)? && self.has(b, arena)? {
                out.push(*b);
            }
        }
        Ok(out)
    }

    /// The nodes reached from `from`, itself among them.
    fn reached(&self, from: Value<'v>, arena: &'v Bump) -> Result<Vec<Value<'v>>, ValueError> {
        let mut seen = vec![from];
        let mut todo = vec![from];
        while let Some(v) = todo.pop() {
            for w in self.next(&v, arena)? {
                let mut fresh = true;
                for s in &seen {
                    if tlc_eq(s, &w, arena)? {
                        fresh = false;
                        break;
                    }
                }
                if fresh {
                    seen.push(w);
                    todo.push(w);
                }
            }
        }
        Ok(seen)
    }

    /// `AreConnectedIn(m, n, G)`: a path of nodes from `m` to `n`, the
    /// one-node path `<<m>>` among them.
    fn connected(&self, m: Value<'v>, n: Value<'v>, arena: &'v Bump) -> Result<bool, ValueError> {
        if !self.has(&m, arena)? || !self.has(&n, arena)? {
            return Ok(false);
        }
        for r in self.reached(m, arena)? {
            if tlc_eq(&r, &n, arena)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `ConnectedComponents(G)` of an undirected graph: its components,
    /// each a set of nodes.
    fn components(&self, arena: &'v Bump) -> Result<Vec<Value<'v>>, ValueError> {
        let mut done: Vec<Value<'v>> = Vec::new();
        let mut out = Vec::new();
        for &n in self.nodes {
            let mut placed = false;
            for d in &done {
                if tlc_eq(d, &n, arena)? {
                    placed = true;
                    break;
                }
            }
            if placed {
                continue;
            }
            let comp = self.reached(n, arena)?;
            done.extend(comp.iter().copied());
            out.push(Value::set(Values::from_iter_in(comp, arena))?);
        }
        Ok(out)
    }

    /// `SimplePath(G)`: the non-empty sequences of distinct nodes, each a
    /// step from the one before.
    fn simple_paths(&self, arena: &'v Bump) -> Result<Vec<Value<'v>>, ValueError> {
        let mut out = Vec::new();
        let mut path: Vec<Value<'v>> = Vec::new();
        for &n in self.nodes {
            path.push(n);
            self.extend(&mut path, &mut out, arena)?;
            path.pop();
        }
        Ok(out)
    }

    fn extend(
        &self,
        path: &mut Vec<Value<'v>>,
        out: &mut Vec<Value<'v>>,
        arena: &'v Bump,
    ) -> Result<(), ValueError> {
        out.push(Value::Tuple(arena.alloc_slice_copy(path)));
        let Some(&last) = path.last() else {
            return Ok(());
        };
        for w in self.next(&last, arena)? {
            let mut fresh = true;
            for p in path.iter() {
                if tlc_eq(p, &w, arena)? {
                    fresh = false;
                    break;
                }
            }
            if fresh {
                path.push(w);
                self.extend(path, out, arena)?;
                path.pop();
            }
        }
        Ok(())
    }
}

/// A value's kind with its article, as TLC names it in errors (`an
/// integer`, `a set`).
/// A value's kind as TLC's `getKindString` names it, by the class TLC
/// holds it in: kripke's tuples are TLC's tuples (a function on `1..n`
/// made with `:>` and `@@` TLC holds as a function), its lazy sets the
/// classes they follow.
fn a_kind(v: &Value<'_>) -> String {
    let kind = match v {
        Value::Bool(_) => "a Boolean value",
        Value::Int(_) => "an integer",
        Value::Str(_) | Value::Text(_) => "a string",
        Value::Model { .. } => "a model value",
        Value::Set(_) => "a set of the form {e1, ... ,eN}",
        Value::Interval(..) => "a set of the form i..j",
        Value::Tuple(_) => "a tuple",
        Value::Record(_) => "a record",
        Value::Fcn(_) => "a function  of the form (d1 :> e1 @@ ... @@ dN :> eN)",
        Value::Lambda(_) => "a function of the form  [x \\in S |-> expr]",
        Value::Lazy(lazy) => match lazy {
            LazySet::Nat | LazySet::Int | LazySet::Strings | LazySet::Seq(_) => {
                "a special set constant"
            }
            LazySet::Subset(_) => "a set of the form SUBSET S",
            LazySet::Functions { .. } => "a set of the form [S -> T]",
            LazySet::Records(_) => "a set of the form [d1 : S1, ... , dN : SN]",
            LazySet::Product(_) => "a cartesian product",
            LazySet::Cup(..) => "a set of the form S \\cup T",
            LazySet::Cap(..) => "a set of the form S \\cap T",
            LazySet::Diff(..) => "a set of the form S \\ T",
            LazySet::Union(_) => "a set of the form UNION  S",
            LazySet::Filter { .. } => "a set of the form {x \\in S : expr}",
            _ => "a set",
        },
    };
    kind.to_owned()
}

#[cfg(test)]
#[path = "eval_tests.rs"]
mod eval_tests;
