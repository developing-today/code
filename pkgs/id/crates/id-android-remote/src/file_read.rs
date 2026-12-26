//! The phone answers a world's `client.file.read` (#32203).
//!
//! The native shell serves this provider from a folder the user picked
//! (F13.7, `FileReadExecutor`). The Android app does the same from a
//! folder tree picked with the Storage Access Framework, for one session
//! only, after telling the user that what the world reads becomes part of
//! its history. The bridge checks each request here and hands the app a
//! path as a list of names; the app looks each name up inside the picked
//! tree, so no path can leave it, and returns the bytes or a refusal. The
//! reply goes back with the same stable codes the native shell uses.
//!
//! One read is open at a time: a second request while the app is reading
//! is refused as busy, and a read the app has not answered by the host's
//! deadline is answered as a timeout.

use serde::Serialize;
use serde_json::{Value, json};

/// The provider name, as the host's registry spells it.
pub const CLIENT_FILE_READ: &str = "client.file.read";

/// Largest file the app returns, the registry's
/// `MAX_CLIENT_FILE_READ_BYTES`. A larger file is refused whole.
pub const MAX_FILE_READ_BYTES: usize = 32_768;

/// Most names in one requested path.
pub const MAX_PATH_NAMES: usize = 32;

/// Refusal: the user has not picked a folder in this session.
pub const REFUSAL_NOT_GRANTED: &str = "provider_not_granted";
/// Refusal: the user picked a folder, then stopped file reads.
pub const REFUSAL_REVOKED: &str = "provider_revoked";
/// Refusal: another read is still open.
pub const REFUSAL_BUSY: &str = "provider_busy";
/// Refusal: the request's deadline passed before the read finished.
pub const REFUSAL_EXPIRED: &str = "provider_timeout";
/// Refusal: the request had no nonce or no provider name.
pub const REFUSAL_MALFORMED: &str = "provider_malformed_request";
/// Refusal: the file is larger than [`MAX_FILE_READ_BYTES`].
pub const REFUSAL_TOO_LARGE: &str = "result_too_large";
/// Refusal: the path is empty, absolute, or names a parent or the root.
pub const REFUSAL_INVALID_PATH: &str = "file_read_invalid_path";
/// Refusal: no file of that name is in the picked folder.
pub const REFUSAL_NOT_FOUND: &str = "file_read_not_found";
/// Refusal: the path names a folder.
pub const REFUSAL_NOT_A_FILE: &str = "file_read_not_a_file";
/// Refusal: the file could not be read.
pub const REFUSAL_IO: &str = "file_read_io";

/// The refusal codes the app may answer a read with. Anything else it
/// sends is reported as [`REFUSAL_IO`].
const APP_REFUSALS: &[&str] = &[
    REFUSAL_NOT_FOUND,
    REFUSAL_NOT_A_FILE,
    REFUSAL_IO,
    REFUSAL_TOO_LARGE,
];

/// A read the app is to do: the request's nonce and the path's names,
/// each to be looked up as a child of the one before it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FileReadAsk {
    /// The host's nonce, echoed in the reply.
    pub nonce: String,
    /// The path's names, outermost first.
    pub names: Vec<String>,
}

impl FileReadAsk {
    /// The path as the world wrote it, names joined with `/`.
    #[must_use]
    pub fn path(&self) -> String {
        self.names.join("/")
    }
}

#[derive(Clone, Debug)]
struct OpenRead {
    nonce: String,
    deadline_at_ms: u64,
}

/// What [`FileReadProvider::request`] decided.
#[derive(Clone, Debug, PartialEq)]
pub enum FileReadStep {
    /// Refused now: send this `provider_reply`.
    Reply(Value),
    /// Accepted: hand this read to the app.
    Read(FileReadAsk),
}

/// The session's `client.file.read` grant and its one open read.
#[derive(Clone, Debug, Default)]
pub struct FileReadProvider {
    granted: bool,
    revoked: bool,
    open: Option<OpenRead>,
}

fn refusal(nonce: &str, code: &str) -> Value {
    json!({"type": "provider_reply", "nonce": nonce, "ok": false, "error": code})
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

/// The names of a requested path, checked as the native shell checks
/// it: not empty, not absolute, no parent and no root component. Empty
/// and `.` components are skipped, as `Path::components` does.
///
/// # Errors
///
/// [`REFUSAL_INVALID_PATH`] for any other path.
pub fn path_names(path: &str) -> Result<Vec<String>, &'static str> {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') || path.contains('\0') {
        return Err(REFUSAL_INVALID_PATH);
    }
    let mut names = Vec::new();
    for name in path.split('/') {
        match name {
            "" | "." => {}
            ".." => return Err(REFUSAL_INVALID_PATH),
            name => names.push(name.to_owned()),
        }
    }
    if names.is_empty() || names.len() > MAX_PATH_NAMES {
        return Err(REFUSAL_INVALID_PATH);
    }
    Ok(names)
}

impl FileReadProvider {
    /// Allow or stop reads. Stopping them after allowing them makes later
    /// requests read as revoked; an open read is dropped and its reply,
    /// if the app still sends one, is refused as revoked.
    pub fn set_allowed(&mut self, allowed: bool) {
        if !allowed && self.granted {
            self.revoked = true;
        }
        if allowed {
            self.revoked = false;
        }
        self.granted = allowed;
    }

    /// Whether the user allows reads now.
    #[must_use]
    pub const fn allowed(&self) -> bool {
        self.granted
    }

    /// Check one contract-checked `provider_request` for
    /// `client.file.read` at `now_ms`.
    pub fn request(&mut self, request: &Value, now_ms: u64) -> FileReadStep {
        let nonce = request["nonce"].as_str().unwrap_or_default();
        let provider = request["provider"].as_str().unwrap_or_default();
        if nonce.is_empty() || provider != CLIENT_FILE_READ {
            return FileReadStep::Reply(refusal(nonce, REFUSAL_MALFORMED));
        }
        let budget = request["deadline_ms"].as_u64().unwrap_or_default();
        if budget == 0 {
            return FileReadStep::Reply(refusal(nonce, REFUSAL_EXPIRED));
        }
        if !self.granted {
            let code = if self.revoked {
                REFUSAL_REVOKED
            } else {
                REFUSAL_NOT_GRANTED
            };
            return FileReadStep::Reply(refusal(nonce, code));
        }
        if self.open.is_some() {
            return FileReadStep::Reply(refusal(nonce, REFUSAL_BUSY));
        }
        let names = match request["args"]["path"].as_str().map(path_names) {
            Some(Ok(names)) => names,
            Some(Err(code)) => return FileReadStep::Reply(refusal(nonce, code)),
            None => return FileReadStep::Reply(refusal(nonce, REFUSAL_INVALID_PATH)),
        };
        self.open = Some(OpenRead {
            nonce: nonce.to_owned(),
            deadline_at_ms: now_ms.saturating_add(budget),
        });
        FileReadStep::Read(FileReadAsk {
            nonce: nonce.to_owned(),
            names,
        })
    }

    /// The reply for the app's answer to the open read: the bytes, or one
    /// of the refusal codes. `None` when no read with that nonce is open.
    pub fn complete(
        &mut self,
        nonce: &str,
        outcome: Result<Vec<u8>, String>,
        now_ms: u64,
    ) -> Option<Value> {
        if !self.granted {
            // A revoked grant dropped the read; its late answer stays here.
            return None;
        }
        let open = self.open.take_if(|open| open.nonce == nonce)?;
        if now_ms > open.deadline_at_ms {
            return Some(refusal(nonce, REFUSAL_EXPIRED));
        }
        Some(match outcome {
            Ok(bytes) if bytes.len() > MAX_FILE_READ_BYTES => refusal(nonce, REFUSAL_TOO_LARGE),
            Ok(bytes) => json!({
                "type": "provider_reply", "nonce": nonce, "ok": true, "result_hex": hex(&bytes),
            }),
            Err(code) => {
                let code = APP_REFUSALS
                    .iter()
                    .find(|known| **known == code)
                    .copied()
                    .unwrap_or(REFUSAL_IO);
                refusal(nonce, code)
            }
        })
    }

    /// The timeout reply for an open read past its deadline at `now_ms`.
    pub fn expire(&mut self, now_ms: u64) -> Option<Value> {
        let open = self.open.take_if(|open| now_ms > open.deadline_at_ms)?;
        Some(refusal(&open.nonce, REFUSAL_EXPIRED))
    }

    /// Drop any open read, as when the user stops reads.
    pub fn cancel_open(&mut self) -> Option<Value> {
        let open = self.open.take()?;
        Some(refusal(&open.nonce, REFUSAL_REVOKED))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;

    fn request(nonce: &str, path: &str) -> Value {
        json!({
            "type": "provider_request", "nonce": nonce, "provider": CLIENT_FILE_READ,
            "args": {"path": path}, "deadline_ms": 5000,
        })
    }

    fn read(step: FileReadStep) -> FileReadAsk {
        match step {
            FileReadStep::Read(ask) => ask,
            FileReadStep::Reply(reply) => panic!("refused: {reply}"),
        }
    }

    fn refused(step: FileReadStep) -> String {
        match step {
            FileReadStep::Reply(reply) => reply["error"].as_str().unwrap().to_owned(),
            FileReadStep::Read(ask) => panic!("accepted: {ask:?}"),
        }
    }

    #[test]
    fn paths_follow_the_native_shells_rules() {
        assert_eq!(
            path_names("notes/today.txt").unwrap(),
            ["notes", "today.txt"]
        );
        assert_eq!(path_names("./a//b").unwrap(), ["a", "b"]);
        for bad in ["", "/etc/passwd", "../x", "a/../b", ".", "a\\b", "a\0b"] {
            assert_eq!(path_names(bad), Err(REFUSAL_INVALID_PATH), "{bad:?}");
        }
        let deep = vec!["d"; MAX_PATH_NAMES + 1].join("/");
        assert_eq!(path_names(&deep), Err(REFUSAL_INVALID_PATH));
    }

    #[test]
    fn a_read_is_refused_until_a_folder_is_picked_and_revoked_after() {
        let mut provider = FileReadProvider::default();
        assert_eq!(
            refused(provider.request(&request("n1", "a.txt"), 0)),
            REFUSAL_NOT_GRANTED
        );
        provider.set_allowed(true);
        let ask = read(provider.request(&request("n2", "a.txt"), 0));
        assert_eq!(ask.path(), "a.txt");
        provider.set_allowed(false);
        assert_eq!(provider.complete("n2", Ok(b"late".to_vec()), 1), None);
        assert_eq!(
            refused(provider.request(&request("n3", "a.txt"), 2)),
            REFUSAL_REVOKED
        );
    }

    #[test]
    fn one_read_is_open_at_a_time_and_its_answer_is_hex() {
        let mut provider = FileReadProvider::default();
        provider.set_allowed(true);
        read(provider.request(&request("n1", "a.txt"), 0));
        assert_eq!(
            refused(provider.request(&request("n2", "b.txt"), 1)),
            REFUSAL_BUSY
        );
        assert_eq!(provider.complete("other", Ok(Vec::new()), 2), None);
        let reply = provider.complete("n1", Ok(b"hi".to_vec()), 3).unwrap();
        assert_eq!(
            reply,
            json!({"type": "provider_reply", "nonce": "n1", "ok": true, "result_hex": "6869"})
        );
        read(provider.request(&request("n3", "b.txt"), 4));
    }

    #[test]
    fn large_slow_and_unknown_answers_are_refused_with_stable_codes() {
        let mut provider = FileReadProvider::default();
        provider.set_allowed(true);
        read(provider.request(&request("n1", "big"), 0));
        let reply = provider
            .complete("n1", Ok(vec![0; MAX_FILE_READ_BYTES + 1]), 1)
            .unwrap();
        assert_eq!(reply["error"], REFUSAL_TOO_LARGE);

        read(provider.request(&request("n2", "slow"), 0));
        assert_eq!(provider.expire(4_000), None);
        assert_eq!(provider.expire(5_001).unwrap()["error"], REFUSAL_EXPIRED);

        read(provider.request(&request("n3", "dir"), 0));
        let reply = provider
            .complete("n3", Err(REFUSAL_NOT_A_FILE.to_owned()), 1)
            .unwrap();
        assert_eq!(reply["error"], REFUSAL_NOT_A_FILE);

        read(provider.request(&request("n4", "odd"), 0));
        let reply = provider
            .complete("n4", Err("anything else".to_owned()), 1)
            .unwrap();
        assert_eq!(reply["error"], REFUSAL_IO);
    }

    #[test]
    fn malformed_and_expired_requests_are_refused() {
        let mut provider = FileReadProvider::default();
        provider.set_allowed(true);
        let mut missing = request("n1", "a");
        missing["nonce"] = json!("");
        assert_eq!(refused(provider.request(&missing, 0)), REFUSAL_MALFORMED);
        let mut expired = request("n2", "a");
        expired["deadline_ms"] = json!(0);
        assert_eq!(refused(provider.request(&expired, 0)), REFUSAL_EXPIRED);
        let mut no_path = request("n3", "a");
        no_path["args"] = json!({});
        assert_eq!(refused(provider.request(&no_path, 0)), REFUSAL_INVALID_PATH);
        assert_eq!(
            refused(provider.request(&request("n4", "../a"), 0)),
            REFUSAL_INVALID_PATH
        );
    }
}
