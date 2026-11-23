//! Spike S1: fingerprint stores (ROADMAP S1, DESIGN.md "Fingerprints").
//!
//! `s1-fpstore memory N THREADS...`: insert rates of three in-memory sets.
//! `s1-fpstore quotient N SLOT_BITS THREADS...`: the quotient table alone.
//! `s1-fpstore disk N DIR`: an Elias-Fano run of N fingerprints on disk.

mod disk;
mod memory;

/// The `i`th fingerprint of a stream: random-looking 128 bits, from
/// SplitMix64 twice.
pub fn fp(i: u64) -> u128 {
    fn mix(mut z: u64) -> u64 {
        z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    (u128::from(mix(i)) << 64) | u128::from(mix(i ^ 0x5555_5555_5555_5555))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let num = |i: usize| -> u64 {
        let s = args.get(i).unwrap_or_else(|| panic!("argument {i} missing"));
        let s = s.replace('_', "");
        if let Some((m, e)) = s.split_once('e') {
            m.parse::<u64>().unwrap() * 10u64.pow(e.parse().unwrap())
        } else {
            s.parse().unwrap()
        }
    };
    match args.first().map(String::as_str) {
        Some("memory") => {
            let threads: Vec<usize> = (2..args.len()).map(|i| num(i) as usize).collect();
            memory::all(num(1), &threads);
        }
        Some("quotient") => {
            let threads: Vec<usize> = (3..args.len()).map(|i| num(i) as usize).collect();
            memory::quotient_only(num(1), num(2) as u32, &threads);
        }
        Some("disk") => disk::run(num(1), std::path::Path::new(&args[2])),
        _ => eprintln!("usage: s1-fpstore memory N THREADS... | quotient N SLOT_BITS THREADS... | disk N DIR"),
    }
}
