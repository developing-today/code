//! Test-only fixture command line; no listener or state is created while parsing.
//! Contract: PORT [screen|text-counter] [--bind IPV4 --allowed-host HOST].

use std::net::Ipv4Addr;

#[derive(Debug, PartialEq, Eq)]
pub struct FixtureArgs {
    pub port: u16,
    pub program: String,
    pub bind: Ipv4Addr,
    pub allowed_host: String,
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<FixtureArgs, String> {
    let mut args = args.into_iter();
    let port = args
        .next()
        .ok_or("missing port")?
        .parse::<u16>()
        .map_err(|_| "invalid port")?;
    if port == 0 {
        return Err("port must not be zero".into());
    }
    let mut args = args.peekable();
    let program = match args.peek() {
        Some(arg) if !arg.starts_with("--") => args.next().ok_or("missing program")?,
        _ => "screen".into(),
    };
    if !matches!(program.as_str(), "screen" | "text-counter") {
        return Err("unknown signed world test fixture".into());
    }
    let mut bind = None;
    let mut allowed_host = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bind" if bind.is_none() => {
                bind = Some(
                    args.next()
                        .ok_or("missing bind address")?
                        .parse::<Ipv4Addr>()
                        .map_err(|_| "invalid IPv4 bind address")?,
                );
            }
            "--allowed-host" if allowed_host.is_none() => {
                let host = args.next().ok_or("missing allowed host")?;
                // The security middleware compares this exact Host; never accept a wildcard,
                // URL, port, whitespace, or host-header injection as configuration.
                if host.is_empty()
                    || !host.starts_with(|c: char| c.is_ascii_alphanumeric())
                    || !host.ends_with(|c: char| c.is_ascii_alphanumeric())
                    || !host
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
                {
                    return Err(
                        "allowed host must be an exact ASCII hostname or IPv4 address".into(),
                    );
                }
                // Match the middleware's lowercase normalization of incoming Host headers.
                allowed_host = Some(host.to_ascii_lowercase());
            }
            _ => return Err(format!("unknown, duplicate, or trailing argument: {arg}")),
        }
    }
    match (bind, allowed_host) {
        (None, None) => Ok(FixtureArgs {
            port,
            program,
            bind: Ipv4Addr::LOCALHOST,
            allowed_host: "127.0.0.1".into(),
        }),
        (Some(bind), Some(allowed_host)) => Ok(FixtureArgs {
            port,
            program,
            bind,
            allowed_host,
        }),
        _ => Err("--bind and --allowed-host must be supplied together".into()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn config(args: &[&str]) -> Result<FixtureArgs, String> {
        parse(args.iter().map(|arg| (*arg).to_owned()))
    }

    #[test]
    fn test_loopback_default_for_every_valid_port() {
        // Oracle: exhaustive port domain, with unchanged loopback/host/program defaults.
        for port in 1..=u16::MAX {
            let result = parse([port.to_string()]).unwrap();
            assert_eq!(result.port, port);
            assert_eq!(result.bind, Ipv4Addr::LOCALHOST);
            assert_eq!(result.allowed_host, "127.0.0.1");
            assert_eq!(result.program, "screen");
        }
        assert_eq!(
            config(&["4187", "text-counter"]).unwrap().program,
            "text-counter"
        );
    }

    #[test]
    fn test_explicit_vm_bind_keeps_exact_host() {
        // Oracle: declared grammar maps exactly to the requested address/Host pair.
        let result = config(&[
            "4187",
            "screen",
            "--bind",
            "0.0.0.0",
            "--allowed-host",
            "chromium_server",
        ])
        .unwrap();
        assert_eq!(result.bind, Ipv4Addr::UNSPECIFIED);
        assert_eq!(result.allowed_host, "chromium_server");
        assert_eq!(result.port, 4187);
        assert_eq!(result.program, "screen");
        let reversed = config(&[
            "4187",
            "--allowed-host",
            "firefox_server",
            "--bind",
            "192.168.1.2",
        ])
        .unwrap();
        assert_eq!(reversed.bind, Ipv4Addr::new(192, 168, 1, 2));
        assert_eq!(reversed.allowed_host, "firefox_server");
        // Oracle: security.rs lowercases the incoming Host before exact allowlist lookup.
        let mixed_case = config(&[
            "4187",
            "--bind",
            "0.0.0.0",
            "--allowed-host",
            "Chromium_Server",
        ])
        .unwrap();
        assert_eq!(mixed_case.allowed_host, "chromium_server");
    }

    #[test]
    fn test_invalid_or_unaccounted_arguments_fail() {
        // Oracle: strict command grammar; every undeclared/incomplete token is rejected.
        for args in [
            vec![],
            vec!["0"],
            vec!["65536"],
            vec!["abc"],
            vec!["4187", "unknown"],
            vec!["4187", "screen", "junk"],
            vec!["4187", "--bind", "0.0.0.0"],
            vec!["4187", "--allowed-host", "server"],
            vec!["4187", "--bind"],
            vec!["4187", "--bind", "bad", "--allowed-host", "server"],
            vec![
                "4187",
                "screen",
                "--bind",
                "0.0.0.0",
                "--allowed-host",
                "server",
                "junk",
            ],
            vec![
                "4187",
                "--bind",
                "0.0.0.0",
                "--bind",
                "127.0.0.1",
                "--allowed-host",
                "server",
            ],
            vec![
                "4187",
                "--bind",
                "0.0.0.0",
                "--allowed-host",
                "server",
                "--allowed-host",
                "other",
            ],
        ] {
            assert!(config(&args).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn test_host_cannot_disable_or_inject_allowlist() {
        // Oracle: an explicit host is a single exact ASCII hostname or IPv4, not a URL/wildcard.
        for host in [
            "",
            "*",
            "server:4187",
            "http://server",
            "server/path",
            "user@server",
            "server\nother",
            "server other",
            ".",
            "..",
            "-server",
            "server-",
        ] {
            assert!(
                config(&["4187", "--bind", "0.0.0.0", "--allowed-host", host]).is_err(),
                "accepted host {host:?}"
            );
        }
    }
}
