#![allow(non_snake_case)]
#![allow(clippy::unwrap_used)]
#![allow(clippy::expect_used)]

use super::{Step, first_difference, read};

const SAFETY: &str = "\
Error: Invariant Inv is violated.
Error: The behavior up to this point is:
State 1: <Initial predicate>
/\\ x = 0
/\\ f = ( a :> 1 @@
  b :> 2 )

State 2: <Next line 9, col 9 to line 9, col 20 of module M>
/\\ x = 1
/\\ f = (a :> 1 @@ b :> 2)

12 states generated, 10 distinct states found, 3 states left on queue.
";

const LASSO: &str = "\
Error: Temporal properties were violated.
Error: The following behavior constitutes a counter-example:
State 1: <Initial predicate>
x = 0

State 2: <Next line 9, col 9 to line 9, col 20 of module M>
x = 1

3: Back to state 1: <Next line 9, col 9 to line 9, col 20 of module M>

";

#[test]
fn read____safety_counterexample____gives_each_state_with_white_space_made_one() {
    let got = read(SAFETY);

    assert_eq!(
        got,
        vec![
            Step {
                number: 1,
                label: "<Initial predicate>".to_owned(),
                state: "/\\ x = 0 /\\ f = ( a :> 1 @@ b :> 2 )".to_owned(),
            },
            Step {
                number: 2,
                label: "<Next line 9, col 9 to line 9, col 20 of module M>".to_owned(),
                state: "/\\ x = 1 /\\ f = (a :> 1 @@ b :> 2)".to_owned(),
            },
        ]
    );
}

#[test]
fn read____lasso____ends_with_the_step_back_and_no_state() {
    let got = read(LASSO);

    assert_eq!(got.len(), 3);
    assert_eq!(
        got[2].label,
        "Back to state 1: <Next line 9, col 9 to line 9, col 20 of module M>"
    );
    assert_eq!(got[2].state, "");
}

#[test]
fn read____stuttering_step____is_a_step_without_a_state() {
    let output = "State 1: <Initial predicate>\nx = 0\n\n2: Stuttering\n";

    let got = read(output);

    assert_eq!(got.len(), 2);
    assert_eq!((got[1].number, got[1].label.as_str()), (2, "Stuttering"));
}

#[test]
fn read____output_without_a_counterexample____is_empty() {
    let output = "Model checking completed. No error has been found.\n";

    let got = read(output);

    assert!(got.is_empty());
}

#[test]
fn read____second_counterexample____is_not_read() {
    let output = format!("{SAFETY}{SAFETY}");

    let got = read(&output);

    assert_eq!(got.len(), 2);
}

#[test]
fn read____lines_between_states____are_not_a_state_s() {
    let output = "State 1: <Initial predicate>\nx = 0\n\n\"printed\"\nState 2: <A line 1, col 1 to line 1, col 2 of module M>\nx = 1\n";

    let got = read(output);

    assert_eq!(got[0].state, "x = 0");
    assert_eq!(got[1].state, "x = 1");
}

#[test]
fn first_difference____same_steps____is_none() {
    let steps = read(SAFETY);

    let got = first_difference(&steps, &steps);

    assert_eq!(got, None);
}

#[test]
fn first_difference____one_value_changed____is_that_step() {
    let reference = read(SAFETY);
    let candidate = read(&SAFETY.replace("/\\ x = 1", "/\\ x = 2"));

    let got = first_difference(&reference, &candidate);

    let (r, c) = got.unwrap();
    assert_eq!(r.unwrap().number, 2);
    assert_eq!(c.unwrap().state, "/\\ x = 2 /\\ f = (a :> 1 @@ b :> 2)");
}

#[test]
fn first_difference____shorter_candidate____is_the_missing_step() {
    let reference = read(SAFETY);
    let candidate = reference[..1].to_vec();

    let got = first_difference(&reference, &candidate);

    assert_eq!(got.map(|(r, c)| (r.unwrap().number, c)), Some((2, None)));
}
