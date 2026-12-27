#![allow(clippy::unwrap_used)]

use ed25519_dalek::SigningKey;
use id_caps::world_scopes::WorldScopes;
use id_core::hex::hex_encode;
use id_directory::directory::{Actor, Directory, Level, Member};
use proptest::prelude::*;
use tempfile::TempDir;

fn synthetic_account(directory: &mut Directory, seed: u8, name: &str) -> String {
    let id = hex_encode(
        &SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes(),
    );
    directory.sign_up_keyed(&id, name).unwrap();
    id
}

fn expected_members(
    owner: &str,
    people: &[String; 3],
    levels: [Option<Level>; 3],
) -> Vec<(Member, Level)> {
    let mut members = vec![(owner.to_owned(), Level::Admin)];
    for (id, level) in people.iter().zip(levels) {
        if let Some(level) = level {
            members.push((id.clone(), level));
        }
    }
    members.sort_by(|left, right| left.0.cmp(&right.0));
    members
        .into_iter()
        .map(|(id, level)| (Member::Account { id }, level))
        .collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn indexed_group_members_agree_with_vector_model_after_edits(
        edits in prop::collection::vec((0usize..2, 0usize..3, 0u8..4), 0..24),
    ) {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("directory.jsonl");
        let mut directory = Directory::open(&path).unwrap();
        let owner = synthetic_account(&mut directory, 90, "Owner");
        let people = [
            synthetic_account(&mut directory, 91, "Iris"),
            synthetic_account(&mut directory, 92, "Noor"),
            synthetic_account(&mut directory, 93, "Rae"),
        ];
        let groups = [
            directory.create_group(&owner, "Studio", "First", WorldScopes::BUILDER).unwrap().0,
            directory.create_group(&owner, "Garden", "Second", WorldScopes::BUILDER).unwrap().0,
        ];
        let mut model = [[None; 3]; 2];

        // Always exercise both groups, including removal and replacement,
        // even if the generated commands shrink to an empty list.
        let fixed = [(0, 0, 1), (1, 1, 2), (0, 0, 0), (1, 1, 3)];
        for (group, person, op) in fixed.into_iter().chain(edits) {
            let level = match op {
                0 => None,
                1 => Some(Level::Read),
                2 => Some(Level::Write),
                _ => Some(Level::Manage),
            };
            directory.set_member(
                Actor::Account(&owner),
                groups[group],
                Member::Account { id: people[person].clone() },
                level,
            ).unwrap();
            model[group][person] = level;

            for (index, group_id) in groups.into_iter().enumerate() {
                prop_assert_eq!(
                    directory.members_of(group_id),
                    expected_members(&owner, &people, model[index]),
                    "indexed listing differs from vector model for group {}",
                    index,
                );
            }
        }

        // A fresh read-only directory must rebuild exactly the same
        // membership index from the journal, not inherit the live index.
        drop(directory);
        let replayed = Directory::replay_read_only(&path).unwrap();
        for (index, group_id) in groups.into_iter().enumerate() {
            prop_assert_eq!(
                replayed.members_of(group_id),
                expected_members(&owner, &people, model[index]),
                "replayed listing differs from vector model for group {}",
                index,
            );
        }
    }
}
