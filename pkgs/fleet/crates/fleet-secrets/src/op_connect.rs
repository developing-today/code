//! Tests for the opt-in 1Password Connect REST read source (#13950).

#[cfg(test)]
mod tests {
    use super::super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::thread::JoinHandle;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn token_file() -> (PathBuf, PathBuf) {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after the Unix epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fleet-op-connect-test-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create synthetic token directory");
        let path = dir.join("connect-token");
        std::fs::write(&path, "synthetic-connect-token\n").expect("write synthetic token");
        (dir, path)
    }

    fn connect_server(replies: Vec<(u16, &'static str)>) -> (String, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture server");
        let address = listener.local_addr().expect("read fixture address");
        let handle = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for (status, body) in replies {
                let (stream, _) = listener.accept().expect("accept fixture request");
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .expect("bound fixture read");
                let mut reader = BufReader::new(stream);
                let mut request_line = String::new();
                reader
                    .read_line(&mut request_line)
                    .expect("read fixture request line");
                let mut authorization = String::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).expect("read fixture headers");
                    if line == "\r\n" || line == "\n" || line.is_empty() {
                        break;
                    }
                    if line.to_ascii_lowercase().starts_with("authorization:") {
                        authorization = line.trim().to_string();
                    }
                }
                requests.push(format!("{}{}", request_line.trim(), authorization));

                let mut stream = reader.into_inner();
                let reason = if status == 200 { "OK" } else { "Error" };
                write!(
                    stream,
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .expect("write fixture response");
                stream.flush().expect("flush fixture response");
            }
            requests
        });
        (format!("http://{address}"), handle)
    }

    fn fixture_source(base_url: &str, token_file: PathBuf, field: Option<&str>) -> OpConnectSource {
        OpConnectSource::from_values(Some(base_url), Some(token_file), Some("Fleet"), field)
            .expect("valid Connect source is configured")
    }

    #[test]
    fn op_connect_reads_one_named_field_from_synthetic_connect_api() {
        // Oracle (#13950): a named item in the selected vault resolves
        // its configured field through the bearer-authenticated Connect API.
        let (dir, token_file) = token_file();
        let vault_id = "00000000000000000000000000";
        let item_id = "11111111111111111111111111";
        let (url, server) = connect_server(vec![
            (
                200,
                r#"[{"id":"00000000000000000000000000","name":"Fleet"}]"#,
            ),
            (
                200,
                r#"[{"id":"11111111111111111111111111","title":"named.secret"}]"#,
            ),
            (
                200,
                r#"{"id":"11111111111111111111111111","fields":[{"id":"api-token","label":"API Token","value":"synthetic-value"}]}"#,
            ),
        ]);
        let source = fixture_source(&url, token_file, Some("api-token"));
        let value = source
            .resolve("named.secret")
            .expect("synthetic item resolves");
        assert_eq!(value.expose(), "synthetic-value");

        let requests = server.join().expect("fixture server exits");
        assert_eq!(requests.len(), 3, "vault lookup, item lookup, item read");
        assert!(
            requests
                .iter()
                .all(|request| request.contains("Authorization: Bearer synthetic-connect-token")),
            "Connect token is sent only as the bearer header"
        );
        assert!(requests[0].starts_with("GET /v1/vaults HTTP/1.1"));
        assert!(requests[1].contains(&format!("/v1/vaults/{vault_id}/items")));
        assert!(requests[2].starts_with(&format!(
            "GET /v1/vaults/{vault_id}/items/{item_id} HTTP/1.1"
        )));
        std::fs::remove_dir_all(dir).ok();
    }

    struct CliRunner;

    impl CommandRunner for CliRunner {
        fn run(&self, program: &str, _args: &[&str]) -> Result<String, String> {
            assert_eq!(program, "op");
            Ok("cli-fallback-value".to_string())
        }
    }

    #[test]
    fn op_connect_failures_are_value_free_and_keep_the_cli_fallback() {
        // Oracle (#13950): Connect errors expose neither bearer token
        // nor response payload, and the existing CLI remains next in chain.
        let (dir, token_file) = token_file();
        let (url, server) = connect_server(vec![(
            500,
            r#"{"message":"synthetic-connect-token synthetic-response-secret"}"#,
        )]);
        let connect = fixture_source(&url, token_file.clone(), None);
        let error = connect
            .resolve("named.secret")
            .expect_err("failed Connect request is unavailable");
        let message = error.to_string();
        assert!(!message.contains("synthetic-connect-token"));
        assert!(!message.contains("synthetic-response-secret"));
        assert_eq!(server.join().expect("fixture server exits").len(), 1);

        let (url, server) =
            connect_server(vec![(500, r#"{"message":"synthetic Connect failure"}"#)]);
        let connect = fixture_source(&url, token_file, None);
        let cli = OpSource::from_values(Some("Fleet"), None, Box::new(CliRunner))
            .expect("named vault enables the CLI fallback");
        let resolver = Resolver::new(vec![Box::new(connect), Box::new(cli)]);
        let value = resolver
            .resolve("named.secret")
            .expect("CLI fallback answers after Connect failure");
        assert_eq!(value.expose(), "cli-fallback-value");
        assert_eq!(server.join().expect("fixture server exits").len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }
}
