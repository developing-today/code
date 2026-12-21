//! Exercise registry-generated source with the actual pinned Roc compiler.
//! The fixture builds values only; it does not dispatch capability requests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

use id_caps::cap_expr::{CapExpr, CapRequirementsDoc};
use id_caps::roc_cap_req::{generate_cap_req, generate_cap_result};
use id_caps::world_caps::PurityLevel;

fn run_roc(compiler: &Path, root: &Path, source: &str) -> (bool, String) {
    fs::create_dir(root).expect("test owns a fresh fixture directory");
    fs::write(root.join("package.roc"), "package [Fixture] {}\n").unwrap();
    fs::write(root.join("Fixture.roc"), source).unwrap();
    let result = Command::new(compiler)
        .arg("test")
        .arg(root.join("package.roc"))
        .output()
        .expect("start the explicitly selected pinned Roc compiler");
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    (result.status.success(), text)
}

#[test]
#[ignore = "requires ID_ROC_PINNED and a fresh ID_ROC_FIXTURE_DIR; run on Fleet"]
fn declared_tag_compiles_and_an_undeclared_tag_is_rejected() {
    let compiler = std::path::PathBuf::from(env::var_os("ID_ROC_PINNED").unwrap());
    let root = std::path::PathBuf::from(env::var_os("ID_ROC_FIXTURE_DIR").unwrap());
    let requirements = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(vec![CapExpr::atom("time.now"), CapExpr::atom("http.fetch")]),
        optional: vec![],
    };
    let declaration = generate_cap_req(&requirements, PurityLevel::UnscopedImpure).unwrap();
    let fixture = |tag: &str| {
        format!(
            "Fixture := {{}}.{{}}\n\n{declaration}\n\
             request : CapReq\nrequest = {tag}\n\n\
             expect match request {{\n    Req74696D652E6E6F77 => Bool.True\n    _ => Bool.False\n}}\n"
        )
    };

    let (passed, positive) = run_roc(
        &compiler,
        &root.join("positive"),
        &fixture("Req74696D652E6E6F77"),
    );
    println!("Declared request compiler result:\n{positive}");
    assert!(
        passed && positive.contains("All (1) tests passed"),
        "{positive}"
    );

    let (passed, negative) = run_roc(&compiler, &root.join("negative"), &fixture("ReqUnlisted"));
    println!("Undeclared request compiler result:\n{negative}");
    assert!(
        !passed
            && negative.contains("ReqUnlisted")
            && negative.to_lowercase().contains("type mismatch"),
        "{negative}"
    );
}

#[test]
#[ignore = "requires ID_ROC_PINNED and a fresh ID_ROC_FIXTURE_DIR; run on Fleet"]
fn optional_integer_request_field_is_type_checked() {
    let compiler = std::path::PathBuf::from(env::var_os("ID_ROC_PINNED").unwrap());
    let root = std::path::PathBuf::from(env::var_os("ID_ROC_FIXTURE_DIR").unwrap());
    let requirements = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom("chat.history"),
        optional: vec![],
    };
    let declaration = generate_cap_req(&requirements, PurityLevel::UnscopedImpure).unwrap();
    const TAG: &str = "Req636861742E686973746F7279"; // registry name chat.history
    let fixture = |count: &str| {
        format!(
            "Fixture := {{}}.{{}}\n\n{declaration}\n\
             request : CapReq\nrequest = {TAG}({{ count: {count} }})\n\n\
             expect match request {{\n    {TAG}(_) => Bool.True\n}}\n"
        )
    };

    for (name, count) in [
        ("optional-absent", "Absent"),
        ("optional-number", "Present(7)"),
    ] {
        let (passed, output) = run_roc(&compiler, &root.join(name), &fixture(count));
        println!("Optional request compiler result ({name}):\n{output}");
        assert!(
            passed && output.contains("All (1) tests passed"),
            "{output}"
        );
    }

    let (passed, output) = run_roc(
        &compiler,
        &root.join("optional-wrong-type"),
        &fixture("Present(\"seven\")"),
    );
    println!("Optional request wrong-type compiler result:\n{output}");
    assert!(
        !passed && output.contains("Present") && output.to_lowercase().contains("type mismatch"),
        "{output}"
    );
}

#[test]
#[ignore = "requires ID_ROC_PINNED and a fresh ID_ROC_FIXTURE_DIR; run on Fleet"]
fn optional_provider_keeps_its_required_string_field() {
    let compiler = std::path::PathBuf::from(env::var_os("ID_ROC_PINNED").unwrap());
    let root = std::path::PathBuf::from(env::var_os("ID_ROC_FIXTURE_DIR").unwrap());
    let requirements = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(vec![]),
        optional: vec![id_caps::cap_expr::OptionalClause {
            id: "fetch".into(),
            expr: CapExpr::atom("http.fetch"),
            degrade_note: None,
        }],
    };
    let declaration = generate_cap_req(&requirements, PurityLevel::UnscopedImpure).unwrap();
    const TAG: &str = "Req687474702E6665746368";
    let fixture = |record: &str| {
        format!(
            "Fixture := {{}}.{{}}\n\n{declaration}\n\
             request : CapReq\nrequest = {TAG}({record})\n\n\
             expect match request {{\n    {TAG}(_) => Bool.True\n}}\n"
        )
    };

    let (passed, output) = run_roc(
        &compiler,
        &root.join("required-present"),
        &fixture("{ url: \"https://example.invalid/fixture\" }"),
    );
    println!("Required field compiler result:\n{output}");
    assert!(
        passed && output.contains("All (1) tests passed"),
        "{output}"
    );

    for (case, record) in [
        ("required-field-absent", "{ other: \"not the URL field\" }"),
        ("required-field-number", "{ url: 7 }"),
    ] {
        let (passed, output) = run_roc(&compiler, &root.join(case), &fixture(record));
        println!("Invalid required field compiler result ({case}):\n{output}");
        let diagnostic = output.to_lowercase();
        assert!(
            !passed && diagnostic.contains("type mismatch") && diagnostic.contains("url"),
            "{output}"
        );
    }
}

#[test]
#[ignore = "requires ID_ROC_PINNED and a fresh ID_ROC_FIXTURE_DIR; run on Fleet"]
fn typed_result_compiles_and_requires_refusal_branch() {
    let compiler = std::path::PathBuf::from(env::var_os("ID_ROC_PINNED").unwrap());
    let root = std::path::PathBuf::from(env::var_os("ID_ROC_FIXTURE_DIR").unwrap());
    let requirements = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom("time.now"),
        optional: vec![],
    };
    let declaration = generate_cap_result(&requirements, PurityLevel::UnscopedImpure).unwrap();
    let fixture = |refusal: &str| {
        format!(
            "Fixture := {{}}.{{}}\n\n{declaration}\n\
             accepted : CapResult -> Bool\n\
             accepted = |result| match result {{\n    Got74696D652E6E6F77(_) => Bool.True\n{refusal}}}\n\n\
             expect accepted(Got74696D652E6E6F77({{ now: 7 }}))\n"
        )
    };
    let (passed, output) = run_roc(
        &compiler,
        &root.join("result-exhaustive"),
        &fixture("    Refused(_) => Bool.False\n"),
    );
    println!("Typed result compiler success:\n{output}");
    assert!(
        passed && output.contains("All (1) tests passed"),
        "{output}"
    );
    let (passed, output) = run_roc(
        &compiler,
        &root.join("result-missing-refusal"),
        &fixture(""),
    );
    println!("Missing refusal compiler result:\n{output}");
    assert!(!passed && output.contains("Refused"), "{output}");
}
