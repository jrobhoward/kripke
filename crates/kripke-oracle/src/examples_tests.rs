#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use std::path::Path;

use super::{Expected, ExpectedResult, parse};

const MANIFEST: &str = r#"{
  "sources": [],
  "authors": ["A. Author"],
  "tags": ["beginner"],
  "modules": [
    {
      "path": "specifications/DieHard/DieHard.tla",
      "features": [],
      "models": [
        {"path": "specifications/DieHard/DieHard.cfg", "runtime": "00:00:01",
         "mode": "exhaustive search", "result": "safety failure"},
        {"path": "specifications/DieHard/Model_1/MC.cfg", "runtime": "00:00:02",
         "mode": "exhaustive search", "result": "success",
         "distinctStates": 16, "totalStates": 97, "stateDepth": 8},
        {"path": "specifications/DieHard/Odd.cfg", "runtime": "unknown",
         "mode": "exhaustive search", "result": "unknown"},
        {"path": "specifications/DieHard/APDieHarder.cfg", "runtime": "00:00:05",
         "mode": "symbolic", "result": "success"},
        {"path": "specifications/DieHard/Sim.cfg", "runtime": "00:00:05",
         "mode": {"simulate": {"traceCount": 100}}, "result": "success"}
      ]
    }
  ]
}"#;

#[test]
fn parse____manifest____gives_its_exhaustive_models_with_tlcs_results() {
    let root = Path::new("/ex");

    let got = parse(
        MANIFEST,
        Path::new("/ex/specifications/DieHard/manifest.json"),
        root,
        &root.join("specifications/DieHard"),
    )
    .unwrap();

    let ids: Vec<&str> = got.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        ["DieHard.DieHard", "DieHard.Model_1.MC", "DieHard.Odd"]
    );
    assert_eq!(got[0].spec, root.join("specifications/DieHard/DieHard.tla"));
    assert_eq!(
        got[1].config,
        root.join("specifications/DieHard/Model_1/MC.cfg")
    );
    assert_eq!(
        got[0].expected,
        Some(Expected {
            result: ExpectedResult::SafetyViolation,
            distinct: None,
            generated: None,
            depth: None,
        })
    );
    assert_eq!(
        got[1].expected,
        Some(Expected {
            result: ExpectedResult::Pass,
            distinct: Some(16),
            generated: Some(97),
            depth: Some(8),
        })
    );
    assert_eq!(got[2].expected, None);
}

#[test]
fn parse____not_the_schema____is_refused() {
    let root = Path::new("/ex");

    let got = parse(
        r#"{"modules": [{"path": "A.tla"}]}"#,
        Path::new("/ex/specifications/A/manifest.json"),
        root,
        &root.join("specifications/A"),
    );

    assert!(got.is_err());
}
