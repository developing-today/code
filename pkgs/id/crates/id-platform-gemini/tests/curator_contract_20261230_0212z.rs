//! Contract tests for `id_platform_gemini::curator` declaration parsing,
//! Gemtext outline extraction, and quota-bounded `file_capture` provenance
//! (Refs #18845).

use id_caps::creation_cap::{CreationCap, CreationDenial, CreationLedger, CreationRights};
use id_platform_gemini::curator::{
    CURATOR_HOLDER, CurationError, CuratorDeclaration, DeclarationError, LINK_KIND,
    MAX_CAPTURE_BYTES, MAX_TITLE_CHARS, PAGE_KIND, file_capture, outline,
};

const NOW: u64 = 1_700_000_000;

#[test]
fn curator_declaration_parses_valid_table_and_rejects_invalid_tables() {
    let none_decl = CuratorDeclaration::from_app_toml("name = \"plain-viewer\"\n");
    assert_eq!(none_decl, Ok(None));

    let valid_toml = format!(
        "[curator]\nnamespace = \"capsules\"\nkinds = [\"{PAGE_KIND}\", \"{LINK_KIND}\"]\nquota = 12\n"
    );
    let parsed = CuratorDeclaration::from_app_toml(&valid_toml);
    assert!(parsed.is_ok());
    if let Ok(Some(decl)) = parsed {
        assert_eq!(decl.namespace.as_str(), "capsules");
        assert_eq!(decl.kinds.len(), 2);
        assert_eq!(
            decl.rights,
            CreationRights::OBJECTS.union(CreationRights::LINKS)
        );
        assert_eq!(decl.quota, 12);

        let grant = decl.grant(NOW + 3600, 7);
        assert_eq!(grant.holder, CURATOR_HOLDER);
        let cap_res = CreationCap::issue(grant);
        assert!(cap_res.is_ok());
        if let Ok(cap) = cap_res {
            assert!(decl.admits(&cap));
        }

        // Wider quota is not admitted.
        let mut wider = decl.grant(NOW + 3600, 8);
        wider.quota = 13;
        if let Ok(wider_cap) = CreationCap::issue(wider) {
            assert!(!decl.admits(&wider_cap));
        }

        // Different holder is not admitted.
        let mut foreign = decl.grant(NOW + 3600, 9);
        foreign.holder = String::from("other-app");
        if let Ok(foreign_cap) = CreationCap::issue(foreign) {
            assert!(!decl.admits(&foreign_cap));
        }
    }

    assert_eq!(
        CuratorDeclaration::from_app_toml(
            "[curator]\nnamespace = \"capsules\"\nkinds = []\nquota = 5\n"
        ),
        Err(DeclarationError::NoKinds)
    );
    assert_eq!(
        CuratorDeclaration::from_app_toml(
            "[curator]\nnamespace = \"capsules\"\nkinds = [\"unknown-kind\"]\nquota = 5\n"
        ),
        Err(DeclarationError::UnknownKind(String::from("unknown-kind")))
    );
    assert_eq!(
        CuratorDeclaration::from_app_toml(&format!(
            "[curator]\nnamespace = \"capsules\"\nkinds = [\"{PAGE_KIND}\"]\nquota = 0\n"
        )),
        Err(DeclarationError::ZeroQuota)
    );
    assert!(matches!(
        CuratorDeclaration::from_app_toml(
            "[curator]\nnamespace = \"capsules\"\nkinds = [\"gemini-page\"]\nquota = 1\nextra = true\n"
        ),
        Err(DeclarationError::Toml(_))
    ));
}

#[test]
fn outline_respects_preformatted_blocks_heading_level_and_title_truncation() {
    let long_title = "T".repeat(MAX_TITLE_CHARS + 32);
    let doc = format!(
        "## Subheading ignored as title\n\
         ```\n\
         # Heading inside preformatted block\n\
         => /ignored.gmi Inside Pre\n\
         ```\n\
         # {long_title}\n\
         # Second H1 ignored\n\
         =>   /first.gmi   First Link\x07\n\
         => /unlabeled.gmi\n\
         =>   \n"
    );
    let parsed = outline(&doc);
    assert!(!parsed.is_empty());
    assert_eq!(parsed.title.as_deref().map(str::len), Some(MAX_TITLE_CHARS));
    assert_eq!(parsed.link_count(), 2);
    assert_eq!(parsed.links[0].target, "/first.gmi");
    assert_eq!(parsed.links[0].label.as_deref(), Some("First Link"));
    assert_eq!(parsed.links[1].target, "/unlabeled.gmi");
    assert_eq!(parsed.links[1].label, None);
}

#[test]
fn file_capture_rejects_bad_urls_oversized_and_non_utf8_without_spending_quota() {
    let toml_src = format!(
        "[curator]\nnamespace = \"capsules\"\nkinds = [\"{PAGE_KIND}\", \"{LINK_KIND}\"]\nquota = 3\n"
    );
    let Ok(Some(decl)) = CuratorDeclaration::from_app_toml(&toml_src) else {
        return;
    };
    let Ok(cap) = CreationCap::issue(decl.grant(NOW + 3600, 1)) else {
        return;
    };
    let mut ledger = CreationLedger::new();

    for bad_url in [
        "https://example.org/",
        "gemini://",
        "gemini:///missing-host",
        "gemini://example.org/with space",
    ] {
        assert!(matches!(
            file_capture(&mut ledger, &cap, bad_url, b"# Hi\n", NOW),
            Err(CurationError::NotGemini(_))
        ));
    }

    let oversized = vec![b'a'; MAX_CAPTURE_BYTES + 1];
    assert_eq!(
        file_capture(
            &mut ledger,
            &cap,
            "gemini://example.org/big",
            &oversized,
            NOW
        ),
        Err(CurationError::TooLarge {
            bytes: MAX_CAPTURE_BYTES + 1
        })
    );

    assert_eq!(
        file_capture(
            &mut ledger,
            &cap,
            "gemini://example.org/bin",
            &[0xFF, 0xFE],
            NOW
        ),
        Err(CurationError::NotUtf8)
    );
    assert!(ledger.exhaustion_events().is_empty());
}

#[test]
fn file_capture_records_provenance_and_stops_visibly_on_quota_exhaustion() {
    let toml_src = format!(
        "[curator]\nnamespace = \"capsules\"\nkinds = [\"{PAGE_KIND}\", \"{LINK_KIND}\"]\nquota = 2\n"
    );
    let Ok(Some(decl)) = CuratorDeclaration::from_app_toml(&toml_src) else {
        return;
    };
    let Ok(cap) = CreationCap::issue(decl.grant(NOW + 3600, 42)) else {
        return;
    };
    let mut ledger = CreationLedger::new();

    let body = b"# Capsule Index\n=> /a.gmi Alpha\n=> /b.gmi Beta\n=> /c.gmi Gamma\n";
    let res = file_capture(
        &mut ledger,
        &cap,
        "gemini://capsule.example/index.gmi",
        body,
        NOW,
    );
    assert!(res.is_ok());
    if let Ok(filing) = res {
        // Quota 2 allows 1 page + 1 link; remaining 2 links are unfiled with QuotaExhausted.
        assert_eq!(filing.page.title.as_deref(), Some("Capsule Index"));
        assert_eq!(filing.page.citation, filing.page.provenance.digest());
        assert_eq!(filing.filed_link_count(), 1);
        assert_eq!(filing.unfiled_links, 2);
        assert_eq!(filing.total_links_seen(), 3);
        assert!(!filing.is_complete());
        assert_eq!(filing.links[0].from, filing.page.citation);
        assert_eq!(filing.links[0].target, "/a.gmi");
        assert!(matches!(
            filing.stopped,
            Some(CreationDenial::QuotaExhausted(_))
        ));
        assert!(filing.quota_exhausted().is_some());
        assert_eq!(ledger.exhaustion_events().len(), 1);
    }
}
