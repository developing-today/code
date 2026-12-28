//! One admitted scalar graph.get on a native world program. The host
//! supplies the pinned public descriptor even when requesting raw content.
//! It owns the bounded source, access check, deadline and private journal.
use super::{
    FRAME, Grant, MAX_EVENT_BYTES, WorldEvent, WorldEventKind, WorldProgram, cid, digest, io,
    token, validate, want,
};
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::Serialize;

#[derive(Serialize)]
struct Value<'a> {
    #[serde(rename = "ref")]
    content: &'a str,
    size: usize,
    encoding: &'static str,
    data: String,
}

#[derive(PartialEq)]
struct Binding {
    request: String,
    requested: String,
    descriptor: String,
    content: String,
    size: usize,
    policy: String,
}

impl Binding {
    fn checked(program: &mut dyn WorldProgram, grant: &Grant<'_>) -> Result<Self> {
        let request = want(program)?;
        let limits = grant.limits;
        ensure!(
            request.args.as_object().is_some_and(|args| args.len() == 1)
                && request.args["ref"] == grant.object
                && token(grant.app)
                && token(grant.publisher)
                && token(grant.policy)
                && grant.build_sha256.len() == 64
                && grant
                    .build_sha256
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                && (grant.active)(),
            "graph grant denied"
        );
        ensure!(
            (1..=256).contains(&limits.effects)
                && limits.input <= 1 << 20
                && limits.output <= 4 << 20
                && limits.bandwidth <= 4 << 20
                && limits.in_flight <= 16 << 20,
            "graph read limit"
        );
        let descriptor = validate(grant.file)?;
        let content = grant.file["hash"].as_str().context("content")?;
        ensure!(
            grant.file["kind"] == "file" && (grant.object == descriptor || grant.object == content),
            "graph descriptor"
        );
        let size = usize::try_from(grant.file["size"].as_u64().context("size")?)?;
        let policy = cid(&serde_json::to_vec(&[
            grant.publisher,
            grant.app,
            grant.build_sha256,
            grant.policy,
        ])?);
        Ok(Self {
            request: request.id,
            requested: grant.object.into(),
            descriptor,
            content: content.into(),
            size,
            policy: digest(&policy)?.into(),
        })
    }
}

enum Answer {
    Bytes(Vec<u8>),
    Refused(&'static str),
}

/// Private, verified answer. Replay never opens a transport.
pub struct Journal {
    binding: Binding,
    answer: Answer,
    /// Entity bytes received from the bounded source.
    pub bandwidth: usize,
}

impl Journal {
    /// Stable evidence for the request, including error outcomes.
    ///
    /// # Errors
    /// Returns an error on invalid retained content or wire serialization.
    pub fn reference(&self) -> Result<String> {
        let b = &self.binding;
        Ok(cid(&serde_json::to_vec(&(
            "id.graph.scalar/v1",
            &b.request,
            &b.requested,
            &b.descriptor,
            &b.content,
            &b.policy,
            self.event()?,
        ))?))
    }

    fn event(&self) -> Result<String> {
        let b = &self.binding;
        let id = serde_json::to_string(&b.request)?;
        let bytes = match &self.answer {
            Answer::Refused(code) => {
                let code = serde_json::to_string(code)?;
                return Ok(format!(
                    r#"{{"cap":"result","id":{id},"ok":false,"value":{{"error":{code}}}}}"#
                ));
            }
            Answer::Bytes(bytes) => bytes,
        };
        ensure!(
            bytes.len() == b.size && b.size <= FRAME && cid(bytes) == b.content,
            "bad_content"
        );
        let (encoding, data) = match std::str::from_utf8(bytes) {
            Ok(text) if serde_json::to_vec(text)?.len() <= 61_000 => ("utf8", text.to_owned()),
            _ => ("base64", STANDARD.encode(bytes)),
        };
        let value = serde_json::to_string(&Value {
            content: &b.content,
            size: b.size,
            encoding,
            data,
        })?;
        Ok(format!(
            r#"{{"cap":"result","id":{id},"ok":true,"value":{value}}}"#
        ))
    }

    /// Deliver a retained result under the same current authority. The
    /// caller discards the program on a withdrawal during guest update.
    ///
    /// # Errors
    /// Refuses a changed binding, revoked grant or exhausted resource.
    pub fn replay(&self, program: &mut dyn WorldProgram, grant: &Grant<'_>) -> Result<()> {
        ensure!(
            Binding::checked(program, grant)? == self.binding,
            "graph replay mismatch"
        );
        if let Answer::Bytes(bytes) = &self.answer {
            ensure!(
                bytes.len() <= grant.limits.output
                    && bytes.len() <= grant.limits.in_flight
                    && bytes.len() as u64 <= grant.limits.object,
                "graph read limit"
            );
        }
        let event = self.event()?;
        ensure!(
            event.len() <= MAX_EVENT_BYTES && event.len() <= grant.limits.input && (grant.active)(),
            "graph delivery refused"
        );
        program.update(&WorldEvent {
            sequence: 0,
            participant_id: 0,
            kind: WorldEventKind::System { event },
        })?;
        ensure!((grant.active)(), "graph grant withdrawn");
        Ok(())
    }
}

/// Fetch a single exact object. The trusted adapter must cap its input
/// before allocating and reading. A miss or failed integrity check is
/// returned to the guest as a normal, replayable negative result.
///
/// # Errors
/// Invalid grants, over-budget transports and guest failures abort the run.
pub fn read(
    program: &mut dyn WorldProgram,
    grant: &Grant<'_>,
    fetch: impl FnOnce(&str, usize) -> io::Result<Option<Vec<u8>>>,
) -> Result<Journal> {
    let binding = Binding::checked(program, grant)?;
    let size = binding.size;
    let limits = grant.limits;
    let mut bandwidth = 0;
    let answer = if size > FRAME
        || size as u64 > limits.object
        || size > limits.output
        || size > limits.in_flight
    {
        Answer::Refused("result_too_large")
    } else {
        ensure!(size <= limits.bandwidth, "graph read limit");
        (grant.observe)(1, size);
        ensure!((grant.active)(), "grant withdrawn");
        match fetch(grant.object, size) {
            Ok(Some(bytes)) => {
                bandwidth = bytes.len();
                ensure!(bandwidth <= size, "oversize transport");
                if bandwidth != size || cid(&bytes) != binding.content {
                    Answer::Refused("bad_content")
                } else {
                    Answer::Bytes(bytes)
                }
            }
            Ok(None) => Answer::Refused("not_found"),
            Err(_) => {
                bandwidth = size;
                Answer::Refused("unavailable")
            }
        }
    };
    let journal = Journal {
        binding,
        answer,
        bandwidth,
    };
    journal.replay(program, grant)?;
    Ok(journal)
}
