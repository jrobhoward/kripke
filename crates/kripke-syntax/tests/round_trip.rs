//! `Spec::show` against `kripke-syntax`: every operator definition's body
//! of each model in `tests/specs`, printed and written back in place of
//! its text, reads again, and after that first trip printing and reading
//! are a fixed point: the printer's output is TLA+ the parser reads, and
//! the two agree on precedence and grouping.

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

use kripke_syntax::{Module, Unit, lower, parse, standard_module};

fn specs() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/specs")
}

/// The specification whose root module is `source`, the modules it uses
/// from `tests/specs` and the standard modules.
fn lowered(source: &str) -> Option<kripke_ir::Spec> {
    let root = parse(source).ok()?;
    let mut load = |name: &str| {
        let text = fs::read_to_string(specs().join(format!("{name}.tla")))
            .ok()
            .or_else(|| standard_module(name).map(str::to_owned))?;
        parse(&text).ok()
    };
    lower(&root, &mut load).ok()
}

/// Each of the root module's own definitions as printed, by name.
fn printed(spec: &kripke_ir::Spec) -> Vec<(String, String)> {
    let root = spec.module(spec.root);
    let mut out: Vec<(String, String)> = root
        .defs
        .iter()
        .filter(|&&id| spec.def(id).module == spec.root)
        .map(|&id| (spec.def(id).name.clone(), spec.show_def(id).to_string()))
        .collect();
    out.sort();
    out
}

/// The character offset in `source` of line `line`, column `col` (from 1).
fn offset(lines: &[Vec<char>], line: u32, col: u32) -> usize {
    let before: usize = lines[..line as usize - 1].iter().map(|l| l.len() + 1).sum();
    before + col as usize - 1
}

/// `source` with each operator definition's body of the root module
/// replaced by its body as `spec` prints it; function definitions (their
/// tree is the whole function), and bodies that name through an instance,
/// kept as written.
fn rewritten(source: &str, root: &Module, spec: &kripke_ir::Spec) -> String {
    let lines: Vec<Vec<char>> = source.split('\n').map(|l| l.chars().collect()).collect();
    let module = spec.module(spec.root);
    let mut edits: Vec<(usize, usize, String)> = root
        .units
        .iter()
        .filter_map(|u| match u {
            Unit::Definition(d) if d.function.is_none() => Some(d),
            _ => None,
        })
        .filter_map(|d| {
            let id = module
                .defs
                .iter()
                .find(|&&id| spec.def(id).name == d.name && spec.def(id).module == spec.root)?;
            let s = d.body.span;
            let from = offset(&lines, s.line, s.col);
            let to = offset(&lines, s.end_line, s.end_col) + 1;
            let body = spec.show(&spec.def(*id).body).to_string();
            // The printer leaves out instances (a `LET`'s, and their
            // substitutions): a body that names through one stays as it
            // is written.
            (!body.contains('!')).then(|| (from, to, format!("({body})")))
        })
        .collect();
    edits.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut chars: Vec<char> = source.chars().collect();
    for (from, to, text) in edits {
        chars.splice(from..to, text.chars());
    }
    chars.into_iter().collect()
}

/// The model's text after one trip through the printer, and its tree.
fn trip(source: &str) -> Option<(String, kripke_ir::Spec)> {
    let spec = lowered(source)?;
    let root = parse(source).ok()?;
    let again = rewritten(source, &root, &spec);
    let back = lowered(&again)?;
    Some((again, back))
}

#[test]
fn show____bodies_printed_and_read_again____are_a_fixed_point_after_one_trip() {
    let mut names: Vec<String> = fs::read_dir(specs())
        .unwrap()
        .flatten()
        .filter_map(|e| {
            e.file_name()
                .to_str()?
                .strip_suffix(".tla")
                .map(str::to_owned)
        })
        .collect();
    names.sort();
    let models: Vec<(String, String)> = names
        .into_iter()
        .map(|n| {
            let text = fs::read_to_string(specs().join(format!("{n}.tla"))).unwrap();
            (n, text)
        })
        .collect();

    // A bulleted list (`$ConjList`) comes back as nested binary `/\`, as
    // SANY reads the same text inline: the first trip keeps the names, the
    // second must give the first's tree exactly.
    let mut checked = 0;
    let mut differ = Vec::new();
    for (name, source) in &models {
        let Some(spec) = lowered(source) else {
            continue;
        };
        let Some((once, first)) = trip(source) else {
            differ.push(format!("{name}: one trip does not read"));
            continue;
        };
        let names = |p: &[(String, String)]| p.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>();
        if names(&printed(&first)) != names(&printed(&spec)) {
            differ.push(format!("{name}: one trip changed the definitions"));
            continue;
        }
        match trip(&once) {
            Some((_, second)) if printed(&second) == printed(&first) => checked += 1,
            Some((_, second)) => {
                let lines: Vec<String> = printed(&second)
                    .iter()
                    .zip(&printed(&first))
                    .filter(|(x, y)| x != y)
                    .map(|(x, y)| format!("  {}\n  {}", x.1, y.1))
                    .collect();
                differ.push(format!("{name}:\n{}", lines.join("\n")));
            }
            None => differ.push(format!("{name}: a second trip does not read:\n{once}")),
        }
    }

    assert!(checked > 40, "{checked} models checked");
    assert!(differ.is_empty(), "{}", differ.join("\n\n"));
}
