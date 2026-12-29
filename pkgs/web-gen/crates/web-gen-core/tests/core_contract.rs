use web_gen_core::{
    generate_divisible_i_from_n_up_to_m, generate_random_number,
    generate_random_number_and_multiply, generate_random_number_and_multiply_result, parse_input,
};

#[test]
fn generate_random_number_stays_within_0_to_100_inclusive() {
    for _ in 0..64 {
        let n = generate_random_number();
        assert!((0..=100).contains(&n));
    }
}

#[test]
fn generate_divisible_computes_integer_quotients_over_half_open_range() {
    assert_eq!(
        generate_divisible_i_from_n_up_to_m(3, 0, 7),
        vec![(0, 0), (1, 0), (2, 0), (3, 1), (4, 1), (5, 1), (6, 2)]
    );
    assert!(generate_divisible_i_from_n_up_to_m(3, 5, 5).is_empty());
    assert!(generate_divisible_i_from_n_up_to_m(3, 8, 5).is_empty());
}

#[test]
fn multiply_and_parse_helpers_propagate_values_and_errors() {
    assert_eq!(generate_random_number_and_multiply(0), 0);
    let m = generate_random_number_and_multiply(7);
    assert_eq!(m % 7, 0);
    assert!((0..=700).contains(&m));

    assert_eq!(parse_input("123"), Ok(123));
    assert!(parse_input("xyz").is_err());

    let ok_str = generate_random_number_and_multiply_result(Ok(0)).expect("Ok(0) succeeds");
    assert_eq!(ok_str, "0");
    assert!(generate_random_number_and_multiply_result(parse_input("bad")).is_err());
}
