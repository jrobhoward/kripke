#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::fs;

use kripke_ir::{Arg, BuiltIn, ExprKind, Level, OpRef, Spec};

use super::from_xml;
use crate::error::SanyError;

/// A fixture: SANY's export of `tests/specs/<name>.tla`
/// (scripts/sany-fixtures.sh writes them).
fn fixture(name: &str) -> Spec {
    let path = format!("{}/tests/fixtures/{name}.xml", env!("CARGO_MANIFEST_DIR"));
    from_xml(&fs::read_to_string(path).unwrap()).unwrap()
}

/// The root module's definition `name`, printed.
fn shown(spec: &Spec, name: &str) -> String {
    let def = spec.find_def(spec.root, name).unwrap();
    spec.show_def(def).to_string()
}

fn names(spec: &Spec, decls: &[kripke_ir::DeclId]) -> Vec<String> {
    decls.iter().map(|&d| spec.decl(d).name.clone()).collect()
}

/// A minimal export: module M defining Op with `body`, and a built-in
/// with UID 3 named `builtin`.
fn minimal(body: &str, builtin: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?><modules><RootModule>M</RootModule><context>\
         <entry><UID>1</UID><ModuleNode><uniquename>M</uniquename><extends/>\
         <UserDefinedOpKindRef><UID>2</UID></UserDefinedOpKindRef></ModuleNode></entry>\
         <entry><UID>2</UID><UserDefinedOpKind><uniquename>Op</uniquename><arity>0</arity>\
         <body>{body}</body><params/></UserDefinedOpKind></entry>\
         <entry><UID>3</UID><BuiltInKind><uniquename>{builtin}</uniquename><arity>0</arity></BuiltInKind></entry>\
         </context><ModuleNodeRef><UID>1</UID></ModuleNodeRef></modules>"
    )
}

const APPLY_UID_3: &str = "<OpApplNode><operator><BuiltInKindRef><UID>3</UID></BuiltInKindRef></operator><operands/></OpApplNode>";

#[test]
fn from_xml____counter____gives_modules_declarations_and_levels() {
    let spec = fixture("Counter");

    let root = spec.root_module();

    assert_eq!(root.name, "Counter");
    assert_eq!(
        spec.modules
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>(),
        ["Naturals", "Counter"]
    );
    assert_eq!(root.extends, ["Naturals"]);
    assert_eq!(names(&spec, &root.constants), ["N"]);
    assert_eq!(names(&spec, &root.variables), ["x"]);
    let level = |name| spec.def(spec.find_def(spec.root, name).unwrap()).level;
    assert_eq!(level("TypeOK"), Some(Level::State));
    assert_eq!(level("Next"), Some(Level::Action));
    assert_eq!(level("Spec"), Some(Level::Temporal));
}

#[test]
fn from_xml____counter____prints_definitions_back() {
    let spec = fixture("Counter");

    let got = [
        shown(&spec, "TypeOK"),
        shown(&spec, "Next"),
        shown(&spec, "Spec"),
    ];

    assert_eq!(
        got,
        [
            "TypeOK == x \\in (0 .. N)",
            "Next == x' = (IF x < N THEN x + 1 ELSE 0)",
            "Spec == (Init /\\ ([][Next]_x)) /\\ WF_x(Next)",
        ]
    );
}

#[test]
fn from_xml____counter____locates_definitions_in_the_source() {
    let spec = fixture("Counter");

    let next = spec.def(spec.find_def(spec.root, "Next").unwrap());

    assert_eq!(
        next.loc.as_ref().map(ToString::to_string).as_deref(),
        Some("line 13, col 1 to line 13, col 39 of module Counter")
    );
}

#[test]
fn from_xml____standard_operators____belong_to_their_modules() {
    let spec = fixture("Shapes");

    let module_of = |name| spec.standard_module(spec.find_def(spec.root, name).unwrap());

    assert_eq!(module_of("+"), Some("Naturals"));
    assert_eq!(module_of("-."), Some("Integers"));
    assert_eq!(module_of("Append"), Some("Sequences"));
    assert_eq!(module_of("Cardinality"), Some("FiniteSets"));
    assert_eq!(module_of("Bump"), None);
}

#[test]
fn from_xml____local_instance_copies____stay_in_standard_modules() {
    let spec = fixture("Shapes");
    let sequences = spec
        .modules
        .iter()
        .position(|m| m.name == "Sequences")
        .unwrap();

    let copy_of_plus = spec
        .find_def(kripke_ir::ModuleId::new(sequences), "+")
        .unwrap();

    assert_ne!(Some(copy_of_plus), spec.find_def(spec.root, "+"));
    assert_eq!(spec.standard_module(copy_of_plus), Some("Sequences"));
}

#[test]
fn from_xml____shapes____prints_each_construct() {
    let spec = fixture("Shapes");

    let got: Vec<String> = ["Msg", "Sum", "Leader", "Pairs", "Bump", "Swap", "Grows"]
        .iter()
        .map(|name| shown(&spec, name))
        .collect();

    assert_eq!(
        got,
        [
            "Msg == [kind : {\"beat\", \"ack\"}, e : 0 .. Max]",
            "Sum == [s \\in Seq(0 .. Max) |-> IF s = <<>> THEN 0 ELSE Head(s) + Sum[Tail(s)]]",
            "Leader == CHOOSE n \\in Nodes : role[n] = \"Primary\"",
            "Pairs == {<<a, b>> : a \\in Nodes, b \\in Nodes}",
            "Bump(n) == LET next == epoch[n] + 1 IN (next \\leq Max) /\\ (epoch' = [epoch EXCEPT ![n] = @ + 1]) \
             /\\ (log' = Append(log, [kind |-> \"beat\", e |-> next])) /\\ (UNCHANGED role)",
            "Swap == (\\E <<a, b>> \\in Pairs : (a /= b) /\\ (role[a] = \"Primary\")) /\\ (role' = [n \\in Nodes |-> \
             CASE role[n] = \"Primary\" -> \"Standby\" [] OTHER -> \"Primary\"]) /\\ (UNCHANGED <<log, epoch>>)",
            "Grows == [][Len(log') \\geq Len(log)]_vars",
        ]
    );
}

#[test]
fn from_xml____variables____keep_sany_order() {
    let spec = fixture("Shapes");

    let got = names(&spec, &spec.root_module().variables);

    // SANY's order, not the declaration's (role, log, epoch); TLC prints a
    // state's variables in this order.
    assert_eq!(got, ["epoch", "role", "log"]);
}

#[test]
fn from_xml____recursive_function____binds_its_own_name_unbounded() {
    let spec = fixture("Shapes");

    let sum = spec.def(spec.find_def(spec.root, "Sum").unwrap());

    let (op, _, bounds) = sum.body.as_apply().unwrap();
    assert_eq!(op, OpRef::BuiltIn(BuiltIn::RecursiveFcnSpec));
    assert_eq!(bounds.len(), 2);
    assert_eq!(spec.param(bounds[0].params[0]).name, "Sum");
    assert!(bounds[0].domain.is_none());
    assert!(bounds[1].domain.is_some());
}

#[test]
fn from_xml____tuple_bound____is_marked() {
    let spec = fixture("Shapes");

    let pairs = spec.def(spec.find_def(spec.root, "Pairs").unwrap());

    let (_, _, bounds) = pairs.body.as_apply().unwrap();
    assert_eq!(bounds.len(), 2);
    assert!(!bounds[0].tuple);
    let swap = spec.def(spec.find_def(spec.root, "Swap").unwrap());
    let Some((_, [Arg::Expr(exists), ..], _)) = swap.body.as_apply() else {
        panic!("Swap is not a conjunction");
    };
    let (_, _, exists_bounds) = exists.as_apply().unwrap();
    assert!(exists_bounds[0].tuple);
    assert_eq!(exists_bounds[0].params.len(), 2);
}

#[test]
fn from_xml____let_definition____belongs_to_the_enclosing_module() {
    let spec = fixture("Shapes");
    let bump = spec.def(spec.find_def(spec.root, "Bump").unwrap());

    let ExprKind::Let { defs, .. } = &bump.body.kind else {
        panic!("Bump is not a LET");
    };

    assert_eq!(spec.def(defs[0]).name, "next");
    assert_eq!(spec.def(defs[0]).module, spec.root);
}

#[test]
fn from_xml____minimal_export____converts() {
    let xml = minimal(APPLY_UID_3, "TRUE");

    let spec = from_xml(&xml).unwrap();

    assert_eq!(shown(&spec, "Op"), "Op == TRUE");
}

#[test]
fn from_xml____recursive_reference____converts_to_itself() {
    let xml = minimal(
        "<OpApplNode><operator><UserDefinedOpKindRef><UID>2</UID></UserDefinedOpKindRef></operator><operands/></OpApplNode>",
        "TRUE",
    );

    let spec = from_xml(&xml).unwrap();

    assert_eq!(shown(&spec, "Op"), "Op == Op");
}

#[test]
fn from_xml____unknown_builtin____is_refused() {
    let xml = minimal(APPLY_UID_3, "$Pick");

    let got = from_xml(&xml);

    assert!(matches!(got, Err(SanyError::UnknownBuiltIn { name, .. }) if name == "$Pick"));
}

#[test]
fn from_xml____reference_to_missing_uid____is_refused() {
    let xml = minimal(&APPLY_UID_3.replace("<UID>3</UID>", "<UID>9</UID>"), "TRUE");

    let got = from_xml(&xml);

    assert!(matches!(
        got,
        Err(SanyError::BadReference {
            uid: 9,
            expected: "BuiltInKind",
            ..
        })
    ));
}

#[test]
fn from_xml____reference_to_wrong_kind____is_refused() {
    let xml = minimal(
        &APPLY_UID_3.replace("BuiltInKindRef", "OpDeclNodeRef"),
        "TRUE",
    );

    let got = from_xml(&xml);

    assert!(matches!(
        got,
        Err(SanyError::BadReference {
            uid: 3,
            expected: "OpDeclNode",
            ..
        })
    ));
}

#[test]
fn from_xml____unexpected_expression____is_refused() {
    let xml = minimal("<TheoremDefRef><UID>3</UID></TheoremDefRef>", "TRUE");

    let got = from_xml(&xml);

    assert!(matches!(got, Err(SanyError::Unexpected { found, .. }) if found == "TheoremDefRef"));
}

#[test]
fn from_xml____not_xml____is_refused() {
    let xml = "<modules><RootModule>";

    let got = from_xml(xml);

    assert!(matches!(got, Err(SanyError::Xml(_))));
}

#[test]
fn from_xml____other_document____is_refused() {
    let xml = "<?xml version=\"1.0\"?><schema/>";

    let got = from_xml(xml);

    assert!(matches!(got, Err(SanyError::Unexpected { found, .. }) if found == "schema"));
}
