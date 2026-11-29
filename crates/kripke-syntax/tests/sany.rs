//! The parser against SANY: for each module of `tests/specs` that
//! kripke-sany has SANY's export of, the root module's own constants,
//! variables and definitions, in SANY's order.

#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use kripke_ir::DeclKind;
use kripke_syntax::{Module, declarations, lower, parse, parse_all};

/// The module `name` from the first of `dirs` that has it, then from
/// the standard modules.
fn load_from(dirs: &[PathBuf], name: &str) -> Option<Module> {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    dirs.iter()
        .cloned()
        .chain([root.join("crates/kripke-syntax/standard-modules")])
        .find_map(|d| fs::read_to_string(d.join(format!("{name}.tla"))).ok())
        .and_then(|src| parse(&src).ok())
        .or_else(|| {
            // A module after the first in a file of the directories.
            dirs.iter().find_map(|d| {
                fs::read_dir(d).ok()?.flatten().find_map(|e| {
                    let path = e.path();
                    if path.extension().is_none_or(|x| x != "tla") {
                        return None;
                    }
                    let src = fs::read_to_string(&path).ok()?;
                    parse_all(&src)
                        .ok()?
                        .into_iter()
                        .skip(1)
                        .find(|m| m.name == name)
                })
            })
        })
}

/// What the parser finds in a module, in order: the constants and
/// variables visible in it in SANY's order, then its definitions.
fn parsed(src: &str, dirs: &[PathBuf]) -> Vec<(char, String)> {
    let module = parse(src).unwrap();
    let decls = declarations(&module, &mut |n| load_from(dirs, n));
    let mut out: Vec<(char, String)> = decls.constants.into_iter().map(|n| ('c', n)).collect();
    out.extend(decls.variables.into_iter().map(|n| ('v', n)));
    out.extend(
        decls
            .definitions
            .into_iter()
            .filter(|n| !n.contains('!'))
            .map(|n| ('d', n)),
    );
    out
}

/// What SANY's export has, in the same form.
fn exported(xml: &str) -> Vec<(char, String)> {
    let spec = kripke_sany::from_xml(xml).unwrap();
    let root = spec.module(spec.root);
    let mut out = Vec::new();
    for &id in root.constants.iter().chain(&root.variables) {
        let decl = spec.decl(id);
        let kind = if decl.kind == DeclKind::Variable {
            'v'
        } else {
            'c'
        };
        out.push((kind, decl.name.clone()));
    }
    for &id in &root.defs {
        let def = spec.def(id);
        if def.module == spec.root && !def.name.contains('!') {
            out.push(('d', def.name.clone()));
        }
    }
    out
}

#[test]
fn parse____modules_of_tests_specs____have_sanys_declarations_and_definitions() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let fixtures = root.join("crates/kripke-sany/tests/fixtures");
    let mut names: Vec<_> = fs::read_dir(&fixtures)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "xml"))
        .collect();
    names.sort();
    let mut differ = Vec::new();
    for xml in &names {
        let stem = xml.file_stem().unwrap().to_string_lossy().into_owned();
        let Ok(src) = fs::read_to_string(root.join("tests/specs").join(format!("{stem}.tla")))
        else {
            continue;
        };
        let ours = parsed(&src, &[root.join("tests/specs")]);
        let theirs = exported(&fs::read_to_string(xml).unwrap());
        if ours != theirs {
            differ.push(format!("{stem}:\n  ours   {ours:?}\n  SANY's {theirs:?}"));
        }
    }

    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

fn modules(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        if path.is_dir() {
            modules(&path, out);
        } else if path.extension().is_some_and(|x| x == "tla") {
            out.push(path);
        }
    }
}

/// Every module under the root `KRIPKE_CORPUS_EXAMPLES` names and under
/// the directories `KRIPKE_CORPUS_OTHER` names (the reader's own
/// specifications, separated as in `PATH`), against SANY's export of it
/// (`KRIPKE_TLC_JAR`, modules also from `KRIPKE_TLA_LIBRARY`). Skipped
/// without the jar; a module SANY refuses is not compared.
#[test]
fn parse____modules_of_the_corpora____have_sanys_declarations_and_definitions() {
    let Ok(jar) = std::env::var("KRIPKE_TLC_JAR") else {
        eprintln!("skipped: KRIPKE_TLC_JAR is not set");
        return;
    };
    let sany = kripke_sany::Sany {
        java: PathBuf::from("java"),
        jar: PathBuf::from(jar),
    };
    let library: Vec<PathBuf> = std::env::var("KRIPKE_TLA_LIBRARY")
        .map(|l| std::env::split_paths(&l).collect())
        .unwrap_or_default();
    let mut files = Vec::new();
    if let Ok(d) = std::env::var("KRIPKE_CORPUS_EXAMPLES") {
        modules(Path::new(&d), &mut files);
    }
    if let Some(other) = std::env::var_os("KRIPKE_CORPUS_OTHER") {
        for d in std::env::split_paths(&other) {
            modules(&d, &mut files);
        }
    }
    files.sort();
    let next = Mutex::new(files.iter());
    let differ = Mutex::new(Vec::new());
    let refused = Mutex::new(0usize);
    // The lowering, reported rather than asserted while it is partial:
    // modules lowered, definitions the same, differences, refusals.
    let lowering = Mutex::new((0usize, 0usize, Vec::new(), Vec::new()));
    // Levels: definitions with SANY's levels everywhere, and those not.
    let leveled = Mutex::new((0usize, Vec::new()));

    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                loop {
                    let Some(file) = next.lock().unwrap().next() else {
                        return;
                    };
                    // A module SANY refuses, or whose export kripke-sany
                    // cannot read, is not compared.
                    let Ok(xml) = sany.export(file, &library) else {
                        *refused.lock().unwrap() += 1;
                        continue;
                    };
                    if kripke_sany::from_xml(&xml).is_err() {
                        *refused.lock().unwrap() += 1;
                        continue;
                    }
                    let src = fs::read_to_string(file).unwrap();
                    let mut dirs = vec![file.parent().unwrap().to_path_buf()];
                    dirs.extend(library.iter().cloned());
                    let ours = parsed(&src, &dirs);
                    let theirs = exported(&xml);
                    let module = parse(&src).unwrap();
                    match lower(&module, &mut |n| load_from(&dirs, n)) {
                        Ok(spec) => {
                            let ours = shown(&spec);
                            let sany_spec = kripke_sany::from_xml(&xml).unwrap();
                            let sany = shown(&sany_spec);
                            {
                                let ours = def_levels(&spec);
                                let mut lv = leveled.lock().unwrap();
                                for (name, levels) in def_levels(&sany_spec) {
                                    match ours.iter().find(|(n, _)| *n == name) {
                                        Some((_, l)) if *l == levels => lv.0 += 1,
                                        Some(_) => lv.1.push(format!("{}.{name}", file.display())),
                                        None => {}
                                    }
                                }
                            }
                            let mut l = lowering.lock().unwrap();
                            l.0 += 1;
                            for (name, text) in &sany {
                                match ours.iter().find(|(n, _)| n == name) {
                                    Some((_, t)) if t == text => l.1 += 1,
                                    Some((_, t)) => l.2.push(format!(
                                        "{}.{name}:\n  ours   {t}\n  SANY's {text}",
                                        file.display()
                                    )),
                                    None => {
                                        l.2.push(format!("{}.{name}: not lowered", file.display()))
                                    }
                                }
                            }
                        }
                        Err(e) => lowering.lock().unwrap().3.push(e.to_string()),
                    }
                    if ours != theirs {
                        differ.lock().unwrap().push(format!(
                            "{}:\n  ours   {ours:?}\n  SANY's {theirs:?}",
                            file.display()
                        ));
                    }
                }
            });
        }
    });

    let (lowered, same, ldiffer, lrefused) = lowering.into_inner().unwrap();
    eprintln!(
        "lowering: {lowered} modules lowered, {same} definitions as SANY's, {} differ, {} modules refused",
        ldiffer.len(),
        lrefused.len()
    );
    for d in &ldiffer {
        eprintln!("lowering differs: {d}");
    }
    let (lsame, ldiff) = leveled.into_inner().unwrap();
    eprintln!(
        "levels: {lsame} definitions as SANY's, {} differ",
        ldiff.len()
    );
    for d in &ldiff {
        eprintln!("levels differ: {d}");
    }
    for r in &lrefused {
        eprintln!("lowering refused: {r}");
    }
    let differ = differ.into_inner().unwrap();
    eprintln!(
        "{} modules, {} refused by SANY or kripke-sany, {} differ",
        files.len(),
        refused.into_inner().unwrap(),
        differ.len()
    );
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// Each of the root module's own definitions as `Spec::show_def` prints
/// it, by name.
fn shown(spec: &kripke_ir::Spec) -> Vec<(String, String)> {
    let root = spec.module(spec.root);
    root.defs
        .iter()
        .filter(|&&id| spec.def(id).module == spec.root)
        .map(|&id| {
            let mut text = spec.show_def(id).to_string();
            // The printer leaves out an instance's substitutions.
            if let kripke_ir::ExprKind::SubstIn { substs, .. } = &spec.def(id).body.kind {
                let mut with: Vec<String> = substs
                    .iter()
                    .map(|s| {
                        let value = match &s.with {
                            kripke_ir::Arg::Expr(e) => spec.show(e).to_string(),
                            kripke_ir::Arg::Op { .. } => "(an operator)".to_owned(),
                        };
                        format!("{} <- {value}", spec.decl(s.target).name)
                    })
                    .collect();
                with.sort();
                text.push_str(&format!(" WITH {}", with.join(", ")));
            }
            // And where it is written.
            let at = spec
                .def(id)
                .loc
                .as_ref()
                .map_or_else(|| "?".to_owned(), ToString::to_string);
            text.push_str(&format!(" @ {at}"));
            // And whether a `RECURSIVE` statement names it.
            if spec.def(id).recursive {
                text.push_str(" RECURSIVE");
            }
            (spec.def(id).name.clone(), text)
        })
        .collect()
}

/// The lowering against SANY's import, definition by definition, on the
/// modules of `tests/specs` that kripke-sany has SANY's export of; a
/// module the lowering refuses (what it does not do yet) is counted, not
/// compared.
#[test]
fn lower____modules_of_tests_specs____print_as_sanys_definitions() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let dirs = [root.join("tests/specs")];
    let mut xmls: Vec<_> = fs::read_dir(root.join("crates/kripke-sany/tests/fixtures"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "xml"))
        .collect();
    xmls.sort();
    let mut differ = Vec::new();
    let mut refused = Vec::new();
    let mut compared = 0;
    let mut defs = 0;
    for xml in &xmls {
        let stem = xml.file_stem().unwrap().to_string_lossy().into_owned();
        let Ok(src) = fs::read_to_string(dirs[0].join(format!("{stem}.tla"))) else {
            continue;
        };
        let module = parse(&src).unwrap();
        let ours = match lower(&module, &mut |n| load_from(&dirs, n)) {
            Ok(spec) => shown(&spec),
            Err(e) => {
                refused.push(format!("{stem}: {e}"));
                continue;
            }
        };
        let theirs = shown(&kripke_sany::from_xml(&fs::read_to_string(xml).unwrap()).unwrap());
        compared += 1;
        for (name, text) in &theirs {
            defs += 1;
            match ours.iter().find(|(n, _)| n == name) {
                Some((_, t)) if t == text => {}
                Some((_, t)) => {
                    differ.push(format!("{stem}.{name}:\n  ours   {t}\n  SANY's {text}"))
                }
                None => differ.push(format!("{stem}.{name}: not lowered")),
            }
        }
    }

    eprintln!("{compared} modules, {defs} definitions compared; refused: {refused:#?}");
    assert!(defs > 0, "nothing compared");
    assert!(
        differ.is_empty(),
        "{} differ:\n{}",
        differ.len(),
        differ.join("\n")
    );
}

/// Every level in an expression, in preorder.
fn levels_of(e: &kripke_ir::Expr, out: &mut Vec<Option<kripke_ir::Level>>) {
    use kripke_ir::{Arg, ExprKind};
    out.push(e.level);
    match &e.kind {
        ExprKind::Apply { args, bounds, .. } => {
            for a in args {
                if let Arg::Expr(x) = a {
                    levels_of(x, out);
                }
            }
            for b in bounds {
                if let Some(d) = &b.domain {
                    levels_of(d, out);
                }
            }
        }
        ExprKind::Let { body, .. } | ExprKind::Label { body, .. } => levels_of(body, out),
        ExprKind::At { base, path } => {
            levels_of(base, out);
            levels_of(path, out);
        }
        ExprKind::SubstIn { substs, body } => {
            levels_of(body, out);
            // Substitutions in an order of their own: SANY's is not
            // the lowering's, and means nothing.
            let mut each: Vec<Vec<Option<kripke_ir::Level>>> = substs
                .iter()
                .filter_map(|s| match &s.with {
                    Arg::Expr(x) => {
                        let mut v = Vec::new();
                        levels_of(x, &mut v);
                        Some(v)
                    }
                    Arg::Op { .. } => None,
                })
                .collect();
            each.sort();
            out.extend(each.into_iter().flatten());
        }
        _ => {}
    }
}

/// The root module's own definitions' levels: the definition's, then its
/// body's nodes', by name.
fn def_levels(spec: &kripke_ir::Spec) -> Vec<(String, Vec<Option<kripke_ir::Level>>)> {
    let root = spec.module(spec.root);
    root.defs
        .iter()
        .filter(|&&id| spec.def(id).module == spec.root)
        .map(|&id| {
            let d = spec.def(id);
            let mut out = vec![d.level];
            levels_of(&d.body, &mut out);
            (d.name.clone(), out)
        })
        .collect()
}

/// The lowering's levels against SANY's, on the fixtures it lowers.
#[test]
fn lower____modules_of_tests_specs____have_sanys_levels() {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let dirs = [root.join("tests/specs")];
    let mut xmls: Vec<_> = fs::read_dir(root.join("crates/kripke-sany/tests/fixtures"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "xml"))
        .collect();
    xmls.sort();
    let (mut same, mut differ) = (0, Vec::new());
    for xml in &xmls {
        let stem = xml.file_stem().unwrap().to_string_lossy().into_owned();
        let Ok(src) = fs::read_to_string(dirs[0].join(format!("{stem}.tla"))) else {
            continue;
        };
        let Ok(spec) = lower(&parse(&src).unwrap(), &mut |n| load_from(&dirs, n)) else {
            continue;
        };
        let ours = def_levels(&spec);
        let sany = kripke_sany::from_xml(&fs::read_to_string(xml).unwrap()).unwrap();
        for (name, levels) in def_levels(&sany) {
            match ours.iter().find(|(n, _)| *n == name) {
                Some((_, l)) if *l == levels => same += 1,
                Some((_, l)) => differ.push(format!(
                    "{stem}.{name}:\n  ours   {l:?}\n  SANY's {levels:?}"
                )),
                None => {}
            }
        }
    }

    eprintln!(
        "levels: {same} definitions as SANY's, {} differ",
        differ.len()
    );
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}
