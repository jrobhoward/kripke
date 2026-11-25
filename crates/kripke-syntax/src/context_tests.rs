#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{Kind, Sym, Table, java_hash};

#[test]
fn java_hash____strings____match_javas_string_hashcode() {
    assert_eq!(java_hash(""), 0);
    assert_eq!(java_hash("hello"), 99_162_322);
    assert_eq!(java_hash("\\in"), 92 * 31 * 31 + 105 * 31 + 110);
    assert_eq!(java_hash("polygenelubricants"), i32::MIN);
}

fn sym(name: &str) -> Sym {
    Sym {
        name: name.to_owned(),
        hash: java_hash(name),
        kind: Kind::Def,
        local: false,
        origin: "M".to_owned(),
        params: false,
    }
}

#[test]
fn table____past_its_threshold____grows_as_hashtable_does() {
    let syms: Vec<Sym> = (0..9).map(|i| sym(&format!("s{i}"))).collect();
    let mut table = Table::new();

    for (id, s) in syms.iter().enumerate() {
        table.add(s.hash, id, &syms);
    }

    assert_eq!(table.buckets.len(), 23);
    assert_eq!(table.threshold, 17);
    assert_eq!(table.elements().count(), 9);
}

#[test]
fn table____one_bucket____enumerates_newest_first() {
    // Hashes 0 and 11 share bucket 0 of 11.
    let mut a = sym("a");
    let mut b = sym("b");
    a.hash = 0;
    b.hash = 11;
    let syms = vec![a, b];
    let mut table = Table::new();

    table.add(0, 0, &syms);
    table.add(11, 1, &syms);

    assert_eq!(table.elements().collect::<Vec<_>>(), [1, 0]);
}
