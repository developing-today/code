#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_cli::helpers::{
    download_output_path, parse_duration_secs, parse_get_spec, parse_put_spec,
};

#[test]
fn parse_put_and_get_specs_handle_optional_separators() {
    assert_eq!(parse_put_spec("local.txt"), ("local.txt", None));
    assert_eq!(
        parse_put_spec("local.txt:remote.txt"),
        ("local.txt", Some("remote.txt"))
    );
    assert_eq!(parse_get_spec("doc.md"), ("doc.md", None));
    assert_eq!(
        parse_get_spec("doc.md:out.md"),
        ("doc.md", Some("out.md"))
    );
}

#[test]
fn parse_duration_secs_and_download_output_path() {
    assert_eq!(parse_duration_secs("30s"), Ok(30));
    assert_eq!(parse_duration_secs("2m"), Ok(120));
    assert_eq!(parse_duration_secs("1h"), Ok(3600));
    assert!(parse_duration_secs("").is_err());
    assert!(parse_duration_secs("abc").is_err());

    let path = download_output_path(Some("/tmp"), "report.txt").unwrap();
    assert!(path.ends_with("report.txt"));
}
