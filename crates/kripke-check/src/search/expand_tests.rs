#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{Batch, Claims};

#[test]
fn claim____a_fingerprint_met_twice_in_a_batch____is_the_first_ones_to_check() {
    let claims = Claims::new();
    let batch = Batch {
        own: &claims,
        before: None,
    };

    let got = [
        batch.claim(7, (0, 3)),
        batch.claim(7, (5, 1)),
        batch.claim(8, (5, 2)),
    ];

    assert_eq!(got, [true, false, true]);
    assert_eq!(claims.claimer(7), Some((0, 3)));
    assert_eq!(claims.claimer(8), Some((5, 2)));
    assert_eq!(claims.claimer(9), None);
}

#[test]
fn claim____a_fingerprint_the_batch_before_claimed____is_no_ones_in_this_batch() {
    let (before, claims) = (Claims::new(), Claims::new());
    let earlier = Batch {
        own: &before,
        before: None,
    };
    assert!(earlier.claim(7, (2, 0)));
    let batch = Batch {
        own: &claims,
        before: Some(&before),
    };

    let got = [batch.claim(7, (0, 0)), batch.claim(8, (0, 1))];

    // The batch before puts 7 in the set of seen states: nothing to check
    // here, and no claimer to ask.
    assert_eq!(got, [false, true]);
    assert_eq!(claims.claimer(7), None);
}

#[test]
fn claim____from_many_threads____each_fingerprint_has_one_claimer() {
    let claims = Claims::new();
    let batch = Batch {
        own: &claims,
        before: None,
    };

    let won: usize = std::thread::scope(|s| {
        let handles: Vec<_> = (0..8usize)
            .map(|t| {
                let batch = &batch;
                s.spawn(move || {
                    (0..2000u128)
                        .filter(|&fp| batch.claim(fp << 100, (t, 0)))
                        .count()
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).sum()
    });

    assert_eq!(won, 2000);
    assert!((0..2000u128).all(|fp| claims.claimer(fp << 100).is_some()));
}
