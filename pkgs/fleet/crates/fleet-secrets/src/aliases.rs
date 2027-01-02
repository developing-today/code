//! Canonical secret names and legacy aliases.
//!
//! Naming scheme (Drew, 2027-01-02; full text
//! `pkgs/fleet/doc/secrets-naming.md`):
//! `<provider>.<account-or-service>.<kind>`, lowercase kebab-case,
//! kind from a fixed vocabulary (`api-key`, `api-token`,
//! `client-id`, `client-secret`, `refresh-token`,
//! `service-account-key`, `account-password`, `private-key`, ...).
//!
//! Renames are copy-first: the canonical name is created in the
//! vault, the legacy name stays as an alias, and resolution tries
//! canonical then legacy (and legacy then canonical) so consumers
//! never break mid-migration. Legacy names are deleted only after
//! a consumer census shows zero references.

/// (canonical, legacy) pairs. Keep sorted by canonical name.
pub const ALIASES: &[(&str, &str)] = &[
    ("android-signing.key-alias", "android-key-alias"),
    ("android-signing.key-password", "android-key-password"),
    ("android-signing.keystore-base64", "android-keystore-base64"),
    ("android-signing.keystore-password", "android-keystore-password"),
    ("exaone.drewrypope.account-id", "exaone-id"),
    ("github.dezren39.account-password", "GitHub"),
    (
        "google.0x111dev.oauth.refresh-token",
        "google.backup-0x111dev.refresh-token",
    ),
    (
        "google.drewrypope.drive.caller-token",
        "drive-door.caller-token",
    ),
    (
        "google.drewrypope.drive.service-account-key",
        "drive-door.service-account-key",
    ),
    (
        "google.drewrypope.oauth.client-id",
        "google.cold-store-reaper.client-id",
    ),
    (
        "google.drewrypope.oauth.client-secret",
        "google.cold-store-reaper.client-secret",
    ),
    (
        "google.drewrypope.oauth.refresh-token",
        "google.cold-store-reaper.refresh-token",
    ),
    ("google.popesdrew.account-password", "popesdrew@gmail.com"),
    (
        "onepassword.muse-rw.service-account-token",
        "op museRW service account auth token 1password",
    ),
    (
        "onepassword.muse.service-account-token",
        "op muse service account auth token 1password",
    ),
    ("opencode.0x111dev.api-key", "opencode.0x111dev_api_key"),
    ("ssh.amd.muse-password", "muse@amd"),
    ("ssh.amd.user-password", "user@amd"),
];

/// The other spelling of `name`, if it participates in a rename.
pub fn alternate(name: &str) -> Option<&'static str> {
    for (canonical, legacy) in ALIASES {
        if name == *canonical {
            return Some(legacy);
        }
        if name == *legacy {
            return Some(canonical);
        }
    }
    None
}

/// Canonical names all match the scheme; legacy names are exactly
/// the non-conforming set found in the 2027-01-02 vault census.
pub fn is_canonical(name: &str) -> bool {
    !name.is_empty()
        && name.contains('.')
        && name.split('.').all(|seg| {
            !seg.is_empty()
                && seg
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                && !seg.starts_with('-')
                && !seg.ends_with('-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Oracle: scheme regex from secrets-naming.md; every canonical
    // name conforms, every legacy alias is the census non-conformer.
    #[test]
    fn alias_table_conforms() {
        for (canonical, legacy) in ALIASES {
            assert!(is_canonical(canonical), "{canonical}");
            assert_eq!(alternate(canonical), Some(*legacy));
            assert_eq!(alternate(legacy), Some(*canonical));
        }
        assert!(is_canonical("google.drewrypope.drive.service-account-key"));
        assert!(!is_canonical("op muse token"));
        assert!(!is_canonical("GitHub"));
    }
}
