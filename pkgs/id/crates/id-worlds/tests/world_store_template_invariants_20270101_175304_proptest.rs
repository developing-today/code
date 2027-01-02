//! Property-based invariants for `id_worlds::world_store::template`.
//!
//! Additive integration suite covering `TEMPLATE_GAPS_FILE`, `TemplateWorld`
//! and `TemplateResume` value semantics, and `template_source_from_dir`
//! refusal on missing directories without modifying production code.
//!
//! Refs #20785

use std::path::PathBuf;

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::world_store::{
    TEMPLATE_GAPS_FILE, TemplateResume, TemplateWorld, template_source_from_dir,
};
use proptest::prelude::*;

fn arb_program_id() -> impl Strategy<Value = ProgramIdentity> {
    (
        "[a-z0-9]{4,12}",
        "[a-z0-9_-]{1,12}",
        1_u64..1000,
        "[a-f0-9]{8,16}",
    )
        .prop_map(|(author, name, version, content_hash)| ProgramIdentity {
            author,
            name,
            version,
            content_hash,
        })
}

proptest! {
    #[test]
    fn template_world_and_resume_preserve_equality_and_debug(
        world_id in "[a-z0-9_-]{1,16}",
        installed in prop::collection::vec("[a-f0-9]{8,16}", 0..4),
        gaps in prop::collection::vec(arb_program_id(), 0..4),
        state_keys in prop::collection::vec("[a-z_]{1,10}", 0..6),
    ) {
        let world = TemplateWorld {
            world_id: world_id.clone(),
            installed: installed.clone(),
            gaps: gaps.clone(),
            state_keys: state_keys.clone(),
        };
        let cloned = world.clone();
        prop_assert_eq!(&world, &cloned);
        let world_debug = format!("{world:?}");
        prop_assert!(world_debug.contains(&world_id));

        let resume = TemplateResume { installed, gaps };
        prop_assert_eq!(&resume, &resume.clone());
        prop_assert_eq!(TEMPLATE_GAPS_FILE, "template-gaps.json");
    }

    #[test]
    fn template_source_from_dir_errors_on_absent_directory(
        suffix in "[a-z0-9]{8,16}",
        keep in prop::collection::vec("[a-z_]{1,8}", 0..4),
    ) {
        let missing = PathBuf::from(format!("/nonexistent-id-worlds-template-{suffix}"));
        prop_assert!(!missing.exists());
        prop_assert!(template_source_from_dir(&missing, &keep).is_err());
    }
}
