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
use kripke_syntax::{Module, declarations, parse, parse_all};

/// The module `name` from the first of `dirs` that has it, then from
/// the standard modules.
fn load_from(dirs: &[PathBuf], name: &str) -> Option<Module> {
    let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    dirs.iter()
        .cloned()
        .chain([root.join("crates/kripke-sany/standard-modules")])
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

/// Every module of the corpora `KRIPKE_CORPUS_EXAMPLES` and
/// `KRIPKE_CORPUS_BULKHEAD` name, as a root, against SANY's export of it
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
    for var in ["KRIPKE_CORPUS_EXAMPLES", "KRIPKE_CORPUS_BULKHEAD"] {
        if let Ok(d) = std::env::var(var) {
            modules(Path::new(&d), &mut files);
        }
    }
    files.sort();
    let next = Mutex::new(files.iter());
    let differ = Mutex::new(Vec::new());
    let refused = Mutex::new(0usize);

    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                loop {
                    let Some(file) = next.lock().unwrap().next() else {
                        return;
                    };
                    let Ok(xml) = sany.export(file, &library) else {
                        *refused.lock().unwrap() += 1;
                        continue;
                    };
                    let src = fs::read_to_string(file).unwrap();
                    let mut dirs = vec![file.parent().unwrap().to_path_buf()];
                    dirs.extend(library.iter().cloned());
                    let ours = parsed(&src, &dirs);
                    let theirs = exported(&xml);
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

    let differ = differ.into_inner().unwrap();
    eprintln!(
        "{} modules, {} refused by SANY, {} differ",
        files.len(),
        refused.into_inner().unwrap(),
        differ.len()
    );
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}
