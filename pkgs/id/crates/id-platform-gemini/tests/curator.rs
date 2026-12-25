//! Oracle for #18845 slice 2 (IDEA-0489): the gemini-viewer curator files
//! a fetched page as one object and its links as links, every creation
//! under a declared creation grant, with provenance naming the fetch and
//! its capture, and a spent quota as a visible event.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

use id_caps::creation_cap::{
    Attenuation, CreationAct, CreationCap, CreationDenial, CreationLedger, CreationRights,
    Namespace, ObjectKind, SourceEvent,
};
use id_platform_gemini::curator::{
    CURATOR_HOLDER, CurationError, CuratorDeclaration, DeclarationError, LINK_KIND,
    MAX_CAPTURE_BYTES, MAX_LINKS_PER_PAGE, PAGE_KIND, file_capture, outline,
};
use sha2::{Digest, Sha256};

const NOW: u64 = 1_000;
const EXPIRES: u64 = 2_000;
const URL: &str = "gemini://example.org/notes/";

const PAGE: &str = "\
# Field notes
Some text.
=> gemini://example.org/a.gmi First note
=>/b.gmi
```
=> gemini://example.org/not-a-link.gmi inside a preformatted block
# Not a title
```
## A subheading
=>  https://example.com/  An outside page
";

fn declaration(quota: u64) -> CuratorDeclaration {
    let source = format!(
        "[app]\nid = \"gemini-viewer\"\n\n[curator]\nnamespace = \"gemini/captures\"\nkinds = [\"{PAGE_KIND}\", \"{LINK_KIND}\"]\nquota = {quota}\n"
    );
    CuratorDeclaration::from_app_toml(&source).unwrap().unwrap()
}

fn cap(quota: u64) -> CreationCap {
    CreationCap::issue(declaration(quota).grant(EXPIRES, 1)).unwrap()
}

#[test]
fn the_checked_in_gemini_viewer_declares_the_curator_grant() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/gemini-viewer/app.toml");
    let source = std::fs::read_to_string(path).unwrap();
    let declared = CuratorDeclaration::from_app_toml(&source).unwrap().unwrap();
    assert_eq!(
        declared.namespace,
        Namespace::new("gemini/captures").unwrap()
    );
    let kinds: BTreeSet<_> = [PAGE_KIND, LINK_KIND]
        .iter()
        .map(|kind| ObjectKind::new(kind).unwrap())
        .collect();
    assert_eq!(declared.kinds, kinds);
    assert_eq!(declared.rights, CreationRights::ALL);
    assert!(declared.quota > 0);
    let issued = CreationCap::issue(declared.grant(EXPIRES, 9)).unwrap();
    assert_eq!(issued.holder, CURATOR_HOLDER);
    assert!(declared.admits(&issued));
}

#[test]
fn an_app_without_a_curator_table_declares_nothing() {
    let source = "[app]\nid = \"gopher-viewer\"\n";
    assert_eq!(CuratorDeclaration::from_app_toml(source), Ok(None));
}

#[test]
fn a_bad_declaration_is_refused() {
    let table = |body: &str| format!("[curator]\n{body}\n");
    assert!(matches!(
        CuratorDeclaration::from_app_toml(&table(
            "namespace = \"n\"\nkinds = [\"gemini-page\"]\nquota = 1\nmandate = \"all\""
        )),
        Err(DeclarationError::Toml(_))
    ));
    assert_eq!(
        CuratorDeclaration::from_app_toml(&table("namespace = \"n\"\nkinds = []\nquota = 1")),
        Err(DeclarationError::NoKinds)
    );
    assert_eq!(
        CuratorDeclaration::from_app_toml(&table(
            "namespace = \"n\"\nkinds = [\"irc-message\"]\nquota = 1"
        )),
        Err(DeclarationError::UnknownKind("irc-message".to_owned()))
    );
    assert_eq!(
        CuratorDeclaration::from_app_toml(&table(
            "namespace = \"n\"\nkinds = [\"gemini-page\"]\nquota = 0"
        )),
        Err(DeclarationError::ZeroQuota)
    );
    assert!(matches!(
        CuratorDeclaration::from_app_toml(&table(
            "namespace = \"a//b\"\nkinds = [\"gemini-page\"]\nquota = 1"
        )),
        Err(DeclarationError::Name(_))
    ));
}

#[test]
fn a_page_only_declaration_grants_objects_only() {
    let source = "[curator]\nnamespace = \"n\"\nkinds = [\"gemini-page\"]\nquota = 3\n";
    let declared = CuratorDeclaration::from_app_toml(source).unwrap().unwrap();
    assert_eq!(declared.rights, CreationRights::OBJECTS);
}

#[test]
fn admits_refuses_a_cap_wider_than_the_declaration() {
    let declared = declaration(10);
    assert!(declared.admits(&cap(10)));
    assert!(
        declared.admits(
            &cap(10)
                .attenuate(&Attenuation {
                    quota: Some(4),
                    ..Attenuation::default()
                })
                .unwrap()
        )
    );
    assert!(!declared.admits(&cap(11)));

    let mut other_holder = declared.grant(EXPIRES, 1);
    other_holder.holder = "irc".to_owned();
    assert!(!declared.admits(&CreationCap::issue(other_holder).unwrap()));

    let mut other_namespace = declared.grant(EXPIRES, 1);
    other_namespace.namespace = Namespace::new("elsewhere").unwrap();
    assert!(!declared.admits(&CreationCap::issue(other_namespace).unwrap()));

    let mut extra_kind = declared.grant(EXPIRES, 1);
    extra_kind
        .kinds
        .insert(ObjectKind::new("gemini-reply").unwrap());
    assert!(!declared.admits(&CreationCap::issue(extra_kind).unwrap()));
}

#[test]
fn outline_reads_the_title_and_links_outside_preformatted_blocks() {
    let read = outline(PAGE);
    assert_eq!(read.title.as_deref(), Some("Field notes"));
    let links: Vec<_> = read
        .links
        .iter()
        .map(|link| (link.target.as_str(), link.label.as_deref()))
        .collect();
    assert_eq!(
        links,
        [
            ("gemini://example.org/a.gmi", Some("First note")),
            ("/b.gmi", None),
            ("https://example.com/", Some("An outside page")),
        ]
    );
}

#[test]
fn outline_takes_the_first_level_one_heading_and_drops_control_characters() {
    let read = outline("## sub\n#  Title\x1b[31m here \n# Second\n=> \x07gemini://x/ label\x1b\n");
    assert_eq!(read.title.as_deref(), Some("Title[31m here"));
    assert_eq!(read.links[0].target, "gemini://x/");
    assert_eq!(read.links[0].label.as_deref(), Some("label"));
    assert_eq!(outline("=>\n=>   \n").links, []);
}

#[test]
fn a_capture_files_the_page_and_its_links_with_fetch_provenance() {
    let mut ledger = CreationLedger::new();
    let cap = cap(10);
    let filing = file_capture(&mut ledger, &cap, URL, PAGE.as_bytes(), NOW).unwrap();

    let capture: [u8; 32] = Sha256::digest(PAGE.as_bytes()).into();
    let source = SourceEvent::Fetch {
        url: URL.to_owned(),
        capture,
    };
    assert_eq!(filing.page.url, URL);
    assert_eq!(filing.page.title.as_deref(), Some("Field notes"));
    assert_eq!(filing.page.capture, capture);
    assert_eq!(filing.page.provenance.source, source);
    assert_eq!(filing.page.provenance.act, CreationAct::Object);
    assert_eq!(filing.page.provenance.kind.as_str(), PAGE_KIND);
    assert_eq!(filing.page.provenance.holder, CURATOR_HOLDER);
    assert_eq!(filing.page.provenance.namespace, cap.namespace);
    assert_eq!(filing.page.provenance.sequence, 1);
    assert_eq!(filing.page.citation, filing.page.provenance.digest());

    assert_eq!(filing.links.len(), 3);
    for (index, link) in filing.links.iter().enumerate() {
        assert_eq!(link.from, filing.page.citation);
        assert_eq!(link.provenance.source, source);
        assert_eq!(link.provenance.act, CreationAct::Link);
        assert_eq!(link.provenance.kind.as_str(), LINK_KIND);
        assert_eq!(link.provenance.sequence, u64::try_from(index).unwrap() + 2);
        assert_eq!(link.citation, link.provenance.digest());
    }
    assert_eq!(filing.links[0].target, "gemini://example.org/a.gmi");
    assert_eq!(filing.links[1].label, None);
    assert_eq!(filing.unfiled_links, 0);
    assert_eq!(filing.stopped, None);
    assert_eq!(ledger.used(&cap.grant), 4);
    assert_eq!(ledger.exhaustion_events(), []);

    // Every citation is distinct, so each filed object is citable alone.
    let citations: BTreeSet<_> = std::iter::once(filing.page.citation)
        .chain(filing.links.iter().map(|link| link.citation))
        .collect();
    assert_eq!(citations.len(), 4);
}

#[test]
fn a_spent_quota_stops_filing_and_is_a_visible_event() {
    let mut ledger = CreationLedger::new();
    let cap = cap(2);
    let filing = file_capture(&mut ledger, &cap, URL, PAGE.as_bytes(), NOW).unwrap();
    assert_eq!(filing.links.len(), 1);
    assert_eq!(filing.unfiled_links, 2);
    let event = filing.quota_exhausted().unwrap();
    assert_eq!(event.grant, cap.grant);
    assert_eq!(event.quota, 2);
    assert_eq!(event.used, 2);
    assert_eq!(ledger.exhaustion_events(), std::slice::from_ref(event));

    // The next capture files nothing and draws nothing.
    let error = file_capture(&mut ledger, &cap, URL, PAGE.as_bytes(), NOW + 1).unwrap_err();
    assert!(matches!(
        error,
        CurationError::Denied(CreationDenial::QuotaExhausted(_))
    ));
    assert_eq!(ledger.used(&cap.grant), 2);
    assert_eq!(ledger.exhaustion_events().len(), 1);
}

#[test]
fn an_attenuated_copy_draws_on_the_same_grant() {
    let mut ledger = CreationLedger::new();
    let cap = cap(5);
    let narrow = cap
        .attenuate(&Attenuation {
            quota: Some(3),
            ..Attenuation::default()
        })
        .unwrap();
    let first = file_capture(&mut ledger, &narrow, URL, PAGE.as_bytes(), NOW).unwrap();
    assert_eq!(first.links.len(), 2);
    assert!(first.quota_exhausted().is_some());
    let second = file_capture(&mut ledger, &cap, URL, b"# Two\n=> /x\n=> /y\n", NOW).unwrap();
    assert_eq!(second.links.len(), 1);
    assert_eq!(ledger.used(&cap.grant), 5);
}

#[test]
fn a_page_only_cap_files_the_page_and_refuses_its_links() {
    let mut ledger = CreationLedger::new();
    let objects_only = cap(10)
        .attenuate(&Attenuation {
            kinds: Some(std::iter::once(ObjectKind::new(PAGE_KIND).unwrap()).collect()),
            rights: Some(CreationRights::OBJECTS),
            ..Attenuation::default()
        })
        .unwrap();
    let filing = file_capture(&mut ledger, &objects_only, URL, PAGE.as_bytes(), NOW).unwrap();
    assert_eq!(filing.links, []);
    assert_eq!(filing.unfiled_links, 3);
    assert!(matches!(
        filing.stopped,
        Some(CreationDenial::KindNotGranted(_))
    ));
    assert_eq!(filing.quota_exhausted(), None);
    assert_eq!(ledger.used(&objects_only.grant), 1);
}

#[test]
fn an_expired_cap_files_nothing() {
    let mut ledger = CreationLedger::new();
    let cap = cap(10);
    let error = file_capture(&mut ledger, &cap, URL, PAGE.as_bytes(), EXPIRES).unwrap_err();
    assert!(matches!(
        error,
        CurationError::Denied(CreationDenial::Expired { .. })
    ));
    assert_eq!(ledger.used(&cap.grant), 0);
}

#[test]
fn bad_captures_are_refused_before_any_creation() {
    let mut ledger = CreationLedger::new();
    let cap = cap(10);
    assert!(matches!(
        file_capture(&mut ledger, &cap, "https://example.org/", b"# x", NOW),
        Err(CurationError::NotGemini(_))
    ));
    assert!(matches!(
        file_capture(&mut ledger, &cap, "gemini://", b"# x", NOW),
        Err(CurationError::NotGemini(_))
    ));
    assert_eq!(
        file_capture(&mut ledger, &cap, URL, &[0xff, 0xfe], NOW),
        Err(CurationError::NotUtf8)
    );
    let large = vec![b'a'; MAX_CAPTURE_BYTES + 1];
    assert_eq!(
        file_capture(&mut ledger, &cap, URL, &large, NOW),
        Err(CurationError::TooLarge {
            bytes: MAX_CAPTURE_BYTES + 1
        })
    );
    for bad_url in [
        "gemini://   ",
        "gemini:///no-host",
        "gemini://?query",
        "gemini://#frag",
        "gemini://example.org/with space",
    ] {
        assert!(
            matches!(
                file_capture(&mut ledger, &cap, bad_url, b"# x", NOW),
                Err(CurationError::NotGemini(_))
            ),
            "expected NotGemini for {bad_url:?}"
        );
    }
    assert_eq!(ledger.used(&cap.grant), 0);
    assert!(file_capture(&mut ledger, &cap, "GEMINI://example.org/", b"# x", NOW).is_ok());
    assert_eq!(ledger.used(&cap.grant), 1);
}

#[test]
fn links_past_the_page_limit_are_counted_unfiled() {
    let mut ledger = CreationLedger::new();
    let cap = cap(1_000);
    let mut body = String::new();
    for index in 0..MAX_LINKS_PER_PAGE + 4 {
        writeln!(body, "=> /n{index}").unwrap();
    }
    let filing = file_capture(&mut ledger, &cap, URL, body.as_bytes(), NOW).unwrap();
    assert_eq!(filing.links.len(), MAX_LINKS_PER_PAGE);
    assert_eq!(filing.unfiled_links, 4);
    assert_eq!(filing.stopped, None);
}
