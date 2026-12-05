//! HOME resolution shared by the queue client and broker processes.

pub(crate) const HOME_REQUIRED: &str = "HOME is unset or empty";

pub(crate) fn resolve(value: Option<&str>) -> Result<&str, &'static str> {
    value.filter(|home| !home.is_empty()).ok_or(HOME_REQUIRED)
}

/// The home for this process: the `HOME` env value when it is
/// set and non-empty, otherwise the account's real home from
/// the passwd database — the same fallback fleet-config adopted
/// in #5737. Broker processes are spawned by supervisors and
/// init scripts whose env may carry no `HOME` at all; dying on
/// that (#17223: the secrets broker exited at startup with
/// `HOME is unset or empty` when spawned HOME-less, which took
/// the pooled secrets path down with it) is worse than resolving
/// the home the account actually has. `HOME_REQUIRED` remains
/// only when neither source yields a home.
pub(crate) fn from_env() -> Result<String, &'static str> {
    let value = std::env::var("HOME").ok();
    match resolve(value.as_deref()) {
        Ok(home) => Ok(home.to_owned()),
        Err(error) => passwd_home().ok_or(error),
    }
}

/// The process's real uid (the first `Uid:` field of
/// `/proc/self/status`). Linux-only by construction; elsewhere
/// there is no uid to look up and the passwd fallback is absent.
fn process_uid() -> Option<u32> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        let rest = line.strip_prefix("Uid:")?;
        rest.split_whitespace().next()?.parse().ok()
    })
}

/// The home directory recorded in passwd-database text for
/// `uid`, when that home is absolute. Pure over the database
/// text so the parsing is pinnable in tests.
fn passwd_home_for_uid(passwd: &str, uid: u32) -> Option<String> {
    passwd.lines().find_map(|line| {
        let mut fields = line.split(':');
        let _name = fields.next()?;
        let _passwd = fields.next()?;
        let entry_uid: u32 = fields.next()?.parse().ok()?;
        if entry_uid != uid {
            return None;
        }
        let _gid = fields.next()?;
        let _gecos = fields.next()?;
        let home = fields.next()?;
        std::path::Path::new(home)
            .is_absolute()
            .then(|| home.to_owned())
    })
}

/// This process account's real home directory from the passwd
/// database (`/etc/passwd`, matched by the process uid).
fn passwd_home() -> Option<String> {
    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    passwd_home_for_uid(&passwd, process_uid()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_and_empty_home_fail_with_the_same_named_error() {
        assert_eq!(resolve(None), Err(HOME_REQUIRED));
        assert_eq!(resolve(Some("")), Err(HOME_REQUIRED));
    }

    #[test]
    fn set_home_is_preserved_exactly() {
        assert_eq!(resolve(Some("/home/test")), Ok("/home/test"));
        assert_eq!(resolve(Some(" /home/test ")), Ok(" /home/test "));
    }

    #[test]
    fn passwd_fallback_finds_the_uids_absolute_home() {
        // Oracle (#17223): a HOME-less broker spawn resolves the
        // account's passwd home instead of dying. The database
        // text is the fixture; parsing is pure.
        let passwd = "\
root:x:0:0:root:/root:/bin/bash
test:x:1000:1000:Test User:/home/test:/bin/bash
other:x:1001:1001:Other:/home/other:/bin/bash
";
        assert_eq!(
            passwd_home_for_uid(passwd, 1000),
            Some("/home/test".to_string())
        );
        assert_eq!(passwd_home_for_uid(passwd, 4242), None);
    }

    #[test]
    fn passwd_fallback_rejects_relative_homes_and_malformed_lines() {
        let passwd = "\
test:x:1000:1000:Test User:relative/home:/bin/bash
broken:x:not-a-uid:1000:Broken:/home/broken:/bin/bash
";
        assert_eq!(passwd_home_for_uid(passwd, 1000), None);
        assert_eq!(passwd_home_for_uid(passwd, 1001), None);
    }
}
