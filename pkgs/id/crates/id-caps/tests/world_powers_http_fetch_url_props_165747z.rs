//! Property-based tests for `world_powers` and `http_fetch_url` (Run 165747z).

use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const VALID_POWER_MASK: u16 = (1 << 9) - 1;
const VALID_SCOPE_MASK: u8 = 0b0111_1111;

fn arb_world_powers() -> impl Strategy<Value = WorldPowers> {
    (0_u16..=VALID_POWER_MASK)
        .prop_filter_map("valid world power bits", WorldPowers::from_bits)
}

fn arb_world_scopes() -> impl Strategy<Value = WorldScopes> {
    (0_u8..=VALID_SCOPE_MASK)
        .prop_filter_map("valid world scope bits", WorldScopes::from_bits)
}

proptest! {
    #[test]
    fn world_powers_from_bits_names_and_display_roundtrip(raw in any::<u16>()) {
        let recognized = WorldPowers::all_recognized().bits();
        if raw & !recognized == 0 {
            let Some(powers) = WorldPowers::from_bits(raw) else {
                return Err(TestCaseError::fail("recognized bits must construct WorldPowers"));
            };
            prop_assert_eq!(powers.bits(), raw);
            prop_assert_eq!(powers.count(), raw.count_ones());
            prop_assert_eq!(powers.is_empty(), raw == 0);
            let names: Vec<&str> = powers.names().collect();
            prop_assert_eq!(names.len(), powers.count() as usize);
            prop_assert_eq!(WorldPowers::from_names(names.iter().copied()), Some(powers));

            let rendered = powers.to_string();
            if powers.is_empty() {
                prop_assert!(rendered.is_empty());
            } else {
                let reparsed = WorldPowers::from_names(rendered.split(','));
                prop_assert_eq!(reparsed, Some(powers));
            }
        } else {
            prop_assert_eq!(WorldPowers::from_bits(raw), None);
        }
    }

    #[test]
    fn world_powers_lattice_and_scope_implication_laws(
        a in arb_world_powers(),
        b in arb_world_powers(),
        scopes in arb_world_scopes(),
    ) {
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert_eq!(a.difference(b).intersect(b), WorldPowers::EMPTY);
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);

        let implied = WorldPowers::implied_by(scopes);
        prop_assert_eq!(implied.contains(WorldPowers::INSTALL), scopes.is_builder());
        prop_assert_eq!(implied.contains(WorldPowers::REVOKE), scopes.is_moderator());
        prop_assert_eq!(implied.contains(WorldPowers::BOOT), scopes.is_moderator());
        prop_assert_eq!(implied.contains(WorldPowers::MUTE), scopes.is_moderator());

        let effective = WorldPowers::effective(scopes, a);
        prop_assert!(effective.contains(implied));
        prop_assert!(effective.contains(a));
        prop_assert_eq!(effective, implied.union(a));
    }

    #[test]
    fn world_powers_tag_gate_and_unknown_name_fail_closed(
        tag in "[a-z0-9_-]{1,16}",
    ) {
        if tag == MUTED_TAG {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::MUTE);
        } else {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::TAG);
        }
        let bogus = format!("unknown_power_{tag}");
        prop_assert_eq!(WorldPowers::from_name(&bogus), None);
        prop_assert_eq!(WorldPowers::from_names(["install", bogus.as_str()]), None);
    }

    #[test]
    fn http_fetch_host_normalization_is_idempotent_and_case_insensitive(
        label1 in "[a-zA-Z][a-zA-Z0-9-]{0,8}[a-zA-Z0-9]",
        label2 in "[a-zA-Z]{2,6}",
        trailing_dot in any::<bool>(),
    ) {
        let host = if trailing_dot {
            format!("{label1}.{label2}.")
        } else {
            format!("{label1}.{label2}")
        };
        let norm1 = normalize_http_fetch_host(&host);
        let norm2 = normalize_http_fetch_host(&norm1);
        prop_assert_eq!(&norm1, &norm2);
        prop_assert_eq!(&norm1, &norm1.to_ascii_lowercase());
        prop_assert!(!norm1.ends_with('.'));
    }

    #[test]
    fn http_fetch_entry_validation_and_port_admission_invariants(
        label1 in "[a-z][a-z0-9]{1,8}",
        label2 in "[a-z]{2,6}",
        custom_port in 1024_u16..=65000_u16,
        use_https in any::<bool>(),
    ) {
        let bare_entry = format!("{label1}.{label2}");
        let canon = validate_http_fetch_entry(&bare_entry)
            .map_err(|err| TestCaseError::fail(format!("valid bare entry failed: {err}")))?;
        prop_assert_eq!(&canon, &bare_entry);

        let scheme = if use_https { "https" } else { "http" };
        let default_url = format!("{scheme}://{bare_entry}/data");
        let custom_url = format!("{scheme}://{bare_entry}:{custom_port}/data");
        let subdomain_url = format!("{scheme}://sub.{bare_entry}/data");

        let validated_host = validate_http_fetch_url(&default_url)
            .map_err(|err| TestCaseError::fail(format!("valid url failed: {err}")))?;
        prop_assert_eq!(&validated_host, &bare_entry);

        // Bare entry admits default port only, never custom port or subdomain.
        prop_assert!(http_fetch_entry_admits(&bare_entry, &default_url));
        prop_assert!(!http_fetch_entry_admits(&bare_entry, &custom_url));
        prop_assert!(!http_fetch_entry_admits(&bare_entry, &subdomain_url));

        // Explicit port entry admits that exact port and matches HttpFetchSource helper.
        let port_entry = format!("{bare_entry}:{custom_port}");
        let canon_port = validate_http_fetch_entry(&port_entry)
            .map_err(|err| TestCaseError::fail(format!("valid port entry failed: {err}")))?;
        prop_assert_eq!(&canon_port, &port_entry);
        prop_assert!(http_fetch_entry_admits(&port_entry, &custom_url));
        prop_assert!(!http_fetch_entry_admits(&port_entry, &default_url));

        let source = HttpFetchSource {
            entry: port_entry.clone(),
            capture_lifetime_ms: Some(60_000),
        };
        prop_assert_eq!(
            http_fetch_source_admits(&source, &custom_url),
            http_fetch_entry_admits(&port_entry, &custom_url)
        );
    }

    #[test]
    fn http_fetch_url_rejects_credentials_and_non_http_schemes(
        user in "[a-z]{1,6}",
        host in "[a-z]{2,8}",
    ) {
        let with_creds = format!("https://{user}:secret@{host}.example/path");
        prop_assert!(validate_http_fetch_url(&with_creds).is_err());
        prop_assert!(!http_fetch_entry_admits(&format!("{host}.example"), &with_creds));

        let ftp_url = format!("ftp://{host}.example/path");
        prop_assert!(validate_http_fetch_url(&ftp_url).is_err());
        prop_assert!(!http_fetch_entry_admits(&format!("{host}.example"), &ftp_url));

        let wildcard_entry = format!("*.{host}.example");
        prop_assert!(validate_http_fetch_entry(&wildcard_entry).is_err());
    }
}
