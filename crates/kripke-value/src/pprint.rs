// Adapted from TLC's `tlc2.pprint` (`Parse.java`, `Format.java`,
// `PrettyPrint.java`), https://github.com/tlaplus/tlaplus, MIT licence
// (LICENSES/tlaplus-MIT.txt). Copyright (c) 199? HP Corporation,
// Copyright (c) 2003 Microsoft Corporation, Copyright (c) 2023 Linux
// Foundation.

//! TLC's printer of long values (`Values.ppr`): a value's printed form
//! longer than the width is broken over several lines, one element or
//! field to a line, as TLC prints a state's variables and `Print`'s and
//! `PrintT`'s arguments.
//!
//! As TLC's, it reads the flat printed form back: a form it cannot read
//! through (a string holding `"`, a name holding `_`, a set kept as a
//! description such as `[S -> T]`) is printed as it is.

/// TLC's width, `tlc2.value.Values.width`'s default.
pub const WIDTH: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Constant,
    Set,
    Sequence,
    Function,
    Record,
    Subset,
    /// An argument and its value, of a function or record.
    Pair,
}

#[derive(Debug)]
struct Node {
    first: usize,
    last: usize,
    kind: Kind,
    children: Vec<Node>,
}

impl Node {
    fn len(&self) -> usize {
        self.last + 1 - self.first
    }

    fn value(&self, s: &[char]) -> String {
        s[self.first..=self.last].iter().collect()
    }
}

/// `flat`, a value's printed form, broken over lines of `width` as TLC
/// breaks it; `flat` itself when it fits, or when it is not a form TLC's
/// printer reads.
#[must_use]
pub fn ppr(flat: &str, width: usize) -> String {
    let s: Vec<char> = flat.chars().collect();
    if s.len() <= width {
        return flat.to_owned();
    }
    match parse(&s, 0) {
        Some(tree) if tree.last + 1 >= s.len() => layout(&s, &tree, width, 0, ""),
        _ => flat.to_owned(),
    }
}

fn at(s: &[char], i: usize) -> Option<char> {
    s.get(i).copied()
}

fn starts_with(s: &[char], i: usize, prefix: &str) -> bool {
    prefix
        .chars()
        .enumerate()
        .all(|(k, c)| at(s, i + k) == Some(c))
}

fn skip_whitespace(s: &[char], mut i: usize) -> Option<usize> {
    while at(s, i)?.is_whitespace() {
        i += 1;
    }
    Some(i)
}

fn parse(s: &[char], index: usize) -> Option<Node> {
    let index = skip_whitespace(s, index)?;
    match at(s, index)? {
        '{' => parse_list(s, index, Kind::Set),
        '<' => parse_list(s, index, Kind::Sequence),
        '[' => parse_pairs(s, index, Kind::Record),
        '(' => parse_pairs(s, index, Kind::Function),
        _ if starts_with(s, index, "SUBSET") => {
            let child = parse(s, index + "SUBSET".len())?;
            Some(Node {
                first: index,
                last: child.last,
                kind: Kind::Subset,
                children: vec![child],
            })
        }
        _ => parse_constant(s, index),
    }
}

/// A set or sequence: elements, each followed by an optional comma.
fn parse_list(s: &[char], first: usize, kind: Kind) -> Option<Node> {
    let (open, close) = if kind == Kind::Set {
        (1, '}')
    } else {
        (2, '>')
    };
    let mut last = skip_whitespace(s, first + open)?;
    let mut children = Vec::new();
    while at(s, last)? != close {
        let elt = parse(s, last)?;
        last = skip_whitespace(s, elt.last + 1)?;
        children.push(elt);
        if at(s, last)? == ',' {
            last += 1;
        }
        last = skip_whitespace(s, last)?;
    }
    if kind == Kind::Sequence {
        // The second `>` of `>>`.
        last += 1;
    }
    Some(Node {
        first,
        last,
        kind,
        children,
    })
}

/// A record (`[a |-> 1, ...]`, comma-separated) or function (`(1 :> a @@
/// ...)`): pairs of an argument and its value.
fn parse_pairs(s: &[char], first: usize, kind: Kind) -> Option<Node> {
    let (close, div, sep) = if kind == Kind::Record {
        (']', "|->", ",")
    } else {
        (')', ":>", "@@")
    };
    let mut last = skip_whitespace(s, first + 1)?;
    let mut children = Vec::new();
    while at(s, last)? != close {
        let arg = parse(s, last)?;
        let mut i = skip_whitespace(s, arg.last + 1)?;
        if !starts_with(s, i, div) {
            return None;
        }
        i = skip_whitespace(s, i + div.len())?;
        let val = parse(s, i)?;
        last = skip_whitespace(s, val.last + 1)?;
        children.push(Node {
            first: arg.first,
            last: val.last,
            kind: Kind::Pair,
            children: vec![arg, val],
        });
        if starts_with(s, last, sep) {
            last += sep.len();
        }
        last = skip_whitespace(s, last)?;
    }
    Some(Node {
        first,
        last,
        kind,
        children,
    })
}

fn constant(first: usize, last: usize) -> Option<Node> {
    Some(Node {
        first,
        last,
        kind: Kind::Constant,
        children: Vec::new(),
    })
}

/// A string (to the next `"`, without escapes, as TLC's), an interval
/// `i..j`, a negative integer, or a run of letters and digits.
fn parse_constant(s: &[char], first: usize) -> Option<Node> {
    let c = at(s, first)?;
    if c == '"' {
        let mut last = first + 1;
        while at(s, last)? != '"' {
            last += 1;
        }
        return constant(first, last);
    }
    if c.is_ascii_digit()
        && let Some(node) = parse_interval(s, first)
    {
        return Some(node);
    }
    let run = |start: usize, keep: fn(char) -> bool| {
        let mut last = start;
        while at(s, last).is_some_and(keep) {
            last += 1;
        }
        last
    };
    if c == '-' {
        let end = run(first + 1, |c| c.is_ascii_digit());
        return constant(first, end - 1);
    }
    if c.is_alphanumeric() {
        let end = run(first, char::is_alphanumeric);
        return constant(first, end - 1);
    }
    None
}

fn parse_interval(s: &[char], first: usize) -> Option<Node> {
    let mut last = first;
    while at(s, last).is_some_and(|c| c.is_ascii_digit()) {
        last += 1;
    }
    if !starts_with(s, last, "..") {
        return None;
    }
    last += 2;
    if !at(s, last)?.is_ascii_digit() {
        return None;
    }
    while at(s, last).is_some_and(|c| c.is_ascii_digit()) {
        last += 1;
    }
    constant(first, last - 1)
}

/// The brackets, padding and separators of each kind, as TLC's `Format`.
struct Style {
    open: &'static str,
    close: &'static str,
    pad: &'static str,
    sep: &'static str,
    /// Of pairs: the divider and the padding of a value on its own line.
    div: &'static str,
    div_pad: &'static str,
}

fn style(kind: Kind) -> Style {
    let simple = |open, close, pad| Style {
        open,
        close,
        pad,
        sep: ",",
        div: "",
        div_pad: "",
    };
    match kind {
        Kind::Sequence => simple("<< ", " >>", "   "),
        Kind::Subset => simple("SUBSET ", " ", " "),
        Kind::Function => Style {
            open: "( ",
            close: " )",
            pad: "  ",
            sep: " @@",
            div: " :>",
            div_pad: "    ",
        },
        Kind::Record => Style {
            open: "[ ",
            close: " ]",
            pad: "  ",
            sep: ",",
            div: " |->",
            div_pad: "    ",
        },
        Kind::Set | Kind::Constant | Kind::Pair => simple("{ ", " }", "  "),
    }
}

fn layout(s: &[char], node: &Node, width: usize, trailer: usize, left: &str) -> String {
    if node.len() + trailer <= width || node.kind == Kind::Constant || node.kind == Kind::Pair {
        return node.value(s);
    }
    let st = style(node.kind);
    let inner = width.saturating_sub(st.open.len().max(st.pad.len()));
    let trailer = trailer + st.close.len();
    let left = format!("{left}{}", st.pad);
    let body = match node.kind {
        Kind::Function | Kind::Record => pairs(s, &node.children, inner, trailer, &left, &st),
        _ => {
            let mut out = String::new();
            for (i, v) in node.children.iter().enumerate() {
                if i + 1 < node.children.len() {
                    out += &layout(s, v, inner, st.sep.len(), &left);
                    out += st.sep;
                    out.push('\n');
                    out += &left;
                } else {
                    out += &layout(s, v, inner, trailer, &left);
                }
            }
            out
        }
    };
    format!("{}{body}{}", st.open, st.close)
}

/// TLC's `formatPairs`: an argument and its value on one line if they
/// fit, else the value on the next line, else the argument broken too.
fn pairs(
    s: &[char],
    list: &[Node],
    width: usize,
    trailer: usize,
    left: &str,
    st: &Style,
) -> String {
    let mut out = String::new();
    let below = format!("{left}{}", st.div_pad);
    let narrow = width.saturating_sub(st.div_pad.len());
    for (i, pair) in list.iter().enumerate() {
        let [arg, val] = pair.children.as_slice() else {
            continue;
        };
        let last = i + 1 == list.len();
        let (room, end, val_trailer) = if last {
            (width.saturating_sub(trailer), "", trailer)
        } else {
            (width, st.sep, st.sep.len())
        };
        let end_len = if last { 0 } else { st.sep.len() };
        if arg.len() + st.div.len() + 1 + val.len() + end_len <= room {
            out += &format!("{}{} {}{end}", arg.value(s), st.div, val.value(s));
        } else {
            let head = if arg.len() + st.div.len() <= width {
                arg.value(s)
            } else {
                layout(s, arg, width, trailer + st.div.len(), left)
            };
            out += &format!(
                "{head}{}\n{below}{}{end}",
                st.div,
                layout(s, val, narrow, val_trailer, &below)
            );
        }
        if !last {
            out.push('\n');
            out += left;
        }
    }
    out
}

#[cfg(test)]
#[path = "pprint_tests.rs"]
mod pprint_tests;
