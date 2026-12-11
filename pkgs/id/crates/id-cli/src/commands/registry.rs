//! `id registry`: browse, search and show one world over local copies of
//! registry lists (#18468; v2 public registry design §9).
//!
//! Every list is verified exactly as a client verifies it (its own
//! signature and shape, and every entry's world-key signature), and,
//! when `--registry-key` names keys, it must be signed by one of them.
//! The rows, attribution, freshness and refusals are
//! [`id_sync::registry_view`]'s, the same view the endpoint serves;
//! this command only reads files and prints the view, as JSON or as
//! lines that keep every §7 display rule.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail};

use id_core::hex::hex_encode;
use id_sync::announcement::Occupancy;
use id_sync::registry::SignedRegistryList;
use id_sync::registry_view::{self, RegistryFilter, RegistryView, StandingView};

use crate::cli::{RegistryArgs, RegistryCommand};

/// Run `id registry`.
///
/// # Errors
///
/// A list does not read or verify, or a detail lookup finds no single
/// world.
pub fn cmd_registry(args: &RegistryArgs) -> Result<()> {
    let view = registry_view_for(args, now())?;
    if args.json {
        println!("{}", serde_json::to_string_pretty(&view)?);
    } else {
        print!("{}", render(&view));
    }
    Ok(())
}

/// The view `id registry` prints for these arguments at `now`.
///
/// # Errors
///
/// A list does not read or verify, or a detail lookup finds no single
/// world.
pub fn registry_view_for(args: &RegistryArgs, now: u64) -> Result<RegistryView> {
    let lists = load_lists(&args.lists, &args.registry_keys)?;
    Ok(match &args.command {
        RegistryCommand::Browse { occupancy } => registry_view::query(
            &lists,
            &RegistryFilter {
                occupancy: *occupancy,
                ..RegistryFilter::default()
            },
            now,
        ),
        RegistryCommand::Search { q, tag, occupancy } => registry_view::query(
            &lists,
            &RegistryFilter {
                q: q.clone(),
                tag: tag.clone(),
                occupancy: *occupancy,
            },
            now,
        ),
        RegistryCommand::Detail { world } => registry_view::detail(&lists, world, now)?,
    })
}

/// Read and verify every list named, in order: a file is one list, a
/// directory every file in it by file name.
///
/// # Errors
///
/// A path does not read, a file is not a signed registry list, a list
/// does not verify, or `registry_keys` is not empty and a list is signed
/// by another key.
pub fn load_lists(paths: &[PathBuf], registry_keys: &[String]) -> Result<Vec<SignedRegistryList>> {
    let wanted: Vec<String> = registry_keys
        .iter()
        .map(|key| {
            let key = key.trim().to_ascii_lowercase();
            if key.len() == 64 && key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                Ok(key)
            } else {
                bail!("--registry-key {key:?} is not 64 hex characters")
            }
        })
        .collect::<Result<_>>()?;
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            let mut inside: Vec<PathBuf> = std::fs::read_dir(path)
                .with_context(|| format!("reading {}", path.display()))?
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<std::io::Result<_>>()
                .with_context(|| format!("reading {}", path.display()))?;
            inside.retain(|file| file.is_file());
            inside.sort();
            files.extend(inside);
        } else {
            files.push(path.clone());
        }
    }
    files.iter().map(|file| load_list(file, &wanted)).collect()
}

fn load_list(file: &Path, wanted: &[String]) -> Result<SignedRegistryList> {
    let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let list = SignedRegistryList::from_bytes(&bytes)
        .with_context(|| format!("{} is not a signed registry list", file.display()))?;
    list.verify()
        .with_context(|| format!("{} does not verify", file.display()))?;
    let key = hex_encode(&list.list.registry_key);
    if !wanted.is_empty() && !wanted.contains(&key) {
        bail!(
            "{} is signed by registry key {key}, which is not one of the --registry-key keys",
            file.display()
        );
    }
    Ok(list)
}

/// The view as lines: names next to their keys, every registry's
/// standing on every row, lookalikes and tag hints flagged, and each
/// list's policy, freshness or refusal stated.
#[must_use]
pub fn render(view: &RegistryView) -> String {
    let mut out = String::new();
    for row in &view.rows {
        let _ = writeln!(
            out,
            "{}  [{}]  world {}  seq {}, issued {}s ago",
            row.name,
            occupancy_word(row.occupancy),
            row.world_id_short,
            row.seq,
            row.age,
        );
        let _ = writeln!(out, "  world_id {}  (signs the announcement)", row.world_id);
        if !row.description.is_empty() {
            let _ = writeln!(out, "  {}", row.description);
        }
        if !row.tags.is_empty() {
            let _ = writeln!(out, "  tags (unsigned hints): {}", row.tags.join(", "));
        }
        if let Some(tag) = &row.tag_hint {
            let _ = writeln!(
                out,
                "  matched tag {tag:?}: an unsigned hint, not a claim about the world"
            );
        }
        for other in &row.lookalikes {
            let _ = writeln!(
                out,
                "  lookalike: world {other} has the same name; keys distinguish, names only suggest"
            );
        }
        for attribution in &row.attribution {
            let key = &attribution.registry_key;
            let _ = match &attribution.standing {
                StandingView::Listed {
                    seq,
                    included_at,
                    registry_seq,
                } => writeln!(
                    out,
                    "  listed by {key}: seq {seq}, included at {included_at}, registry seq {registry_seq}"
                ),
                StandingView::Delisted {
                    removed_at,
                    reason,
                    registry_seq,
                } => writeln!(
                    out,
                    "  delisted by {key} at {removed_at}, registry seq {registry_seq}: {reason:?}"
                ),
                StandingView::Silent => writeln!(out, "  silent in {key}: never seen there"),
            };
        }
    }
    if view.rows.is_empty() {
        let _ = writeln!(out, "No live, listed worlds match.");
    }
    let _ = writeln!(out);
    for list in &view.lists {
        let _ = writeln!(
            out,
            "registry {}: list seq {}, published at {} ({}s old)",
            list.registry_key, list.seq, list.published_at, list.copy_age
        );
        let _ = writeln!(out, "  policy: {}", list.policy);
    }
    for refused in &view.refused {
        let _ = writeln!(
            out,
            "refused registry {}: {}",
            refused.registry_key, refused.reason
        );
    }
    out
}

const fn occupancy_word(occupancy: Occupancy) -> &'static str {
    match occupancy {
        Occupancy::HasRoom => "has room",
        Occupancy::NearFull => "near full",
        Occupancy::Full => "full",
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use ed25519_dalek::SigningKey;

    use id_sync::announcement::{Announcement, SignedAnnouncement, Subject, Visibility};
    use id_sync::registry::Registry;

    use super::*;

    const NOW: u64 = 1_763_500_000;

    fn world(seed: u8, name: &str, tags: &[&str], occupancy: Occupancy) -> SignedAnnouncement {
        let key = SigningKey::from_bytes(&[seed; 32]);
        SignedAnnouncement::sign(
            &key,
            Announcement {
                world_id: key.verifying_key().to_bytes(),
                name: name.to_owned(),
                description: format!("{name} world"),
                subject: Subject::Endpoint {
                    node_id: [8; 32],
                    relay: None,
                },
                occupancy,
                tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
                visibility: Visibility::Listed,
                issued_at: NOW - 60,
                expires_at: NOW + 3_600,
                seq: 1,
                facts_hash: None,
            },
        )
        .unwrap()
    }

    fn key(seed: u8) -> [u8; 32] {
        SigningKey::from_bytes(&[seed; 32])
            .verifying_key()
            .to_bytes()
    }

    fn lists() -> Vec<SignedRegistryList> {
        let mut a = Registry::new(SigningKey::from_bytes(&[100; 32]), "calm worlds only").unwrap();
        a.include(
            world(1, "Harbor", &["sailing"], Occupancy::HasRoom),
            NOW - 30,
        )
        .unwrap();
        a.include(world(2, "HARBOR", &["fishing"], Occupancy::Full), NOW - 30)
            .unwrap();
        a.include(world(3, "Atlas", &["maps"], Occupancy::NearFull), NOW - 30)
            .unwrap();
        let mut b = Registry::new(SigningKey::from_bytes(&[101; 32]), "anything legal").unwrap();
        b.include(world(3, "Atlas", &["maps"], Occupancy::NearFull), NOW - 20)
            .unwrap();
        b.include(
            world(4, "Quarry", &["sailing"], Occupancy::HasRoom),
            NOW - 20,
        )
        .unwrap();
        b.include(
            world(1, "Harbor", &["sailing"], Occupancy::HasRoom),
            NOW - 20,
        )
        .unwrap();
        b.delist(key(1), "spam", NOW - 10).unwrap();
        vec![a.publish(NOW - 5).unwrap(), b.publish(NOW - 5).unwrap()]
    }

    /// Writes the lists into a fresh directory, named so the directory
    /// order is the list order.
    fn written(lists: &[SignedRegistryList]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (index, list) in lists.iter().enumerate() {
            std::fs::write(
                dir.path().join(format!("{index:02}.registry")),
                list.to_bytes().unwrap(),
            )
            .unwrap();
        }
        dir
    }

    fn args(dir: &Path, command: RegistryCommand) -> RegistryArgs {
        RegistryArgs {
            lists: vec![dir.to_path_buf()],
            registry_keys: Vec::new(),
            json: true,
            command,
        }
    }

    /// The shared test (#18468): for the same lists, the CLI's view is
    /// the shared registry view the endpoint serves, row for row and
    /// attribution for attribution, for browse, search and detail.
    #[test]
    fn the_cli_shows_the_shared_views_rows_and_attribution() {
        let lists = lists();
        let dir = written(&lists);
        let browse = registry_view_for(
            &args(dir.path(), RegistryCommand::Browse { occupancy: None }),
            NOW,
        )
        .unwrap();
        assert_eq!(
            browse,
            registry_view::query(&lists, &RegistryFilter::default(), NOW)
        );
        assert_eq!(browse.rows.len(), 4);

        let filter = RegistryFilter {
            q: "harbor".to_owned(),
            tag: Some("Sailing".to_owned()),
            occupancy: Some(Occupancy::HasRoom),
        };
        let search = registry_view_for(
            &args(
                dir.path(),
                RegistryCommand::Search {
                    q: filter.q.clone(),
                    tag: filter.tag.clone(),
                    occupancy: filter.occupancy,
                },
            ),
            NOW,
        )
        .unwrap();
        assert_eq!(search, registry_view::query(&lists, &filter, NOW));
        assert_eq!(search.rows.len(), 1);

        let world = hex_encode(&key(3));
        let detail = registry_view_for(
            &args(
                dir.path(),
                RegistryCommand::Detail {
                    world: world[..8].to_owned(),
                },
            ),
            NOW,
        )
        .unwrap();
        assert_eq!(detail, registry_view::detail(&lists, &world, NOW).unwrap());

        let json = serde_json::to_value(&browse).unwrap();
        assert_eq!(
            json,
            serde_json::to_value(registry_view::query(
                &lists,
                &RegistryFilter::default(),
                NOW
            ))
            .unwrap()
        );
    }

    #[test]
    fn lines_keep_every_display_rule() {
        let view = registry_view::query(
            &lists(),
            &RegistryFilter {
                tag: Some("sailing".to_owned()),
                ..RegistryFilter::default()
            },
            NOW,
        );
        let text = render(&view);
        let harbor = hex_encode(&key(1));
        assert!(text.contains(&format!("world {}", &harbor[..12])));
        assert!(text.contains(&format!("world_id {harbor}")));
        assert!(text.contains(&format!("lookalike: world {}", hex_encode(&key(2)))));
        assert!(text.contains("matched tag \"sailing\": an unsigned hint"));
        assert!(text.contains(&format!("delisted by {}", hex_encode(&key(101)))));
        assert!(text.contains("\"spam\""));
        assert!(text.contains(&format!("silent in {}", hex_encode(&key(100)))));
        assert!(text.contains("policy: calm worlds only"));
        assert!(text.contains("policy: anything legal"));
        let names: Vec<&str> = text
            .lines()
            .filter(|line| !line.starts_with(' ') && line.contains("  world "))
            .map(|line| line.split("  ").next().unwrap())
            .collect();
        assert_eq!(names, ["Harbor", "Quarry"]);
    }

    #[test]
    fn registry_keys_restrict_which_lists_are_served() {
        let lists = lists();
        let dir = written(&lists);
        let only_a = vec![hex_encode(&key(100)).to_uppercase()];
        let error = load_lists(&[dir.path().to_path_buf()], &only_a).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("not one of the --registry-key keys")
        );
        let a_file = dir.path().join("00.registry");
        let loaded = load_lists(&[a_file], &only_a).unwrap();
        assert_eq!(loaded, lists[..1]);
        assert!(load_lists(&[dir.path().to_path_buf()], &["nothex".to_owned()]).is_err());
    }

    #[test]
    fn a_file_that_is_not_a_verified_list_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("junk.registry");
        std::fs::write(&file, b"not a list").unwrap();
        let error = load_lists(&[file], &[]).unwrap_err();
        assert!(format!("{error:#}").contains("is not a signed registry list"));
    }

    #[test]
    fn detail_names_a_missing_world() {
        let dir = written(&lists());
        let error = registry_view_for(
            &args(
                dir.path(),
                RegistryCommand::Detail {
                    world: hex_encode(&key(9)),
                },
            ),
            NOW,
        )
        .unwrap_err();
        assert!(error.to_string().contains("no live, listed world"));
    }
}
