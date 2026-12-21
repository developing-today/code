//! Contract tests for `atlas_core::eval`.

use atlas_core::eval::{
    EVAL_FORMAT, EvalData, MAX_GRADE, MAX_PRECISION_K, PRECISION_REPORT_FORMAT, REPORT_FORMAT,
    Split,
};

#[test]
fn eval_constants_and_split_serde() {
    assert_eq!(EVAL_FORMAT, "atlas-eval/v1");
    assert_eq!(REPORT_FORMAT, "atlas-eval-report/v1");
    assert_eq!(PRECISION_REPORT_FORMAT, "atlas-eval-precision-report/v1");
    assert_eq!(MAX_GRADE, 30);
    assert_eq!(MAX_PRECISION_K, 1000);

    assert!(Split::Dev < Split::Test);
    assert_eq!(serde_json::to_string(&Split::Dev).unwrap(), "\"dev\"");
    assert_eq!(serde_json::to_string(&Split::Test).unwrap(), "\"test\"");
    assert_eq!(
        serde_json::from_str::<Split>("\"dev\"").unwrap(),
        Split::Dev
    );
}

#[test]
fn eval_data_rejects_malformed_json() {
    assert!(EvalData::from_json("{}").is_err());
    assert!(EvalData::from_json("not-json").is_err());
}
