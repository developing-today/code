//! Private native graph.get dispatch for one admitted release and viewer.
//! Fresh workers isolate viewer results from shared world history. The
//! trusted host keeps the answer journal and its receipt separately.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::io;
use std::os::unix::fs::PermissionsExt;

use anyhow::{Context, Result, ensure};
use id_caps::query_policy::QuerySensitivity;
use id_core::portable_graph::{cid, validate};
use id_store::ordered_cache::OrderedCache;

use super::graph_reads::scalar;
use super::{NativeLimits, NativeProgram, OP_GRAPH_RESULT, OP_VIEW};
use super::{graph_pages, graph_reads, is_native_module};
use crate::program_bundle::{ProgramBundle, release_manifest_identity};
use crate::world::{WorldEvent, WorldEventKind, WorldProgram};
use crate::world_caps::{MAX_EVENT_BYTES, parse_wants};

pub use super::graph_services::{
    ActivityEntry, AtlasSearchBackend, AtlasSearchHit, CachedHintEntry, GraphHostServices,
    dispatch_host_graph_request,
};

/// Host-only input for one turn. The bundle signature identifies the
/// publisher. Native execution also needs the host's independent admission,
/// and each reader still requires its own current, exact grant.
pub struct Launch<'a> {
    /// Verified, signed native release.
    pub bundle: &'a ProgramBundle,
    /// Manifest digest from the authorized native install, never guest input.
    pub manifest_sha256: &'a str,
    /// Local effective classification of an exact ID. Missing labels deny.
    pub classify: &'a dyn Fn(&str) -> Option<QuerySensitivity>,
    /// Existing native process, CPU and call limits.
    pub limits: NativeLimits,
    /// Initial worker seed.
    pub seed: u64,
    /// One participant input, replayed verbatim.
    pub input: &'a str,
}

/// Private result of a settled turn. The owner must keep it viewer-scoped.
pub struct Output {
    /// Completed worker view.
    pub view: String,
    /// Completed save, if the guest supports one.
    pub snapshot: Option<String>,
    /// Guest records, if any.
    pub records: Option<String>,
    /// Independent binding of the signed manifest, seed, input and answers.
    pub receipt: String,
}

// Debug output may reach service logs. Omit both the launch material
// and the private answer, including the view and verification receipt.
impl std::fmt::Debug for Launch<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Launch").finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Output {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Output").finish_non_exhaustive()
    }
}

impl Launch<'_> {
    fn public(&self, id: &str) -> bool {
        (self.classify)(id).is_some_and(QuerySensitivity::is_public)
    }

    fn check(&self, publisher: &str, app: &str, build: &str) -> Result<()> {
        let manifest = self.bundle.manifest();
        ensure!(
            self.input.len() <= MAX_EVENT_BYTES
                && is_native_module(self.bundle.payload())
                && manifest.author == publisher
                && manifest.name == app
                && manifest.payload_sha256.as_deref() == Some(build)
                && manifest.capability_release.as_ref().is_some_and(|release| {
                    release.requested.iter().any(|name| name == "graph.get")
                })
                && release_manifest_identity(&self.bundle.record().manifest)
                    == self.manifest_sha256,
            "native graph admission denied"
        );
        Ok(())
    }

    fn start(&self, active: &dyn Fn() -> bool) -> Result<NativeProgram> {
        ensure!(active(), "graph admission withdrawn");
        ensure!(
            cfg!(all(feature = "sandbox-exec", target_os = "linux")),
            "native graph execution unavailable"
        );
        // Execute only the verified bundle bytes. No path supplied by the
        // guest or mutable installation is reopened between check and use.
        let dir = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir()?;
        let path = dir.path().join("worker");
        std::fs::write(&path, self.bundle.payload())?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o500))?;
        ensure!(active(), "graph admission withdrawn");
        let mut worker = NativeProgram::new(&path, self.seed, self.limits, None)?;
        ensure!(active(), "graph admission withdrawn");
        worker.deliver(1, self.input.as_bytes())?;
        ensure!(active(), "graph admission withdrawn");
        Ok(worker)
    }

    fn receipt(&self, answers: &str) -> Result<String> {
        Ok(cid(&serde_json::to_vec(&(
            "id.graph.native-turn/v1",
            self.manifest_sha256,
            self.seed,
            self.input,
            answers,
        ))?))
    }

    fn finish(
        &self,
        mut worker: NativeProgram,
        preview: Option<String>,
        answers: &str,
        active: &dyn Fn() -> bool,
    ) -> Result<Output> {
        ensure!(active() && idle(&mut worker)?, "unsettled graph read");
        let output = Output {
            view: match preview {
                Some(view) => view,
                None => worker.text_call(OP_VIEW)?,
            },
            snapshot: worker.snapshot()?,
            records: worker.records()?,
            receipt: self.receipt(answers)?,
        };
        ensure!(active(), "graph result withdrawn");
        Ok(output)
    }

    fn file_turn<T>(
        &self,
        grant: &graph_reads::Grant<'_>,
        dispatch: impl FnOnce(&mut FileWorker, &graph_reads::Grant<'_>) -> Result<(String, T)>,
    ) -> Result<(Output, T)> {
        self.check(grant.publisher, grant.app, grant.build_sha256)?;
        ensure!(
            (grant.active)() && self.public(grant.object),
            "graph read denied"
        );
        let descriptor = validate(grant.file)?;
        let content = grant.file["hash"].as_str().context("content")?;
        ensure!(
            grant.object == descriptor || grant.object == content,
            "unbound graph file"
        );
        let active = || {
            (grant.active)() && self.public(&descriptor) && self.public(content) && (grant.active)()
        };
        let scoped = graph_reads::Grant {
            active: &active,
            ..*grant
        };
        let mut worker = FileWorker {
            program: self.start(&active)?,
            preview: None,
        };
        let (answers, journal) = dispatch(&mut worker, &scoped)?;
        ensure!(worker.preview.is_some(), "missing graph preview");
        let output = self.finish(worker.program, worker.preview, &answers, &active)?;
        Ok((output, journal))
    }
}

// The ordinary worker restores its last snapshot before OP_VIEW. A file
// preview intentionally omitted from saves must be projected at delivery.
struct FileWorker {
    program: NativeProgram,
    preview: Option<String>,
}

impl WorldProgram for FileWorker {
    fn wants(&mut self) -> Result<Option<String>> {
        self.program.wants()
    }

    fn update(&mut self, input: &WorldEvent) -> Result<()> {
        let WorldEventKind::System { event } = &input.kind else {
            anyhow::bail!("expected graph host event");
        };
        ensure!(
            input.participant_id == 0 && self.preview.is_none() && event.len() <= MAX_EVENT_BYTES,
            "invalid graph host event"
        );
        let bytes = self
            .program
            .call(OP_GRAPH_RESULT, event.as_bytes().to_vec())?;
        self.preview = Some(String::from_utf8(bytes)?);
        Ok(())
    }
}

fn idle(program: &mut dyn WorldProgram) -> Result<bool> {
    let Some(raw) = program.wants()? else {
        return Ok(true);
    };
    let wants = parse_wants(&raw)?;
    Ok(wants.subscribe.is_empty() && wants.requests.is_empty())
}

impl NativeProgram {
    /// Launch an admitted worker and serve its one exact file request. The
    /// trusted source must bound its read by the supplied size before
    /// allocation and honor the grant's cancellation and deadline.
    ///
    /// # Errors
    /// Refuses mismatched admissions, authority loss and extra guest effects.
    pub fn dispatch_graph(
        launch: &Launch<'_>,
        grant: &graph_reads::Grant<'_>,
        fetch: impl FnOnce(&str, usize) -> io::Result<Option<Vec<u8>>>,
    ) -> Result<(Output, scalar::Journal)> {
        launch.file_turn(grant, |worker, scoped| {
            let journal = scalar::read(worker, scoped, fetch)?;
            Ok((journal.reference()?, journal))
        })
    }

    /// Serve one admitted file from the host's existing public ordered cache.
    /// The host pins the descriptor and uses its current account, server and
    /// eligibility epoch scope as the grant policy. Both request forms use
    /// that descriptor's content hash. A miss never triggers a network read.
    /// Keep the returned journal private for [Self::replay_graph].
    ///
    /// # Errors
    /// Refuses mismatched admissions, authority loss and extra guest effects.
    /// Missing and invalid rows are ordinary, replayable guest refusals.
    pub fn dispatch_cached_graph(
        launch: &Launch<'_>,
        grant: &graph_reads::Grant<'_>,
        cache: &OrderedCache,
    ) -> Result<(Output, scalar::Journal)> {
        Self::dispatch_graph(launch, grant, |_, size| {
            // The scalar reader has checked the signed launch, request,
            // descriptor, current classifications and budget before this call.
            let hash = grant.file["hash"]
                .as_str()
                .ok_or(io::ErrorKind::InvalidData)?;
            let key = serde_json::to_string(&["id.ordered/v1", grant.policy, "public", hash])?;
            cache
                .get_binary(&key, size)
                .map_err(|_| io::Error::other("graph cache unavailable"))
        })
    }

    /// Re-run the exact turn from a private journal with no source attached.
    ///
    /// # Errors
    /// Refuses any changed admission, input, request, authority or answer.
    pub fn replay_graph(
        launch: &Launch<'_>,
        grant: &graph_reads::Grant<'_>,
        journal: &scalar::Journal,
        receipt: &str,
    ) -> Result<Output> {
        let (output, ()) = launch.file_turn(grant, |worker, scoped| {
            let answers = journal.reference()?;
            ensure!(launch.receipt(&answers)? == receipt, "wrong graph receipt");
            journal.replay(worker, scoped)?;
            Ok((answers, ()))
        })?;
        Ok(output)
    }

    /// Serve the worker's sequence of pages from a pinned, already filtered
    /// host projection. Replay consumes the whole journal in order.
    ///
    /// # Errors
    /// Refuses changed requests, withdrawn items and exhausted budgets.
    pub fn dispatch_graph_pages(
        launch: &Launch<'_>,
        grant: &graph_pages::Grant<'_>,
        replay: Option<(&graph_pages::Journal, &str)>,
    ) -> Result<(Output, graph_pages::Journal)> {
        launch.check(grant.publisher, grant.app, grant.build_sha256)?;
        let eligible = |id: &str| (grant.visible)(id) && launch.public(id);
        ensure!(eligible(grant.object), "graph projection denied");
        let reference = if let Some((journal, receipt)) = replay {
            let answers = journal.reference()?;
            ensure!(launch.receipt(&answers)? == receipt, "wrong graph receipt");
            Some((journal, answers))
        } else {
            None
        };
        // A later page may revoke a previous result. Retain only the IDs
        // checked by the bounded session and recheck before releasing output.
        let seen = RefCell::new(BTreeSet::new());
        let visible = |id: &str| {
            if !eligible(id) {
                return false;
            }
            seen.borrow_mut().insert(id.to_owned());
            true
        };
        let scoped = graph_pages::Grant {
            visible: &visible,
            ..*grant
        };
        let mut session = graph_pages::Session::open(
            &scoped,
            reference.as_ref().map(|(j, id)| (*j, id.as_str())),
        )?;
        let mut worker = launch.start(&|| eligible(grant.object))?;
        loop {
            session.answer(&mut worker)?;
            if idle(&mut worker)? {
                break;
            }
        }
        let journal = session.finish()?;
        let active = || {
            eligible(grant.object)
                && seen.borrow().iter().all(|id| eligible(id))
                && eligible(grant.object)
        };
        let output = launch.finish(worker, None, &journal.reference()?, &active)?;
        Ok((output, journal))
    }
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::SigningKey;
    use id_core::portable_graph::file;
    use serde_json::Value;

    use super::*;
    use crate::program_bundle::{
        CapabilityReleaseInputs, ProgramSpec, export_with_capability_release,
    };

    fn bundle(bytes: Vec<u8>, app: &str, capability: &str) -> Result<ProgramBundle> {
        let signed = export_with_capability_release(
            bytes,
            ProgramSpec {
                name: app,
                version: 1,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            CapabilityReleaseInputs {
                requested: [capability.to_owned()].into(),
                ..Default::default()
            },
            &SigningKey::from_bytes(&[7; 32]),
        )?;
        Ok(ProgramBundle::decode(&signed.to_bytes())?)
    }

    fn launch<'a>(bundle: &'a ProgramBundle, pin: &'a str, input: &'a str) -> Launch<'a> {
        Launch {
            bundle,
            manifest_sha256: pin,
            classify: &|_| Some(QuerySensitivity::S0),
            limits: NativeLimits::default(),
            seed: 13,
            input,
        }
    }

    fn grant<'a>(
        bundle: &'a ProgramBundle,
        object: &'a str,
        file: &'a Value,
    ) -> Result<graph_reads::Grant<'a>> {
        let manifest = bundle.manifest();
        Ok(graph_reads::Grant {
            object,
            file,
            publisher: &manifest.author,
            app: &manifest.name,
            build_sha256: manifest.payload_sha256.as_deref().context("build")?,
            policy: "viewer-v1",
            active: &|| true,
            observe: &|_, _| {},
            limits: graph_reads::Limits {
                object: 1 << 20,
                in_flight: 1 << 20,
                bandwidth: 1 << 20,
                input: 1 << 20,
                output: 1 << 20,
                effects: 4,
            },
        })
    }

    #[test]
    fn signed_declaration_and_exact_host_pin_are_both_required() -> Result<()> {
        for cap in ["*", "graph", "graph.read", "graph.get"] {
            let bundle = bundle(b"\x7fELFfixture".to_vec(), "core-graph", cap)?;
            let pin = release_manifest_identity(&bundle.record().manifest);
            let mut host = launch(&bundle, &pin, "inspect");
            let manifest = bundle.manifest();
            let publisher = &manifest.author;
            let build = manifest.payload_sha256.as_deref().context("build")?;
            assert_eq!(
                host.check(publisher, "core-graph", build).is_ok(),
                cap == "graph.get"
            );
            assert!(host.check("publisher", "core-graph", build).is_err());
            assert!(host.check(publisher, "other", build).is_err());
            assert!(
                host.check(publisher, "core-graph", &"a".repeat(64))
                    .is_err()
            );
            host.manifest_sha256 = build;
            assert!(host.check(publisher, "core-graph", build).is_err());
        }
        Ok(())
    }

    #[test]
    fn withheld_aliases_stop_before_worker_or_source() -> Result<()> {
        let bundle = bundle(b"\x7fELFfixture".to_vec(), "core-graph", "graph.get")?;
        let pin = release_manifest_identity(&bundle.record().manifest);
        let content = cid(b"hello");
        let file = file(&content, 5, "text", &[], "text")?;
        let descriptor = validate(&file)?;
        for (requested, other) in [(&content, &descriptor), (&descriptor, &content)] {
            let grant = grant(&bundle, requested, &file)?;
            for level in [
                None,
                Some(QuerySensitivity::S1),
                Some(QuerySensitivity::S2),
                Some(QuerySensitivity::S3),
            ] {
                let classify = |id: &str| {
                    if id == other {
                        level
                    } else {
                        Some(QuerySensitivity::S0)
                    }
                };
                let mut host = launch(&bundle, &pin, "inspect");
                host.classify = &classify;
                let denied = NativeProgram::dispatch_graph(&host, &grant, |_, _| unreachable!());
                let error = denied.err().context("withheld alias was allowed")?;
                assert_eq!(error.to_string(), "graph admission withdrawn");
            }
        }
        Ok(())
    }

    #[test]
    fn a_second_capability_or_subscription_never_settles() -> Result<()> {
        struct Guest(&'static str);
        impl WorldProgram for Guest {
            fn wants(&mut self) -> Result<Option<String>> {
                Ok(Some(self.0.to_owned()))
            }
        }
        assert!(idle(&mut Guest("{}"))?);
        assert!(!idle(&mut Guest(r#"{"subscribe":["players"]}"#))?);
        assert!(!idle(&mut Guest(
            r#"{"requests":[{"id":"again","cap":"graph.get","args":{}}]}"#
        ))?);
        assert!(idle(&mut Guest(r#"{"requests":[],"requests":[]}"#)).is_err());
        Ok(())
    }

    #[cfg(all(feature = "sandbox-exec", target_os = "linux", target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires the Core Graph worker, Linux Landlock, WebAssembly and Node"]
    fn native_launch_dispatches_declared_reads_and_replays_offline() -> Result<()> {
        use std::cell::Cell;

        let oracle = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../id-explorer/test/core-graph-read.mjs");
        let response = std::process::Command::new("node").arg(oracle).output()?;
        ensure!(
            response.status.success(),
            "{}",
            String::from_utf8_lossy(&response.stderr)
        );
        let web: Value = serde_json::from_slice(&response.stdout)?;
        let path = std::env::var_os("ID_GRAPH_CORE_NATIVE").context("missing Core Graph")?;
        let bundle = bundle(std::fs::read(path)?, "core-graph", "graph.get")?;
        let pin = release_manifest_identity(&bundle.record().manifest);
        let bytes = "café".as_bytes();
        let content = cid(bytes);
        let file = file(&content, bytes.len() as u64, "text", &[], "text")?;
        let descriptor = validate(&file)?;
        for id in [&content, &descriptor] {
            let mut grant = grant(&bundle, id, &file)?;
            let input = format!("inspect {id}");
            let mut host = launch(&bundle, &pin, &input);
            let (live, journal) = NativeProgram::dispatch_graph(&host, &grant, |key, count| {
                assert_eq!(key, id);
                assert_eq!(count, bytes.len());
                Ok(Some(bytes.to_vec()))
            })?;
            let expected = &web[id.as_str()];
            assert_eq!(expected["view"], live.view);
            assert!(live.view.contains("café"));
            assert_eq!(format!("{host:?}"), "Launch { .. }");
            assert_eq!(format!("{live:?}"), "Output { .. }");
            let save = live.snapshot.as_deref().context("snapshot")?;
            assert_eq!(expected["snapshot"], save);
            assert!(!save.contains("café"));
            let records = live.records.as_deref().context("records")?;
            assert_eq!(expected["records"], records);
            assert_eq!(serde_json::from_str::<Value>(records)?["events"], 2);
            assert!(!records.contains("café"));
            grant.limits.bandwidth = 0;
            let offline = NativeProgram::replay_graph(&host, &grant, &journal, &live.receipt)?;
            assert_eq!(live.view, offline.view);
            assert_eq!(live.snapshot, offline.snapshot);
            assert_eq!(live.records, offline.records);
            assert_eq!(live.receipt, offline.receipt);
            host.seed += 1;
            assert!(NativeProgram::replay_graph(&host, &grant, &journal, &live.receipt).is_err());
            host.seed -= 1;
            grant.policy = "other-viewer";
            assert!(NativeProgram::replay_graph(&host, &grant, &journal, &live.receipt).is_err());
        }

        let input = format!("inspect {content}");
        let host = launch(&bundle, &pin, &input);
        let mut grant = grant(&bundle, &content, &file)?;
        for answer in [None, Some(b"wrong".to_vec())] {
            let (failed, log) = NativeProgram::dispatch_graph(&host, &grant, |_, _| Ok(answer))?;
            assert!(failed.view.contains("Graph object unavailable"));
            let offline = NativeProgram::replay_graph(&host, &grant, &log, &failed.receipt)?;
            assert_eq!(failed.view, offline.view);
            assert_eq!(failed.snapshot, offline.snapshot);
            assert_eq!(failed.records, offline.records);
            assert_eq!(failed.receipt, offline.receipt);
        }
        let small = graph_reads::Grant {
            limits: graph_reads::Limits {
                output: 1,
                ..grant.limits
            },
            ..grant
        };
        let (failed, log) = NativeProgram::dispatch_graph(&host, &small, |_, _| unreachable!())?;
        assert!(failed.view.contains("Graph object unavailable"));
        let offline = NativeProgram::replay_graph(&host, &small, &log, &failed.receipt)?;
        assert_eq!(failed.view, offline.view);
        assert_eq!(failed.snapshot, offline.snapshot);
        assert_eq!(failed.records, offline.records);
        assert_eq!(failed.receipt, offline.receipt);
        let allowed = Cell::new(true);
        let active = || allowed.get();
        grant.active = &active;
        let withdrawn = NativeProgram::dispatch_graph(&host, &grant, |_, _| {
            allowed.set(false);
            Ok(Some(bytes.to_vec()))
        });
        assert!(withdrawn.is_err());
        Ok(())
    }

    #[test]
    fn test_cached_graph_binary_format() -> Result<()> {
        // Native cache wire oracle: tag 0 followed by exactly the requested
        // number of bytes, including the zero-length file and scalar limit.
        let dir = tempfile::tempdir()?;
        let cache = OrderedCache::open(&dir.path().join("graph.redb"), 1 << 20)?;
        assert!(cache.get_binary("row", 0)?.is_none());
        cache.put("row", &[])?;
        assert!(cache.get_binary("row", 0).is_err());
        for size in [0_usize, 1, 44 * 1024] {
            for tag in [0, 1, 255] {
                let mut row = vec![42; size + 1];
                row[0] = tag;
                cache.put("row", &row)?;
                for expected in [size.saturating_sub(1), size, size + 1, usize::MAX] {
                    let result = cache.get_binary("row", expected);
                    if tag == 0 && size == expected {
                        assert_eq!(result?.as_deref(), Some(&row[1..]));
                    } else {
                        assert!(result.is_err());
                    }
                }
                assert_eq!(cache.get("row")?, Some(row));
            }
        }
        Ok(())
    }

    #[cfg(all(feature = "sandbox-exec", target_os = "linux", target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires the Core Graph worker and Linux Landlock"]
    fn test_cached_graph_native_turn_and_offline_replay() -> Result<()> {
        let path = std::env::var_os("ID_GRAPH_CORE_NATIVE").context("missing Core Graph")?;
        let bundle = bundle(std::fs::read(path)?, "core-graph", "graph.get")?;
        let pin = release_manifest_identity(&bundle.record().manifest);
        let content = cid(b"hello");
        let file = file(&content, 5, "text", &[], "text")?;
        let descriptor = validate(&file)?;
        // Golden orderedKey and native-ordered-cache.mjs binary encoding.
        let key = format!(r#"["id.ordered/v1","viewer-v1","public","{content}"]"#);
        let dir = tempfile::tempdir()?;
        let cache = OrderedCache::open(&dir.path().join("graph.redb"), 1 << 20)?;
        cache.put(&key, b"\0hello")?;

        let mut turns = Vec::new();
        for id in [&content, &descriptor] {
            let input = format!("inspect {id}");
            let host = launch(&bundle, &pin, &input);
            let grant = grant(&bundle, id, &file)?;
            let (live, journal) = NativeProgram::dispatch_cached_graph(&host, &grant, &cache)?;
            // Oracle: the exact verified bytes delivered by the direct host.
            let (direct, _) =
                NativeProgram::dispatch_graph(&host, &grant, |_, _| Ok(Some(b"hello".to_vec())))?;
            assert!(live.view.contains("hello"));
            assert_eq!(live.view, direct.view);
            assert_eq!(live.receipt, direct.receipt);
            assert_eq!(journal.bandwidth, 5);
            turns.push((id, live, journal));
        }

        let input = format!("inspect {content}");
        let mut host = launch(&bundle, &pin, &input);
        let mut access = grant(&bundle, &content, &file)?;
        access.policy = "viewer-v2";
        let (miss, _) = NativeProgram::dispatch_cached_graph(&host, &access, &cache)?;
        assert!(miss.view.contains("Graph object unavailable"));
        access.policy = "viewer-v1";
        host.classify = &|_| None;
        assert!(NativeProgram::dispatch_cached_graph(&host, &access, &cache).is_err());
        host.classify = &|_| Some(QuerySensitivity::S0);
        assert_eq!(cache.get(&key)?.as_deref(), Some(b"\0hello".as_slice()));

        for row in [b"\x01hello".as_slice(), b"\0hello!", b"\0wrong"] {
            cache.put(&key, row)?;
            let (failed, log) = NativeProgram::dispatch_cached_graph(&host, &access, &cache)?;
            assert!(failed.view.contains("Graph object unavailable"));
            assert_eq!(cache.get(&key)?.as_deref(), Some(row));
            let offline = NativeProgram::replay_graph(&host, &access, &log, &failed.receipt)?;
            assert_eq!(failed.view, offline.view);
        }
        drop(cache);
        dir.close()?;
        for (id, live, journal) in turns {
            let input = format!("inspect {id}");
            let host = launch(&bundle, &pin, &input);
            let mut access = grant(&bundle, id, &file)?;
            access.limits.bandwidth = 0;
            let offline = NativeProgram::replay_graph(&host, &access, &journal, &live.receipt)?;
            assert_eq!(live.view, offline.view);
            assert_eq!(live.snapshot, offline.snapshot);
            assert_eq!(live.records, offline.records);
            assert_eq!(live.receipt, offline.receipt);
            access.active = &|| false;
            assert!(NativeProgram::replay_graph(&host, &access, &journal, &live.receipt).is_err());
        }
        Ok(())
    }

    #[cfg(all(feature = "sandbox-exec", target_os = "linux", target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires the native page reader and Linux Landlock"]
    fn native_launch_drives_the_cursor_and_rechecks_earlier_items() -> Result<()> {
        use std::cell::Cell;

        let path = std::env::var_os("ID_GRAPH_PAGES_NATIVE").context("missing page reader")?;
        let bundle = bundle(std::fs::read(path)?, "reader", "graph.get")?;
        let pin = release_manifest_identity(&bundle.record().manifest);
        let query = "search:café";
        let ids: Vec<_> = (0..5).map(|i| cid(&[i])).collect();
        let snapshot = graph_pages::Snapshot::pin(query, ids.clone(), 5)?;
        let object = snapshot.reference();
        let input = serde_json::json!({"ref":object, "query":query}).to_string();
        let host = launch(&bundle, &pin, &input);
        let manifest = bundle.manifest();
        let mut grant = graph_pages::Grant {
            snapshot: &snapshot,
            object,
            publisher: &manifest.author,
            app: &manifest.name,
            build_sha256: manifest.payload_sha256.as_deref().context("build")?,
            policy: "viewer-v1",
            visible: &|_| true,
            max_page: 2,
            limits: graph_reads::Limits {
                object: 1 << 20,
                in_flight: 1 << 20,
                bandwidth: 1 << 20,
                input: 1 << 20,
                output: 1 << 20,
                effects: 3,
            },
        };
        let (live, journal) = NativeProgram::dispatch_graph_pages(&host, &grant, None)?;
        assert_eq!(serde_json::from_str::<Vec<String>>(&live.view)?, ids);
        grant.limits.bandwidth = 0;
        let replay = Some((&journal, live.receipt.as_str()));
        let (offline, played) = NativeProgram::dispatch_graph_pages(&host, &grant, replay)?;
        assert_eq!(played.bandwidth, 0);
        assert_eq!(live.view, offline.view);
        assert_eq!(live.snapshot, offline.snapshot);
        assert_eq!(live.receipt, offline.receipt);
        grant.limits.effects = 2;
        assert!(NativeProgram::dispatch_graph_pages(&host, &grant, replay).is_err());
        grant.limits.effects = 3;
        let last = Cell::new(false);
        let visible = |id: &str| {
            if id == ids[4] {
                last.set(true);
            }
            !last.get() || id != ids[0]
        };
        grant.visible = &visible;
        assert!(NativeProgram::dispatch_graph_pages(&host, &grant, replay).is_err());
        assert!(last.get());
        Ok(())
    }
}
