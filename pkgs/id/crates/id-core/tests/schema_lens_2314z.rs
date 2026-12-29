//! Integration regression tests for `id_core::schema_lens` (Refs #3447).

use id_core::schema_lens::{RenameError, RenameLens, WrapError, WrapLens};
use serde_json::json;

#[test]
fn rename_lens_projects_reverses_and_refuses_collisions() {
    assert_eq!(RenameLens::new("", "dst"), Err(RenameError::InvalidField));
    assert_eq!(
        RenameLens::new("src", "bad\nfield"),
        Err(RenameError::InvalidField)
    );
    assert_eq!(
        RenameLens::new("same", "same"),
        Err(RenameError::IdenticalFields)
    );

    let Ok(lens) = RenameLens::new("title", "heading") else {
        unreachable!("valid field names must construct RenameLens");
    };
    assert_eq!(lens.old_field(), "title");
    assert_eq!(lens.new_field(), "heading");

    let Ok(swapped) = RenameLens::new("heading", "title") else {
        unreachable!("valid swapped field names must construct RenameLens");
    };
    assert_ne!(lens.lens_hash(), swapped.lens_hash());

    let input = json!({"title": "Hello", "count": 3});
    let projected = lens.project(&input);
    assert_eq!(projected, Ok(json!({"heading": "Hello", "count": 3})));

    if let Ok(proj) = projected {
        assert_eq!(lens.reverse(&proj), Ok(input));
    }

    assert_eq!(
        lens.project(&json!(["not", "object"])),
        Err(RenameError::NotAnObject)
    );
    assert_eq!(
        lens.project(&json!({"other": 1})),
        Err(RenameError::MissingSource)
    );
    assert_eq!(
        lens.project(&json!({"title": "a", "heading": "b"})),
        Err(RenameError::DestinationExists)
    );
}

#[test]
fn wrap_lens_wraps_unwraps_and_domain_separates_hash() {
    assert_eq!(
        WrapLens::new("same", "same"),
        Err(WrapError::InvalidDeclaration)
    );
    assert_eq!(
        WrapLens::new("", "outer"),
        Err(WrapError::InvalidDeclaration)
    );

    let Ok(wrap) = WrapLens::new("email", "contact") else {
        unreachable!("valid wrap names must construct WrapLens");
    };
    assert_eq!(wrap.field(), "email");
    assert_eq!(wrap.wrapper(), "contact");

    let Ok(rename_same_names) = RenameLens::new("email", "contact") else {
        unreachable!("valid rename names must construct RenameLens");
    };
    assert_ne!(wrap.lens_hash(), rename_same_names.lens_hash());

    let input = json!({"email": "a@example.org", "id": 7});
    let projected = wrap.project(&input);
    assert_eq!(
        projected,
        Ok(json!({"contact": {"email": "a@example.org"}, "id": 7}))
    );

    if let Ok(proj) = projected {
        assert_eq!(wrap.reverse(&proj), Ok(input));
    }

    assert_eq!(wrap.project(&json!(42)), Err(WrapError::NotAnObject));
    assert_eq!(
        wrap.project(&json!({"id": 7})),
        Err(WrapError::MissingSource)
    );
    assert_eq!(
        wrap.project(&json!({"email": "a", "contact": {}})),
        Err(WrapError::DestinationExists)
    );
    assert_eq!(
        wrap.reverse(&json!({"contact": {"email": "a", "extra": 1}})),
        Err(WrapError::InvalidWrapper)
    );
}
