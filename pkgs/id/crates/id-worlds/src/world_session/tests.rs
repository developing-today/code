#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;
    use tokio::sync::mpsc;

    use ed25519_dalek::{Signer, SigningKey};
    use iroh_blobs::api::Store;

    use super::*;
    use crate::directory::{Actor, Level, Member};
    use crate::directory_auth::sign_request;
    use crate::world::{
        Participant, WorldCore, WorldEvent, WorldEventKind, WorldHandle, WorldLimits, WorldScopes,
        hex_encode, unix_ms,
    };
    use crate::world_compile::Compiler;
    use crate::world_hub::WorldHub;
    use crate::world_session::*;
    use crate::world_store::FileJournal;
    use std::collections::BTreeSet;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    const SESSION_FRAME_TIMEOUT: Duration = Duration::from_secs(60);

    #[derive(Debug)]
    struct DenyEnvelopeBoundary(Arc<AtomicUsize>);

    impl id_sync::envelope_net::EnvelopeBoundaryGate for DenyEnvelopeBoundary {
        fn check_envelope(
            &self,
            _: &str,
            _: Option<&str>,
        ) -> id_core::boundary_surfaces::FrameworkOutcome {
            self.0.fetch_add(1, Ordering::SeqCst);
            id_core::boundary_surfaces::FrameworkOutcome::Deny {
                placement: Vec::new(),
                assurance: Vec::new(),
            }
        }
    }

    #[derive(Debug)]
    struct AllowIngressThenDenyCommit(Arc<AtomicUsize>);

    impl id_sync::envelope_net::EnvelopeBoundaryGate for AllowIngressThenDenyCommit {
        fn check_envelope(
            &self,
            _: &str,
            _: Option<&str>,
        ) -> id_core::boundary_surfaces::FrameworkOutcome {
            if self.0.fetch_add(1, Ordering::SeqCst) == 0 {
                id_core::boundary_surfaces::FrameworkOutcome::Allow
            } else {
                id_core::boundary_surfaces::FrameworkOutcome::Deny {
                    placement: Vec::new(),
                    assurance: Vec::new(),
                }
            }
        }
    }

    /// In-memory transport: tests push frames in and read frames out.
    struct ChannelIo {
        inbound: mpsc::Receiver<Inbound>,
        outbound: mpsc::Sender<String>,
        authenticated_caller_account: Option<String>,
        authenticated_caller_jurisdiction: Option<String>,
    }

    impl SessionIo for ChannelIo {
        async fn recv(&mut self) -> Inbound {
            self.inbound.recv().await.unwrap_or(Inbound::Closed)
        }
        async fn send(&mut self, frame: String) -> bool {
            self.outbound.send(frame).await.is_ok()
        }

        fn authenticated_caller_account(&self) -> Option<&str> {
            self.authenticated_caller_account.as_deref()
        }

        fn authenticated_caller_jurisdiction(&self) -> Option<&str> {
            self.authenticated_caller_jurisdiction.as_deref()
        }
    }

    struct StalledSendIo {
        inbound: std::collections::VecDeque<Inbound>,
        send_calls: usize,
    }

    impl SessionIo for StalledSendIo {
        async fn recv(&mut self) -> Inbound {
            self.inbound.pop_front().unwrap_or(Inbound::Closed)
        }

        async fn send(&mut self, _frame: String) -> bool {
            self.send_calls += 1;
            std::future::pending().await
        }
    }

    struct Peer {
        to_server: mpsc::Sender<Inbound>,
        from_server: mpsc::Receiver<String>,
        task: tokio::task::JoinHandle<()>,
    }

    impl Peer {
        fn connect(service: WorldService, config: SessionConfig) -> Self {
            Self::connect_hub(WorldHub::single(service), config)
        }

        fn connect_hub(hub: WorldHub, config: SessionConfig) -> Self {
            Self::connect_hub_with_account(hub, config, None)
        }

        fn connect_hub_with_account(
            hub: WorldHub,
            config: SessionConfig,
            authenticated_caller_account: Option<String>,
        ) -> Self {
            Self::connect_hub_with_context(hub, config, authenticated_caller_account, None)
        }

        fn connect_hub_with_context(
            hub: WorldHub,
            config: SessionConfig,
            authenticated_caller_account: Option<String>,
            authenticated_caller_jurisdiction: Option<String>,
        ) -> Self {
            let (to_server, inbound) = mpsc::channel(16);
            let (outbound, from_server) = mpsc::channel(64);
            let task = tokio::spawn(async move {
                let mut io = ChannelIo {
                    inbound,
                    outbound,
                    authenticated_caller_account,
                    authenticated_caller_jurisdiction,
                };
                run_session_with(&hub, &mut io, config).await;
            });
            Self {
                to_server,
                from_server,
                task,
            }
        }

        async fn say(&self, frame: serde_json::Value) {
            self.to_server
                .send(Inbound::Text(frame.to_string()))
                .await
                .unwrap();
        }

        /// Sends the frame text as given, so a test controls field order.
        async fn say_text(&self, text: &str) {
            self.to_server
                .send(Inbound::Text(text.to_owned()))
                .await
                .unwrap();
        }

        async fn next_text(&mut self) -> Option<String> {
            // An upload takes several seconds in a debug build, so 5 s was too
            // tight. The deadline still bounds a real hang.
            tokio::time::timeout(Duration::from_mins(1), self.from_server.recv())
                .await
                .expect("timed out waiting for a server frame")
        }

        async fn next(&mut self) -> Option<serde_json::Value> {
            self.next_text()
                .await
                .map(|frame| serde_json::from_str(&frame).unwrap())
        }

        async fn close(self) {
            let Self {
                to_server,
                from_server,
                task,
            } = self;
            let _ = to_server.send(Inbound::Closed).await;
            drop(from_server);
            task.await.unwrap();
        }
    }

    async fn admin_history(service: WorldService) -> (Vec<serde_json::Value>, serde_json::Value) {
        let mut admin = Peer::connect(service, SessionConfig::default());
        admin
            .say(serde_json::json!({
                "type": "event_history_admin",
                "admin_token": "admin",
            }))
            .await;
        let begin = admin.next().await.unwrap();
        assert_eq!(begin["type"], "event_history_begin");
        let event_count = usize::try_from(begin["event_count"].as_u64().unwrap()).unwrap();
        let mut events = Vec::with_capacity(event_count);
        for _ in 0..event_count {
            let frame = admin.next().await.unwrap();
            assert_eq!(frame["type"], "event_history_event");
            events.push(frame);
        }
        let records = admin.next().await.unwrap();
        assert_eq!(records["type"], "records");
        admin.close().await;
        (events, records)
    }

    /// A program that does nothing, for tests that only install one.
    struct NoProgram;

    impl crate::world::WorldProgram for NoProgram {}

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn authenticated_session_account_reaches_input_update_without_becoming_durable() {
        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm");
        let sandbox =
            crate::sandbox::Sandbox::compile(wasm, crate::sandbox::SandboxLimits::default())
                .unwrap();
        let mut instance = sandbox.instantiate(1).unwrap();
        let budget = Arc::new(crate::guest_burn::GuestBurnBudget::new(4));
        instance.set_charge_key("lobby".to_owned());
        instance.set_burn_budget(Arc::clone(&budget));
        let world = WorldHandle::spawn_with_program(
            WorldCore::new("lobby", WorldLimits::default()).unwrap(),
            Box::new(instance),
        );
        let (_, capability) = world.issue("Ada", WorldScopes::GUEST).await.unwrap();
        let peer = Peer::connect_hub_with_account(
            WorldHub::single(WorldService::new(world.clone(), None)),
            SessionConfig::default(),
            Some("acct-ada".to_owned()),
        );
        let mut peer = peer;
        peer.say(serde_json::json!({
            "type": "join",
            "capability": capability.expose(),
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");
        peer.say(serde_json::json!({
            "type": "input",
            "data_hex": "31",
        }))
        .await;
        // Oracle synchronization: a view can already have charged this
        // account. Wait for the input's committed event, not any admission.
        assert_eq!(next_reply(&mut peer).await["type"], "event");

        tokio::time::timeout(SESSION_FRAME_TIMEOUT, async {
            while budget
                .snapshot()
                .accounts
                .get("acct-ada")
                .is_none_or(|account| account.admitted == 0)
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("authenticated account receives the guest fuel charge");

        let event = world
            .events_after(capability.clone(), 0)
            .await
            .unwrap()
            .events
            .remove(0);
        let persisted = serde_json::to_value(event).unwrap();
        assert!(persisted.get("caller_account").is_none());
        assert!(persisted.get("authenticated_caller_account").is_none());
        let first = budget.snapshot();
        let ada_calls = first.accounts["acct-ada"].admitted;
        assert!(ada_calls > 0);
        assert!(first.accounts["acct-ada"].settled_fuel > 0);
        peer.close().await;

        // A capability-only session on the same world charges the world
        // bucket and does not inherit the previous connection's account.
        let (_, capability) = world.issue("Grace", WorldScopes::GUEST).await.unwrap();
        let mut peer = Peer::connect(
            WorldService::new(world.clone(), None),
            SessionConfig::default(),
        );
        peer.say(serde_json::json!({
            "type": "join",
            "capability": capability.expose(),
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");
        peer.say(serde_json::json!({
            "type": "input",
            "data_hex": "32",
        }))
        .await;
        assert_eq!(next_reply(&mut peer).await["type"], "event");
        tokio::time::timeout(SESSION_FRAME_TIMEOUT, async {
            while budget
                .snapshot()
                .accounts
                .get("lobby")
                .is_none_or(|account| account.admitted == 0)
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("capability-only input charges the world bucket");
        world.events_after(capability, 1).await.unwrap();
        let second = budget.snapshot();
        assert_eq!(second.accounts["acct-ada"].admitted, ada_calls);
        assert!(second.accounts["lobby"].admitted > 0);
        peer.close().await;
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn authenticated_session_account_reaches_view_charge() {
        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm");
        let sandbox =
            crate::sandbox::Sandbox::compile(wasm, crate::sandbox::SandboxLimits::default())
                .unwrap();
        let mut instance = sandbox.instantiate(1).unwrap();
        let budget = Arc::new(crate::guest_burn::GuestBurnBudget::new(4));
        instance.set_charge_key("lobby".to_owned());
        instance.set_burn_budget(Arc::clone(&budget));
        let world = WorldHandle::spawn_with_program(
            WorldCore::new("lobby", WorldLimits::default()).unwrap(),
            Box::new(instance),
        );
        let (_, capability) = world.issue("Ada", WorldScopes::GUEST).await.unwrap();
        let account_admissions_before = budget
            .snapshot()
            .accounts
            .get("acct-ada")
            .map_or(0, |account| account.admitted);
        let mut peer = Peer::connect_hub_with_account(
            WorldHub::single(WorldService::new(world, None)),
            SessionConfig::default(),
            Some("acct-ada".to_owned()),
        );
        peer.say(serde_json::json!({
            "type": "join",
            "capability": capability.expose(),
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");
        assert_eq!(peer.next().await.unwrap()["type"], "view");

        tokio::time::timeout(SESSION_FRAME_TIMEOUT, async {
            while budget
                .snapshot()
                .accounts
                .get("acct-ada")
                .is_none_or(|account| account.admitted <= account_admissions_before)
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("authenticated account receives the session view fuel charge");

        let snapshot = budget.snapshot();
        assert!(snapshot.accounts["acct-ada"].admitted > account_admissions_before);
        assert!(snapshot.accounts["acct-ada"].settled_fuel > 0);
        peer.close().await;
    }

    /// Publishes 1024 records of about 1 KiB, so one query needs several
    /// pages (the page budget is 768 KiB).
    struct Bulky;

    impl crate::world::WorldProgram for Bulky {
        fn records(&mut self) -> anyhow::Result<Option<String>> {
            let payload = "x".repeat(1024);
            let records: crate::world::Records = (0..1024)
                .map(|i| {
                    (
                        format!("key-{i:04}"),
                        serde_json::Value::from(payload.clone()),
                    )
                })
                .collect();
            Ok(Some(serde_json::to_string(&records)?))
        }
    }

    fn service_with_records(admin: Option<&str>) -> WorldService {
        WorldService::new(
            WorldHandle::spawn_with_program(
                WorldCore::new("lobby", WorldLimits::default()).unwrap(),
                Box::new(Bulky),
            ),
            admin.map(str::to_owned),
        )
    }

    fn service(admin: Option<&str>) -> WorldService {
        WorldService::new(
            WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap()),
            admin.map(str::to_owned),
        )
    }

    struct FormSessionProgram {
        token: Arc<std::sync::Mutex<Option<String>>>,
        results: Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
    }

    impl crate::world::WorldProgram for FormSessionProgram {
        fn wants(&mut self) -> anyhow::Result<Option<String>> {
            Ok(Some(
                serde_json::json!({
                    "requests": [{
                        "id": "present-1",
                        "cap": "form.present",
                        "args": {
                            "form_id": "session-form",
                            "form": {
                                "version": 1,
                                "form_id": "session-form",
                                "title": "Profile",
                                "fields": [{"kind":"text","id":"name","label":"Name","required":true,"max_length":32}],
                                "actions": [
                                    {"id":"submit","label":"Save"},
                                    {"id":"cancel","label":"Cancel","kind":"cancel"}
                                ]
                            }
                        }
                    }]
                })
                .to_string(),
            ))
        }

        fn update(&mut self, event: &WorldEvent) -> anyhow::Result<()> {
            let crate::world::WorldEventKind::System { event } = &event.kind else {
                return Ok(());
            };
            let value: serde_json::Value = serde_json::from_str(event)?;
            if value["cap"] == "result"
                && value["id"] == "present-1"
                && value["ok"] == true
                && let Some(token) = value["value"]["presentation_token"].as_str()
            {
                *self.token.lock().unwrap() = Some(token.to_owned());
            } else if value["cap"] == "form.result" {
                self.results.lock().unwrap().push(value);
            }
            Ok(())
        }

        fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
            let Some(token) = self.token.lock().unwrap().clone() else {
                return Ok(None);
            };
            Ok(Some(
                serde_json::json!({
                    "kind": "form",
                    "version": 1,
                    "form_id": "session-form",
                    "presentation_token": token,
                    "title": "Profile",
                    "fields": [{"kind":"text","id":"name","label":"Name","required":true,"max_length":32}],
                    "actions": [
                        {"id":"submit","label":"Save"},
                        {"id":"cancel","label":"Cancel","kind":"cancel"}
                    ]
                })
                .to_string(),
            ))
        }
    }

    #[tokio::test]
    async fn test_joined_form_result_frame_uses_session_auth_and_reaches_program() {
        let mut core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        core.ledger.set_granted(BTreeSet::from([
            "form.present".to_owned(),
            "form.result".to_owned(),
        ]));
        let form_token = Arc::new(std::sync::Mutex::new(None));
        let results = Arc::new(std::sync::Mutex::new(Vec::new()));
        let world = WorldHandle::spawn_with_device_manifest(
            core,
            Box::new(FormSessionProgram {
                token: Arc::clone(&form_token),
                results: Arc::clone(&results),
            }),
            Some(WorldHandle::host_device_manifest()),
        );
        let (_, capability) = world.issue("Ada", WorldScopes::GUEST).await.unwrap();
        let mut peer = Peer::connect(WorldService::new(world, None), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "join",
            "capability": capability.expose(),
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");
        let view = peer.next().await.unwrap();
        assert_eq!(view["type"], "view");
        assert_eq!(view["surface"]["kind"], "form");
        let presentation_token = view["surface"]["presentation_token"]
            .as_str()
            .unwrap()
            .to_owned();

        peer.say(serde_json::json!({
            "type": "form_result",
            "form_id": "session-form",
            "presentation_token": "00000000000000000000000000000000",
            "action": "submit",
            "values": {"name": "Ada"},
        }))
        .await;
        // View frames interleave freely with replies in a joined
        // session (#13200): read to the reply, not the next frame.
        let stale = next_reply(&mut peer).await;
        assert_eq!(stale["type"], "form_result_status");
        assert_eq!(stale["ok"], false);
        assert_eq!(stale["error"], "bad_args");
        assert_eq!(stale["reason"], "stale_presentation");
        assert!(results.lock().unwrap().is_empty());

        peer.say(serde_json::json!({
            "type": "form_result",
            "form_id": "session-form",
            "presentation_token": presentation_token,
            "action": "submit",
            "values": {"name": "Ada"},
        }))
        .await;
        let ack = next_reply(&mut peer).await;
        assert_eq!(ack["type"], "form_result_status");
        assert_eq!(ack["ok"], true);
        assert_eq!(results.lock().unwrap()[0]["values"]["name"], "Ada");
        peer.close().await;
    }

    #[tokio::test]
    async fn joined_blob_put_frame_stores_by_address_and_refuses_a_mismatch() {
        let mut core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        core.ledger
            .set_granted(BTreeSet::from(["blob.put".to_owned()]));
        let world = WorldHandle::spawn(core);
        let (_, capability) = world.issue("Ada", WorldScopes::GUEST).await.unwrap();
        let mut peer = Peer::connect(WorldService::new(world, None), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "join",
            "capability": capability.expose(),
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");

        let bytes = b"joined blob".to_vec();
        let hash = crate::world::blob_id(&bytes);
        peer.say(serde_json::json!({
            "type": "blob_put",
            "hash": hash,
            "data_base64": crate::world::blob_encode(&bytes),
        }))
        .await;
        let receipt = next_reply(&mut peer).await;
        assert_eq!(receipt["type"], "blob_stored");
        assert_eq!(receipt["hash"], serde_json::json!(hash));
        assert_eq!(receipt["size"], serde_json::json!(bytes.len()));

        peer.say(serde_json::json!({
            "type": "blob_put",
            "hash": "a".repeat(64),
            "data_base64": crate::world::blob_encode(b"other bytes"),
        }))
        .await;
        let refused = next_reply(&mut peer).await;
        assert_eq!(refused["type"], "error");
        // The refusal is coded and the session stays up (#32029).
        assert_eq!(refused["code"], "blob_put_failed");
        peer.say(serde_json::json!({
            "type": "blob_put",
            "hash": hash,
            "data_base64": crate::world::blob_encode(&bytes),
        }))
        .await;
        assert_eq!(next_reply(&mut peer).await["type"], "blob_stored");
        peer.close().await;
    }

    #[tokio::test]
    async fn form_retry_after_host_process_restart_returns_one_durable_response() {
        // Oracle: a synced journal receipt survives a real actor shutdown and
        // restore; the same capability/attempt returns the original response,
        // while changed values are refused without adding another receipt.
        let dir = tempfile::tempdir().unwrap();
        let journal_path = dir.path().join("journal.jsonl");
        let (capability, issued_revision) =
            submit_form_to_durable_host(&journal_path, None, None).await;
        retry_form_on_restored_host(&journal_path, &capability, issued_revision, None).await;
    }

    #[test]
    fn form_retry_across_separate_host_executables_returns_one_durable_response() {
        let dir = tempfile::tempdir().unwrap();
        let exe = std::env::current_exe().unwrap();
        let mut pids = Vec::new();
        for phase in ["submit", "retry"] {
            let output = std::process::Command::new(&exe)
                .args([
                    "--exact",
                    "world_session::tests::tests::form_restart_child_phase",
                    "--ignored",
                    "--nocapture",
                ])
                .env("ID_FORM_RESTART_FIXTURE_DIR", dir.path())
                .env("ID_FORM_RESTART_FIXTURE_PHASE", phase)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("1 passed; 0 failed"),
                "phase {phase} failed: {stdout} {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let marker = format!("ID_FORM_PROCESS_{phase}=");
            pids.push(
                stdout
                    .lines()
                    .find_map(|line| line.strip_prefix(&marker))
                    .expect("phase must report a completed process")
                    .parse::<u32>()
                    .unwrap(),
            );
        }
        assert_ne!(pids[0], pids[1]);
        assert!(!pids.contains(&std::process::id()));
        println!("ID_FORM_SEPARATE_HOST_PROCESSES_OK");
    }

    #[test]
    fn form_retry_after_abrupt_host_exit_keeps_one_durable_response() {
        use std::io::{BufRead as _, BufReader};
        use std::process::{Command, Stdio};

        let dir = tempfile::tempdir().unwrap();
        let exe = std::env::current_exe().unwrap();
        let command = |phase| {
            let mut cmd = Command::new(&exe);
            cmd.args([
                "--exact",
                "world_session::tests::tests::form_restart_child_phase",
                "--ignored",
                "--nocapture",
            ])
            .env("ID_FORM_RESTART_FIXTURE_DIR", dir.path())
            .env("ID_FORM_RESTART_FIXTURE_PHASE", phase);
            cmd
        };
        let mut original = command("crash").stdout(Stdio::piped()).spawn().unwrap();
        let output = original.stdout.take().unwrap();
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
        let reader = std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if line.contains("ID_FORM_COMMITTED_BEFORE_KILL") {
                    let _ = ready_tx.send(());
                    break;
                }
            }
        });
        let ready = ready_rx.recv_timeout(std::time::Duration::from_secs(20));
        let killed = original.kill();
        let status = original.wait().unwrap();
        reader.join().unwrap();
        ready.expect("first process did not commit before the deadline");
        killed.expect("first process must still be alive when killed");
        assert!(!status.success(), "first phase must not exit gracefully");

        let retry = command("retry").output().unwrap();
        let stdout = String::from_utf8_lossy(&retry.stdout);
        assert!(
            retry.status.success()
                && stdout.contains("1 passed; 0 failed")
                && stdout.contains("ID_FORM_PROCESS_retry="),
            "fresh process did not verify the receipt: {stdout} {}",
            String::from_utf8_lossy(&retry.stderr)
        );
        println!("ID_FORM_ABRUPT_HOST_RESTART_OK");
    }

    #[tokio::test]
    #[ignore = "internal subprocess phase; launched by the parent test"]
    async fn form_restart_child_phase() {
        let dir = std::path::PathBuf::from(
            std::env::var_os("ID_FORM_RESTART_FIXTURE_DIR").expect("fixture directory"),
        );
        let journal = dir.join("journal.jsonl");
        let attempt = dir.join("synthetic-attempt.json");
        let phase = std::env::var("ID_FORM_RESTART_FIXTURE_PHASE").expect("fixture phase");
        match phase.as_str() {
            "submit" => {
                let wire = submit_form_to_durable_host(&journal, None, None).await;
                std::fs::write(attempt, serde_json::to_vec(&wire).unwrap()).unwrap();
            }
            "crash" => {
                submit_form_to_durable_host(&journal, Some(&attempt), None).await;
                panic!("crash phase must never shut down normally");
            }
            "browser-submit" => {
                submit_form_to_durable_host(&journal, Some(&attempt), Some(&dir)).await;
                panic!("browser submit phase must wait for process replacement");
            }
            "browser-retry" => {
                let (capability, revision): (String, u64) =
                    serde_json::from_slice(&std::fs::read(attempt).unwrap()).unwrap();
                let frame = read_fixture_frame(&dir.join("retry.json")).await;
                retry_form_on_restored_host(&journal, &capability, revision, Some(frame)).await;
            }
            "retry" => {
                let (capability, revision): (String, u64) =
                    serde_json::from_slice(&std::fs::read(attempt).unwrap()).unwrap();
                retry_form_on_restored_host(&journal, &capability, revision, None).await;
            }
            _ => panic!("unknown fixture phase"),
        }
        println!("ID_FORM_PROCESS_{phase}={}", std::process::id());
    }

    async fn submit_form_to_durable_host(
        journal_path: &std::path::Path,
        crash_attempt_path: Option<&std::path::Path>,
        browser_dir: Option<&std::path::Path>,
    ) -> (String, u64) {
        let limits = WorldLimits::default();
        let (journal, _) = FileJournal::open(journal_path, "lobby").unwrap();
        let mut core = WorldCore::new("lobby", limits.clone()).unwrap();
        let form_caps = BTreeSet::from(["form.present".to_owned(), "form.result".to_owned()]);
        core.ledger.set_granted(form_caps.clone());

        let form_token = Arc::new(std::sync::Mutex::new(None));
        let results = Arc::new(std::sync::Mutex::new(Vec::new()));
        let world = WorldHandle::spawn_durable_with_device_manifest(
            core,
            Box::new(FormSessionProgram {
                token: Arc::clone(&form_token),
                results: Arc::clone(&results),
            }),
            Some(Box::new(journal)),
            Some(WorldHandle::host_device_manifest()),
        );
        let (_, capability) = world.issue("Ada", WorldScopes::GUEST).await.unwrap();
        let mut first = Peer::connect(
            WorldService::new(world.clone(), Some("admin".to_owned())),
            SessionConfig::default(),
        );
        first
            .say(serde_json::json!({
                "type": "join",
                "capability": capability.expose(),
            }))
            .await;
        assert_eq!(first.next().await.unwrap()["type"], "snapshot");
        let view = first.next().await.unwrap();
        assert_eq!(view["surface"]["kind"], "form");
        // Form documents that omit a revision use the version-one surface default.
        let issued_revision = view["surface"]["revision"].as_u64().unwrap_or(1);
        let presentation_token = view["surface"]["presentation_token"]
            .as_str()
            .unwrap()
            .to_owned();

        let submitted = if let Some(dir) = browser_dir {
            let mut surface = view["surface"].clone();
            surface["revision"] = issued_revision.into();
            let pending = dir.join("view.tmp");
            std::fs::write(&pending, serde_json::to_vec(&surface).unwrap()).unwrap();
            std::fs::rename(pending, dir.join("view.json")).unwrap();
            read_fixture_frame(&dir.join("submit.json")).await
        } else {
            serde_json::json!({
                "type": "form_result",
                "form_id": "session-form",
                "presentation_token": presentation_token,
                "attempt_id": "host-restart-attempt-0001",
                "revision": issued_revision,
                "action": "submit",
                "values": {"name": "Ada"},
            })
        };
        let attempt_id = submitted["attempt_id"].as_str().unwrap().to_owned();
        assert_eq!(submitted["values"]["name"], "Ada");
        first.say(submitted).await;
        let lost_ack = next_reply(&mut first).await;
        assert_eq!(lost_ack["type"], "form_result_status");
        assert_eq!(
            lost_ack["ok"], true,
            "fixture submission refused: {}",
            lost_ack["reason"]
        );
        assert_eq!(results.lock().unwrap().len(), 1);
        assert_eq!(results.lock().unwrap()[0]["attempt_id"], attempt_id);
        if let Some(attempt_path) = crash_attempt_path {
            // The harness keeps the synthetic client's retry input. It never
            // delivers the server's result frame to an external client.
            let wire = (capability.expose().to_string(), issued_revision);
            std::fs::write(attempt_path, serde_json::to_vec(&wire).unwrap()).unwrap();
            println!("ID_FORM_COMMITTED_BEFORE_KILL");
            std::io::Write::flush(&mut std::io::stdout()).unwrap();
            std::future::pending::<()>().await;
        }
        first.close().await;
        world.shutdown().await.unwrap();
        (capability.expose().to_string(), issued_revision)
    }

    async fn retry_form_on_restored_host(
        journal_path: &std::path::Path,
        capability: &str,
        issued_revision: u64,
        browser_frame: Option<serde_json::Value>,
    ) {
        let limits = WorldLimits::default();
        let form_caps = BTreeSet::from(["form.present".to_owned(), "form.result".to_owned()]);
        // The fixture client's capability and attempt survive; actor-local
        // pending forms do not. Open a fresh handle to the on-disk journal.
        let (journal, entries) = FileJournal::open(journal_path, "lobby").unwrap();
        fn is_form_receipt(event: &WorldEvent) -> bool {
            matches!(&event.kind, crate::world::WorldEventKind::System { event } if
                serde_json::from_str::<serde_json::Value>(event)
                    .is_ok_and(|event| event["cap"] == "form.result"))
        }
        let journal_count = entries.iter().filter(|entry| {
            matches!(entry, crate::world::JournalEntry::System { event } if is_form_receipt(event))
        }).count();
        let mut restored = WorldCore::restore("lobby", limits, entries).unwrap().core;
        assert_eq!(journal_count, 1);
        assert_eq!(
            restored
                .admin_history
                .iter()
                .filter(|event| is_form_receipt(event))
                .count(),
            1
        );
        restored.ledger.set_granted(form_caps);
        let restarted = WorldHandle::spawn_restored(
            restored,
            Box::new(NoProgram),
            Some(Box::new(journal)),
            Some(WorldHandle::host_device_manifest()),
        );
        let mut retry_peer = Peer::connect(
            WorldService::new(restarted.clone(), Some("admin".to_owned())),
            SessionConfig::default(),
        );
        retry_peer
            .say(serde_json::json!({
                "type": "join",
                "capability": capability,
            }))
            .await;
        assert_eq!(retry_peer.next().await.unwrap()["type"], "snapshot");

        let mut retried = browser_frame.unwrap_or_else(|| {
            serde_json::json!({
                "type": "form_result",
                "form_id": "session-form",
                "presentation_token": "00000000000000000000000000000000",
                "attempt_id": "host-restart-attempt-0001",
                "revision": issued_revision,
                "action": "submit",
                "values": {"name": "Ada"},
            })
        });
        let attempt_id = retried["attempt_id"].as_str().unwrap().to_owned();
        assert_eq!(retried["values"]["name"], "Ada");
        retry_peer.say(retried.clone()).await;
        let retry = next_reply(&mut retry_peer).await;
        assert_eq!(retry["type"], "form_result_status");
        assert_eq!(retry["ok"], true);
        assert_eq!(retry["attempt_id"], attempt_id);
        assert_eq!(retry["revision"], issued_revision);

        retried["values"]["name"] = "Grace".into();
        retry_peer.say(retried).await;
        let conflict = next_reply(&mut retry_peer).await;
        assert_eq!(conflict["type"], "form_result_status");
        assert_eq!(conflict["ok"], false);
        assert_eq!(conflict["reason"], "attempt_id_conflict");
        retry_peer.close().await;

        let (events, _) = admin_history(WorldService::new(
            restarted.clone(),
            Some("admin".to_owned()),
        ))
        .await;
        let form_events = events
            .iter()
            .filter_map(|frame| frame["event"]["kind"]["data"]["event"].as_str())
            .filter_map(|event| serde_json::from_str::<serde_json::Value>(event).ok())
            .filter(|event| event["cap"] == "form.result")
            .collect::<Vec<_>>();
        // Startup invalidates stale form views. This is a distinct
        // notification, not a second accepted submission receipt.
        let (invalidations, receipts): (Vec<_>, Vec<_>) = form_events
            .into_iter()
            .partition(|event| event["event"] == "invalidated");
        assert_eq!(invalidations.len(), 1);
        assert_eq!(invalidations[0]["reason"], "restarted");
        assert_eq!(receipts.len(), 1);
        assert_eq!(receipts[0]["attempt_id"], attempt_id);
        assert_eq!(receipts[0]["values"]["name"], "Ada");
        restarted.shutdown().await.unwrap();
    }

    async fn read_fixture_frame(path: &std::path::Path) -> serde_json::Value {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
        loop {
            match std::fs::read(path) {
                Ok(bytes) => return serde_json::from_slice(&bytes).unwrap(),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "browser frame timed out"
                    );
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                Err(error) => panic!("reading test-only browser frame: {error}"),
            }
        }
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn authenticated_session_account_reaches_form_result_without_becoming_durable() {
        // Oracle: the real sandbox's burn-budget deltas for an accepted joined
        // form result belong to the transport account, never the world bucket.
        // The host fixture supplies form UI; all updates/records run real Wasm.
        struct ChargedFormProgram {
            form: FormSessionProgram,
            guest: crate::sandbox::WorldInstance,
        }
        impl crate::world::WorldProgram for ChargedFormProgram {
            fn replace_caller_account(&mut self, account: Option<&str>) -> Option<String> {
                crate::world::WorldProgram::replace_caller_account(&mut self.guest, account)
            }
            fn update(&mut self, event: &WorldEvent) -> anyhow::Result<()> {
                crate::world::WorldProgram::update(&mut self.guest, event)?;
                crate::world::WorldProgram::update(&mut self.form, event)
            }
            fn records(&mut self) -> anyhow::Result<Option<String>> {
                crate::world::WorldProgram::records(&mut self.guest)
            }
            fn wants(&mut self) -> anyhow::Result<Option<String>> {
                crate::world::WorldProgram::wants(&mut self.form)
            }
            fn view(&mut self, viewer: &Participant) -> anyhow::Result<Option<String>> {
                crate::world::WorldProgram::view(&mut self.form, viewer)
            }
        }

        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm");
        let sandbox =
            crate::sandbox::Sandbox::compile(wasm, crate::sandbox::SandboxLimits::default())
                .unwrap();
        let mut guest = sandbox.instantiate(1).unwrap();
        let budget = Arc::new(crate::guest_burn::GuestBurnBudget::new(4));
        guest.set_charge_key("lobby".to_owned());
        guest.set_burn_budget(Arc::clone(&budget));
        let mut core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        core.ledger.set_granted(BTreeSet::from([
            "form.present".to_owned(),
            "form.result".to_owned(),
        ]));
        let results = Arc::new(std::sync::Mutex::new(Vec::new()));
        let world = WorldHandle::spawn_with_device_manifest(
            core,
            Box::new(ChargedFormProgram {
                form: FormSessionProgram {
                    token: Arc::new(std::sync::Mutex::new(None)),
                    results: Arc::clone(&results),
                },
                guest,
            }),
            Some(WorldHandle::host_device_manifest()),
        );
        let (_, capability) = world.issue("Ada", WorldScopes::GUEST).await.unwrap();
        let mut peer = Peer::connect_hub_with_account(
            WorldHub::single(WorldService::new(world.clone(), Some("admin".to_owned()))),
            SessionConfig::default(),
            Some("acct-ada".to_owned()),
        );
        peer.say(serde_json::json!({
            "type": "join", "capability": capability.expose(),
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");
        let view = peer.next().await.unwrap();
        assert_eq!(view["surface"]["kind"], "form");
        let before = budget.snapshot();
        peer.say(serde_json::json!({
            "type": "form_result",
            "form_id": "session-form",
            "presentation_token": view["surface"]["presentation_token"],
            "action": "submit",
            "values": {"name": "Ada"},
            // Client-supplied identity must not override the transport account.
            "caller_account": "acct-forged",
        }))
        .await;
        let ack = next_reply(&mut peer).await;
        assert_eq!(ack["type"], "form_result_status");
        assert_eq!(ack["ok"], true);
        assert_eq!(results.lock().unwrap()[0]["values"]["name"], "Ada");
        let after = budget.snapshot();
        let ada_before = before.accounts.get("acct-ada");
        assert!(after.accounts["acct-ada"].admitted > ada_before.map_or(0, |a| a.admitted));
        assert!(after.accounts["acct-ada"].settled_fuel > ada_before.map_or(0, |a| a.settled_fuel));
        assert_eq!(
            after.accounts["lobby"].admitted,
            before.accounts["lobby"].admitted
        );
        assert_eq!(
            after.accounts["lobby"].settled_fuel,
            before.accounts["lobby"].settled_fuel
        );
        assert!(!after.accounts.contains_key("acct-forged"));
        peer.close().await;
        let (events, _) = admin_history(WorldService::new(world, Some("admin".to_owned()))).await;
        let durable = serde_json::to_string(&events).unwrap();
        assert!(!durable.contains("acct-ada"));
        assert!(!durable.contains("acct-forged"));
    }

    #[tokio::test]
    async fn test_joined_form_cancel_result_frame_uses_session_auth_and_reaches_program() {
        let mut core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        core.ledger.set_granted(BTreeSet::from([
            "form.present".to_owned(),
            "form.result".to_owned(),
        ]));
        let form_token = Arc::new(std::sync::Mutex::new(None));
        let results = Arc::new(std::sync::Mutex::new(Vec::new()));
        let world = WorldHandle::spawn_with_device_manifest(
            core,
            Box::new(FormSessionProgram {
                token: Arc::clone(&form_token),
                results: Arc::clone(&results),
            }),
            Some(WorldHandle::host_device_manifest()),
        );
        let (_, capability) = world.issue("Ada", WorldScopes::GUEST).await.unwrap();
        let mut peer = Peer::connect(WorldService::new(world, None), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "join",
            "capability": capability.expose(),
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");
        let view = peer.next().await.unwrap();
        assert_eq!(view["type"], "view");
        let presentation_token = view["surface"]["presentation_token"]
            .as_str()
            .unwrap()
            .to_owned();

        peer.say(serde_json::json!({
            "type": "form_result",
            "form_id": "session-form",
            "presentation_token": presentation_token,
            "action": "cancel",
            "values": {},
        }))
        .await;
        let ack = next_reply(&mut peer).await;
        assert_eq!(ack["type"], "form_result_status");
        assert_eq!(ack["ok"], true);
        assert_eq!(results.lock().unwrap()[0]["action"], "cancel");
        peer.close().await;
    }

    #[derive(Default)]
    struct SessionFormGateState {
        input_received: bool,
        presentation_result: Option<serde_json::Value>,
    }

    struct SessionFormGateProgram {
        state: Arc<std::sync::Mutex<SessionFormGateState>>,
    }

    impl crate::world::WorldProgram for SessionFormGateProgram {
        fn wants(&mut self) -> anyhow::Result<Option<String>> {
            if !self.state.lock().unwrap().input_received {
                return Ok(None);
            }
            Ok(Some(
                serde_json::json!({
                    "requests": [{
                        "id": "present-from-session-input",
                        "cap": "form.present",
                        "args": {
                            "form_id": "session-gated-form",
                            "form": {
                                "version": 1,
                                "form_id": "session-gated-form",
                                "title": "Profile",
                                "fields": [{"kind":"text","id":"name","label":"Name","required":true,"max_length":32}],
                                "actions": [{"id":"submit","label":"Save"}]
                            }
                        }
                    }]
                })
                .to_string(),
            ))
        }

        fn update(&mut self, event: &WorldEvent) -> anyhow::Result<()> {
            match &event.kind {
                WorldEventKind::Input { .. } => {
                    self.state.lock().unwrap().input_received = true;
                }
                WorldEventKind::System { event } => {
                    let value: serde_json::Value = serde_json::from_str(event)?;
                    if value["id"] == "present-from-session-input" {
                        self.state.lock().unwrap().presentation_result = Some(value);
                    }
                }
                _ => {}
            }
            Ok(())
        }

        fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
            let state = self.state.lock().unwrap();
            let Some(result) = &state.presentation_result else {
                return Ok(None);
            };
            if result["ok"] == true {
                return Ok(Some(
                    serde_json::json!({
                        "kind": "form",
                        "version": 1,
                        "form_id": "session-gated-form",
                        "presentation_token": result["value"]["presentation_token"],
                        "title": "Profile",
                        "fields": [{"kind":"text","id":"name","label":"Name","required":true,"max_length":32}],
                        "actions": [{"id":"submit","label":"Save"}]
                    })
                    .to_string(),
                ));
            }
            Ok(Some(
                serde_json::json!({
                    "status": "refused",
                    "error": result["error"],
                    "reason": result["reason"],
                })
                .to_string(),
            ))
        }
    }

    async fn session_form_gate_view(device_input: serde_json::Value) -> serde_json::Value {
        let mut core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        core.ledger.set_granted(BTreeSet::from([
            "form.present".to_owned(),
            "form.result".to_owned(),
        ]));
        let state = Arc::new(std::sync::Mutex::new(SessionFormGateState::default()));
        let world = WorldHandle::spawn_with_device_manifest(
            core,
            Box::new(SessionFormGateProgram {
                state: Arc::clone(&state),
            }),
            Some(WorldHandle::host_device_manifest()),
        );
        let (_, capability) = world.issue("Ada", WorldScopes::GUEST).await.unwrap();
        let mut peer = Peer::connect(WorldService::new(world, None), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "join",
            "capability": capability.expose(),
            "device_input": device_input,
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");

        // The join's device_input is session metadata, carried by this
        // authenticated input into actor execution and form.present.
        peer.say(serde_json::json!({
            "type": "input",
            "data_hex": "00",
        }))
        .await;
        loop {
            let frame = peer.next().await.unwrap();
            if frame["type"] == "view" {
                peer.close().await;
                return serde_json::from_str(frame["data"].as_str().unwrap()).unwrap();
            }
        }
    }

    #[tokio::test]
    async fn joined_form_uses_capable_presenter_even_when_host_is_headless() {
        let view = session_form_gate_view(serde_json::json!({
            "keys": 128,
            "text_entry": "keyboard",
            "encoder": false,
            "pointer": true,
        }))
        .await;

        assert_eq!(view["kind"], "form");
        assert_eq!(view["form_id"], "session-gated-form");
    }

    #[tokio::test]
    async fn joined_form_refuses_presenter_without_text_entry() {
        let view = session_form_gate_view(serde_json::json!({
            "keys": 0,
            "text_entry": "none",
            "encoder": false,
            "pointer": false,
        }))
        .await;

        assert_eq!(view["status"], "refused");
        assert_eq!(view["error"], "bad_args");
        assert_eq!(view["reason"], "text_entry_unavailable");
    }

    #[tokio::test(start_paused = true)]
    async fn committed_event_burst_coalesces_views_but_keeps_event_frames_immediate() {
        // Match the 383-byte roc-grid 80x24 guest frame in the F11.9 baseline
        // table; this test compares the full JSON frames sent on the wire.
        const F11_9_ROC_GRID_FRAME_BYTES: usize = 383;
        struct ViewProgram;
        impl crate::world::WorldProgram for ViewProgram {
            fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
                Ok(Some("x".repeat(F11_9_ROC_GRID_FRAME_BYTES)))
            }
        }

        let world = WorldHandle::spawn_with_program(
            WorldCore::new("lobby", WorldLimits::default()).unwrap(),
            Box::new(ViewProgram),
        );
        let service = WorldService::new(world.clone(), None);
        let (_, viewer) = world.issue("viewer", WorldScopes::GUEST).await.unwrap();
        let (_, writer) = world.issue("writer", WorldScopes::GUEST).await.unwrap();
        let mut peer = Peer::connect(service, SessionConfig::default());
        peer.say(serde_json::json!({"type":"join","capability":viewer.expose()}))
            .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");
        assert_eq!(peer.next().await.unwrap()["type"], "view");

        for text in ["one", "two", "three"] {
            world.chat(writer.clone(), text).await.unwrap();
        }
        let mut latest_sequence = 0;
        let mut event_frame_bytes = 0;
        for _ in 0..3 {
            let frame = peer.next_text().await.unwrap();
            event_frame_bytes += frame.len();
            let event: serde_json::Value = serde_json::from_str(&frame).unwrap();
            assert_eq!(event["type"], "event");
            latest_sequence = event["event"]["sequence"].as_u64().unwrap();
        }
        assert!(
            peer.from_server.try_recv().is_err(),
            "no view before the window"
        );

        tokio::time::advance(VIEW_COALESCE_WINDOW).await;
        let view_frame = peer.next_text().await.unwrap();
        let view_frame_bytes = view_frame.len();
        let view: serde_json::Value = serde_json::from_str(&view_frame).unwrap();
        assert_eq!(view["type"], "view");
        assert_eq!(
            view["data"].as_str().unwrap().len(),
            F11_9_ROC_GRID_FRAME_BYTES
        );
        assert_eq!(view["sequence"].as_u64(), Some(latest_sequence));
        let batched_bytes = event_frame_bytes + view_frame_bytes;
        let unbatched_bytes = event_frame_bytes + 3 * view_frame_bytes;
        assert_eq!(unbatched_bytes - batched_bytes, 2 * view_frame_bytes);

        world.chat(writer, "after window").await.unwrap();
        let event = peer.next().await.unwrap();
        assert_eq!(event["type"], "event");
        let latest_sequence = event["event"]["sequence"].as_u64().unwrap();
        assert!(peer.from_server.try_recv().is_err());
        tokio::time::advance(VIEW_COALESCE_WINDOW).await;
        let view = peer.next().await.unwrap();
        assert_eq!(view["type"], "view");
        assert_eq!(view["sequence"].as_u64(), Some(latest_sequence));
    }

    #[tokio::test]
    async fn admin_history_is_admin_only_and_system_events_stay_off_join_streams() {
        struct Players;
        impl crate::world::WorldProgram for Players {
            fn wants(&mut self) -> anyhow::Result<Option<String>> {
                Ok(Some(
                    serde_json::json!({"v": 1, "subscribe": ["players"]}).to_string(),
                ))
            }
        }

        let mut core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        core.ledger
            .set_granted(std::collections::BTreeSet::from(["players".to_owned()]));
        let world = WorldHandle::spawn_with_program(core, Box::new(Players));
        let (_, capability) = world.issue("ann", WorldScopes::GUEST).await.unwrap();
        let service = WorldService::new(world.clone(), Some("admin".to_owned()));

        let mut joiner = Peer::connect(service.clone(), SessionConfig::default());
        joiner
            .say(serde_json::json!({
                "type": "join",
                "capability": capability.expose(),
            }))
            .await;
        assert_eq!(joiner.next().await.unwrap()["type"], "snapshot");
        assert!(
            tokio::time::timeout(Duration::from_millis(75), joiner.from_server.recv())
                .await
                .is_err(),
            "the join event must not enter the participant stream"
        );

        // A second session for this already-present participant, and closing
        // just that session, must not create extra presence journal entries.
        let mut repeat_joiner = Peer::connect(service.clone(), SessionConfig::default());
        repeat_joiner
            .say(serde_json::json!({
                "type": "join",
                "capability": capability.expose(),
            }))
            .await;
        assert_eq!(repeat_joiner.next().await.unwrap()["type"], "snapshot");
        repeat_joiner.close().await;

        let mut missing = Peer::connect(service.clone(), SessionConfig::default());
        missing
            .say(serde_json::json!({"type": "event_history_admin"}))
            .await;
        assert_eq!(missing.next().await.unwrap()["type"], "error");

        let mut denied = Peer::connect(service.clone(), SessionConfig::default());
        denied
            .say(serde_json::json!({
                "type": "event_history_admin",
                "admin_token": capability.expose(),
            }))
            .await;
        assert_eq!(denied.next().await.unwrap()["message"], "admin denied");

        world
            .input(capability.clone(), b"move".to_vec())
            .await
            .unwrap();
        let input = joiner.next().await.unwrap();
        assert_eq!(input["type"], "event");
        assert_eq!(input["event"]["kind"]["kind"], "input");

        // Closing the final Ann session emits exactly one last-presence event.
        joiner.close().await;
        let mut history = Vec::new();
        let mut records = serde_json::Value::Null;
        // PresenceGuard schedules the final decrement when its session ends;
        // retry the history snapshot until that actor command is observed.
        for _ in 0..100 {
            (history, records) = admin_history(service.clone()).await;
            if history.len() == 3 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(history.len(), 3, "one join, one input, and one final leave");
        let joined = &history[0];
        assert_eq!(joined["event"]["kind"]["kind"], "system");
        assert!(
            joined["event"]["kind"]["data"]["event"]
                .as_str()
                .unwrap()
                .contains("joined")
        );
        let input = &history[1];
        assert_eq!(input["event"]["kind"]["kind"], "input");
        let left = &history[2];
        assert_eq!(left["event"]["kind"]["kind"], "system");
        let left_event: serde_json::Value =
            serde_json::from_str(left["event"]["kind"]["data"]["event"].as_str().unwrap()).unwrap();
        assert_eq!(left_event["event"], "left");
        assert_eq!(left_event["participant"]["name"], "ann");
        assert_eq!(records["sequence"], 1);
    }

    #[tokio::test]
    async fn cloned_service_allocates_distinct_ids_for_connections() {
        let service = service(None);
        let another_connection = service.clone();

        assert!(service.next_session_id() != another_connection.next_session_id());
    }

    #[tokio::test]
    async fn execution_profile_change_is_admin_only_and_does_not_replace_live_program() {
        struct MarkerProgram;
        impl crate::world::WorldProgram for MarkerProgram {
            fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
                Ok(Some("existing instance".to_owned()))
            }
        }

        let world = WorldHandle::spawn_with_program(
            WorldCore::new("lobby", WorldLimits::default()).unwrap(),
            Box::new(MarkerProgram),
        );
        let service = WorldService::new(world.clone(), Some("admin".to_owned()));
        let requested = crate::world_limits::WorldExecutionProfile {
            wasm_fuel: Some(1000),
            ..Default::default()
        };
        assert!(
            service
                .set_execution_profile(Some("wrong"), requested)
                .await
                .is_err()
        );
        assert_eq!(
            world.execution_profile().await.unwrap(),
            crate::world_limits::WorldExecutionProfile::default()
        );

        let update = service
            .set_execution_profile(Some("admin"), requested)
            .await
            .unwrap();
        assert_eq!(update.requested, requested);
        assert!(update.applies_on_next_program_install_or_process_restart);
        let (_, token) = world.issue("guest", WorldScopes::GUEST).await.unwrap();
        assert_eq!(
            world.view(token).await.unwrap().as_deref(),
            Some("existing instance"),
            "updating the profile must not replace or mutate the running program"
        );
    }

    #[tokio::test]
    async fn execution_profile_protocol_returns_the_deferred_application_notice() {
        let service = service(Some("admin"));
        let mut peer = Peer::connect(service, SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "set_execution_profile",
            "admin_token": "admin",
            "profile": {"wasm_fuel": 1234},
        }))
        .await;
        let response = peer.next().await.unwrap();
        assert_eq!(response["type"], "execution_profile");
        assert_eq!(response["update"]["requested"]["wasm_fuel"], 1234);
        assert_eq!(
            response["update"]["applies_on_next_program_install_or_process_restart"],
            true
        );
        assert!(
            response["message"]
                .as_str()
                .unwrap()
                .contains("not to the running instance")
        );
    }

    #[tokio::test]
    async fn capacity_metrics_frame_reports_host_metrics_and_overload_state() {
        // F11.7 slice 1: after a scripted session (invite, join, input),
        // the `metrics` frame reads back every host metric `id world
        // stats` surfaces.
        let svc = service(Some("admin"));
        let hub = WorldHub::single(svc.clone());
        let mut host = Peer::connect_hub(hub.clone(), SessionConfig::default());
        host.say(serde_json::json!({
            "type": "invite",
            "admin_token": "admin",
            "display_name": "player",
            "role": "player",
        }))
        .await;
        let capability = host.next().await.unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();

        // A capability that does not join is refused, like `info`.
        let mut stranger = Peer::connect_hub(hub.clone(), SessionConfig::default());
        stranger
            .say(serde_json::json!({"type":"metrics","capability":"bogus"}))
            .await;
        assert_eq!(stranger.next().await.unwrap()["type"], "error");

        let mut player = Peer::connect_hub(hub.clone(), SessionConfig::default());
        player
            .say(serde_json::json!({"type":"join","capability":capability}))
            .await;
        assert_eq!(player.next().await.unwrap()["type"], "snapshot");
        player
            .say(serde_json::json!({"type":"input","data_hex":"6c"}))
            .await;
        let _ = player.next().await;

        let mut reader = Peer::connect_hub(hub.clone(), SessionConfig::default());
        reader
            .say(serde_json::json!({"type":"metrics","capability":capability}))
            .await;
        let reply = reader.next().await.unwrap();
        assert_eq!(reply["type"], "metrics", "{reply}");
        let metrics = &reply["metrics"];
        assert!(
            metrics["commands_total"].as_u64().unwrap() > 0,
            "actor commands were handled: {metrics}"
        );
        assert_eq!(
            metrics["command_latency"]["count"], metrics["commands_total"],
            "every handled command lands in the latency histogram: {metrics}"
        );
        // This world is in-memory: no journal, so appends and checkpoints
        // read as a present, empty metric rather than a missing one.
        assert_eq!(metrics["journal_appends_total"], 0, "{metrics}");
        assert_eq!(metrics["journal_append_latency"]["count"], 0, "{metrics}");
        assert_eq!(metrics["checkpoints_total"], 0, "{metrics}");
        assert_eq!(metrics["checkpoint_duration"]["count"], 0, "{metrics}");
        assert!(
            metrics["frame_bytes_total"].as_u64().unwrap() > 0,
            "session frames were metered: {metrics}"
        );
        assert_eq!(
            metrics["sessions"], 1,
            "the joined player is one live session: {metrics}"
        );
        assert!(metrics["actor_queue_depth"].is_u64(), "{metrics}");
        assert!(metrics["actor_queue_depth_max"].is_u64(), "{metrics}");
        assert!(
            metrics["host_capacity"].is_object(),
            "world stats must include the hub's host-wide snapshot: {metrics}"
        );
        assert_eq!(metrics["overload"]["policy_version"], 1, "{metrics}");
        assert!(
            matches!(
                metrics["overload"]["level"].as_str(),
                Some("healthy" | "warning" | "critical")
            ),
            "a hot world with no queued host work does not refuse guest work: {metrics}"
        );
        assert_eq!(
            metrics["overload"]["actions"]["refuse_new_guest_work"], false,
            "a healthy host does not refuse guest work: {metrics}"
        );
        assert_eq!(metrics["host_capacity"]["active_worlds"], 1, "{metrics}");
        // The invite-only host phase and the rejected stranger are not
        // active world leases at this snapshot. The joined player and the
        // authorized metrics reader are the two live leases.
        assert_eq!(metrics["host_capacity"]["sessions"], 2, "{metrics}");
        assert!(
            metrics["host_capacity"]["outbound"]["delivered_frames"]
                .as_u64()
                .is_some_and(|frames| frames > 0),
            "hub aggregate includes delivered frame totals: {metrics}"
        );
        assert!(
            metrics["host_capacity"]["durable_append_latency"]["count"].is_u64(),
            "host durable-write histogram is present: {metrics}"
        );
        let session_metrics = metrics["outbound_sessions"]
            .as_array()
            .expect("world stats includes bounded per-session outbound metrics");
        assert!(
            !session_metrics.is_empty(),
            "the live stats reader contributes a session snapshot: {metrics}"
        );
        assert!(
            session_metrics.iter().all(|session| {
                session["queued_bytes"].is_u64()
                    && session["oldest_queued_age_ms"].is_u64()
                    && session["delivered_frames"].is_u64()
                    && session.get("participant_id").is_none()
                    && session.get("session_id").is_none()
            }),
            "per-session metrics are bounded numeric snapshots without identities: {metrics}"
        );
        assert_eq!(
            metrics["host_capacity"]["outbound_sessions_count"],
            session_metrics.len(),
            "the host aggregate counts the per-session snapshots: {metrics}"
        );
    }

    /// Read frames until a non-snapshot/non-view reply arrives.
    async fn next_reply(peer: &mut Peer) -> serde_json::Value {
        loop {
            let frame = peer.next().await.unwrap();
            if frame["type"] != "snapshot" && frame["type"] != "view" {
                return frame;
            }
        }
    }

    #[tokio::test]
    async fn joined_metrics_frame_is_refused_after_revocation() {
        // #1506: the joined-phase metrics handler must capability-check
        // like the query phase — a revoked participant keeps no metrics
        // access even if the frame beats the revocation broadcast.
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let svc = WorldService::new(world.clone(), Some("admin".to_owned()));
        let (participant, token) = world.issue("player", WorldScopes::GUEST).await.unwrap();
        let cap = token.expose().to_owned();

        let mut player = Peer::connect(svc.clone(), SessionConfig::default());
        player
            .say(serde_json::json!({"type":"join","capability":cap}))
            .await;
        assert_eq!(player.next().await.unwrap()["type"], "snapshot");

        // While the capability is live, a joined metrics frame is served.
        player
            .say(serde_json::json!({"type":"metrics","capability":cap}))
            .await;
        assert_eq!(next_reply(&mut player).await["type"], "metrics");

        // Queue the frame, then revoke: whichever the session loop
        // processes first — the frame (gate refuses: "join denied") or
        // the revocation broadcast (session closes) — the reply is an
        // error, never metrics.
        player
            .say(serde_json::json!({"type":"metrics","capability":cap}))
            .await;
        assert!(world.revoke(participant.id).await.unwrap());
        let reply = next_reply(&mut player).await;
        assert_eq!(
            reply["type"], "error",
            "revoked metrics must be refused: {reply}"
        );
    }

    #[tokio::test]
    async fn joined_caps_frame_is_refused_after_revocation() {
        // #1506 (same pass): the joined-phase caps handler has the same
        // token-less shape and gets the same participant gate.
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let svc = WorldService::new(world.clone(), Some("admin".to_owned()));
        let (participant, token) = world.issue("player", WorldScopes::GUEST).await.unwrap();
        let cap = token.expose().to_owned();

        let mut player = Peer::connect(svc.clone(), SessionConfig::default());
        player
            .say(serde_json::json!({"type":"join","capability":cap}))
            .await;
        assert_eq!(player.next().await.unwrap()["type"], "snapshot");

        player
            .say(serde_json::json!({"type":"caps","capability":cap}))
            .await;
        assert_eq!(next_reply(&mut player).await["type"], "caps");

        // Queued-frame-then-revoke, as in the metrics test above.
        player
            .say(serde_json::json!({"type":"caps","capability":cap}))
            .await;
        assert!(world.revoke(participant.id).await.unwrap());
        let reply = next_reply(&mut player).await;
        assert_eq!(
            reply["type"], "error",
            "revoked caps must be refused: {reply}"
        );
    }

    #[tokio::test]
    async fn caps_ceiling_is_admin_only_and_applies_at_once() {
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let service = WorldService::new(world.clone(), Some("admin".to_owned()));
        let full = world.caps_report().await.unwrap().ceiling;
        assert!(
            service
                .set_caps_ceiling(Some("wrong"), vec!["time.now".to_owned()])
                .await
                .is_err()
        );
        assert!(
            service
                .set_caps_ceiling(None, vec!["time.now".to_owned()])
                .await
                .is_err()
        );
        assert_eq!(
            world.caps_report().await.unwrap().ceiling,
            full,
            "a refused change changes nothing"
        );

        let report = service
            .set_caps_ceiling(Some("admin"), vec!["time.now".to_owned()])
            .await
            .unwrap();
        assert_eq!(report.ceiling, vec!["time.now".to_owned()]);
        assert_eq!(
            world.caps_report().await.unwrap().ceiling,
            vec!["time.now".to_owned()]
        );
    }

    #[tokio::test]
    async fn caps_ceiling_protocol_round_trips_and_says_it_applies_now() {
        let mut peer = Peer::connect(service(Some("admin")), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "set_caps_ceiling",
            "admin_token": "admin",
            "ceiling": ["time.now"],
        }))
        .await;
        let response = peer.next().await.unwrap();
        assert_eq!(response["type"], "caps_ceiling");
        assert_eq!(
            response["report"]["ceiling"],
            serde_json::json!(["time.now"])
        );
        assert!(
            response["message"]
                .as_str()
                .unwrap()
                .contains("applies immediately")
        );

        let mut peer = Peer::connect(service(Some("admin")), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "set_caps_ceiling",
            "admin_token": "wrong",
            "ceiling": [],
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["type"], "error");

        let mut peer = Peer::connect(service(Some("admin")), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "set_caps_ceiling",
            "admin_token": "admin",
            "ceiling": ["*"],
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["type"], "error");
    }

    #[tokio::test]
    async fn manifest_schedules_are_admin_only_and_replace() {
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let service = WorldService::new(world.clone(), Some("admin".to_owned()));
        let at = unix_ms() + 60_000;
        assert!(
            service
                .set_schedule(Some("wrong"), "nap".to_owned(), at)
                .await
                .is_err()
        );
        assert!(
            service
                .set_schedule(None, "nap".to_owned(), at)
                .await
                .is_err()
        );
        assert!(
            world.manifest_state().await.unwrap().1.is_empty(),
            "a refused change changes nothing"
        );

        let schedules = service
            .set_schedule(Some("admin"), "nap".to_owned(), at)
            .await
            .unwrap();
        assert_eq!(
            schedules,
            std::collections::BTreeMap::from([("nap".to_owned(), at)])
        );
        // Re-setting the same id replaces its fire time: that is how a
        // manifest reconciles a schedule whose time drifted.
        let later = at + 60_000;
        let schedules = service
            .set_schedule(Some("admin"), "nap".to_owned(), later)
            .await
            .unwrap();
        assert_eq!(
            schedules,
            std::collections::BTreeMap::from([("nap".to_owned(), later)])
        );
        let (seed, schedules) = world.manifest_state().await.unwrap();
        assert_eq!(seed, 0, "no install yet, so no install seed");
        assert_eq!(schedules.get("nap"), Some(&later));

        let schedules = service
            .cancel_schedule(Some("admin"), "nap".to_owned())
            .await
            .unwrap();
        assert!(schedules.is_empty());
        // Cancelling an absent id is a no-op, not an error.
        assert!(
            service
                .cancel_schedule(Some("admin"), "nap".to_owned())
                .await
                .unwrap()
                .is_empty()
        );
    }

    /// #807: a module saved only in the module directory (the native
    /// install path never pins blobs) is still retrievable by hash for an
    /// admin reconciling a manifest, and an unknown hash is refused.
    #[tokio::test]
    async fn stored_module_bytes_fall_back_to_the_module_directory() {
        let dir =
            std::env::temp_dir().join(format!("id-stored-module-test-{}", std::process::id()));
        let modules = crate::world_store::ModuleDir::new(dir.clone());
        let bytes: &[u8] = b"native-module-bytes";
        let hash = modules.save(bytes).unwrap();

        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let service = WorldService::new(world, Some("admin".to_owned())).with_module_dir(modules);
        assert_eq!(service.stored_module_bytes(&hash).await.unwrap(), bytes);
        assert!(service.stored_module_bytes(&"0".repeat(64)).await.is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// PR #4708 Codex P2: a read-only replica clears its blob store so
    /// uploads stay refused, which also removed the only source
    /// `module_bytes` would serve from, so an authorized `DownloadModule`
    /// always returned "module bytes are unavailable". The restored
    /// module lives in the module directory; `module_bytes` falls back
    /// to it while uploads stay refused (no blob store to pin into).
    #[tokio::test]
    async fn module_bytes_fall_back_to_the_module_directory_without_blobs() {
        let dir = std::env::temp_dir().join(format!("id-module-bytes-test-{}", std::process::id()));
        let modules = crate::world_store::ModuleDir::new(dir.clone());
        let bytes: &[u8] = b"restored-module-bytes";
        let hash = modules.save(bytes).unwrap();

        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        // No blob store attached, as on a replica; `adopt_module` then
        // only advertises the hash, exactly like the replica restore path.
        let service = WorldService::new(world, Some("admin".to_owned())).with_module_dir(modules);
        service.adopt_module(bytes.to_vec()).await.unwrap();
        assert_eq!(
            service.active_module_hash().await.as_deref(),
            Some(hash.as_str())
        );
        assert_eq!(service.module_bytes(&hash).await.unwrap(), bytes);
        assert!(service.module_bytes(&"0".repeat(64)).await.is_err());
        std::fs::remove_dir_all(&dir).ok();
    }

    /// #8546: the active-install query reports exactly the provenance the
    /// install recorded — nothing before an install, `Artifact` for a raw
    /// upload, the bundle record for a sideloaded bundle — and an adopted
    /// (restored) module reports the record its world journaled, or none
    /// when the world records no install for those bytes.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn active_install_query_reports_the_recorded_provenance() {
        use crate::program_bundle::{ProgramSpec, export};
        use iroh_blobs::store::mem::MemStore;

        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let hash = module_hash(&wasm);
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let service = WorldService::new(world, Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into());

        assert_eq!(service.active_module_provenance().await, None);
        assert_eq!(service.active_bundle_provenance().await, None);

        service
            .install_wasm(Some("admin"), wasm.clone(), 1, &hash)
            .await
            .expect("raw install");
        assert_eq!(
            service.active_module_provenance().await,
            Some(crate::world::ModuleProvenance::Artifact)
        );
        assert_eq!(service.active_bundle_provenance().await, None);

        let author = SigningKey::from_bytes(&[43; 32]);
        let bundle = export(
            wasm.clone(),
            ProgramSpec {
                name: "counter",
                version: 1,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &author,
        )
        .unwrap();
        let trusted = WorldService::new(
            WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap()),
            Some("admin".to_owned()),
        )
        .with_blob_store(MemStore::new().into())
        .with_module_trust_keys(vec![author.verifying_key().to_bytes()]);
        trusted
            .install_bundle(Some("admin"), &bundle.to_bytes(), 5)
            .await
            .expect("bundle install");
        // The install records the trust decision it made on the bundle's
        // signature (#19253), so the active record carries it.
        let mut recorded = bundle.provenance();
        recorded.publisher_trust = Some(crate::world::TrustDecision {
            basis: crate::world::TrustBasis::SignatureVerified,
            publisher: Some(recorded.program.author.clone()),
        });
        assert_eq!(
            trusted.active_module_provenance().await,
            Some(crate::world::ModuleProvenance::Bundle(recorded.clone()))
        );
        assert_eq!(
            trusted.active_bundle_provenance().await,
            Some(recorded.clone())
        );

        // A service that did not observe the install (as after a restart)
        // adopts the active bytes with the record the world journaled.
        let restarted = WorldService::new(trusted.world().clone(), Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into());
        restarted.adopt_module(wasm.clone()).await.unwrap();
        assert_eq!(restarted.active_bundle_provenance().await, Some(recorded));

        // Bytes the world does not record as its active install carry no
        // record at all.
        let fresh = WorldService::new(
            WorldHandle::spawn(WorldCore::new("fresh", WorldLimits::default()).unwrap()),
            Some("admin".to_owned()),
        )
        .with_blob_store(MemStore::new().into());
        fresh.adopt_module(wasm).await.unwrap();
        assert_eq!(fresh.active_module_provenance().await, None);
        assert_eq!(fresh.active_bundle_provenance().await, None);
    }

    #[tokio::test]
    async fn schedule_and_world_state_frames_round_trip_and_hide_the_seed() {
        let svc = service(Some("admin"));
        let world = svc.world().clone();
        let (_, guest) = world.issue("ada", WorldScopes::GUEST).await.unwrap();
        let cap = guest.expose().to_owned();
        world
            .install_program("ab".repeat(32), 4242, Box::new(NoProgram))
            .await
            .unwrap();
        let at = unix_ms() + 60_000;

        let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "set_schedule",
            "admin_token": "admin",
            "id": "nap",
            "at_ms": at,
        }))
        .await;
        let response = peer.next().await.unwrap();
        assert_eq!(response["type"], "schedules");
        assert_eq!(response["schedules"], serde_json::json!({"nap": at}));

        let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "set_schedule",
            "admin_token": "wrong",
            "id": "nap",
            "at_ms": at,
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["type"], "error");

        // A capability reader sees the schedules but never the seed (#240).
        let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
        peer.say(serde_json::json!({"type": "world_state", "capability": cap}))
            .await;
        let response = peer.next().await.unwrap();
        assert_eq!(response["type"], "world_state");
        assert_eq!(response["seed"], serde_json::Value::Null);
        assert_eq!(response["schedules"], serde_json::json!({"nap": at}));

        // The admin reader sees the real install seed.
        let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
        peer.say(serde_json::json!({"type": "world_state", "admin_token": "admin"}))
            .await;
        let response = peer.next().await.unwrap();
        assert_eq!(response["type"], "world_state");
        assert_eq!(response["seed"], 4242);
        assert_eq!(response["schedules"], serde_json::json!({"nap": at}));

        // No credential at all is refused.
        let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
        peer.say(serde_json::json!({"type": "world_state"})).await;
        assert_eq!(peer.next().await.unwrap()["type"], "error");

        let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "cancel_schedule",
            "admin_token": "admin",
            "id": "nap",
        }))
        .await;
        let response = peer.next().await.unwrap();
        assert_eq!(response["type"], "schedules");
        assert_eq!(response["schedules"], serde_json::json!({}));
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn source_compile_sees_the_effective_list_not_the_raw_grants() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("platform.roc"), "x").unwrap();
        std::fs::create_dir_all(root.path().join("targets/wasm32")).unwrap();
        std::fs::write(root.path().join("targets/wasm32/host.wasm"), b"\0asm").unwrap();
        std::fs::write(root.path().join("Key.roc"), "module []\n").unwrap();
        std::fs::write(root.path().join("Screen.roc"), "module []\n").unwrap();
        let compiler =
            Compiler::new(root.path().to_path_buf(), "/nonexistent/roc".to_owned()).unwrap();
        let svc = service(Some("admin")).with_compiler(compiler);
        svc.world()
            .update_caps(vec!["*".to_owned()], Vec::new())
            .await
            .unwrap();
        let spec = CompileSpec {
            files: vec![(
                "main.roc".to_owned(),
                "import pf.Screen\napp [x] {}".to_owned(),
            )],
            seed: 1,
            native: false,
        };

        svc.set_caps_ceiling(Some("admin"), vec!["Key".to_owned()])
            .await
            .unwrap();
        let error = svc
            .compile_and_install(Some("admin"), &spec)
            .await
            .unwrap_err();
        assert!(error.contains("main.roc imports Screen"), "{error}");

        // Inside the ceiling the same import passes the gate and reaches the
        // compiler, which is not installed here.
        svc.set_caps_ceiling(Some("admin"), vec!["Key".to_owned(), "Screen".to_owned()])
            .await
            .unwrap();
        let error = svc
            .compile_and_install(Some("admin"), &spec)
            .await
            .unwrap_err();
        assert!(!error.contains("imports Screen"), "{error}");
    }

    struct FixedScreen;

    impl crate::world::WorldProgram for FixedScreen {
        fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
            Ok(Some(
                r#"{"kind":"screen","version":1,"width":4,"height":2,"rows":["界ab","wxyz"]}"#
                    .to_owned(),
            ))
        }
    }

    #[tokio::test]
    async fn viewport_is_session_local_and_never_advances_the_world_sequence() {
        let world = WorldHandle::spawn_with_program(
            WorldCore::new("lobby", WorldLimits::default()).unwrap(),
            Box::new(FixedScreen),
        );
        let svc = WorldService::new(world.clone(), None);
        let scopes = WorldScopes::from_names(["join", "input"]).unwrap();
        let (_, capability) = world.issue("player".to_owned(), scopes).await.unwrap();
        let mut peer = Peer::connect(svc, SessionConfig::default());
        peer.say(serde_json::json!({"type":"join","capability":capability.expose()}))
            .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");
        assert_eq!(peer.next().await.unwrap()["type"], "view");
        let sequence = world
            .snapshot(capability.clone())
            .await
            .unwrap()
            .current_sequence;

        peer.say(serde_json::json!({"type":"resize","width":1,"height":1}))
            .await;
        let view = peer.next().await.unwrap();
        assert_eq!(view["type"], "view");
        assert_eq!(view["surface"]["width"], 1);
        assert_eq!(view["surface"]["height"], 1);
        assert_eq!(view["surface"]["cells"][0]["symbol"], " ");
        assert_eq!(
            world.snapshot(capability).await.unwrap().current_sequence,
            sequence
        );
    }

    /// A server with Ann and Bo as friends and no outbox. When `bo_home_is_remote`,
    /// Bo's artifacts are held on another server, so removing Bo must be sent.
    async fn friends_without_outbox(
        bo_home_is_remote: bool,
    ) -> (WorldService, crate::directory_auth::Caller, String) {
        let mut core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        let (ann_secret, _) = core.directory_mut().sign_up("Ann").unwrap();
        let (bo_secret, _) = core.directory_mut().sign_up("Bo").unwrap();
        let ann_id = core.directory().account_for(&ann_secret).unwrap();
        let bo_id = core.directory().account_for(&bo_secret).unwrap();
        if bo_home_is_remote {
            let home = crate::artifact::HomeServer {
                endpoint: iroh::SecretKey::from_bytes(&[5; 32]).public().to_string(),
                world_id: "home".to_owned(),
            };
            core.directory_mut()
                .declare_home(&bo_secret, vec![home])
                .unwrap();
        }
        let svc = WorldService::new(WorldHandle::spawn(core), None);
        let ann = crate::directory_auth::Caller::from_secret(&ann_secret);
        let bo = crate::directory_auth::Caller::from_secret(&bo_secret);
        svc.directory(
            ann.clone(),
            crate::directory_view::DirectoryAction::RequestFriend {
                to: bo_id.clone(),
                remote: None,
            },
        )
        .await
        .unwrap();
        svc.directory(
            bo,
            crate::directory_view::DirectoryAction::AcceptFriend {
                from: ann_id,
                remote: None,
            },
        )
        .await
        .unwrap();
        (svc, ann, bo_id)
    }

    async fn friends_of_ann(
        svc: &WorldService,
        ann: &crate::directory_auth::Caller,
    ) -> Option<Vec<String>> {
        let view = svc
            .directory(ann.clone(), crate::directory_view::DirectoryAction::View)
            .await
            .unwrap()
            .view;
        view.accounts
            .iter()
            .find(|a| a.name == "Ann")
            .unwrap()
            .friends
            .clone()
    }

    #[tokio::test]
    async fn a_local_friend_removal_needs_no_outbox() {
        let (svc, ann, bo) = friends_without_outbox(false).await;
        svc.directory(
            ann.clone(),
            crate::directory_view::DirectoryAction::RemoveFriend { other: bo },
        )
        .await
        .unwrap();
        assert_eq!(friends_of_ann(&svc, &ann).await, Some(Vec::new()));
    }

    #[tokio::test]
    async fn a_removal_of_a_friend_on_another_server_is_refused_without_an_outbox() {
        let (svc, ann, bo) = friends_without_outbox(true).await;
        let refused = svc
            .directory(
                ann.clone(),
                crate::directory_view::DirectoryAction::RemoveFriend { other: bo.clone() },
            )
            .await
            .unwrap_err();
        assert!(
            format!("{refused:#}").contains("cannot send to other servers"),
            "{refused:#}"
        );
        assert_eq!(friends_of_ann(&svc, &ann).await, Some(vec![bo]));
    }

    #[tokio::test]
    async fn bridge_federation_denial_leaves_world_and_durable_outbox_untouched() {
        // Oracle: a denied outbound envelope is rejected before the pending
        // directory entry is applied and before an outbox journal is created.
        let (base, ann, bo) = friends_without_outbox(true).await;
        let dir = tempfile::tempdir().unwrap();
        let journal = dir.path().join("outbox.jsonl");
        let outbox = crate::envelope_outbox::Outbox::open(&journal).unwrap();
        let checks = Arc::new(AtomicUsize::new(0));
        let service = WorldService::new(base.world.clone(), None)
            .with_envelope_boundary_gate(Arc::new(DenyEnvelopeBoundary(Arc::clone(&checks))))
            .with_outbox(outbox);

        let result = service
            .directory(
                ann.clone(),
                crate::directory_view::DirectoryAction::RemoveFriend { other: bo.clone() },
            )
            .await;

        assert!(result.is_err());
        assert_eq!(checks.load(Ordering::SeqCst), 1);
        assert_eq!(friends_of_ann(&service, &ann).await, Some(vec![bo]));
        assert!(!journal.exists());
    }

    #[tokio::test]
    async fn signed_envelope_policy_change_between_ingress_and_actor_commit_is_refused() {
        // Oracle: the real Iroh protocol accepts the first boundary check,
        // then the serialized world actor observes a newly denied policy at
        // commit. The request is refused and no incoming friend is retained.
        use id_sync::envelope_net::{ENVELOPE_ALPN, EnvelopeProtocol, deliver};
        use id_sync::envelope_outbox::Outcome;
        use iroh::{Endpoint, EndpointAddr, RelayMode, TransportAddr, endpoint::presets};

        async fn endpoint() -> Endpoint {
            Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .bind()
                .await
                .unwrap()
        }

        fn loopback_addr(endpoint: &Endpoint) -> EndpointAddr {
            EndpointAddr::from_parts(
                endpoint.id(),
                endpoint.bound_sockets().iter().map(|addr| {
                    let ip = if addr.ip().is_unspecified() {
                        std::net::Ipv4Addr::LOCALHOST.into()
                    } else {
                        addr.ip()
                    };
                    TransportAddr::Ip(std::net::SocketAddr::new(ip, addr.port()))
                }),
            )
        }

        let mut recipient_core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        let (bo_secret, _) = recipient_core.directory_mut().sign_up("Bo").unwrap();
        let bo_id = recipient_core.directory().account_for(&bo_secret).unwrap();
        let bo = crate::directory_auth::Caller::from_secret(&bo_secret);
        let checks = Arc::new(AtomicUsize::new(0));
        let gate: Arc<dyn id_sync::envelope_net::EnvelopeBoundaryGate> =
            Arc::new(AllowIngressThenDenyCommit(Arc::clone(&checks)));
        let service = WorldService::new(WorldHandle::spawn(recipient_core), None)
            .with_envelope_boundary_gate(Arc::clone(&gate));
        let hub = WorldHub::single(service);

        let server = endpoint().await;
        let router = iroh::protocol::Router::builder(server.clone())
            .accept(
                ENVELOPE_ALPN,
                EnvelopeProtocol::new(hub.clone()).with_boundary_gate(Arc::clone(&gate)),
            )
            .spawn();
        let client = endpoint().await;

        let mut sender = crate::directory::Directory::new();
        let (sender_secret, _) = sender.sign_up("Sender").unwrap();
        let sender_id = sender.account_for(&sender_secret).unwrap();
        let envelope = sender
            .prepare_request_friend(&sender_secret, &bo_id, "lobby", unix_ms())
            .unwrap()
            .0;

        let outcome = deliver(&client, loopback_addr(&server), &envelope).await;
        assert!(matches!(outcome, Outcome::Refused(_)), "{outcome:?}");
        assert_eq!(
            checks.load(Ordering::SeqCst),
            2,
            "ingress allow, actor deny"
        );

        let lease = hub.lease(None, None).await.unwrap();
        let view = lease
            .service()
            .directory(bo, crate::directory_view::DirectoryAction::View)
            .await
            .unwrap()
            .view;
        let bo_view = view
            .accounts
            .iter()
            .find(|account| account.id == bo_id)
            .unwrap();
        assert_eq!(bo_view.incoming.as_deref(), Some(&[][..]));
        assert!(!view.accounts.iter().any(|account| account.id == sender_id));

        router.shutdown().await.unwrap();
        client.close().await;
        server.close().await;
    }

    #[tokio::test]
    async fn a_signed_moderator_sets_isolation_and_a_forged_request_does_not() {
        let key = SigningKey::from_bytes(&[9; 32]);
        let moderator = hex_encode(&key.verifying_key().to_bytes());
        let mut core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        core.directory_mut()
            .sign_up_keyed(&moderator, "Mo")
            .unwrap();
        let (credential, _) = core.directory_mut().sign_up("Founder").unwrap();
        let founder = core.directory().account_for(&credential).unwrap();
        let (group, _) = core
            .directory_mut()
            .create_group(&founder, "staff", "", WorldScopes::GUEST)
            .unwrap();
        core.directory_mut()
            .set_member(
                Actor::Server,
                group,
                Member::Account {
                    id: moderator.clone(),
                },
                Some(Level::Moderator),
            )
            .unwrap();
        let hub = WorldHub::single(WorldService::new(WorldHandle::spawn(core), None));
        let lease = hub.lease(None, None).await.unwrap();
        let target = format!("/world/{}/isolation", lease.name());
        let now = unix_ms();

        let mut forged = sign_request(&key, "PUT", &target, b"unisolated", now, "forged").unwrap();
        let last = forged.signature.pop().unwrap();
        forged.signature.push(if last == '0' { '1' } else { '0' });
        let other_body =
            sign_request(&key, "PUT", &target, b"isolated", now, "other-body").unwrap();
        for signed in [&forged, &other_body] {
            assert!(
                set_isolation_frame(&hub, &lease, Isolation::Unisolated, None, Some(signed))
                    .await
                    .is_err()
            );
        }
        assert_eq!(
            lease.service().world().isolation().await.unwrap(),
            Isolation::Isolated
        );

        let signed = sign_request(&key, "PUT", &target, b"unisolated", now, "good").unwrap();
        assert_eq!(
            set_isolation_frame(&hub, &lease, Isolation::Unisolated, None, Some(&signed))
                .await
                .unwrap(),
            Isolation::Unisolated
        );
    }

    #[tokio::test]
    async fn a_bad_admin_token_is_refused_for_force_and_override() {
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        world
            .set_isolation(Authority::Admin, Isolation::Unisolated)
            .await
            .unwrap();
        let hub = WorldHub::single(WorldService::new(world, Some("secret".to_owned())));
        let lease = hub.lease(None, None).await.unwrap();
        let force_guess = ClientFrame::ForceCrossWorldWrite {
            admin_token: "guess".to_owned(),
        };
        let override_guess = ClientFrame::SetFileScope {
            scope: FileScope::Unrestricted,
            write_override: Some(true),
            admin_token: Some("guess".to_owned()),
            signed: None,
        };
        assert!(
            policy_frame(&hub, &lease, &force_guess)
                .await
                .unwrap()
                .is_err()
        );
        assert!(
            policy_frame(&hub, &lease, &override_guess)
                .await
                .unwrap()
                .is_err()
        );
        let policy = lease.service().world().policy().await.unwrap();
        assert!(!policy.cross_world_forced && !policy.file_write_override);

        let force = ClientFrame::ForceCrossWorldWrite {
            admin_token: "secret".to_owned(),
        };
        let forced = policy_frame(&hub, &lease, &force).await.unwrap().unwrap();
        assert!(forced.cross_world_forced);
        let override_on = ClientFrame::SetFileScope {
            scope: FileScope::Unrestricted,
            write_override: Some(true),
            admin_token: Some("secret".to_owned()),
            signed: None,
        };
        let set = policy_frame(&hub, &lease, &override_on)
            .await
            .unwrap()
            .unwrap();
        assert!(set.file_write_override);
    }

    #[test]
    fn hex_input_parser_is_bounded_and_strict() {
        assert_eq!(decode_hex("00aBff"), Some(vec![0, 0xab, 0xff]));
        assert_eq!(decode_hex(""), Some(vec![]));
        assert_eq!(decode_hex("0"), None);
        assert_eq!(decode_hex("zz"), None);
        assert_eq!(decode_hex(&"0".repeat(MAX_FRAME_BYTES * 2 + 2)), None);
    }

    #[test]
    fn paste_is_normalized_bounded_and_rejects_controls() {
        assert_eq!(normalize_paste("a\r\nb\rc\t"), Ok(b"a\nb\nc\t".to_vec()));
        assert_eq!(normalize_paste(&"x".repeat(4096)).unwrap().len(), 4096);
        assert!(normalize_paste(&"x".repeat(4097)).is_err());
        assert!(normalize_paste("a\u{1b}b").is_err());
        assert_eq!(
            normalize_paste(&"界".repeat(1366)).unwrap_err(),
            "paste must be at most 4096 UTF-8 bytes and contain no control characters"
        );
    }

    #[test]
    fn wire_event_and_view_shape_are_presentation_neutral() {
        use crate::world::WorldEventKind;
        let event = WorldEvent {
            sequence: 3,
            participant_id: 9,
            kind: WorldEventKind::Chat("hello".to_owned()),
        };
        let encoded = serde_json::to_string(&ServerFrame::Event { event: &event }).unwrap();
        assert!(encoded.contains("\"type\":\"event\""));
        assert!(encoded.contains("\"sequence\":3"));
        assert!(encoded.contains("\"kind\":\"chat\""));
        assert!(encoded.contains("\"data\":\"hello\""));
        let view = serde_json::to_string(&ServerFrame::View {
            sequence: 3,
            data: "count=1",
            surface: None,
            view_revision: 0,
            base_view_revision: None,
            patch: None,
            resume_token: None,
        })
        .unwrap();
        assert!(view.contains("\"type\":\"view\""));
        assert!(view.contains("\"data\":\"count=1\""));
    }

    #[test]
    fn typed_screen_is_an_optional_view_surface_without_dropping_legacy_data() {
        let data =
            r#"{"kind":"screen","version":1,"width":2,"height":1,"rows":["ok"],"styles":[[]]}"#;
        let surface = crate::world_presentation::parse_surface(data)
            .unwrap()
            .unwrap();
        let encoded = serde_json::to_string(&ServerFrame::View {
            sequence: 8,
            data,
            surface: Some(&surface),
            view_revision: 1,
            base_view_revision: None,
            patch: None,
            resume_token: None,
        })
        .unwrap();
        assert!(encoded.contains("\"data\":\"{\\\"kind\\\":\\\"screen\\\""));
        assert!(encoded.contains("\"surface\":{\"kind\":\"screen\",\"version\":1"));
        assert!(encoded.contains("\"symbol\":\"o\""));
    }

    #[test]
    fn secret_comparison_requires_equal_bytes() {
        assert!(secret_eq(b"abc", b"abc"));
        assert!(!secret_eq(b"abc", b"abd"));
        assert!(!secret_eq(b"abc", b"ab"));
    }

    #[tokio::test]
    async fn silent_peers_are_dropped_after_the_join_timeout() {
        let mut peer = Peer::connect(
            service(None),
            SessionConfig {
                join_timeout: Duration::from_millis(50),
                idle_timeout: Duration::from_mins(10),
                documents_store: None,
                carrier: None,
                join_policy: None,
            },
        );
        let frame = peer.next().await.unwrap();
        assert_eq!(frame["type"], "error");
        assert!(frame["message"].as_str().unwrap().contains("timed out"));
        assert!(peer.next().await.is_none());
        peer.task.await.unwrap();
    }

    #[tokio::test]
    async fn join_below_world_minimum_carrier_tier_is_refused_with_named_reason() {
        // Oracle: #18621 acceptance — a world declaring a minimum carrier
        // tier refuses a join arriving on a lower tier, naming the reason,
        // and the refused join never reaches the world (no snapshot).
        use crate::multi_transport::{CarrierKind, WorldJoinPolicy};
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let (_, capability) = world.issue("Ada", WorldScopes::GUEST).await.unwrap();
        let mut peer = Peer::connect(
            WorldService::new(world, None),
            SessionConfig {
                carrier: Some(CarrierKind::Telnet),
                join_policy: Some(WorldJoinPolicy {
                    min_join_carrier: CarrierKind::Https,
                    allow_read_only_below_min: false,
                }),
                ..SessionConfig::default()
            },
        );
        peer.say(serde_json::json!({
            "type": "join",
            "capability": capability.expose(),
        }))
        .await;
        let frame = peer.next().await.unwrap();
        assert_eq!(frame["type"], "error");
        let message = frame["message"].as_str().unwrap();
        assert!(message.contains("carrier downgrade refused"), "{message}");
        assert!(message.contains("Https"), "{message}");
        assert!(message.contains("Telnet"), "{message}");
        assert!(peer.next().await.is_none());
        peer.task.await.unwrap();
    }

    #[tokio::test]
    async fn join_below_minimum_with_read_only_allowance_observes_but_cannot_mutate() {
        // Oracle: #18621 acceptance — with a read-only allowance below the
        // minimum, the join succeeds (snapshot arrives) but a mutating
        // frame is refused with a named read-only reason.
        use crate::multi_transport::{CarrierKind, WorldJoinPolicy};
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let (_, capability) = world.issue("Ada", WorldScopes::GUEST).await.unwrap();
        let mut peer = Peer::connect(
            WorldService::new(world, None),
            SessionConfig {
                carrier: Some(CarrierKind::Telnet),
                join_policy: Some(WorldJoinPolicy {
                    min_join_carrier: CarrierKind::Https,
                    allow_read_only_below_min: true,
                }),
                ..SessionConfig::default()
            },
        );
        peer.say(serde_json::json!({
            "type": "join",
            "capability": capability.expose(),
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");
        peer.say(serde_json::json!({"type": "chat", "text": "hi"}))
            .await;
        let frame = peer.next().await.unwrap();
        assert_eq!(frame["type"], "error");
        let message = frame["message"].as_str().unwrap();
        assert!(message.contains("read-only carrier session"), "{message}");
        assert!(message.contains("chat"), "{message}");
        peer.close().await;
    }

    #[tokio::test]
    async fn stalled_outbound_send_closes_the_session_after_its_deadline() {
        let hub = WorldHub::single(service(None));
        let mut io = StalledSendIo {
            inbound: std::collections::VecDeque::from([Inbound::Text("not json".to_owned())]),
            send_calls: 0,
        };
        let config = SessionConfig {
            join_timeout: Duration::from_secs(1),
            idle_timeout: Duration::from_mins(10),
            documents_store: None,
            carrier: None,
            join_policy: None,
        };

        tokio::time::timeout(
            Duration::from_secs(1),
            run_session_with_send_deadline(&hub, &mut io, config, Duration::from_millis(10)),
        )
        .await
        .expect("a stalled transport must not keep a session alive");
        assert_eq!(
            io.send_calls, 1,
            "the session attempts its refusal frame once"
        );
    }

    /// Oracle for #15976: a joined session that goes silent is reaped
    /// when the idle deadline passes — the session task ends, the hub
    /// presence (lease) count drops to zero, and the freed permit lets
    /// a new session join a hub whose ceiling is one.
    #[tokio::test]
    async fn idle_joined_session_releases_its_permit_and_presence() {
        let (hub, _) = memory_hub(crate::world_hub::HubLimits {
            max_sessions: 1,
            ..crate::world_hub::HubLimits::default()
        });
        let capability = invite_into(&hub, "arena", "ann").await;
        let config = SessionConfig {
            join_timeout: Duration::from_secs(5),
            idle_timeout: Duration::from_millis(500),
            documents_store: None,
            carrier: None,
            join_policy: None,
        };
        let mut silent = Peer::connect_hub(hub.clone(), config);
        silent
            .say(serde_json::json!({"type":"join","capability": capability,"world":"arena"}))
            .await;
        assert_eq!(silent.next().await.unwrap()["type"], "snapshot");
        // Presence is recorded just after the snapshot is sent; poll
        // briefly, well inside the idle window.
        let mut presence = 0;
        for _ in 0..50 {
            presence = hub
                .list()
                .iter()
                .find(|info| info.name == "arena")
                .map_or(0, |info| info.presence);
            if presence == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(presence, 1, "the joined session holds its lease");

        // The peer now goes silent with its transport open. The idle
        // deadline must end the session on its own.
        let Peer {
            to_server: _to_server,
            from_server: _from_server,
            task,
        } = silent;
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("a silent joined session must be reaped at the idle deadline")
            .unwrap();
        assert_eq!(
            hub.list()
                .iter()
                .find(|info| info.name == "arena")
                .map_or(0, |info| info.presence),
            0,
            "the reaped session releases its presence"
        );

        // The freed permit admits a new join under the ceiling of one.
        let mut next = Peer::connect_hub(hub, SessionConfig::default());
        next.say(serde_json::json!({"type":"join","capability": capability,"world":"arena"}))
            .await;
        assert_eq!(next.next().await.unwrap()["type"], "snapshot");
        next.close().await;
    }

    /// Oracle for #15976, other side: a session that keeps sending
    /// frames more often than the idle deadline is never reaped.
    #[tokio::test]
    async fn active_session_survives_past_the_idle_deadline() {
        let (hub, _) = memory_hub(crate::world_hub::HubLimits::default());
        let capability = invite_into(&hub, "arena", "ann").await;
        let config = SessionConfig {
            join_timeout: Duration::from_secs(5),
            idle_timeout: Duration::from_millis(150),
            documents_store: None,
            carrier: None,
            join_policy: None,
        };
        let mut peer = Peer::connect_hub(hub, config);
        peer.say(serde_json::json!({"type":"join","capability": capability,"world":"arena"}))
            .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");

        // Chat every 50 ms for ~450 ms: three idle windows pass while
        // the session stays active.
        for n in 0..9 {
            peer.say(serde_json::json!({"type":"chat","text": format!("ping {n}")}))
                .await;
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        peer.say(serde_json::json!({"type":"chat","text": "still here"}))
            .await;
        let event = next_of_type(&mut peer, "event").await;
        assert_eq!(event["event"]["kind"]["kind"], "chat");
        peer.close().await;
    }

    #[tokio::test]
    async fn first_frame_must_be_join_or_invite() {
        let mut peer = Peer::connect(service(Some("a")), SessionConfig::default());
        peer.say(serde_json::json!({"type": "chat", "text": "hi"}))
            .await;
        assert_eq!(peer.next().await.unwrap()["type"], "error");
        assert!(peer.next().await.is_none());

        let mut garbage = Peer::connect(service(None), SessionConfig::default());
        garbage
            .to_server
            .send(Inbound::Text("not json".to_owned()))
            .await
            .unwrap();
        assert_eq!(garbage.next().await.unwrap()["type"], "error");

        let mut big = Peer::connect(service(None), SessionConfig::default());
        big.to_server.send(Inbound::Oversized).await.unwrap();
        assert_eq!(big.next().await.unwrap()["type"], "error");
        let mut bin = Peer::connect(service(None), SessionConfig::default());
        bin.to_server.send(Inbound::Unsupported).await.unwrap();
        assert_eq!(bin.next().await.unwrap()["type"], "error");
    }

    #[tokio::test]
    async fn first_frame_rejects_duplicate_json_keys_at_every_depth() {
        const FRAMES: [(&str, &str); 7] = [
            (
                "identical type",
                r#"{"type":"join","type":"join","capability":"x"}"#,
            ),
            (
                "conflicting type",
                r#"{"type":"join","type":"chat","capability":"x"}"#,
            ),
            (
                "world duplicate with last value",
                r#"{"type":"join","capability":"x","world":"lobby","world":"other"}"#,
            ),
            (
                "world duplicate with first value",
                r#"{"world":"other","world":"lobby","type":"join","capability":"x"}"#,
            ),
            (
                "capability",
                r#"{"type":"join","capability":"x","capability":"y"}"#,
            ),
            (
                "admin token",
                r#"{"type":"invite","admin_token":"x","admin_token":"y","display_name":"ann"}"#,
            ),
            (
                "nested signed nonce",
                r#"{"type":"join","capability":"x","signed":{"key":"k","at":1,"nonce":"one","nonce":"two","signature":"s"}}"#,
            ),
        ];

        for (case, text) in FRAMES {
            let mut peer = Peer::connect(service(None), SessionConfig::default());
            peer.say_text(text).await;
            let reply = peer.next().await.unwrap();
            assert_eq!(reply["type"], "error", "{case}: {reply}");
            assert_eq!(
                reply["message"], "first frame must be a valid join or invite request",
                "{case}: {reply}"
            );
            assert!(peer.next().await.is_none(), "{case}");
            peer.task.await.unwrap();
        }
    }

    #[tokio::test]
    async fn joined_frame_rejects_duplicate_json_keys_at_every_depth() {
        const FRAMES: [(&str, &str); 7] = [
            (
                "identical type",
                r#"{"type":"chat","type":"chat","text":"hi"}"#,
            ),
            (
                "conflicting type",
                r#"{"type":"chat","type":"input","text":"hi","data_hex":""}"#,
            ),
            (
                "world duplicate with last value",
                r#"{"type":"chat","text":"hi","world":"lobby","world":"other"}"#,
            ),
            (
                "world duplicate with first value",
                r#"{"world":"other","world":"lobby","type":"chat","text":"hi"}"#,
            ),
            (
                "capability",
                r#"{"type":"chat","text":"hi","capability":"x","capability":"y"}"#,
            ),
            (
                "admin token",
                r#"{"type":"set_isolation","isolation":"isolated","admin_token":"x","admin_token":"y"}"#,
            ),
            (
                "nested signed nonce",
                r#"{"type":"set_isolation","isolation":"isolated","signed":{"key":"k","at":1,"nonce":"one","nonce":"two","signature":"s"}}"#,
            ),
        ];

        let svc = service(None);
        let (_, capability) = svc
            .world()
            .issue("ann".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let mut peer = Peer::connect(svc, SessionConfig::default());
        peer.say(serde_json::json!({"type": "join", "capability": capability.expose()}))
            .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");

        for (case, text) in FRAMES {
            peer.say_text(text).await;
            let reply = peer.next().await.unwrap();
            assert_eq!(reply["type"], "error", "{case}: {reply}");
            assert_eq!(reply["message"], "invalid world frame", "{case}: {reply}");
        }

        peer.to_server.send(Inbound::Closed).await.unwrap();
        peer.task.await.unwrap();
    }

    #[tokio::test]
    async fn query_frame_rejects_duplicate_json_keys_before_join() {
        // Regression test for the PR #6508 review finding: frames received
        // after a valid query/info first frame were parsed straight into
        // ClientFrame, so duplicate keys in fields the frame type ignores
        // collapsed silently and a join carrying them still entered the
        // joined phase. Oracle: the strict duplicate-key parser — any
        // repeated key at any depth refuses the frame before conversion.
        let svc = service(None);
        let (_, capability) = svc
            .world()
            .issue("ann".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let cap = capability.expose().to_owned();

        let frames: [(&str, String); 3] = [
            (
                "duplicate ignored world field",
                format!(
                    r#"{{"type":"join","capability":"{cap}","world":"lobby","world":"other"}}"#
                ),
            ),
            (
                "duplicate unknown field",
                format!(r#"{{"type":"join","capability":"{cap}","bogus":1,"bogus":2}}"#),
            ),
            (
                "duplicate inside ignored nested object",
                format!(r#"{{"type":"join","capability":"{cap}","extra":{{"a":1,"a":2}}}}"#),
            ),
        ];

        for (case, text) in frames {
            let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
            peer.say(serde_json::json!({"type": "info", "capability": cap}))
                .await;
            assert_eq!(peer.next().await.unwrap()["type"], "module_info", "{case}");
            peer.say_text(&text).await;
            let reply = peer.next().await.unwrap();
            assert_eq!(reply["type"], "error", "{case}: {reply}");
            assert_eq!(reply["message"], "invalid world frame", "{case}: {reply}");
            assert!(peer.next().await.is_none(), "{case}");
            peer.task.await.unwrap();
        }
    }

    proptest! {
        #[test]
        fn duplicate_json_keys_are_rejected_at_any_nesting_depth(
            key in "[a-zA-Z_][a-zA-Z0-9_]{0,15}",
            depth in 0usize..8,
        ) {
            let duplicate = format!(r#"{{"{key}":0,"{key}":1}}"#);
            let nested = (0..depth).fold(duplicate, |value, _| {
                format!(r#"{{"nested":{value}}}"#)
            });
            prop_assert!(parse_json_without_duplicate_keys(&nested).is_err());
        }
    }

    #[test]
    fn invite_lifetimes_default_to_a_week_and_stop_at_thirty_days() {
        let now = 1_000_000;
        let default = invite_bounds(None, None, now).unwrap();
        assert_eq!(default.expires_at, Some(now + INVITE_DEFAULT_SECS * 1000));
        assert_eq!(default.uses, None);
        let longest = invite_bounds(Some(INVITE_MAX_SECS), Some(3), now).unwrap();
        assert_eq!(longest.expires_at, Some(now + INVITE_MAX_SECS * 1000));
        assert_eq!(longest.uses, Some(3));
        assert!(invite_bounds(Some(0), None, now).is_err());
        assert!(invite_bounds(Some(INVITE_MAX_SECS + 1), None, now).is_err());
        assert!(invite_bounds(None, Some(0), now).is_err());
    }

    #[tokio::test]
    async fn invite_frame_refuses_bounds_out_of_range() {
        let svc = service(Some("admin"));
        let mut long = Peer::connect(svc.clone(), SessionConfig::default());
        long.say(serde_json::json!({"type":"invite","admin_token":"admin","display_name":"ann","expires_in_secs":INVITE_MAX_SECS + 1}))
            .await;
        assert_eq!(long.next().await.unwrap()["type"], "error");
        let mut none = Peer::connect(svc, SessionConfig::default());
        none.say(serde_json::json!({"type":"invite","admin_token":"admin","display_name":"ann","uses":0}))
            .await;
        assert_eq!(
            none.next().await.unwrap()["message"],
            "uses must be at least 1"
        );
    }

    #[tokio::test]
    async fn delegate_to_friend_frame_needs_an_account_capability() {
        let svc = service(Some("admin"));
        let mut host = Peer::connect(svc.clone(), SessionConfig::default());
        host.say(serde_json::json!({"type":"invite","admin_token":"admin","display_name":"ann"}))
            .await;
        let capability = host.next().await.unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();

        let mut guest = Peer::connect(svc, SessionConfig::default());
        guest
            .say(serde_json::json!({"type":"join","capability":capability}))
            .await;
        assert_eq!(guest.next().await.unwrap()["type"], "snapshot");
        guest
            .say(serde_json::json!({"type":"delegate_to_friend","friend":"nobody","name":"bo","scopes":["join"]}))
            .await;
        let denied = guest.next().await.unwrap();
        assert_eq!(denied["message"], "delegation denied");
        // Coded, and the session stays up for the next frame (#32141).
        assert_eq!(denied["code"], "delegation_failed");
        guest
            .say(serde_json::json!({"type":"delegate_to_friend","friend":"nobody","name":"bo","scopes":["root"]}))
            .await;
        let unknown = guest.next().await.unwrap();
        assert_eq!(unknown["message"], "unknown scope");
        assert_eq!(unknown["code"], "delegation_failed");
    }

    #[tokio::test]
    async fn invite_frame_issues_a_capability_that_can_join() {
        let svc = service(Some("admin"));

        let mut denied = Peer::connect(svc.clone(), SessionConfig::default());
        denied
            .say(serde_json::json!({"type":"invite","admin_token":"nope","display_name":"x"}))
            .await;
        assert_eq!(denied.next().await.unwrap()["message"], "invite denied");

        let mut host = Peer::connect(svc.clone(), SessionConfig::default());
        host.say(serde_json::json!({"type":"invite","admin_token":"admin","display_name":"ann"}))
            .await;
        let invite = host.next().await.unwrap();
        assert_eq!(invite["type"], "invite");
        let capability = invite["capability"].as_str().unwrap().to_owned();

        let mut guest = Peer::connect(svc, SessionConfig::default());
        guest
            .say(serde_json::json!({"type":"join","capability":capability}))
            .await;
        assert_eq!(guest.next().await.unwrap()["type"], "snapshot");
    }

    #[tokio::test]
    async fn invite_roles_grant_and_withhold_the_expected_scopes() {
        let svc = service(Some("admin"));

        // An unknown role is refused by name.
        let mut bad = Peer::connect(svc.clone(), SessionConfig::default());
        bad.say(serde_json::json!({
            "type": "invite",
            "admin_token": "admin",
            "display_name": "spec",
            "role": "telepath",
        }))
        .await;
        let message = bad.next().await.unwrap()["message"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(message.contains("unknown invite role"), "{message}");

        // A spectator may join and read, but not chat or submit input.
        let mut host = Peer::connect(svc.clone(), SessionConfig::default());
        host.say(serde_json::json!({
            "type": "invite",
            "admin_token": "admin",
            "display_name": "spec",
            "role": "spectator",
        }))
        .await;
        let capability = host.next().await.unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();
        let mut spectator = Peer::connect(svc.clone(), SessionConfig::default());
        spectator
            .say(serde_json::json!({"type":"join","capability":capability}))
            .await;
        assert_eq!(spectator.next().await.unwrap()["type"], "snapshot");
        spectator
            .say(serde_json::json!({"type":"chat","text":"hello"}))
            .await;
        let refusal = spectator.next().await.unwrap();
        assert_eq!(refusal["type"], "error", "{refusal}");
        spectator
            .say(serde_json::json!({"type":"input","data_hex":"6c"}))
            .await;
        let refusal = spectator.next().await.unwrap();
        assert_eq!(refusal["type"], "error", "{refusal}");

        // A player may submit input but not chat.
        let mut host = Peer::connect(svc.clone(), SessionConfig::default());
        host.say(serde_json::json!({
            "type": "invite",
            "admin_token": "admin",
            "display_name": "player",
            "role": "player",
        }))
        .await;
        let capability = host.next().await.unwrap()["capability"]
            .as_str()
            .unwrap()
            .to_owned();
        let mut player = Peer::connect(svc, SessionConfig::default());
        player
            .say(serde_json::json!({"type":"join","capability":capability}))
            .await;
        assert_eq!(player.next().await.unwrap()["type"], "snapshot");
        player
            .say(serde_json::json!({"type":"input","data_hex":"6c"}))
            .await;
        let event = player.next().await.unwrap();
        assert_eq!(event["type"], "event", "{event}");
        player
            .say(serde_json::json!({"type":"chat","text":"hello"}))
            .await;
        let refusal = player.next().await.unwrap();
        assert_eq!(refusal["type"], "error", "{refusal}");
    }

    #[tokio::test]
    async fn a_delegate_mints_narrower_capabilities_over_the_session() {
        let svc = service(None);
        let delegate = WorldScopes::from_names(["join", "chat", "input", "delegate"]).unwrap();
        let (_, owner) = svc.world().issue("ann".to_owned(), delegate).await.unwrap();

        let mut owner_peer = Peer::connect(svc.clone(), SessionConfig::default());
        owner_peer
            .say(serde_json::json!({"type":"join","capability":owner.expose()}))
            .await;
        assert_eq!(owner_peer.next().await.unwrap()["type"], "snapshot");
        owner_peer
            .say(serde_json::json!({"type":"attenuate","name":"bo","scopes":["join"]}))
            .await;
        let delegated = owner_peer.next().await.unwrap();
        assert_eq!(delegated["type"], "invite");
        let child = delegated["capability"].as_str().unwrap().to_owned();

        let mut child_peer = Peer::connect(svc, SessionConfig::default());
        child_peer
            .say(serde_json::json!({"type":"join","capability":child}))
            .await;
        assert_eq!(child_peer.next().await.unwrap()["type"], "snapshot");
        child_peer
            .say(serde_json::json!({"type":"attenuate","name":"cy","scopes":["join"]}))
            .await;
        assert_eq!(child_peer.next().await.unwrap()["type"], "error");
        child_peer
            .say(serde_json::json!({"type":"attenuate","name":"cy","scopes":["telepathy"]}))
            .await;
        assert_eq!(child_peer.next().await.unwrap()["message"], "unknown scope");
    }

    /// A joined participant that may delegate `join`.
    async fn delegator(svc: &WorldService) -> Peer {
        let delegate = WorldScopes::from_names(["join", "chat", "input", "delegate"]).unwrap();
        let (_, owner) = svc.world().issue("ann".to_owned(), delegate).await.unwrap();
        let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
        peer.say(serde_json::json!({"type":"join","capability":owner.expose()}))
            .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");
        peer
    }

    /// Delegation frames that name `uses`, in each position a client could put
    /// it. Serde would ignore the field and mint an unbounded grant.
    const FRAMES_NAMING_USES: [&str; 9] = [
        r#"{"type":"attenuate","uses":1,"name":"bo","scopes":["join"]}"#,
        r#"{"type":"attenuate","name":"bo","uses":1,"scopes":["join"]}"#,
        r#"{"type":"attenuate","name":"bo","scopes":["join"],"uses":1}"#,
        r#"{"type":"attenuate","name":"bo","scopes":["join"],"expires_at":null,"uses":null}"#,
        r#"{"type":"attenuate","name":"bo","scopes":["join"],"bounds":{"uses":1}}"#,
        r#"{"type":"attenuate","name":"bo","scopes":[{"uses":1}]}"#,
        r#"{"type":"delegate_to_friend","uses":1,"friend":"nobody","name":"bo","scopes":["join"]}"#,
        r#"{"type":"delegate_to_friend","friend":"nobody","name":"bo","scopes":["join"],"uses":1}"#,
        r#"{"type":"delegate_to_friend","friend":"nobody","name":"bo","scopes":["join"],"bounds":{"uses":1}}"#,
    ];

    #[tokio::test]
    async fn a_delegation_frame_that_names_uses_is_refused_by_name() {
        let svc = service(None);
        let mut peer = delegator(&svc).await;
        for text in FRAMES_NAMING_USES {
            peer.say_text(text).await;
            let reply = peer.next().await.unwrap();
            assert_eq!(reply["type"], "error", "{text}");
            assert!(
                reply["message"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("`uses`"),
                "{text}: {reply}"
            );
        }
    }

    #[tokio::test]
    async fn a_delegation_frame_without_uses_is_accepted() {
        let svc = service(None);
        let mut peer = delegator(&svc).await;
        for text in [
            r#"{"type":"attenuate","name":"bo","scopes":["join"]}"#,
            r#"{"type":"attenuate","scopes":["join"],"expires_at":null,"name":"cy"}"#,
        ] {
            peer.say_text(text).await;
            assert_eq!(peer.next().await.unwrap()["type"], "invite", "{text}");
        }
        // Past the uses check, this delegate has no account, so the friend
        // delegation is denied for that reason alone.
        peer.say_text(
            r#"{"type":"delegate_to_friend","friend":"nobody","name":"di","scopes":["join"]}"#,
        )
        .await;
        assert_eq!(peer.next().await.unwrap()["message"], "delegation denied");
    }

    #[tokio::test]
    async fn selected_records_returns_only_requested_values_and_statuses() {
        // Oracle: explicit IDs receive one request-scoped status; only granted
        // requested IDs carry values, while missing, denied and over-budget
        // outcomes disclose neither values nor unrequested records.
        let svc = service_with_records(None);
        let (_, token) = svc
            .world()
            .issue("ann".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let mut peer = Peer::connect(svc, SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "selected_records",
            "requestId": 1,
            "capability": token.expose(),
            "ids": ["key-0000", "key-0001", "not-present"],
            "maxObjects": 1,
            "maxBytes": 4096
        }))
        .await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["type"], "selected_records");
        assert_eq!(
            reply["selection"][0],
            serde_json::json!({"id":"key-0000","status":"granted"})
        );
        assert_eq!(
            reply["selection"][1],
            serde_json::json!({"id":"key-0001","status":"over_budget"})
        );
        assert_eq!(
            reply["selection"][2],
            serde_json::json!({"id":"not-present","status":"missing"})
        );
        assert_eq!(
            reply["records"]
                .as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect::<Vec<_>>(),
            vec!["key-0000"]
        );
        let serialized = reply.to_string();
        assert!(!serialized.contains("key-0002"));

        let mut denied = Peer::connect(service_with_records(None), SessionConfig::default());
        denied
            .say(serde_json::json!({
                "type": "selected_records",
                "requestId": 1,
                "capability": "not-a-capability",
                "ids": ["key-0000"],
                "maxObjects": 1,
                "maxBytes": 4096
            }))
            .await;
        let reply = denied.next().await.unwrap();
        assert_eq!(
            reply,
            serde_json::json!({
                "type": "selected_records", "requestId": 1,
                "selection": [{"id": "key-0000", "status": "denied"}], "records": {}
            })
        );
    }

    #[tokio::test]
    async fn selected_records_bounds_the_whole_serialized_response() {
        // Oracle: the largest permitted selection, record values and escaped
        // record keys still fit the whole serialized response cap. Values
        // retain the world's existing independent 8 KiB per-record limit.
        fn selected_id(n: usize) -> String {
            format!("{}{n:06}", "\"".repeat(250))
        }
        struct MaximumSelection;
        impl crate::world::WorldProgram for MaximumSelection {
            fn records(&mut self) -> anyhow::Result<Option<String>> {
                let records: crate::world::Records = (0..64)
                    .map(|n| {
                        (
                            selected_id(n),
                            serde_json::json!("x".repeat(crate::world::MAX_RECORD_VALUE_BYTES - 2)),
                        )
                    })
                    .collect();
                Ok(Some(serde_json::to_string(&records)?))
            }
        }
        let svc = WorldService::new(
            WorldHandle::spawn_with_program(
                WorldCore::new("lobby", WorldLimits::default()).unwrap(),
                Box::new(MaximumSelection),
            ),
            None,
        );
        let (_, token) = svc
            .world()
            .issue("ann".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let ids: Vec<_> = (0..64).map(selected_id).collect();
        let mut peer = Peer::connect(svc, SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "selected_records", "requestId": 1, "capability": token.expose(),
            "ids": ids, "maxObjects": 64, "maxBytes": MAX_RECORDS_PAGE_BYTES
        }))
        .await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["selection"].as_array().unwrap().len(), 64);
        assert!(
            reply["selection"]
                .as_array()
                .unwrap()
                .iter()
                .all(|item| item["status"] == "granted")
        );
        assert_eq!(reply["records"].as_object().unwrap().len(), 64);
        assert!(serde_json::to_vec(&reply).unwrap().len() <= MAX_RECORDS_PAGE_BYTES);
    }

    #[tokio::test]
    async fn selected_records_rejects_invalid_bounds_and_counts_encoded_value_bytes() {
        // Oracle: request bounds are strict, byte budgets count JSON VALUES
        // (not keys), and joining makes the session token authoritative.
        let svc = service_with_records(None);
        let (_, token) = svc
            .world()
            .issue("ann".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let request = serde_json::json!({
            "type": "selected_records", "requestId": 8, "capability": token.expose(),
            "ids": ["key-0000"], "maxObjects": 1, "maxBytes": 1026
        });
        for patch in [
            serde_json::json!({"ids": []}),
            serde_json::json!({"ids": ["key-0000", "key-0000"]}),
            serde_json::json!({"ids": [""]}),
            serde_json::json!({"ids": ["é".repeat(129)]}),
            serde_json::json!({"ids": (0..65).map(|n| format!("id-{n}")).collect::<Vec<_>>()}),
            serde_json::json!({"maxObjects": 65}),
            serde_json::json!({"maxBytes": MAX_RECORDS_PAGE_BYTES + 1}),
            serde_json::json!({"requestId": 9_007_199_254_740_992_u64}),
        ] {
            let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
            let mut invalid = request.clone();
            invalid
                .as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            peer.say(invalid).await;
            assert_eq!(peer.next().await.unwrap()["type"], "error");
        }
        let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
        peer.say(request.clone()).await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["requestId"], 8);
        let value_bytes = serde_json::to_vec(&reply["records"]["key-0000"])
            .unwrap()
            .len();
        assert_eq!(value_bytes, 1026);
        assert_eq!(reply["selection"][0]["status"], "granted");
        for patch in [
            serde_json::json!({"maxBytes": 1025}),
            serde_json::json!({"maxObjects": 0}),
        ] {
            let mut bounded = request.clone();
            bounded
                .as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            peer.say(bounded).await;
            let reply = peer.next().await.unwrap();
            assert_eq!(reply["selection"][0]["status"], "over_budget");
            assert_eq!(reply["records"], serde_json::json!({}));
            assert!(serde_json::to_vec(&reply).unwrap().len() <= MAX_RECORDS_PAGE_BYTES);
        }
        let mut joined = Peer::connect(svc, SessionConfig::default());
        joined
            .say(serde_json::json!({"type": "join", "capability": token.expose()}))
            .await;
        assert_eq!(joined.next().await.unwrap()["type"], "snapshot");
        let mut request = request;
        request["capability"] = serde_json::json!("invalid-frame-capability");
        joined.say(request).await;
        assert_eq!(
            joined.next().await.unwrap()["selection"][0]["status"],
            "granted"
        );
    }

    #[tokio::test]
    async fn records_are_paged_prefixed_and_queryable_while_joined() {
        let svc = service_with_records(None);
        let (_, token) = svc
            .world()
            .issue("ann".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();

        // A fresh session can page through records; pages must be bounded and
        // terminate with `next_after: null`.
        let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
        let mut pages = 0;
        let mut seen = crate::world::Records::new();
        let mut after: Option<String> = None;
        loop {
            let mut frame = serde_json::json!({
                "type": "records",
                "capability": token.expose(),
            });
            if let Some(after) = &after {
                frame["after"] = serde_json::Value::from(after.clone());
            }
            peer.say(frame).await;
            let reply = peer.next().await.unwrap();
            assert_eq!(reply["type"], "records");
            assert!(reply["sequence"].as_u64().is_some());
            let page: crate::world::Records =
                serde_json::from_value(reply["records"].clone()).unwrap();
            assert!(!page.is_empty());
            assert!(
                serde_json::to_vec(&page).unwrap().len() <= MAX_RECORDS_PAGE_BYTES,
                "page exceeds the byte budget"
            );
            pages += 1;
            seen.extend(page);
            match reply["next_after"].as_str() {
                Some(next) => after = Some(next.to_owned()),
                None => break,
            }
        }
        assert_eq!(seen.len(), 1024, "every record arrives exactly once");
        assert!(pages > 1, "1 MiB of records cannot fit in one page");
        assert!(seen.contains_key("key-0000") && seen.contains_key("key-1023"));

        // Prefix filtering works on the same session.
        peer.say(serde_json::json!({
            "type": "records",
            "capability": token.expose(),
            "prefix": "key-010",
        }))
        .await;
        let reply = peer.next().await.unwrap();
        let page: crate::world::Records = serde_json::from_value(reply["records"].clone()).unwrap();
        assert_eq!(page.len(), 10, "key-0100..key-0109");

        // A joined session can also request the records document ticket (the
        // reply is an error here only because this service has no docs store).
        let mut joined = Peer::connect(svc, SessionConfig::default());
        joined
            .say(serde_json::json!({"type":"join","capability": token.expose()}))
            .await;
        assert_eq!(joined.next().await.unwrap()["type"], "snapshot");
        joined
            .say(serde_json::json!({"type":"records","capability": token.expose()}))
            .await;
        let reply = joined.next().await.unwrap();
        assert_eq!(reply["type"], "records");
        let page: crate::world::Records = serde_json::from_value(reply["records"].clone()).unwrap();
        assert!(!page.is_empty() && page.len() < 1024, "one bounded page");
        assert!(
            reply["next_after"].is_string(),
            "the page advertises that more records follow"
        );
        // Still joined afterwards.
        joined
            .say(serde_json::json!({"type":"chat","text":"hi"}))
            .await;
        let reply = joined.next().await.unwrap();
        assert_eq!(reply["type"], "event");
    }

    #[tokio::test]
    async fn records_failures_have_a_records_specific_code() {
        let service = service_with_records(None);
        let mut peer = Peer::connect(service, SessionConfig::default());

        peer.say(serde_json::json!({
            "type": "records",
            "capability": "invalid-records-capability",
        }))
        .await;
        let error = peer.next().await.unwrap();
        assert_eq!(error["type"], "error");
        assert_eq!(error["code"], "records_fetch_failed");
    }

    async fn put_document(store: &iroh_blobs::api::Store, name: &str, bytes: Vec<u8>) {
        let outcome = store.blobs().add_bytes(bytes).await.unwrap();
        store.tags().set(name, outcome.hash).await.unwrap();
    }

    async fn documents_service() -> (WorldService, iroh_blobs::api::Store) {
        use iroh_blobs::store::mem::MemStore;
        let store: iroh_blobs::api::Store = MemStore::new().into();
        put_document(&store, "guide.md", b"# guide\nhello".to_vec()).await;
        put_document(&store, "notes.txt", b"plain notes".to_vec()).await;
        put_document(&store, "zzz.md", b"last".to_vec()).await;
        put_document(&store, ".internal.md", b"hidden".to_vec()).await;
        put_document(&store, "evil\nname.md", b"injection".to_vec()).await;
        put_document(&store, "binary.txt", vec![0xff, 0x00]).await;
        put_document(&store, "big.txt", vec![b'x'; MAX_DOCUMENT_BYTES + 1]).await;
        (service(None).with_blob_store(store.clone()), store)
    }

    #[tokio::test]
    async fn documents_are_listed_read_and_refused_over_a_session() {
        let (svc, store) = documents_service().await;
        let (_, token) = svc
            .world()
            .issue("ann".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();

        // Listing: sorted public names only, prefix-filtered on request.
        let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "documents",
            "capability": token.expose(),
        }))
        .await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["type"], "documents");
        let names: Vec<String> = serde_json::from_value(reply["names"].clone()).unwrap();
        assert!(reply["next_after"].is_null());
        // The store also holds the `auto-*` temp tags `add_bytes` leaves
        // behind; the documents this test planted must appear in sorted
        // order, and non-public names must not appear at all.
        let planted: Vec<&str> = names
            .iter()
            .map(String::as_str)
            .filter(|name| !name.starts_with("auto-"))
            .collect();
        assert_eq!(
            planted,
            ["big.txt", "binary.txt", "guide.md", "notes.txt", "zzz.md"]
        );
        assert!(!names.iter().any(|name| name == ".internal.md"));
        assert!(!names.iter().any(|name| name.contains("evil")));

        // Parity: the frame-served listing renders exactly the names the
        // shell-local listing renders, in the same order.
        let rendered = list_public_documents(&store, None).await.unwrap();
        let rendered_names: Vec<&str> = rendered.lines().skip(1).take(names.len()).collect();
        assert_eq!(
            rendered_names,
            names.iter().map(String::as_str).collect::<Vec<_>>()
        );

        // `after` is exclusive; `prefix` filters.
        peer.say(serde_json::json!({
            "type": "documents",
            "capability": token.expose(),
            "after": "guide.md",
        }))
        .await;
        let reply = peer.next().await.unwrap();
        let names: Vec<String> = serde_json::from_value(reply["names"].clone()).unwrap();
        assert_eq!(names, ["notes.txt", "zzz.md"]);
        peer.say(serde_json::json!({
            "type": "documents",
            "capability": token.expose(),
            "prefix": "no",
        }))
        .await;
        let reply = peer.next().await.unwrap();
        let names: Vec<String> = serde_json::from_value(reply["names"].clone()).unwrap();
        assert_eq!(names, ["notes.txt"]);

        // Reading one document returns name, byte size, and text.
        peer.say(serde_json::json!({
            "type": "document",
            "capability": token.expose(),
            "name": "guide.md",
        }))
        .await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["type"], "document");
        assert_eq!(reply["name"], "guide.md");
        assert_eq!(reply["size"], 13);
        assert_eq!(reply["text"], "# guide\nhello");

        // Refusals ride the error path with the shell's own words.
        for (name, message) in [
            ("missing.md", "document not found"),
            (
                ".internal.md",
                "document name must be a public .txt, .md, or .markdown tag",
            ),
            (
                "guide.png",
                "document name must be a public .txt, .md, or .markdown tag",
            ),
            ("binary.txt", "document is not valid UTF-8 text"),
            ("big.txt", "document exceeds the 64 KiB SSH viewing limit"),
        ] {
            let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
            peer.say(serde_json::json!({
                "type": "document",
                "capability": token.expose(),
                "name": name,
            }))
            .await;
            let reply = peer.next().await.unwrap();
            assert_eq!(reply["type"], "error", "case {name}");
            assert_eq!(reply["message"], message, "case {name}");
        }

        // A bad capability is join denied, for both frames.
        for frame in [
            serde_json::json!({"type": "documents", "capability": "bogus"}),
            serde_json::json!({"type": "document", "capability": "bogus", "name": "guide.md"}),
        ] {
            let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
            peer.say(frame).await;
            let reply = peer.next().await.unwrap();
            assert_eq!(reply["type"], "error");
            assert_eq!(reply["message"], "join denied");
        }

        // A joined session can list and read with its session capability.
        let mut joined = Peer::connect(svc, SessionConfig::default());
        joined
            .say(serde_json::json!({"type":"join","capability": token.expose()}))
            .await;
        assert_eq!(joined.next().await.unwrap()["type"], "snapshot");
        joined
            .say(serde_json::json!({"type":"documents","capability": token.expose()}))
            .await;
        let reply = joined.next().await.unwrap();
        assert_eq!(reply["type"], "documents");
        joined
            .say(serde_json::json!({"type":"document","capability": token.expose(),"name":"notes.txt"}))
            .await;
        let reply = joined.next().await.unwrap();
        assert_eq!(reply["type"], "document");
        assert_eq!(reply["text"], "plain notes");

        // A joined-session failure carries a stable code, keeps the shell's
        // words, and leaves the session up (#30953).
        joined
            .say(serde_json::json!({"type":"document","capability": token.expose(),"name":"missing.md"}))
            .await;
        let reply = joined.next().await.unwrap();
        assert_eq!(reply["type"], "error");
        assert_eq!(reply["code"], "document_fetch_failed");
        assert_eq!(reply["message"], "document not found");
        joined
            .say(serde_json::json!({"type":"document","capability": token.expose(),"name":"guide.md"}))
            .await;
        let reply = joined.next().await.unwrap();
        assert_eq!(reply["type"], "document");
        assert_eq!(reply["text"], "# guide\nhello");
    }

    #[tokio::test]
    async fn a_joined_documents_listing_without_a_store_is_a_coded_refusal() {
        // No blob store: the listing fails, coded, and the session stays up
        // for the next frame (#30953).
        let svc = service(None);
        let (_, token) = svc
            .world()
            .issue("ann".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let mut joined = Peer::connect(svc, SessionConfig::default());
        joined
            .say(serde_json::json!({"type":"join","capability": token.expose()}))
            .await;
        assert_eq!(joined.next().await.unwrap()["type"], "snapshot");
        joined
            .say(serde_json::json!({"type":"documents","capability": token.expose()}))
            .await;
        let reply = joined.next().await.unwrap();
        assert_eq!(reply["type"], "error");
        assert_eq!(reply["code"], "documents_fetch_failed");
        assert_eq!(reply["message"], "documents unavailable");
        joined
            .say(serde_json::json!({"type":"documents","capability": token.expose(),"prefix":"a"}))
            .await;
        let again = joined.next().await.expect("the session is still up");
        assert_eq!(again["code"], "documents_fetch_failed");
    }

    #[test]
    fn document_pages_account_for_json_escaping_and_bounded_selection_never_skips() {
        // Names of 197 raw bytes carrying 190 double quotes serialize to
        // ~390 bytes each; a raw-byte budget would overrun the frame.
        let names: Vec<String> = (0..3800)
            .map(|i| format!("doc-{i:04}-{}", "\"".repeat(190)))
            .collect();
        let (page, next_after) = document_names_page(&names).unwrap();
        let used: usize = page.iter().map(|name| document_name_wire_size(name)).sum();
        assert!(used <= MAX_RECORDS_PAGE_BYTES, "serialized page budget");
        assert_eq!(next_after.as_deref(), page.last().map(String::as_str));

        // The bounded selector, fed the whole set, returns the same first
        // page as the unbounded walk, and its cursor continues correctly.
        let mut selector = DocumentPageSelector::default();
        for name in &names {
            selector.push(name.clone());
        }
        let (selected, selected_after) = selector.finish().unwrap();
        assert_eq!(selected, page);
        assert_eq!(selected_after, next_after);

        // Many small names (2.2 MB worth): selection still matches the
        // sorted walk, even fed in reverse order.
        let small: Vec<String> = (0..200_000).map(|i| format!("n-{i:06}")).collect();
        let (walk_page, walk_after) = document_names_page(&small).unwrap();
        let mut selector = DocumentPageSelector::default();
        for name in small.iter().rev() {
            selector.push(name.clone());
        }
        let (selected, selected_after) = selector.finish().unwrap();
        assert_eq!(selected, walk_page);
        assert_eq!(selected_after, walk_after);
    }

    #[test]
    fn document_name_pages_break_on_the_byte_budget_with_an_exclusive_cursor() {
        let names: Vec<String> = (0..2000)
            .map(|i| format!("doc-{i:04}-{}", "x".repeat(500)))
            .collect();
        let (page, next_after) = document_names_page(&names).unwrap();
        assert_ne!(page, [] as [String; 0]);
        assert!(page.len() < names.len());
        assert_eq!(next_after.as_deref(), page.last().map(String::as_str));
        let used: usize = page.iter().map(|name| name.len() + 1).sum();
        assert!(used <= MAX_RECORDS_PAGE_BYTES);
    }

    fn memory_hub(
        limits: crate::world_hub::HubLimits,
    ) -> (WorldHub, Arc<crate::world_hub::testing::MemoryOpener>) {
        let opener = crate::world_hub::testing::MemoryOpener::new(false);
        let dyn_opener: Arc<dyn crate::world_hub::WorldOpener> = opener.clone();
        (
            WorldHub::new(dyn_opener, Some("admin".to_owned()), "lobby", limits),
            opener,
        )
    }

    #[tokio::test]
    async fn partitioned_session_refuses_missing_or_foreign_callers_before_world_lookup() {
        use crate::world_hub::{OpenFuture, WorldOpener};

        struct PartitionedOpener(Arc<crate::world_hub::testing::MemoryOpener>);

        impl WorldOpener for PartitionedOpener {
            fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
                self.0.open(name, create)
            }

            fn exists(&self, name: &str) -> bool {
                self.0.exists(name)
            }

            fn list(&self) -> Vec<String> {
                self.0.list()
            }

            fn partition(&self) -> Option<&str> {
                Some("us")
            }

            fn durable(&self) -> bool {
                self.0.durable()
            }
        }

        let opener = Arc::new(PartitionedOpener(
            crate::world_hub::testing::MemoryOpener::new(false),
        ));
        let hub = WorldHub::new(
            opener,
            Some("admin".to_owned()),
            "lobby",
            crate::world_hub::HubLimits::default(),
        );

        async fn first_response(
            hub: &WorldHub,
            jurisdiction: Option<&str>,
            world: &str,
        ) -> serde_json::Value {
            let mut peer = Peer::connect_hub_with_context(
                hub.clone(),
                SessionConfig::default(),
                None,
                jurisdiction.map(str::to_owned),
            );
            peer.say(serde_json::json!({
                "type": "join",
                "world": world,
                "capability": "invalid",
            }))
            .await;
            let response = peer.next().await.unwrap();
            peer.close().await;
            response
        }

        let anonymous = first_response(&hub, None, "not-present").await;
        let foreign = first_response(&hub, Some("eu"), "not-present").await;
        let unknown_world = first_response(&hub, Some("us"), "not-present").await;

        assert_eq!(anonymous["message"], "unknown world");
        assert_eq!(foreign["message"], anonymous["message"]);
        assert_eq!(unknown_world["message"], anonymous["message"]);
        assert_eq!(hub.open_count(), 0, "refused callers never look up a world");

        hub.create("present").await.unwrap();
        let matching = first_response(&hub, Some("us"), "present").await;
        assert_eq!(
            matching["message"], "join denied",
            "matching jurisdiction reaches normal capability checks"
        );
    }

    /// Invite `name` into `world` (creating it) and return the capability.
    async fn invite_into(hub: &WorldHub, world: &str, name: &str) -> String {
        let mut peer = Peer::connect_hub(hub.clone(), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "invite",
            "admin_token": "admin",
            "display_name": name,
            "world": world,
        }))
        .await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["type"], "invite", "{reply}");
        reply["capability"].as_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn the_world_field_routes_a_session_and_capabilities_do_not_cross_worlds() {
        let (hub, _) = memory_hub(crate::world_hub::HubLimits::default());
        let in_arena = invite_into(&hub, "arena", "ann").await;
        let in_bazaar = invite_into(&hub, "bazaar", "bob").await;

        // Joining the world the capability belongs to works...
        let mut arena = Peer::connect_hub(hub.clone(), SessionConfig::default());
        arena
            .say(serde_json::json!({"type":"join","capability": in_arena,"world":"arena"}))
            .await;
        let snapshot = arena.next().await.unwrap();
        assert_eq!(snapshot["type"], "snapshot");
        assert_eq!(snapshot["snapshot"]["world_id"], "arena");

        // ...the same capability is refused in another world...
        let mut wrong = Peer::connect_hub(hub.clone(), SessionConfig::default());
        wrong
            .say(serde_json::json!({"type":"join","capability": in_arena,"world":"bazaar"}))
            .await;
        assert_eq!(wrong.next().await.unwrap()["message"], "join denied");

        // ...and chat in one world is invisible in the other.
        arena
            .say(serde_json::json!({"type":"chat","text":"hello arena"}))
            .await;
        assert_eq!(arena.next().await.unwrap()["type"], "event");
        let mut bazaar = Peer::connect_hub(hub.clone(), SessionConfig::default());
        bazaar
            .say(serde_json::json!({"type":"join","capability": in_bazaar,"world":"bazaar"}))
            .await;
        let snapshot = bazaar.next().await.unwrap();
        assert_eq!(snapshot["snapshot"]["world_id"], "bazaar");
        assert_eq!(snapshot["snapshot"]["events"].as_array().unwrap().len(), 0);

        // No `world` field means the default world, which nobody created.
        let mut default = Peer::connect_hub(hub, SessionConfig::default());
        default
            .say(serde_json::json!({"type":"join","capability": in_arena}))
            .await;
        assert_eq!(default.next().await.unwrap()["message"], "unknown world");
    }

    // Oracle (#20629 session authority): authority is strictly per-world and
    // there is no session coordinator — a capability issued by one world is
    // refused by every other world in BOTH directions, and state produced
    // under one world's authority never appears under another's. A
    // coordinator (or any cross-world authority bleed) would break at least
    // one of these assertions.
    #[tokio::test]
    async fn session_authority_is_per_world_with_no_coordinator() {
        let (hub, _) = memory_hub(crate::world_hub::HubLimits::default());
        let in_arena = invite_into(&hub, "arena", "ann").await;
        let in_bazaar = invite_into(&hub, "bazaar", "bob").await;

        // Each world's capability is refused by the other world.
        let mut wrong = Peer::connect_hub(hub.clone(), SessionConfig::default());
        wrong
            .say(serde_json::json!({"type":"join","capability": in_arena,"world":"bazaar"}))
            .await;
        assert_eq!(wrong.next().await.unwrap()["message"], "join denied");
        let mut wrong = Peer::connect_hub(hub.clone(), SessionConfig::default());
        wrong
            .say(serde_json::json!({"type":"join","capability": in_bazaar,"world":"arena"}))
            .await;
        assert_eq!(wrong.next().await.unwrap()["message"], "join denied");

        // Activity under arena's authority is invisible under bazaar's:
        // bazaar's snapshot carries none of arena's events, and arena's
        // snapshot carries exactly its own.
        let mut arena = Peer::connect_hub(hub.clone(), SessionConfig::default());
        arena
            .say(serde_json::json!({"type":"join","capability": in_arena,"world":"arena"}))
            .await;
        assert_eq!(arena.next().await.unwrap()["type"], "snapshot");
        arena
            .say(serde_json::json!({"type":"chat","text":"arena only"}))
            .await;
        assert_eq!(arena.next().await.unwrap()["type"], "event");

        let mut bazaar = Peer::connect_hub(hub.clone(), SessionConfig::default());
        bazaar
            .say(serde_json::json!({"type":"join","capability": in_bazaar,"world":"bazaar"}))
            .await;
        let snapshot = bazaar.next().await.unwrap();
        assert_eq!(snapshot["snapshot"]["world_id"], "bazaar");
        assert_eq!(snapshot["snapshot"]["events"].as_array().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn only_an_admin_creates_or_lists_worlds() {
        let (hub, _) = memory_hub(crate::world_hub::HubLimits::default());
        let mut denied = Peer::connect_hub(hub.clone(), SessionConfig::default());
        denied
            .say(serde_json::json!({"type":"create_world","admin_token":"nope","world":"arena"}))
            .await;
        assert_eq!(denied.next().await.unwrap()["message"], "admin denied");
        let mut denied = Peer::connect_hub(hub.clone(), SessionConfig::default());
        denied
            .say(serde_json::json!({"type":"list_worlds","admin_token":"nope"}))
            .await;
        assert_eq!(denied.next().await.unwrap()["message"], "admin denied");

        let mut admin = Peer::connect_hub(hub.clone(), SessionConfig::default());
        admin
            .say(serde_json::json!({"type":"create_world","admin_token":"admin","world":"arena"}))
            .await;
        let created = admin.next().await.unwrap();
        assert_eq!(
            (created["type"].as_str(), created["created"].as_bool()),
            (Some("world_created"), Some(true))
        );
        let mut admin = Peer::connect_hub(hub.clone(), SessionConfig::default());
        admin
            .say(serde_json::json!({"type":"create_world","admin_token":"admin","world":"arena"}))
            .await;
        assert_eq!(admin.next().await.unwrap()["created"], false);
        let mut admin = Peer::connect_hub(hub.clone(), SessionConfig::default());
        admin
            .say(serde_json::json!({"type":"create_world","admin_token":"admin","world":"../x"}))
            .await;
        assert_eq!(admin.next().await.unwrap()["message"], "invalid world name");

        let mut admin = Peer::connect_hub(hub, SessionConfig::default());
        admin
            .say(serde_json::json!({"type":"list_worlds","admin_token":"admin"}))
            .await;
        let listed = admin.next().await.unwrap();
        assert_eq!(listed["type"], "worlds");
        assert_eq!(listed["default"], "lobby");
        assert_eq!(listed["worlds"][0]["name"], "arena");
    }

    // ---- #1063: session admin-frame audit capture ----

    #[derive(Clone, Default)]
    struct FrameAuditCapture(Arc<std::sync::Mutex<Vec<serde_json::Value>>>);

    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for FrameAuditCapture {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _context: tracing_subscriber::layer::Context<'_, S>,
        ) {
            if event.metadata().target() != "id::audit" {
                return;
            }
            let mut visitor = FrameAuditVisitor::default();
            event.record(&mut visitor);
            if let Some(json) = visitor.record
                && let Ok(record) = serde_json::from_str(&json)
            {
                self.0.lock().unwrap().push(record);
            }
        }
    }

    #[derive(Default)]
    struct FrameAuditVisitor {
        record: Option<String>,
    }

    impl tracing::field::Visit for FrameAuditVisitor {
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            if field.name() == "audit_record" {
                self.record = Some(value.to_owned());
            }
        }

        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            if field.name() == "audit_record" {
                let formatted = format!("{value:?}");
                self.record = Some(serde_json::from_str::<String>(&formatted).unwrap_or(formatted));
            }
        }
    }

    /// #1063: every admin frame produces exactly one audit line —
    /// hub-gate denials included — with the v2 fields, and the token
    /// itself never appears in a record.
    #[tokio::test]
    async fn admin_frames_emit_exactly_one_audit_line_each() {
        crate::test_tracing::register_audit_callsite();
        use tracing_subscriber::prelude::*;
        let records = Arc::new(std::sync::Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(FrameAuditCapture(records.clone()));
        let _guard = tracing::subscriber::set_default(subscriber);
        crate::test_tracing::rebuild_interest_cache();

        let (hub, _) = memory_hub(crate::world_hub::HubLimits::default());

        let mut denied = Peer::connect_hub(hub.clone(), SessionConfig::default());
        denied
            .say(serde_json::json!({"type":"list_worlds","admin_token":"nope"}))
            .await;
        assert_eq!(denied.next().await.unwrap()["message"], "admin denied");

        let mut denied = Peer::connect_hub(hub.clone(), SessionConfig::default());
        denied
            .say(serde_json::json!({"type":"create_world","admin_token":"nope","world":"audit-arena"}))
            .await;
        assert_eq!(denied.next().await.unwrap()["message"], "admin denied");

        let mut admin = Peer::connect_hub(hub.clone(), SessionConfig::default());
        admin
            .say(serde_json::json!({"type":"create_world","admin_token":"admin","world":"audit-arena"}))
            .await;
        assert_eq!(admin.next().await.unwrap()["type"], "world_created");

        let mut admin = Peer::connect_hub(hub, SessionConfig::default());
        admin
            .say(serde_json::json!({"type":"list_worlds","admin_token":"admin"}))
            .await;
        assert_eq!(admin.next().await.unwrap()["type"], "worlds");

        let captured = records.lock().unwrap().clone();
        let frames: Vec<_> = captured
            .iter()
            .filter(|record| {
                record["action"]
                    .as_str()
                    .is_some_and(|action| action.starts_with("frame:"))
            })
            .collect();
        assert_eq!(frames.len(), 4, "one line per admin frame: {frames:?}");
        let mut by_action_outcome: Vec<(&str, &str)> = frames
            .iter()
            .map(|record| {
                (
                    record["action"].as_str().unwrap(),
                    record["outcome"].as_str().unwrap(),
                )
            })
            .collect();
        by_action_outcome.sort();
        assert_eq!(
            by_action_outcome,
            [
                ("frame:CreateWorld", "accepted"),
                ("frame:CreateWorld", "refused"),
                ("frame:ListWorlds", "accepted"),
                ("frame:ListWorlds", "refused"),
            ]
        );
        let mut correlation_ids = BTreeSet::new();
        for record in &frames {
            assert_eq!(record["schema_version"], 2);
            assert_eq!(record["actor"], "admin");
            assert!(
                record["correlation_id"]
                    .as_str()
                    .is_some_and(|id| id.starts_with("audit:")),
                "correlation id present: {record:?}"
            );
            assert!(correlation_ids.insert(record["correlation_id"].as_str().unwrap()));
            let serialized = record.to_string();
            assert!(
                !serialized.contains("nope"),
                "the supplied token is never recorded: {serialized}"
            );
        }
        let create_accepted = frames
            .iter()
            .find(|record| {
                record["action"] == "frame:CreateWorld" && record["outcome"] == "accepted"
            })
            .unwrap();
        assert_eq!(create_accepted["target"], "audit-arena");
        assert_eq!(create_accepted["parameters"]["created"], true);
    }

    #[tokio::test]
    async fn directory_frame_lists_worlds_without_an_admin_token() {
        let (hub, _) = memory_hub(crate::world_hub::HubLimits::default());
        let mut admin = Peer::connect_hub(hub.clone(), SessionConfig::default());
        admin
            .say(serde_json::json!({"type":"create_world","admin_token":"admin","world":"arena"}))
            .await;
        assert_eq!(admin.next().await.unwrap()["type"], "world_created");

        // No token at all: the directory is public metadata (#812).
        let mut guest = Peer::connect_hub(hub, SessionConfig::default());
        guest.say(serde_json::json!({"type":"directory"})).await;
        let listed = guest.next().await.unwrap();
        assert_eq!(listed["type"], "worlds");
        assert_eq!(listed["default"], "lobby");
        assert_eq!(listed["worlds"][0]["name"], "arena");
        assert_eq!(listed["worlds"][0]["presence"], 0);
    }

    #[tokio::test]
    async fn unauthenticated_frames_cannot_create_or_probe_worlds() {
        let (hub, opener) = memory_hub(crate::world_hub::HubLimits::default());
        for frame in [
            serde_json::json!({"type":"join","capability":"1.abc","world":"arena"}),
            serde_json::json!({"type":"info","capability":"1.abc","world":"arena"}),
            serde_json::json!({"type":"invite","admin_token":"wrong","display_name":"x","world":"arena"}),
        ] {
            let mut peer = Peer::connect_hub(hub.clone(), SessionConfig::default());
            peer.say(frame).await;
            assert_eq!(peer.next().await.unwrap()["message"], "unknown world");
        }
        assert_eq!(
            opener.opens.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "nothing was opened or created by outsiders"
        );
    }

    /// Oracle (#1067 F12.10 world-count activation slice): a session
    /// acting for an account at its per-account world limit is refused
    /// with the hub's existing `TooManyWorlds` message — on both the
    /// `create_world` frame and the lease path — while another
    /// account may still create, and a session with no account skips
    /// the quota exactly as before.
    #[tokio::test]
    async fn session_world_creation_enforces_the_caller_account_quota() {
        use crate::world_hub::ResolveError;
        let (hub, _) = memory_hub(crate::world_hub::HubLimits {
            max_worlds_per_account: 1,
            ..crate::world_hub::HubLimits::default()
        });
        assert!(hub.create_as("w1", Some("acct-a")).await.unwrap());
        let refused = ResolveError::TooManyWorlds.message();

        // The explicit create-world frame counts against the caller.
        let mut full = Peer::connect_hub_with_account(
            hub.clone(),
            SessionConfig::default(),
            Some("acct-a".to_owned()),
        );
        full.say(serde_json::json!({"type":"create_world","admin_token":"admin","world":"w2"}))
            .await;
        assert_eq!(full.next().await.unwrap()["message"], refused);
        full.close().await;

        // So does the lease path: an admin invite that would create a
        // new world for the full account is refused the same way.
        let mut lease_full = Peer::connect_hub_with_account(
            hub.clone(),
            SessionConfig::default(),
            Some("acct-a".to_owned()),
        );
        lease_full
            .say(serde_json::json!({"type":"invite","admin_token":"admin","display_name":"x","world":"w3"}))
            .await;
        assert_eq!(lease_full.next().await.unwrap()["message"], refused);
        lease_full.close().await;

        // Another account is unaffected, and no-account sessions skip
        // the quota exactly as the pre-quota paths did.
        let mut other = Peer::connect_hub_with_account(
            hub.clone(),
            SessionConfig::default(),
            Some("acct-b".to_owned()),
        );
        other
            .say(serde_json::json!({"type":"create_world","admin_token":"admin","world":"w2"}))
            .await;
        assert_eq!(other.next().await.unwrap()["type"], "world_created");
        other.close().await;

        let mut anon = Peer::connect_hub(hub.clone(), SessionConfig::default());
        anon.say(serde_json::json!({"type":"create_world","admin_token":"admin","world":"w-anon"}))
            .await;
        assert_eq!(anon.next().await.unwrap()["type"], "world_created");
        anon.close().await;
    }

    /// Oracle (#1067 F12.10 storage-boundary slice): a session
    /// acting for an account at its per-account storage limit is
    /// refused with the hub's `StorageQuota` message — on both the
    /// `create_world` frame and the lease path — while another
    /// account may still create, and a session with no account skips
    /// the quota exactly as before.
    #[tokio::test]
    async fn session_world_creation_surfaces_the_caller_storage_quota() {
        use crate::world_hub::{ResolveError, WorldOpener};
        use std::collections::HashMap;

        struct SizedOpener {
            inner: Arc<crate::world_hub::testing::MemoryOpener>,
            sizes: HashMap<String, u64>,
        }
        impl WorldOpener for SizedOpener {
            fn open<'a>(&'a self, name: &'a str, create: bool) -> crate::world_hub::OpenFuture<'a> {
                self.inner.open(name, create)
            }
            fn exists(&self, name: &str) -> bool {
                self.inner.exists(name)
            }
            fn list(&self) -> Vec<String> {
                self.inner.list()
            }
            fn durable(&self) -> bool {
                self.inner.durable()
            }
            fn stored_bytes(&self, name: &str) -> Option<u64> {
                self.sizes.get(name).copied()
            }
        }

        let opener = Arc::new(SizedOpener {
            inner: crate::world_hub::testing::MemoryOpener::new(false),
            sizes: HashMap::from([
                ("w60".to_owned(), 60),
                ("w50".to_owned(), 50),
                ("w51".to_owned(), 50),
            ]),
        });
        let dyn_opener: Arc<dyn WorldOpener> = opener;
        let hub = WorldHub::new(
            dyn_opener,
            Some("admin".to_owned()),
            "lobby",
            crate::world_hub::HubLimits {
                max_storage_bytes_per_account: 100,
                ..crate::world_hub::HubLimits::default()
            },
        );
        hub.lease_as(Some("w60"), Some("admin"), Some("acct-a"))
            .await
            .unwrap();
        assert_eq!(hub.storage_charged_by("acct-a"), 60);
        let refused = ResolveError::StorageQuota.message();

        // The explicit create-world frame counts the measured bytes
        // against the caller and is refused whole at the limit.
        let mut full = Peer::connect_hub_with_account(
            hub.clone(),
            SessionConfig::default(),
            Some("acct-a".to_owned()),
        );
        full.say(serde_json::json!({"type":"create_world","admin_token":"admin","world":"w50"}))
            .await;
        assert_eq!(full.next().await.unwrap()["message"], refused);
        full.close().await;

        // So does the lease path: an admin invite that would create a
        // new world for the full account is refused the same way.
        let mut lease_full = Peer::connect_hub_with_account(
            hub.clone(),
            SessionConfig::default(),
            Some("acct-a".to_owned()),
        );
        lease_full
            .say(serde_json::json!({"type":"invite","admin_token":"admin","display_name":"x","world":"w51"}))
            .await;
        assert_eq!(lease_full.next().await.unwrap()["message"], refused);
        lease_full.close().await;

        // Another account is unaffected, and no-account sessions skip
        // the quota exactly as the pre-quota paths did.
        let mut other = Peer::connect_hub_with_account(
            hub.clone(),
            SessionConfig::default(),
            Some("acct-b".to_owned()),
        );
        other
            .say(serde_json::json!({"type":"create_world","admin_token":"admin","world":"w51"}))
            .await;
        assert_eq!(other.next().await.unwrap()["type"], "world_created");
        other.close().await;

        let mut anon = Peer::connect_hub(hub.clone(), SessionConfig::default());
        anon.say(serde_json::json!({"type":"create_world","admin_token":"admin","world":"w-anon"}))
            .await;
        assert_eq!(anon.next().await.unwrap()["type"], "world_created");
        anon.close().await;
    }

    #[tokio::test]
    async fn routed_admin_history_authenticates_before_lookup_and_never_creates() {
        let (hub, opener) = memory_hub(crate::world_hub::HubLimits::default());
        invite_into(&hub, "arena", "ann").await;
        let opens = opener.opens.load(std::sync::atomic::Ordering::SeqCst);

        for world in ["arena", "missing"] {
            let mut denied = Peer::connect_hub(hub.clone(), SessionConfig::default());
            denied
                .say(serde_json::json!({
                    "type": "event_history_admin",
                    "admin_token": "wrong",
                    "world": world,
                }))
                .await;
            assert_eq!(denied.next().await.unwrap()["message"], "admin denied");
        }
        assert_eq!(
            opener.opens.load(std::sync::atomic::Ordering::SeqCst),
            opens,
            "invalid admin tokens are rejected without resolving either route"
        );

        let mut missing = Peer::connect_hub(hub.clone(), SessionConfig::default());
        missing
            .say(serde_json::json!({
                "type": "event_history_admin",
                "admin_token": "admin",
                "world": "missing",
            }))
            .await;
        assert_eq!(missing.next().await.unwrap()["message"], "unknown world");
        assert_eq!(
            opener.known.lock().unwrap().clone(),
            vec!["arena".to_owned()],
            "an authenticated history read does not create a missing world"
        );
        assert_eq!(
            opener.opens.load(std::sync::atomic::Ordering::SeqCst),
            opens,
            "a non-creating history read does not open the world"
        );

        let mut existing = Peer::connect_hub(hub, SessionConfig::default());
        existing
            .say(serde_json::json!({
                "type": "event_history_admin",
                "admin_token": "admin",
                "world": "arena",
            }))
            .await;
        let begin = existing.next().await.unwrap();
        assert_eq!(begin["type"], "event_history_begin");
        assert_eq!(begin["world_id"], "arena");
        assert_eq!(existing.next().await.unwrap()["type"], "records");
    }

    #[tokio::test]
    async fn many_sessions_across_many_worlds_stay_separate() {
        let (hub, _) = memory_hub(crate::world_hub::HubLimits::default());
        let mut tasks = tokio::task::JoinSet::new();
        for world in 0..8 {
            for player in 0..8 {
                let hub = hub.clone();
                tasks.spawn(async move {
                    let name = format!("world-{world}");
                    let capability = invite_into(&hub, &name, &format!("p{player}")).await;
                    let mut peer = Peer::connect_hub(hub, SessionConfig::default());
                    peer.say(serde_json::json!({
                        "type": "join", "capability": capability, "world": name
                    }))
                    .await;
                    let snapshot = peer.next().await.unwrap();
                    assert_eq!(snapshot["snapshot"]["world_id"], name.as_str());
                    peer.say(serde_json::json!({
                        "type": "chat", "text": format!("{name}/{player}")
                    }))
                    .await;
                    // Every event this session sees was said in its own world.
                    let mut seen = 0;
                    while seen < 1 {
                        let frame = peer.next().await.unwrap();
                        if frame["type"] == "event" {
                            let text = frame["event"]["kind"]["data"].as_str().unwrap_or_default();
                            assert!(text.starts_with(&name), "{name} saw {text}");
                            seen += 1;
                        }
                    }
                });
            }
        }
        while let Some(result) = tasks.join_next().await {
            result.unwrap();
        }
        assert_eq!(hub.open_count(), 8);
    }

    #[tokio::test]
    async fn a_session_over_the_ceiling_is_refused_politely() {
        let (hub, _) = memory_hub(crate::world_hub::HubLimits {
            max_sessions: 1,
            ..crate::world_hub::HubLimits::default()
        });
        let capability = invite_into(&hub, "arena", "ann").await;
        let mut first = Peer::connect_hub(hub.clone(), SessionConfig::default());
        first
            .say(serde_json::json!({"type":"join","capability": capability,"world":"arena"}))
            .await;
        assert_eq!(first.next().await.unwrap()["type"], "snapshot");
        let mut second = Peer::connect_hub(hub, SessionConfig::default());
        second
            .say(serde_json::json!({"type":"join","capability": capability,"world":"arena"}))
            .await;
        assert_eq!(
            second.next().await.unwrap()["message"],
            "server is busy; try again shortly"
        );
    }

    #[tokio::test]
    async fn records_queries_need_a_valid_capability() {
        let svc = service_with_records(None);
        let mut peer = Peer::connect(svc, SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "records",
            "capability": "0.00",
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["message"], "join denied");
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn admin_upload_pins_validates_and_activates_a_roc_program() {
        use iroh_blobs::store::mem::MemStore;

        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let blobs: Store = MemStore::new().into();
        let svc = WorldService::new(world.clone(), Some("admin".to_owned()))
            .with_blob_store(blobs.clone());
        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm");
        let hash = module_hash(wasm);

        let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "install_begin",
            "admin_token": "wrong",
            "total_bytes": wasm.len(),
            "module_hash": hash,
            "seed": 12,
        }))
        .await;
        assert_eq!(
            peer.next().await.unwrap()["message"],
            "module install denied"
        );

        let (_, guest) = world
            .issue("ada".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let mut peer = Peer::connect(svc, SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "install_begin",
            "admin_token": "admin",
            "total_bytes": wasm.len(),
            "module_hash": null,
            "seed": 12,
        }))
        .await;
        let ready = peer.next().await.unwrap();
        assert_eq!(ready["type"], "upload_ready");
        let chunk_bytes = usize::try_from(ready["chunk_bytes"].as_u64().unwrap()).unwrap();
        for (index, chunk) in wasm.chunks(chunk_bytes).enumerate() {
            peer.say(serde_json::json!({
                "type": "install_chunk",
                "offset": index * chunk_bytes,
                "data_hex": encode_hex(chunk),
            }))
            .await;
        }
        peer.say(serde_json::json!({"type": "install_end"})).await;
        let ack = peer.next().await.unwrap();
        assert_eq!(ack["type"], "module_installed");
        assert_eq!(ack["module_hash"], hash);

        let hash: iroh_blobs::Hash = hash.parse().unwrap();
        assert!(
            blobs.blobs().has(hash).await.unwrap(),
            "uploaded module is pinned in the blob store"
        );
        assert!(
            world
                .view(guest.clone())
                .await
                .unwrap()
                .as_deref()
                .is_some_and(|view| view.contains("count=0"))
        );
        world.input(guest.clone(), b"inc".to_vec()).await.unwrap();
        assert!(
            world
                .view(guest)
                .await
                .unwrap()
                .as_deref()
                .is_some_and(|view| view.contains("count=1"))
        );
    }

    #[cfg(feature = "sandbox-exec")]
    #[test]
    fn a_module_upload_deadline_grows_with_its_size() {
        use super::super::install::{
            MODULE_UPLOAD_IDLE, MODULE_UPLOAD_MIN_BYTES_PER_SEC, module_upload_deadline,
        };
        assert_eq!(
            module_upload_deadline(1),
            MODULE_UPLOAD_IDLE + Duration::from_secs(1)
        );
        assert_eq!(
            module_upload_deadline(MODULE_UPLOAD_MIN_BYTES_PER_SEC * 10),
            MODULE_UPLOAD_IDLE + Duration::from_secs(10)
        );
        // The largest module still has a bound, under 18 minutes.
        let largest = module_upload_deadline(MAX_WORLD_MODULE_BYTES);
        assert_eq!(largest, MODULE_UPLOAD_IDLE + Duration::from_secs(1024));
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test(start_paused = true)]
    async fn a_trickled_module_upload_ends_at_its_deadline() {
        // #5685 row 4 (slow input): a client that sends one byte just
        // inside every idle window used to hold its upload slot forever.
        // The whole upload now ends by its deadline: here 64 bytes get
        // the 30 s idle bound plus one second.
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let svc = WorldService::new(world, Some("admin".to_owned()));
        let mut peer = Peer::connect(svc, SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "install_begin",
            "admin_token": "admin",
            "total_bytes": 64,
            "module_hash": null,
            "seed": 12,
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["type"], "upload_ready");
        let started = tokio::time::Instant::now();
        // The byte lands well inside the 30 s idle window, so only the
        // deadline can end the upload.
        tokio::time::sleep(Duration::from_secs(20)).await;
        peer.say(serde_json::json!({
            "type": "install_chunk",
            "offset": 0,
            "data_hex": "00",
        }))
        .await;
        let reply = peer.next().await.unwrap();
        let ended = started.elapsed();
        assert_eq!(reply["type"], "error", "{reply}");
        assert_eq!(
            reply["message"], "module upload exceeded its deadline",
            "{reply}"
        );
        assert!(
            (Duration::from_secs(31)..Duration::from_secs(32)).contains(&ended),
            "the upload ended after {ended:?}"
        );
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn admin_upload_rejects_duplicate_json_keys_in_chunk_and_install_end() {
        // Regression test for issue #6523: install_module_session parsed
        // chunk and install_end frames with plain serde_json::from_str, so
        // duplicate keys in fields ClientFrame ignores (unknown fields, or
        // nested inside an ignored object) collapsed silently — unlike
        // every other ClientFrame path, which routes through
        // parse_json_without_duplicate_keys (PR #6508, issue #6501).
        // Oracle: the strict duplicate-key parser refuses the frame before
        // any chunk bytes are appended or the upload counts as complete,
        // ending the install with the existing parse-failure errors.
        use iroh_blobs::store::mem::MemStore;

        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let blobs: Store = MemStore::new().into();
        let svc = WorldService::new(world, Some("admin".to_owned())).with_blob_store(blobs);

        let chunk_frames: [(&str, &str); 2] = [
            (
                "duplicate unknown key in chunk",
                r#"{"type":"install_chunk","offset":0,"data_hex":"00","bogus":1,"bogus":2}"#,
            ),
            (
                "duplicate key nested in ignored chunk object",
                r#"{"type":"install_chunk","offset":0,"data_hex":"00","extra":{"a":1,"a":2}}"#,
            ),
        ];
        for (case, text) in chunk_frames {
            let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
            peer.say(serde_json::json!({
                "type": "install_begin",
                "admin_token": "admin",
                "total_bytes": 1,
                "module_hash": null,
                "seed": 12,
            }))
            .await;
            assert_eq!(peer.next().await.unwrap()["type"], "upload_ready", "{case}");
            peer.say_text(text).await;
            let reply = peer.next().await.unwrap();
            assert_eq!(reply["type"], "error", "{case}: {reply}");
            assert_eq!(
                reply["message"], "expected module chunk frame",
                "{case}: {reply}"
            );
            assert!(peer.next().await.is_none(), "{case}");
            peer.task.await.unwrap();
        }

        let mut peer = Peer::connect(svc, SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "install_begin",
            "admin_token": "admin",
            "total_bytes": 1,
            "module_hash": null,
            "seed": 12,
        }))
        .await;
        assert_eq!(peer.next().await.unwrap()["type"], "upload_ready");
        peer.say(serde_json::json!({
            "type": "install_chunk",
            "offset": 0,
            "data_hex": "00",
        }))
        .await;
        peer.say_text(r#"{"type":"install_end","bogus":1,"bogus":2}"#)
            .await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["type"], "error", "install_end: {reply}");
        assert_eq!(
            reply["message"], "expected install_end frame",
            "install_end: {reply}"
        );
        assert!(peer.next().await.is_none(), "install_end");
        peer.task.await.unwrap();
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn admin_fuel_limit_applies_to_installed_programs() {
        use iroh_blobs::store::mem::MemStore;

        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let hash = module_hash(&wasm);
        let starved = crate::world_limits::RuntimeLimits {
            sandbox: crate::sandbox::SandboxLimits {
                fuel: 1,
                ..crate::sandbox::SandboxLimits::default()
            },
            ..crate::world_limits::RuntimeLimits::default()
        };
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let svc = WorldService::new(world, Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_runtime_limits(starved);
        assert!(matches!(
            svc.install_wasm(Some("admin"), wasm.clone(), 12, &hash)
                .await,
            Err(InstallError::InvalidModule)
        ));

        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let svc = WorldService::new(world, Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into());
        svc.set_execution_profile(
            Some("admin"),
            crate::world_limits::WorldExecutionProfile {
                wasm_fuel: Some(1),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert!(matches!(
            svc.install_wasm(Some("admin"), wasm.clone(), 12, &hash)
                .await,
            Err(InstallError::InvalidModule)
        ));

        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let svc = WorldService::new(world, Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into());
        svc.install_wasm(Some("admin"), wasm, 12, &hash)
            .await
            .expect("default limits install");
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn source_only_policy_rejects_raw_modules_but_preserves_normal_mode() {
        use iroh_blobs::store::mem::MemStore;

        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let hash = module_hash(&wasm);
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let service = WorldService::new(world.clone(), Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_source_only(true);

        assert!(service.source_only());
        assert!(matches!(
            service
                .install_wasm(Some("wrong"), wasm.clone(), 1, &hash)
                .await,
            Err(InstallError::Unauthorized)
        ));
        assert!(matches!(
            service
                .install_wasm(Some("admin"), wasm.clone(), 1, &hash)
                .await,
            Err(InstallError::RawModuleDisabled)
        ));
        assert_eq!(service.active_module_hash().await, None);

        let normal = WorldService::new(
            WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap()),
            Some("admin".to_owned()),
        )
        .with_blob_store(MemStore::new().into());
        normal
            .install_wasm(Some("admin"), wasm, 1, &hash)
            .await
            .expect("raw modules stay supported by default");
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn module_trust_list_allows_empty_refuses_unsigned_and_accepts_trusted_signer() {
        use iroh_blobs::store::mem::MemStore;

        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let hash = module_hash(&wasm);

        let empty = WorldService::new(
            WorldHandle::spawn(WorldCore::new("empty-trust", WorldLimits::default()).unwrap()),
            Some("admin".to_owned()),
        )
        .with_blob_store(MemStore::new().into());
        empty
            .install_wasm(Some("admin"), wasm.clone(), 1, &hash)
            .await
            .expect("empty trust list keeps legacy installs working");

        let signer = SigningKey::from_bytes(&[42; 32]);
        let trusted = WorldService::new(
            WorldHandle::spawn(WorldCore::new("trusted", WorldLimits::default()).unwrap()),
            Some("admin".to_owned()),
        )
        .with_blob_store(MemStore::new().into())
        .with_module_trust_keys(vec![signer.verifying_key().to_bytes()]);
        assert_eq!(
            trusted
                .install_wasm(Some("admin"), wasm.clone(), 1, &hash)
                .await,
            Err(InstallError::UntrustedModule),
            "a non-empty trust list refuses unsigned uploads"
        );

        let mut message = b"developing-today/id-world-module/v1\0".to_vec();
        message.extend_from_slice(blake3::hash(&wasm).as_bytes());
        let signature = ModuleSignature {
            public_key: hex_encode(&signer.verifying_key().to_bytes()),
            signature: hex_encode(&signer.sign(&message).to_bytes()),
        };
        trusted
            .install_wasm_with_signature(Some("admin"), wasm, 2, &hash, Some(&signature))
            .await
            .expect("a trust-listed signer may install the module");
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn source_only_policy_rejects_streaming_upload_before_accepting_chunks() {
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let service = WorldService::new(world, Some("admin".to_owned())).with_source_only(true);
        let mut peer = Peer::connect(service, SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "install_begin",
            "admin_token": "admin",
            "total_bytes": 32,
            "module_hash": null,
            "seed": 1,
        }))
        .await;
        let error = peer.next().await.unwrap();
        assert_eq!(error["type"], "error");
        assert!(error["message"].as_str().unwrap().contains("source-only"));
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn bad_module_replacement_preserves_the_active_program() {
        use iroh_blobs::store::mem::MemStore;

        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm");
        let sandbox =
            crate::sandbox::Sandbox::compile(wasm, crate::sandbox::SandboxLimits::default())
                .unwrap();
        let world = WorldHandle::spawn_with_program(
            WorldCore::new("counter", WorldLimits::default()).unwrap(),
            Box::new(sandbox.instantiate(1).unwrap()),
        );
        let blobs: Store = MemStore::new().into();
        let service =
            WorldService::new(world.clone(), Some("admin".to_owned())).with_blob_store(blobs);
        let (_, guest) = world.issue("guest", WorldScopes::GUEST).await.unwrap();
        assert!(
            world
                .view(guest.clone())
                .await
                .unwrap()
                .as_deref()
                .is_some_and(|view| view.contains("count=0"))
        );

        let bad = b"not wasm".to_vec();
        let hash = module_hash(&bad);
        assert_eq!(
            service
                .install_wasm(Some("admin"), bad, 2, &hash)
                .await
                .unwrap_err(),
            InstallError::InvalidModule
        );
        assert!(
            world
                .view(guest.clone())
                .await
                .unwrap()
                .as_deref()
                .is_some_and(|view| view.contains("count=0"))
        );
        world.input(guest.clone(), b"inc".to_vec()).await.unwrap();
        assert!(
            world
                .view(guest)
                .await
                .unwrap()
                .as_deref()
                .is_some_and(|view| view.contains("count=1"))
        );
    }

    #[tokio::test]
    async fn invites_are_disabled_without_an_admin_secret() {
        let mut peer = Peer::connect(service(None), SessionConfig::default());
        peer.say(serde_json::json!({"type":"invite","admin_token":"","display_name":"x"}))
            .await;
        assert_eq!(
            peer.next().await.unwrap()["message"],
            "invites are not enabled"
        );
    }

    #[tokio::test]
    async fn chat_is_broadcast_and_rejections_are_private() {
        let svc = service(None);
        let (_, alice) = svc
            .world()
            .issue("alice".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let (_, watcher) = svc
            .world()
            .issue("watcher".to_owned(), WorldScopes::JOIN)
            .await
            .unwrap();
        let mut a = Peer::connect(svc.clone(), SessionConfig::default());
        let mut w = Peer::connect(svc, SessionConfig::default());
        a.say(serde_json::json!({"type":"join","capability":alice.expose()}))
            .await;
        w.say(serde_json::json!({"type":"join","capability":watcher.expose()}))
            .await;
        assert_eq!(a.next().await.unwrap()["type"], "snapshot");
        assert_eq!(w.next().await.unwrap()["type"], "snapshot");

        // Oracle: a join-only participant cannot speak; the scope preflight
        // rejects before dispatch, and only they hear about it.
        w.say(serde_json::json!({"type":"chat","text":"psst"}))
            .await;
        let refusal = w.next().await.unwrap();
        assert_eq!(refusal["type"], "error", "{refusal}");
        assert_eq!(refusal["message"], "join denied", "{refusal}");

        // Chat reaches the guest; the join-only watcher hears the next
        // non-chat event instead, past a gap in sequence numbers.
        a.say(serde_json::json!({"type":"chat","text":"hello"}))
            .await;
        let frame = a.next().await.unwrap();
        assert_eq!(frame["type"], "event");
        assert!(frame.to_string().contains("hello"));
        a.say(serde_json::json!({"type":"input","data_hex":"00"}))
            .await;
        let frame = w.next().await.unwrap();
        assert_eq!(frame["type"], "event");
        assert_eq!(frame["event"]["sequence"], 2, "{frame}");
        assert!(!frame.to_string().contains("hello"), "{frame}");
        assert_eq!(a.next().await.unwrap()["event"]["sequence"], 2);
        a.say(serde_json::json!({"type":"input","data_hex":"xyz"}))
            .await;
        assert_eq!(
            a.next().await.unwrap()["message"],
            "input data must be hexadecimal"
        );
        a.say(serde_json::json!({"type":"join","capability":"x"}))
            .await;
        assert_eq!(a.next().await.unwrap()["message"], "already joined");
    }

    fn kinds(events: &serde_json::Value) -> Vec<String> {
        events
            .as_array()
            .unwrap()
            .iter()
            .map(|event| event["kind"]["kind"].as_str().unwrap().to_owned())
            .collect()
    }

    #[tokio::test]
    async fn chat_visibility_a_join_only_joiner_gets_a_snapshot_without_chat() {
        let svc = service(None);
        let world = svc.world();
        let (_, guest) = world
            .issue("guest".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let (_, join_only) = world
            .issue("join".to_owned(), WorldScopes::JOIN)
            .await
            .unwrap();
        let (_, reader) = world
            .issue(
                "reader".to_owned(),
                WorldScopes::from_names(["join", "history"]).unwrap(),
            )
            .await
            .unwrap();
        world
            .chat(guest.clone(), "secret".to_owned())
            .await
            .unwrap();
        world.input(guest.clone(), b"move".to_vec()).await.unwrap();

        for (token, sees_chat) in [(&guest, true), (&reader, true), (&join_only, false)] {
            let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
            peer.say(serde_json::json!({"type":"join","capability":token.expose()}))
                .await;
            let frame = peer.next().await.unwrap();
            assert_eq!(frame["type"], "snapshot");
            let events = &frame["snapshot"]["events"];
            assert_eq!(frame["snapshot"]["current_sequence"], 2);
            assert_eq!(
                kinds(events),
                if sees_chat {
                    vec!["chat", "input"]
                } else {
                    vec!["input"]
                },
                "{frame}"
            );
            assert_eq!(frame.to_string().contains("secret"), sees_chat, "{frame}");
        }

        // A rejoin from a cursor goes through catch-up, which projects too.
        let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
        peer.say(serde_json::json!({"type":"join","capability":join_only.expose(),"after":0}))
            .await;
        let frame = peer.next().await.unwrap();
        assert_eq!(frame["type"], "event", "{frame}");
        assert_eq!(frame["event"]["sequence"], 2);
        assert!(!frame.to_string().contains("secret"));
    }

    #[tokio::test]
    async fn chat_visibility_a_live_install_never_shows_a_session_the_seed() {
        // The raw broadcast carries the real seed; the session sends a
        // snapshot and a program-changed frame instead, and every frame it
        // sends is built from the projection.
        let svc = service(None);
        let world = svc.world();
        let (_, guest) = world
            .issue("guest".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
        peer.say(serde_json::json!({"type":"join","capability":guest.expose()}))
            .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");
        world
            .install_program("ab".repeat(32), 424_242, Box::new(NoProgram))
            .await
            .unwrap();
        let mut frames = Vec::new();
        loop {
            let frame = peer.next().await.unwrap();
            let done = frame["type"] == "program_changed";
            frames.push(frame);
            if done {
                break;
            }
        }
        let text = serde_json::to_string(&frames).unwrap();
        assert!(!text.contains("424242"), "{text}");
        assert!(text.contains(&"ab".repeat(32)), "the module hash is kept");
    }

    #[tokio::test]
    async fn join_requires_the_module_identity_checked_before_connect() {
        // Oracle: the actor's active module hash is the only accepted expected
        // identity, and the comparison is serialized with join authorization
        // and snapshot creation.
        let service = service(None);
        let world = service.world().clone();
        let (_, guest) = world
            .issue("guest".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let preflight_hash = "a".repeat(64);
        world
            .install_program(preflight_hash.clone(), 1, Box::new(NoProgram))
            .await
            .unwrap();

        let mut current = Peer::connect(service.clone(), SessionConfig::default());
        current
            .say(serde_json::json!({
                "type": "join",
                "capability": guest.expose(),
                "expected_module_hash": preflight_hash,
            }))
            .await;
        assert_eq!(current.next().await.unwrap()["type"], "snapshot");
        current.close().await;

        // Model the preflight/join race: a successful preflight observed the
        // previous hash, but the actor has installed a different module by the
        // time it processes the join frame. It must refuse before snapshot.
        world
            .install_program("b".repeat(64), 2, Box::new(NoProgram))
            .await
            .unwrap();
        let mut stale = Peer::connect(service.clone(), SessionConfig::default());
        stale
            .say(serde_json::json!({
                "type": "join",
                "capability": guest.expose(),
                "expected_module_hash": "a".repeat(64),
            }))
            .await;
        let refused = stale.next().await.unwrap();
        assert_eq!(refused["type"], "error", "{refused}");
        assert_eq!(refused["message"], "join denied", "{refused}");
        stale.close().await;

        let mut missing = Peer::connect(service, SessionConfig::default());
        missing
            .say(serde_json::json!({
                "type": "join",
                "capability": guest.expose(),
            }))
            .await;
        let refused = missing.next().await.unwrap();
        assert_eq!(refused["type"], "error", "{refused}");
        assert_eq!(refused["message"], "join denied", "{refused}");
        missing.close().await;
    }

    #[tokio::test]
    async fn chat_visibility_the_live_stream_follows_the_viewers_scopes() {
        let svc = service(None);
        let world = svc.world();
        let (_, guest) = world
            .issue("guest".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let (_, join_only) = world
            .issue("join".to_owned(), WorldScopes::JOIN)
            .await
            .unwrap();
        let (_, reader) = world
            .issue(
                "reader".to_owned(),
                WorldScopes::from_names(["join", "history"]).unwrap(),
            )
            .await
            .unwrap();
        let mut watcher = Peer::connect(svc.clone(), SessionConfig::default());
        let mut reading = Peer::connect(svc.clone(), SessionConfig::default());
        for (peer, token) in [(&mut watcher, &join_only), (&mut reading, &reader)] {
            peer.say(serde_json::json!({"type":"join","capability":token.expose()}))
                .await;
            assert_eq!(peer.next().await.unwrap()["type"], "snapshot");
        }

        world
            .chat(guest.clone(), "secret".to_owned())
            .await
            .unwrap();
        world.input(guest.clone(), b"move".to_vec()).await.unwrap();

        let frame = reading.next().await.unwrap();
        assert!(frame.to_string().contains("secret"), "{frame}");
        assert_eq!(reading.next().await.unwrap()["event"]["sequence"], 2);
        // The join-only watcher's first event is the input, after the gap.
        let frame = watcher.next().await.unwrap();
        assert_eq!(frame["type"], "event", "{frame}");
        assert_eq!(frame["event"]["sequence"], 2, "{frame}");
        assert!(!frame.to_string().contains("secret"));

        // Oracle: HISTORY permits reading, not speaking. The CHAT scope
        // preflight refuses this frame before dispatch.
        reading
            .say(serde_json::json!({"type":"chat","text":"hi"}))
            .await;
        let refusal = reading.next().await.unwrap();
        assert_eq!(refusal["type"], "error", "{refusal}");
        assert_eq!(refusal["message"], "join denied", "{refusal}");
        assert_eq!(world.snapshot(guest).await.unwrap().current_sequence, 2);
    }

    // ---- Design #835 phase 3 (#8036): joined builder/moderator frames ----

    /// A journal the test can inspect, so session tests can assert the
    /// audit records a frame wrote — and, for denials, did not write.
    #[derive(Clone, Default)]
    struct CapturingJournal(std::sync::Arc<std::sync::Mutex<Vec<crate::world::JournalEntry>>>);

    impl CapturingJournal {
        fn entries(&self) -> Vec<crate::world::JournalEntry> {
            self.0.lock().unwrap().clone()
        }
    }

    impl crate::world::WorldJournal for CapturingJournal {
        fn append(&mut self, entry: &crate::world::JournalEntry) -> anyhow::Result<()> {
            self.0.lock().unwrap().push(entry.clone());
            Ok(())
        }

        fn append_transaction(
            &mut self,
            entries: &[crate::world::JournalEntry],
        ) -> anyhow::Result<()> {
            self.0.lock().unwrap().extend_from_slice(entries);
            Ok(())
        }
    }

    /// Reject every write so session tests can exercise effect handling when
    /// durable audit persistence fails.
    #[derive(Clone, Default)]
    struct FailingJournal(Arc<std::sync::atomic::AtomicUsize>);

    impl FailingJournal {
        fn attempts(&self) -> usize {
            self.0.load(std::sync::atomic::Ordering::Relaxed)
        }

        fn record_attempt(&self) {
            self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }

    impl crate::world::WorldJournal for FailingJournal {
        fn append(&mut self, _entry: &crate::world::JournalEntry) -> anyhow::Result<()> {
            self.record_attempt();
            anyhow::bail!("injected journal append failure")
        }

        fn append_transaction(
            &mut self,
            _entries: &[crate::world::JournalEntry],
        ) -> anyhow::Result<()> {
            self.record_attempt();
            anyhow::bail!("injected journal transaction failure")
        }
    }

    /// A durable session service whose journal fails every write and counts
    /// attempts, so failure-path tests prove they reached persistence.
    fn durable_service_with_failing_journal(
        core: WorldCore,
    ) -> (WorldHandle, WorldService, FailingJournal) {
        use iroh_blobs::store::mem::MemStore;

        let journal = FailingJournal::default();
        let world =
            WorldHandle::spawn_durable(core, Box::new(NoProgram), Some(Box::new(journal.clone())));
        let blobs: Store = MemStore::new().into();
        let service =
            WorldService::new(world.clone(), Some("admin".to_owned())).with_blob_store(blobs);
        (world, service, journal)
    }

    /// A durable world behind a session service with a blob store, so
    /// joined installs can pin their module and journal their audit.
    fn durable_service() -> (WorldHandle, WorldService, CapturingJournal) {
        use iroh_blobs::store::mem::MemStore;

        let journal = CapturingJournal::default();
        let world = WorldHandle::spawn_durable(
            WorldCore::new("lobby", WorldLimits::default()).unwrap(),
            Box::new(NoProgram),
            Some(Box::new(journal.clone())),
        );
        let blobs: Store = MemStore::new().into();
        let service =
            WorldService::new(world.clone(), Some("admin".to_owned())).with_blob_store(blobs);
        (world, service, journal)
    }

    async fn join_as(service: &WorldService, token: &JoinCapability) -> Peer {
        let mut peer = Peer::connect(service.clone(), SessionConfig::default());
        peer.say(serde_json::json!({"type": "join", "capability": token.expose()}))
            .await;
        assert_eq!(peer.next().await.unwrap()["type"], "snapshot");
        peer
    }

    /// Read until a frame of `wanted` type arrives (broadcasts and view
    /// frames interleave freely in a joined session).
    async fn next_of_type(peer: &mut Peer, wanted: &str) -> serde_json::Value {
        tokio::time::timeout(SESSION_FRAME_TIMEOUT, async {
            loop {
                let frame = peer
                    .next()
                    .await
                    .unwrap_or_else(|| panic!("session closed before a {wanted} frame"));
                if frame["type"] == wanted {
                    return frame;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for a {wanted} frame"))
    }

    /// Read until an `error` frame arrives, failing if a frame of the
    /// `forbidden` type shows up first. `next_of_type` alone would skip a
    /// success ack sent ahead of a failure and so could not prove its absence.
    async fn next_error_before(peer: &mut Peer, forbidden: &str) -> serde_json::Value {
        tokio::time::timeout(SESSION_FRAME_TIMEOUT, async {
            loop {
                let frame = peer
                    .next()
                    .await
                    .expect("session closed before an error frame");
                assert_ne!(
                    frame["type"], forbidden,
                    "a {forbidden} frame must not precede the failure: {frame}"
                );
                if frame["type"] == "error" {
                    return frame;
                }
            }
        })
        .await
        .expect("timed out waiting for an error frame")
    }

    /// Send an upload's chunks after its `upload_ready`, then
    /// `install_end`; returns nothing — the caller reads the outcome.
    async fn upload_chunks(peer: &mut Peer, ready: &serde_json::Value, bytes: &[u8]) {
        let chunk_bytes = usize::try_from(ready["chunk_bytes"].as_u64().unwrap()).unwrap();
        for (index, chunk) in bytes.chunks(chunk_bytes).enumerate() {
            peer.say(serde_json::json!({
                "type": "install_chunk",
                "offset": index * chunk_bytes,
                "data_hex": encode_hex(chunk),
            }))
            .await;
        }
        peer.say(serde_json::json!({"type": "install_end"})).await;
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn joined_builder_installs_and_journals_builder_installed() {
        let (world, service, journal) = durable_service();
        let (builder, builder_token) = world
            .issue(
                "builder".to_owned(),
                WorldScopes::from_role("builder").unwrap(),
            )
            .await
            .unwrap();
        let mut peer = join_as(&service, &builder_token).await;

        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm");
        let hash = module_hash(wasm);
        // No `admin_token` field at all: the joined path must not need
        // one, and serde must accept its absence.
        peer.say(serde_json::json!({
            "type": "install_begin",
            "total_bytes": wasm.len(),
            "module_hash": hash,
            "seed": 12,
        }))
        .await;
        let ready = next_of_type(&mut peer, "upload_ready").await;
        upload_chunks(&mut peer, &ready, wasm).await;
        let ack = next_of_type(&mut peer, "module_installed").await;
        assert_eq!(ack["module_hash"], hash);

        let entries = journal.entries();
        assert!(
            entries.iter().any(|entry| matches!(
                entry,
                crate::world::JournalEntry::BuilderInstalled { by, module_hash, .. }
                if *by == builder.id && *module_hash == hash
            )),
            "install must be journal-attributed to the builder: {entries:?}"
        );
        assert!(
            entries.iter().any(|entry| matches!(
                entry,
                crate::world::JournalEntry::Committed { event }
                    if matches!(
                        &event.kind,
                        crate::world::WorldEventKind::ProgramInstalled { trust: Some(decision), .. }
                            if decision.basis == crate::world::TrustBasis::NoTrustList
                                && decision.publisher.is_none()
                    )
            )),
            "the install event must record the no-trust-list decision: {entries:?}"
        );

        // The installed program is live for ordinary participants.
        let (_, guest) = world
            .issue("ada".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        assert!(
            world
                .view(guest)
                .await
                .unwrap()
                .as_deref()
                .is_some_and(|view| view.contains("count=0")),
            "the builder-installed program must serve views"
        );
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn joined_builder_install_journal_failure_does_not_ack_or_activate() {
        let mut core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        let (_, builder_token) = core
            .issue_capability(
                "builder",
                WorldScopes::from_role("builder").unwrap(),
                crate::world::CapabilityBounds::default(),
            )
            .unwrap();
        let (_, guest_token) = core
            .issue_capability(
                "guest",
                WorldScopes::GUEST,
                crate::world::CapabilityBounds::default(),
            )
            .unwrap();
        let (world, service, journal) = durable_service_with_failing_journal(core);
        let mut peer = join_as(&service, &builder_token).await;
        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm");
        peer.say(serde_json::json!({
            "type": "install_begin",
            "total_bytes": wasm.len(),
            "module_hash": module_hash(wasm),
            "seed": 12,
        }))
        .await;
        let ready = next_of_type(&mut peer, "upload_ready").await;
        upload_chunks(&mut peer, &ready, wasm).await;

        let failed = next_error_before(&mut peer, "module_installed").await;
        assert_eq!(
            failed["message"], "world could not activate the module",
            "the error must come from the failed activation transaction: {failed}"
        );
        assert_eq!(
            journal.attempts(),
            1,
            "the install journal transaction must be attempted"
        );
        assert_eq!(
            world.view(guest_token).await.unwrap(),
            None,
            "the old program must remain active when the install transaction fails"
        );
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn joined_builder_install_with_trusted_signer_journals_signature_decision() {
        use iroh_blobs::store::mem::MemStore;

        let journal = CapturingJournal::default();
        let world = WorldHandle::spawn_durable(
            WorldCore::new("lobby", WorldLimits::default()).unwrap(),
            Box::new(NoProgram),
            Some(Box::new(journal.clone())),
        );
        let signer = SigningKey::from_bytes(&[42; 32]);
        let publisher = hex_encode(&signer.verifying_key().to_bytes());
        let service = WorldService::new(world.clone(), Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_trust_keys(vec![signer.verifying_key().to_bytes()]);
        let (builder, builder_token) = world
            .issue(
                "builder".to_owned(),
                WorldScopes::from_role("builder").unwrap(),
            )
            .await
            .unwrap();
        let mut peer = join_as(&service, &builder_token).await;

        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm");
        let hash = module_hash(wasm);
        let mut message = b"developing-today/id-world-module/v1\0".to_vec();
        message.extend_from_slice(blake3::hash(wasm).as_bytes());
        let signature = hex_encode(&signer.sign(&message).to_bytes());
        peer.say(serde_json::json!({
            "type": "install_begin",
            "total_bytes": wasm.len(),
            "module_hash": hash,
            "seed": 12,
            "signature": {"public_key": publisher, "signature": signature},
        }))
        .await;
        let ready = next_of_type(&mut peer, "upload_ready").await;
        upload_chunks(&mut peer, &ready, wasm).await;
        let ack = next_of_type(&mut peer, "module_installed").await;
        assert_eq!(ack["module_hash"], hash);

        let entries = journal.entries();
        assert!(
            entries.iter().any(|entry| matches!(
                entry,
                crate::world::JournalEntry::BuilderInstalled { by, .. } if *by == builder.id
            )),
            "install must be journal-attributed to the builder: {entries:?}"
        );
        assert!(
            entries.iter().any(|entry| matches!(
                entry,
                crate::world::JournalEntry::Committed { event }
                    if matches!(
                        &event.kind,
                        crate::world::WorldEventKind::ProgramInstalled { trust: Some(decision), .. }
                            if decision.basis == crate::world::TrustBasis::SignatureVerified
                                && decision.publisher.as_deref() == Some(publisher.as_str())
                    )
            )),
            "the install event must record the verified publisher: {entries:?}"
        );
    }

    /// #8280 slice 2: a bundle exported and forked offline sideloads into a
    /// fresh trust-listed world, runs, and the install record matches the
    /// bundle; tampered and untrusted bundles install nothing.
    /// #8281 acceptance: a bundle published to a self-hosted registry is
    /// listed and fetched by a second host over iroh and installs through
    /// the same verification path as a sideloaded file.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn a_bundle_fetched_from_a_registry_over_iroh_installs_like_a_sideload() {
        use crate::program_bundle::{ProgramSpec, export};
        use crate::program_gallery::Gallery;
        use crate::program_registry::{AdmitAll, ListQuery, Registry};
        use crate::program_registry_net::{REGISTRY_ALPN, RegistryProtocol, fetch, list, publish};
        use iroh::{Endpoint, EndpointAddr, RelayMode, TransportAddr, endpoint::presets};
        use iroh_blobs::store::mem::MemStore;

        async fn endpoint() -> Endpoint {
            Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .bind()
                .await
                .unwrap()
        }
        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let author = SigningKey::from_bytes(&[43; 32]);
        let bundle = export(
            wasm,
            ProgramSpec {
                name: "counter",
                version: 1,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &author,
        )
        .unwrap();

        let gallery = Arc::new(std::sync::RwLock::new(Gallery::new(Registry::in_memory(
            AdmitAll,
        ))));
        let registry_host = endpoint().await;
        let addr = EndpointAddr::from_parts(
            registry_host.id(),
            registry_host.bound_sockets().iter().map(|addr| {
                TransportAddr::Ip(std::net::SocketAddr::new(
                    std::net::Ipv4Addr::LOCALHOST.into(),
                    addr.port(),
                ))
            }),
        );
        let _router = iroh::protocol::Router::builder(registry_host)
            .accept(
                REGISTRY_ALPN,
                RegistryProtocol::new(gallery).accepting_publish(),
            )
            .spawn();
        let publisher = endpoint().await;
        publish(&publisher, addr.clone(), &bundle.to_bytes())
            .await
            .unwrap();

        let second_host = endpoint().await;
        let records = list(&second_host, addr.clone(), &ListQuery::default())
            .await
            .unwrap();
        assert_eq!(records, vec![bundle.record()]);
        let fetched = fetch(&second_host, addr, &bundle.identity().content_hash)
            .await
            .unwrap();

        let world = WorldHandle::spawn_durable(
            WorldCore::new("from-registry", WorldLimits::default()).unwrap(),
            Box::new(NoProgram),
            None,
        );
        let service = WorldService::new(world, Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_trust_keys(vec![author.verifying_key().to_bytes()]);
        let (hash, _) = service
            .install_bundle(Some("admin"), &fetched.to_bytes(), 5)
            .await
            .expect("a bundle fetched over iroh installs like a sideloaded file");
        assert_eq!(hash, bundle.identity().content_hash);
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn sideloaded_bundle_installs_with_its_identity_lineage_and_signature() {
        use crate::program_bundle::{BundleInstallError, ProgramSpec, export, fork};
        use iroh_blobs::store::mem::MemStore;

        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let original_author = SigningKey::from_bytes(&[41; 32]);
        let forker = SigningKey::from_bytes(&[42; 32]);
        let spec = |name| ProgramSpec {
            name,
            version: 1,
            licence: Some("MIT"),
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        };
        let parent = export(wasm.clone(), spec("counter"), &original_author).unwrap();
        let bundle = fork(&parent, wasm.clone(), spec("counter-plus"), &forker).unwrap();
        let file = bundle.to_bytes();

        let journal = CapturingJournal::default();
        let world = WorldHandle::spawn_durable(
            WorldCore::new("sideload", WorldLimits::default()).unwrap(),
            Box::new(NoProgram),
            Some(Box::new(journal.clone())),
        );
        let service = WorldService::new(world, Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_trust_keys(vec![forker.verifying_key().to_bytes()]);

        let mut tampered = file.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        match service.install_bundle(Some("admin"), &tampered, 5).await {
            Err(BundleInstallError::Bundle(error)) => {
                assert_eq!(error.check(), "content_hash", "{error}");
            }
            other => panic!("a tampered bundle must fail verification: {other:?}"),
        }
        assert_eq!(
            service
                .install_bundle(Some("admin"), &parent.to_bytes(), 5)
                .await,
            Err(BundleInstallError::Install(InstallError::UntrustedModule)),
            "the trust list still governs whose bundles install"
        );
        assert_eq!(
            service.install_bundle(Some("wrong"), &file, 5).await,
            Err(BundleInstallError::Install(InstallError::Unauthorized))
        );
        let installs = |entries: &[crate::world::JournalEntry]| {
            entries
                .iter()
                .filter(|entry| {
                    matches!(
                        entry,
                        crate::world::JournalEntry::Committed { event }
                            if matches!(event.kind, crate::world::WorldEventKind::ProgramInstalled { .. })
                    )
                })
                .count()
        };
        assert_eq!(installs(&journal.entries()), 0, "refusals install nothing");

        let (hash, _) = service
            .install_bundle(Some("admin"), &file, 5)
            .await
            .expect("a verified bundle from a trusted author installs offline");
        assert_eq!(hash, bundle.identity().content_hash);

        let entries = journal.entries();
        let recorded = entries
            .iter()
            .find_map(|entry| match entry {
                crate::world::JournalEntry::Committed { event } => match &event.kind {
                    crate::world::WorldEventKind::ProgramInstalled {
                        module_hash,
                        provenance: Some(crate::world::ModuleProvenance::Bundle(provenance)),
                        trust,
                        ..
                    } => Some((
                        module_hash.clone(),
                        provenance.clone(),
                        trust.clone(),
                        entry,
                    )),
                    _ => None,
                },
                _ => None,
            })
            .expect("the install event records bundle provenance");
        let (module_hash, provenance, trust, entry) = recorded;
        assert_eq!(module_hash, hash);
        // The record also carries the trust decision the install made
        // (#19253); everything else is the bundle's own provenance.
        assert_eq!(
            crate::world::BundleProvenance {
                publisher_trust: None,
                ..provenance.clone()
            },
            bundle.provenance()
        );
        assert_eq!(provenance.program, bundle.identity());
        assert_eq!(provenance.lineage, vec![parent.identity()]);
        assert_eq!(provenance.bundle_signature, bundle.bundle_signature());
        assert_eq!(provenance.policy, crate::world::InstallPolicy::Pinned);
        let trust = trust.expect("the trust decision rides on the install event");
        assert_eq!(provenance.publisher_trust.as_ref(), Some(&trust));
        assert_eq!(trust.basis, crate::world::TrustBasis::SignatureVerified);
        assert_eq!(
            trust.publisher.as_deref(),
            Some(provenance.program.author.as_str())
        );
        assert_eq!(
            crate::world::journal_version_required_by(entry),
            crate::world::JOURNAL_VERSION_PROGRAM_BUNDLE
        );
    }

    // #28216 item 3 oracle: default WorldService has no tombstone set;
    // with_tombstones isolates its clone while set_tombstones updates shared
    // clones dynamically; operator tombstones match content_hash while author
    // tombstones match only the full ProgramIdentity.
    #[tokio::test]
    async fn world_service_tombstone_set_builder_and_dynamic_updates_match_oracle() {
        use crate::program_bundle::{ProgramSpec, export};
        use crate::program_gallery_admission::{
            ProgramTombstone, ReasonClass, SignedProgramTombstone, TombstoneError, TombstoneRole,
            TombstoneSet,
        };
        use std::collections::BTreeSet;

        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let author = SigningKey::from_bytes(&[51; 32]);
        let operator = SigningKey::from_bytes(&[52; 32]);
        let op_hex = crate::world_session::hex::encode_hex(operator.verifying_key().as_bytes());
        let author_hex = crate::world_session::hex::encode_hex(author.verifying_key().as_bytes());
        let trusted_ops = BTreeSet::from([op_hex.clone()]);

        let bundle_a = export(
            wasm.clone(),
            ProgramSpec {
                name: "alpha",
                version: 1,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &author,
        )
        .unwrap();
        let bundle_b = export(
            wasm,
            ProgramSpec {
                name: "beta",
                version: 1,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &author,
        )
        .unwrap();

        let base = WorldService::new(
            WorldHandle::spawn(WorldCore::new("tomb-cfg", WorldLimits::default()).unwrap()),
            Some("admin".to_owned()),
        );
        // Default None allows both bundles.
        assert!(base.check_bundle_tombstone(&bundle_a).is_ok());
        assert!(base.check_bundle_tombstone(&bundle_b).is_ok());

        // Author tombstone for alpha matches alpha only, not beta (same payload hash).
        let mut author_set = TombstoneSet::default();
        let author_tomb = SignedProgramTombstone::sign(
            &ProgramTombstone {
                record: bundle_a.identity(),
                role: TombstoneRole::Author,
                issuer: author_hex,
                seq: 1,
                issued_at: 1_800_000_001,
                reason: ReasonClass::Policy,
                note: None,
            },
            &author,
        )
        .unwrap();
        author_set.apply(author_tomb, &trusted_ops).unwrap();

        let with_author = base.clone().with_tombstones(author_set);
        assert_eq!(
            with_author.check_bundle_tombstone(&bundle_a),
            Err(TombstoneError::Tombstoned(bundle_a.identity().content_hash))
        );
        assert!(with_author.check_bundle_tombstone(&bundle_b).is_ok());
        // `with_tombstones` does not mutate the prior clone.
        assert!(base.check_bundle_tombstone(&bundle_a).is_ok());

        // `set_tombstones` mutates the shared slot observed by existing clones.
        let base_clone = base.clone();
        let mut op_set = TombstoneSet::default();
        let op_tomb = SignedProgramTombstone::sign(
            &ProgramTombstone {
                record: bundle_a.identity(),
                role: TombstoneRole::Operator,
                issuer: op_hex,
                seq: 1,
                issued_at: 1_800_000_002,
                reason: ReasonClass::Malware,
                note: None,
            },
            &operator,
        )
        .unwrap();
        op_set.apply(op_tomb, &trusted_ops).unwrap();
        base.set_tombstones(Some(op_set));
        assert_eq!(
            base_clone.check_bundle_tombstone(&bundle_b),
            Err(TombstoneError::Tombstoned(bundle_b.identity().content_hash)),
            "operator tombstone covers every bundle sharing content_hash"
        );
        base.set_tombstones(None);
        assert!(base_clone.check_bundle_tombstone(&bundle_b).is_ok());
    }

    // #28216 item 3 oracle: install_bundle_with_policy_and_scan refuses a
    // tombstoned bundle strictly BEFORE try_reserve_module_upload / install,
    // dynamic set_tombstones blocks subsequent sideloads, and update_bundle
    // refuses a tombstoned candidate before reserving upload slots or charging
    // storage quota.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn sideloaded_bundle_and_update_refuse_tombstoned_bundles_before_upload_reservation() {
        use crate::program_bundle::{BundleInstallError, ProgramSpec, export};
        use crate::program_gallery_admission::{
            ProgramTombstone, ReasonClass, SignedProgramTombstone, TombstoneError, TombstoneRole,
            TombstoneSet,
        };
        use crate::program_update::BundleUpdateError;
        use iroh_blobs::store::mem::MemStore;
        use std::collections::BTreeSet;

        let wasm_v1 = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let mut wasm_v2 = wasm_v1.clone();
        wasm_v2.extend_from_slice(&[0x00, 0x05, 0x03, b't', b's', b't', 0x01]);
        let author = SigningKey::from_bytes(&[61; 32]);
        let operator = SigningKey::from_bytes(&[62; 32]);
        let op_hex = crate::world_session::hex::encode_hex(operator.verifying_key().as_bytes());
        let trusted_ops = BTreeSet::from([op_hex.clone()]);

        let bundle_v1 = export(
            wasm_v1,
            ProgramSpec {
                name: "counter-tomb",
                version: 1,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &author,
        )
        .unwrap();
        let bundle_v2 = export(
            wasm_v2,
            ProgramSpec {
                name: "counter-tomb",
                version: 2,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &author,
        )
        .unwrap();
        let v1_bytes = bundle_v1.to_bytes();
        let v2_bytes = bundle_v2.to_bytes();

        let make_op_set = |target: &crate::program_bundle::ProgramBundle| {
            let mut set = TombstoneSet::default();
            let tomb = SignedProgramTombstone::sign(
                &ProgramTombstone {
                    record: target.identity(),
                    role: TombstoneRole::Operator,
                    issuer: op_hex.clone(),
                    seq: 1,
                    issued_at: 1_800_000_010,
                    reason: ReasonClass::Malware,
                    note: None,
                },
                &operator,
            )
            .unwrap();
            set.apply(tomb, &trusted_ops).unwrap();
            set
        };
        let installs = |entries: &[crate::world::JournalEntry]| {
            entries
                .iter()
                .filter(|entry| {
                    matches!(
                        entry,
                        crate::world::JournalEntry::Committed { event }
                            if matches!(event.kind, crate::world::WorldEventKind::ProgramInstalled { .. })
                    )
                })
                .count()
        };

        let journal = CapturingJournal::default();
        let world = WorldHandle::spawn_durable(
            WorldCore::new("sideload-tomb", WorldLimits::default()).unwrap(),
            Box::new(NoProgram),
            Some(Box::new(journal.clone())),
        );
        let quota = Arc::new(std::sync::Mutex::new(
            crate::account_charge::AccountStorageQuota::new(10_000_000),
        ));
        let service = WorldService::new(world, Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_trust_keys(vec![author.verifying_key().to_bytes()])
            .with_storage_quota(Arc::clone(&quota), "acct-1")
            .with_tombstones(make_op_set(&bundle_v1));

        // Exhaust all upload slots to prove the tombstone check runs BEFORE
        // `try_reserve_module_upload` (otherwise we would get Install(Unavailable)).
        let mut permits = Vec::new();
        while let Ok(permit) = service.try_reserve_module_upload() {
            permits.push(permit);
        }
        assert_eq!(
            service.install_bundle(Some("admin"), &v1_bytes, 5).await,
            Err(BundleInstallError::Tombstoned(TombstoneError::Tombstoned(
                bundle_v1.identity().content_hash
            )))
        );
        assert_eq!(installs(&journal.entries()), 0);
        drop(permits);

        // Clear tombstones: non-delisted bundle_v1 installs cleanly.
        service.set_tombstones(None);
        let (installed_hash, _) = service
            .install_bundle(Some("admin"), &v1_bytes, 5)
            .await
            .expect("non-delisted bundle installs cleanly");
        assert_eq!(installed_hash, bundle_v1.identity().content_hash);
        assert_eq!(installs(&journal.entries()), 1);

        // Dynamically attach tombstone for bundle_v2 and exhaust upload slots:
        // both direct install_bundle and update_bundle refuse before reserving
        // an upload slot or charging storage quota.
        service.set_tombstones(Some(make_op_set(&bundle_v2)));
        let mut permits = Vec::new();
        while let Ok(permit) = service.try_reserve_module_upload() {
            permits.push(permit);
        }
        let used_before = quota.lock().unwrap().charged_by("acct-1");
        assert_eq!(
            service.install_bundle(Some("admin"), &v2_bytes, 5).await,
            Err(BundleInstallError::Tombstoned(TombstoneError::Tombstoned(
                bundle_v2.identity().content_hash
            )))
        );
        assert_eq!(
            service
                .update_bundle(Some("admin"), &v2_bytes, 5, true)
                .await,
            Err(BundleUpdateError::Tombstoned(TombstoneError::Tombstoned(
                bundle_v2.identity().content_hash
            )))
        );
        assert_eq!(quota.lock().unwrap().charged_by("acct-1"), used_before);
        assert_eq!(
            service.active_module_hash().await.as_deref(),
            Some(bundle_v1.identity().content_hash.as_str())
        );
        assert_eq!(installs(&journal.entries()), 1);
    }

    /// #8546: a counter release line for the update tests. Version 2's
    /// payload is the same counter with a custom section appended, so it
    /// is a distinct module that takes version 1's state.
    #[cfg(feature = "sandbox-exec")]
    fn counter_release(
        author: &SigningKey,
        name: &'static str,
        version: u64,
        wasm: Vec<u8>,
    ) -> crate::program_bundle::ProgramBundle {
        crate::program_bundle::export(
            wasm,
            crate::program_bundle::ProgramSpec {
                name,
                version,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            author,
        )
        .unwrap()
    }

    /// #8546: a world running version 1 of the counter line from a
    /// trusted author, counted up twice, with the guest that counted.
    #[cfg(feature = "sandbox-exec")]
    async fn counted_bundle_world(
        author: &SigningKey,
        policy: crate::world::InstallPolicy,
    ) -> (WorldService, WorldHandle, JoinCapability, String) {
        use iroh_blobs::store::mem::MemStore;

        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let world = WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let service = WorldService::new(world.clone(), Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_trust_keys(vec![author.verifying_key().to_bytes()]);
        let (v1_hash, _) = service
            .install_bundle_with_policy(
                Some("admin"),
                &counter_release(author, "counter", 1, wasm).to_bytes(),
                5,
                policy,
            )
            .await
            .expect("version 1 installs");
        let (_, guest) = world
            .issue("ada".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        world.input(guest.clone(), b"inc".to_vec()).await.unwrap();
        world.input(guest.clone(), b"inc".to_vec()).await.unwrap();
        (service, world, guest, v1_hash)
    }

    #[cfg(feature = "sandbox-exec")]
    async fn shows_count(world: &WorldHandle, guest: &JoinCapability, count: u64) -> bool {
        world
            .view(guest.clone())
            .await
            .unwrap()
            .as_deref()
            .is_some_and(|view| view.contains(&format!("count={count}")))
    }

    #[cfg(feature = "sandbox-exec")]
    fn counter_v2_payload() -> Vec<u8> {
        let mut wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        // An empty custom section named "test": a new module hash, the
        // same program.
        wasm.extend_from_slice(b"\x00\x05\x04test");
        wasm
    }

    /// Oracle: verified same-line/newer identities are the only candidates;
    /// unauthorized replies are identical regardless of world/install existence,
    /// and discovery preserves the module, provenance, sequence and history.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn session_admin_program_update_discovery_is_read_only_and_admin_gated() {
        use crate::world::InstallPolicy;

        let author = SigningKey::from_bytes(&[61; 32]);
        let other_author = SigningKey::from_bytes(&[62; 32]);
        let v2 = counter_release(&author, "counter", 2, counter_v2_payload());
        let mut tampered = counter_release(&author, "counter", 3, counter_v2_payload()).record();
        tampered.manifest = tampered.manifest.replace("counter", "countex");
        let offered = vec![
            v2.record(),
            counter_release(&author, "counter", 1, counter_v2_payload()).record(),
            counter_release(&author, "other", 3, counter_v2_payload()).record(),
            counter_release(&other_author, "counter", 3, counter_v2_payload()).record(),
            tampered,
            v2.record(),
            counter_release(&author, "counter", 0, counter_v2_payload()).record(),
        ];
        for policy in [InstallPolicy::Pinned, InstallPolicy::Tracking] {
            let (service, world, guest, _) = counted_bundle_world(&author, policy).await;
            let hash_before = service.active_module_hash().await;
            let provenance_before = service.active_module_provenance().await;
            let sequence_before = world
                .snapshot(guest.clone())
                .await
                .unwrap()
                .current_sequence;
            let history_before = admin_history(service.clone()).await;

            // Omission, null, invalid/guest and oversized credentials must all
            // fail before looking up even a nonexistent named world.
            for token in [
                None,
                Some(serde_json::Value::Null),
                Some(serde_json::json!("")),
                Some(serde_json::json!("wrong")),
                Some(serde_json::json!(guest.expose())),
                Some(serde_json::json!("x".repeat(MAX_ADMIN_TOKEN_BYTES + 1))),
            ] {
                for name in ["lobby", "does-not-exist"] {
                    let mut peer = Peer::connect(service.clone(), SessionConfig::default());
                    let mut frame = serde_json::json!({
                        "type": "discover_updates", "world": name, "offered": offered,
                    });
                    if let Some(token) = token.clone() {
                        frame["admin_token"] = token;
                    }
                    peer.say(frame).await;
                    assert_eq!(
                        peer.next().await.unwrap(),
                        serde_json::json!({
                            "type": "error", "message": "admin denied",
                        })
                    );
                    assert!(peer.next().await.is_none());
                    peer.close().await;
                }
            }
            let mut peer = Peer::connect(service.clone(), SessionConfig::default());
            peer.say(serde_json::json!({
                "type": "discover_updates", "admin_token": "admin", "offered": offered,
            }))
            .await;
            let reply = peer.next().await.unwrap();
            assert_eq!(reply["type"], "updates_discovered");
            assert_eq!(reply["candidates"], serde_json::json!([v2.identity()]));
            let unverified = reply["unverified"].as_array().unwrap();
            assert_eq!(unverified.len(), 1);
            assert_eq!(unverified[0][0], 4);
            assert!(
                unverified[0][1]
                    .as_str()
                    .unwrap()
                    .contains("bundle_signature")
            );
            assert!(peer.next().await.is_none());
            peer.close().await;
            assert_eq!(service.active_module_hash().await, hash_before);
            assert_eq!(service.active_module_provenance().await, provenance_before);
            assert_eq!(
                world
                    .snapshot(guest.clone())
                    .await
                    .unwrap()
                    .current_sequence,
                sequence_before
            );
            assert_eq!(admin_history(service.clone()).await, history_before);
            assert!(shows_count(&world, &guest, 2).await);
        }

        // Even an existing world with no bundle must not disclose that fact
        // until the admin authenticates.
        let raw_world =
            WorldHandle::spawn(WorldCore::new("lobby", WorldLimits::default()).unwrap());
        let raw_service = WorldService::new(raw_world, Some("admin".to_owned()));
        for token in [None, Some("wrong"), Some("admin")] {
            let mut peer = Peer::connect(raw_service.clone(), SessionConfig::default());
            peer.say(serde_json::json!({
                "type": "discover_updates", "admin_token": token, "offered": [],
            }))
            .await;
            let reply = peer.next().await.unwrap();
            assert_eq!(reply["type"], "error");
            if token == Some("admin") {
                assert!(
                    reply["message"]
                        .as_str()
                        .unwrap()
                        .contains("not a bundle install")
                );
            } else {
                assert_eq!(reply["message"], "admin denied");
            }
            assert!(peer.next().await.is_none());
            peer.close().await;
        }
    }

    /// #8546 acceptance: a pinned install is only reported on until the
    /// owner approves; the approved update carries the running state, and
    /// the install record names the new identity with the policy kept.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn pinned_bundle_update_waits_for_approval_then_carries_the_running_state() {
        use crate::program_update::BundleUpdate;

        let author = SigningKey::from_bytes(&[44; 32]);
        let (service, world, guest, v1_hash) =
            counted_bundle_world(&author, crate::world::InstallPolicy::Pinned).await;
        let v2 = counter_release(&author, "counter", 2, counter_v2_payload());

        match service
            .update_bundle(Some("admin"), &v2.to_bytes(), 5, false)
            .await
        {
            Ok(BundleUpdate::ApprovalRequired(summary)) => {
                assert_eq!(summary.to, v2.identity());
                assert_eq!(summary.policy, crate::world::InstallPolicy::Pinned);
                assert!(summary.breaches.is_empty(), "{summary:?}");
            }
            other => panic!("a pinned install needs approval: {other:?}"),
        }
        assert_eq!(service.active_module_hash().await, Some(v1_hash));
        assert!(shows_count(&world, &guest, 2).await, "nothing changed");

        match service
            .update_bundle(Some("admin"), &v2.to_bytes(), 5, true)
            .await
        {
            Ok(BundleUpdate::Applied {
                module_hash,
                summary,
                ..
            }) => {
                assert_eq!(module_hash, v2.identity().content_hash);
                assert_eq!(summary.to, v2.identity());
            }
            other => panic!("the approved update applies: {other:?}"),
        }
        assert_eq!(
            service.active_module_hash().await,
            Some(v2.identity().content_hash)
        );
        let record = service
            .active_bundle_provenance()
            .await
            .expect("the update is a bundle install");
        assert_eq!(record.program, v2.identity());
        assert_eq!(record.policy, crate::world::InstallPolicy::Pinned);
        assert!(
            shows_count(&world, &guest, 2).await,
            "the running state carried into version 2"
        );
        world.input(guest.clone(), b"inc".to_vec()).await.unwrap();
        assert!(shows_count(&world, &guest, 3).await, "version 2 runs on");
    }

    /// #8546 acceptance: a tracking install applies an in-envelope update
    /// without an approval act and stays tracking.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn tracking_bundle_update_applies_without_approval() {
        use crate::program_update::BundleUpdate;

        let author = SigningKey::from_bytes(&[45; 32]);
        let (service, world, guest, _) =
            counted_bundle_world(&author, crate::world::InstallPolicy::Tracking).await;
        let v2 = counter_release(&author, "counter", 2, counter_v2_payload());
        assert!(matches!(
            service
                .update_bundle(Some("admin"), &v2.to_bytes(), 5, false)
                .await,
            Ok(BundleUpdate::Applied { .. })
        ));
        let record = service.active_bundle_provenance().await.unwrap();
        assert_eq!(record.program, v2.identity());
        assert_eq!(record.policy, crate::world::InstallPolicy::Tracking);
        assert!(shows_count(&world, &guest, 2).await);
    }

    /// #8546 acceptance: a tracking install discovers a later release in a
    /// registry and applies it; the same release offered as a local file
    /// to an identical world produces the identical outcome; and a pinned
    /// install's discovery only reports availability.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn a_registry_update_and_a_file_update_end_the_same_way() {
        use crate::program_registry::{AdmitAll, ListQuery, Registry};
        use crate::program_update::{BundleUpdate, BundleUpdateError};
        use crate::world::InstallPolicy;

        let author = SigningKey::from_bytes(&[49; 32]);
        let v2 = counter_release(&author, "counter", 2, counter_v2_payload());
        // Version 1 is in the registry too, but it is not a later release.
        let v1 = counter_release(
            &author,
            "counter",
            1,
            include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec(),
        );
        let mut registry = Registry::in_memory(AdmitAll);
        registry.publish(&v1.to_bytes()).unwrap();
        registry.publish(&v2.to_bytes()).unwrap();
        let listed = registry.list(&ListQuery::default());

        // The registry path: discover, fetch the candidate, apply it.
        let (by_registry, registry_world, registry_guest, _) =
            counted_bundle_world(&author, InstallPolicy::Tracking).await;
        let discovery = by_registry.discover_updates(&listed).await.unwrap();
        assert_eq!(discovery.candidates, vec![v2.identity()]);
        assert!(discovery.unverified.is_empty());
        let fetched = registry
            .fetch(&discovery.candidates[0].content_hash)
            .unwrap();
        let from_registry = by_registry
            .update_bundle(Some("admin"), &fetched, 5, false)
            .await;
        assert!(matches!(from_registry, Ok(BundleUpdate::Applied { .. })));

        // The file path: the same release's bytes, straight from disk.
        let (by_file, file_world, file_guest, _) =
            counted_bundle_world(&author, InstallPolicy::Tracking).await;
        let from_file = by_file
            .update_bundle(Some("admin"), &v2.to_bytes(), 5, false)
            .await;
        assert_eq!(from_registry, from_file);
        assert_eq!(
            by_registry.active_bundle_provenance().await,
            by_file.active_bundle_provenance().await
        );
        assert_eq!(
            by_registry.active_module_hash().await,
            by_file.active_module_hash().await
        );
        assert_eq!(
            registry_world.view(registry_guest).await.unwrap(),
            file_world.view(file_guest).await.unwrap()
        );

        // A pinned install sees the same candidate and stays as it was.
        let (pinned, pinned_world, pinned_guest, v1_hash) =
            counted_bundle_world(&author, InstallPolicy::Pinned).await;
        let before = pinned.active_bundle_provenance().await;
        let discovery = pinned.discover_updates(&listed).await.unwrap();
        assert_eq!(discovery.candidates, vec![v2.identity()]);
        assert_eq!(pinned.active_module_hash().await, Some(v1_hash));
        assert_eq!(pinned.active_bundle_provenance().await, before);
        assert!(shows_count(&pinned_world, &pinned_guest, 2).await);

        // A world with no bundle install has no line to discover on.
        let raw = WorldService::new(
            WorldHandle::spawn(WorldCore::new("raw", WorldLimits::default()).unwrap()),
            Some("admin".to_owned()),
        );
        assert_eq!(
            raw.discover_updates(&listed).await,
            Err(BundleUpdateError::NotABundleInstall)
        );
    }

    /// #8546: the owner changes an installed bundle's policy; the change is
    /// journaled, so a tracked update then applies without approval, in this
    /// service and in one that adopts the module after a restart.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn the_owner_changes_an_installed_bundle_policy() {
        use crate::program_update::BundleUpdate;
        use crate::world::InstallPolicy;
        use iroh_blobs::store::mem::MemStore;

        let author = SigningKey::from_bytes(&[48; 32]);
        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let (service, world, guest, _) = counted_bundle_world(&author, InstallPolicy::Pinned).await;

        assert!(
            service
                .set_install_policy(Some("wrong"), InstallPolicy::Tracking)
                .await
                .is_err()
        );
        assert!(
            service
                .set_install_policy(Some("admin"), InstallPolicy::Tracking)
                .await
                .unwrap()
        );
        assert!(
            !service
                .set_install_policy(Some("admin"), InstallPolicy::Tracking)
                .await
                .unwrap()
        );

        let restarted = WorldService::new(world.clone(), Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_trust_keys(vec![author.verifying_key().to_bytes()]);
        restarted.adopt_module(wasm.clone()).await.unwrap();
        assert_eq!(
            restarted
                .active_bundle_provenance()
                .await
                .map(|record| record.policy),
            Some(InstallPolicy::Tracking)
        );

        let v2 = counter_release(&author, "counter", 2, counter_v2_payload());
        assert!(matches!(
            service
                .update_bundle(Some("admin"), &v2.to_bytes(), 5, false)
                .await,
            Ok(BundleUpdate::Applied { .. })
        ));
        assert!(shows_count(&world, &guest, 2).await);

        // A raw upload has no update line, so it has no policy to change.
        let raw = WorldService::new(
            WorldHandle::spawn(WorldCore::new("raw", WorldLimits::default()).unwrap()),
            Some("admin".to_owned()),
        )
        .with_blob_store(MemStore::new().into());
        let hash = module_hash(&wasm);
        raw.install_wasm(Some("admin"), wasm, 1, &hash)
            .await
            .expect("raw install");
        assert!(
            raw.set_install_policy(Some("admin"), InstallPolicy::Tracking)
                .await
                .is_err()
        );
    }

    /// #8546: the owner's policy chosen at install is journaled with the
    /// install, so a service that adopts the module after a restart still
    /// applies a tracked update without approval.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn the_install_policy_survives_a_restart() {
        use crate::program_update::BundleUpdate;
        use iroh_blobs::store::mem::MemStore;

        let author = SigningKey::from_bytes(&[47; 32]);
        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let (_, world, guest, _) =
            counted_bundle_world(&author, crate::world::InstallPolicy::Tracking).await;
        let restarted = WorldService::new(world.clone(), Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_trust_keys(vec![author.verifying_key().to_bytes()]);
        restarted.adopt_module(wasm).await.unwrap();
        assert_eq!(
            restarted
                .active_bundle_provenance()
                .await
                .map(|record| record.policy),
            Some(crate::world::InstallPolicy::Tracking)
        );

        let v2 = counter_release(&author, "counter", 2, counter_v2_payload());
        assert!(matches!(
            restarted
                .update_bundle(Some("admin"), &v2.to_bytes(), 5, false)
                .await,
            Ok(BundleUpdate::Applied { .. })
        ));
        assert!(shows_count(&world, &guest, 2).await);
    }

    /// #8546 acceptance: every refused or failed update leaves the prior
    /// install, its state and its record untouched.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn a_refused_or_failed_bundle_update_leaves_the_prior_install_untouched() {
        use crate::program_update::{BundleUpdateError, UpdateRefusal};

        let author = SigningKey::from_bytes(&[46; 32]);
        let (service, world, guest, v1_hash) =
            counted_bundle_world(&author, crate::world::InstallPolicy::Pinned).await;
        let before = service.active_bundle_provenance().await;
        let unchanged = async || {
            assert_eq!(service.active_module_hash().await, Some(v1_hash.clone()));
            assert_eq!(service.active_bundle_provenance().await, before);
            assert!(shows_count(&world, &guest, 2).await);
        };

        let v2 = counter_release(&author, "counter", 2, counter_v2_payload());
        assert_eq!(
            service
                .update_bundle(Some("wrong"), &v2.to_bytes(), 5, true)
                .await,
            Err(BundleUpdateError::Install(InstallError::Unauthorized))
        );
        unchanged().await;

        let fork = counter_release(&author, "counter-plus", 2, counter_v2_payload());
        assert!(matches!(
            service
                .update_bundle(Some("admin"), &fork.to_bytes(), 5, true)
                .await,
            Err(BundleUpdateError::Refused(UpdateRefusal::WrongLine { .. }))
        ));
        unchanged().await;

        let same = counter_release(&author, "counter", 1, counter_v2_payload());
        assert!(matches!(
            service
                .update_bundle(Some("admin"), &same.to_bytes(), 5, true)
                .await,
            Err(BundleUpdateError::Refused(UpdateRefusal::NotNewer { .. }))
        ));
        unchanged().await;

        // A grid cannot take the counter's state: restoring "2" into it
        // snapshots as a padded grid, so the state does not carry.
        let grid = include_bytes!("../../../../examples/roc-grid/roc-grid.wasm").to_vec();
        let incompatible = counter_release(&author, "counter", 3, grid);
        match service
            .update_bundle(Some("admin"), &incompatible.to_bytes(), 5, true)
            .await
        {
            Err(BundleUpdateError::RolledBack(summary)) => {
                assert_eq!(summary.to, incompatible.identity());
                assert!(
                    summary
                        .breaches
                        .iter()
                        .any(|breach| breach.term() == "migration_failure"),
                    "{summary:?}"
                );
            }
            other => panic!("a state that does not carry rolls back: {other:?}"),
        }
        unchanged().await;

        let raw = WorldService::new(
            WorldHandle::spawn(WorldCore::new("raw", WorldLimits::default()).unwrap()),
            Some("admin".to_owned()),
        )
        .with_blob_store(iroh_blobs::store::mem::MemStore::new().into());
        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let hash = module_hash(&wasm);
        raw.install_wasm(Some("admin"), wasm, 1, &hash)
            .await
            .expect("raw install");
        assert_eq!(
            raw.update_bundle(Some("admin"), &v2.to_bytes(), 5, true)
                .await,
            Err(BundleUpdateError::NotABundleInstall)
        );
    }

    #[cfg(feature = "sandbox-exec")]
    fn bundle_hub_with_limits(
        world_name: &str,
        service: WorldService,
        limits: crate::world_hub::HubLimits,
    ) -> (WorldHub, Arc<std::sync::atomic::AtomicBool>) {
        struct PreloadedOpener {
            world_name: String,
            service: WorldService,
            created_unknown: Arc<std::sync::atomic::AtomicBool>,
        }

        impl crate::world_hub::WorldOpener for PreloadedOpener {
            fn open<'a>(&'a self, name: &'a str, create: bool) -> crate::world_hub::OpenFuture<'a> {
                Box::pin(async move {
                    if name == self.world_name {
                        return Ok(Some(self.service.clone()));
                    }
                    if create {
                        self.created_unknown.store(true, Ordering::SeqCst);
                    }
                    Ok(None)
                })
            }

            fn exists(&self, name: &str) -> bool {
                name == self.world_name
            }

            fn list(&self) -> Vec<String> {
                vec![self.world_name.clone()]
            }

            fn durable(&self) -> bool {
                false
            }
        }

        let created_unknown = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let opener: Arc<dyn crate::world_hub::WorldOpener> = Arc::new(PreloadedOpener {
            world_name: world_name.to_owned(),
            service,
            created_unknown: Arc::clone(&created_unknown),
        });
        let hub = WorldHub::new(opener, Some("admin".to_owned()), world_name, limits);
        (hub, created_unknown)
    }

    /// #8546: pre-lookup admin-auth refusal for networked `apply_update` never
    /// leaks world existence, never auto-creates a world, and rejects joined
    /// sessions with `"already joined"`.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn apply_update_enforces_prelookup_admin_auth_without_leaking_existence() {
        let author = SigningKey::from_bytes(&[71; 32]);
        let (service, world, guest, hash_before) =
            counted_bundle_world(&author, crate::world::InstallPolicy::Tracking).await;
        let provenance_before = service.active_module_provenance().await;
        let sequence_before = world
            .snapshot(guest.clone())
            .await
            .unwrap()
            .current_sequence;
        let history_before = admin_history(service.clone()).await;

        let v2 = counter_release(&author, "counter", 2, counter_v2_payload());
        let v2_hex = encode_hex(&v2.to_bytes());

        let (hub, created_unknown) = bundle_hub_with_limits(
            "lobby",
            service.clone(),
            crate::world_hub::HubLimits::default(),
        );

        for token in [
            None,
            Some(serde_json::Value::Null),
            Some(serde_json::json!("")),
            Some(serde_json::json!("wrong")),
            Some(serde_json::json!(guest.expose())),
            Some(serde_json::json!("x".repeat(MAX_ADMIN_TOKEN_BYTES + 1))),
        ] {
            for name in ["lobby", "does-not-exist"] {
                let mut peer = Peer::connect_hub(hub.clone(), SessionConfig::default());
                let mut frame = serde_json::json!({
                    "type": "apply_update",
                    "world": name,
                    "bundle_hex": v2_hex,
                    "seed": 5,
                    "approved": true,
                });
                if let Some(token) = token.clone() {
                    frame["admin_token"] = token;
                }
                peer.say(frame).await;
                assert_eq!(
                    peer.next().await.unwrap(),
                    serde_json::json!({
                        "type": "error",
                        "message": "admin denied",
                    })
                );
                assert!(peer.next().await.is_none());
                peer.close().await;
            }
        }
        assert!(
            !created_unknown.load(Ordering::SeqCst),
            "unauthorized apply_update must never create a world"
        );

        // Valid admin against nonexistent world returns "unknown world" and
        // never auto-creates it.
        let mut peer = Peer::connect_hub(hub.clone(), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "apply_update",
            "world": "does-not-exist",
            "admin_token": "admin",
            "bundle_hex": v2_hex,
            "seed": 5,
            "approved": true,
        }))
        .await;
        let missing_reply = peer.next().await.unwrap();
        assert_eq!(missing_reply["type"], "error");
        assert_eq!(missing_reply["message"], "unknown world");
        assert!(peer.next().await.is_none());
        peer.close().await;
        assert!(
            !created_unknown.load(Ordering::SeqCst),
            "valid admin apply_update must never auto-create a missing world"
        );

        // Raw non-bundle world does not disclose non-bundle status until admin
        // authenticates.
        let raw_world = WorldHandle::spawn(WorldCore::new("raw", WorldLimits::default()).unwrap());
        let raw_service = WorldService::new(raw_world, Some("admin".to_owned()));
        for token in [None, Some("wrong"), Some("admin")] {
            let mut peer = Peer::connect(raw_service.clone(), SessionConfig::default());
            peer.say(serde_json::json!({
                "type": "apply_update",
                "admin_token": token,
                "bundle_hex": v2_hex,
            }))
            .await;
            let reply = peer.next().await.unwrap();
            assert_eq!(reply["type"], "error");
            if token == Some("admin") {
                assert_eq!(reply["code"], "not_a_bundle_install");
            } else {
                assert_eq!(
                    reply,
                    serde_json::json!({ "type": "error", "message": "admin denied" })
                );
            }
            assert!(peer.next().await.is_none());
            peer.close().await;
        }

        // Joined session rejects apply_update with "already joined".
        let release_identity = service
            .active_bundle_provenance()
            .await
            .unwrap()
            .release_manifest
            .as_deref()
            .map(crate::program_bundle::release_manifest_identity);
        let mut joined = Peer::connect(service.clone(), SessionConfig::default());
        joined
            .say(serde_json::json!({
                "type": "join",
                "capability": guest.expose(),
                "expected_module_hash": hash_before,
                "expected_release_identity": release_identity,
            }))
            .await;
        let opening = joined.next().await.unwrap();
        assert_eq!(opening["type"], "snapshot", "{opening}");
        joined
            .say(serde_json::json!({
                "type": "apply_update",
                "admin_token": "admin",
                "bundle_hex": v2_hex,
            }))
            .await;
        let already = next_of_type(&mut joined, "error").await;
        assert_eq!(already["message"], "already joined");
        joined.close().await;

        assert_eq!(service.active_module_hash().await, Some(hash_before));
        assert_eq!(service.active_module_provenance().await, provenance_before);
        assert_eq!(
            world
                .snapshot(guest.clone())
                .await
                .unwrap()
                .current_sequence,
            sequence_before
        );
        assert_eq!(admin_history(service).await, history_before);
        assert!(shows_count(&world, &guest, 2).await);
    }

    /// #8546: networked `apply_update` handles out-of-envelope capability
    /// widening with signed changelog / `NO_CHANGELOG`, explicit approval,
    /// wrong-line/fork refusals, and `InstallPolicy` preservation.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn apply_update_handles_envelope_approval_wrong_line_fork_and_policy() {
        use crate::program_bundle::{ProgramSpec, export_with_changelog, fork_with_changelog};
        use crate::program_update::NO_CHANGELOG;
        use crate::world::InstallPolicy;
        use crate::world_caps::HttpFetchSource;

        let author = SigningKey::from_bytes(&[72; 32]);
        let other_author = SigningKey::from_bytes(&[73; 32]);
        let (service, world, guest, v1_hash) =
            counted_bundle_world(&author, InstallPolicy::Tracking).await;
        let v1_provenance = service.active_bundle_provenance().await.unwrap();

        let widened_sources = [HttpFetchSource {
            entry: "example.com".to_owned(),
            capture_lifetime_ms: None,
        }];
        let changelog = "Add example.com fetch for live scoreboard.";
        let v2_widened = export_with_changelog(
            counter_v2_payload(),
            ProgramSpec {
                name: "counter",
                version: 2,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &widened_sources,
                level: None,
            },
            Some(changelog),
            &author,
        )
        .unwrap();
        let v2_no_changelog = export_with_changelog(
            counter_v2_payload(),
            ProgramSpec {
                name: "counter",
                version: 2,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &widened_sources,
                level: None,
            },
            None,
            &author,
        )
        .unwrap();

        // 1. Out-of-envelope with approved omitted -> update_approval_required
        //    naming capability_widening + added source + verbatim signed changelog.
        let mut peer = Peer::connect(service.clone(), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "apply_update",
            "admin_token": "admin",
            "bundle_hex": encode_hex(&v2_widened.to_bytes()),
            "seed": 5,
        }))
        .await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["type"], "update_approval_required", "{reply}");
        assert_eq!(reply["summary"]["changelog"], changelog);
        assert_eq!(reply["summary"]["policy"], "tracking");
        let breaches = reply["summary"]["breaches"].as_array().unwrap();
        assert_eq!(breaches.len(), 1);
        assert_eq!(breaches[0]["term"], "capability_widening");
        assert_eq!(
            breaches[0]["detail"]["added"],
            serde_json::json!(["http.fetch:example.com"])
        );
        assert!(peer.next().await.is_none());
        peer.close().await;
        assert_eq!(service.active_module_hash().await, Some(v1_hash.clone()));
        assert!(shows_count(&world, &guest, 2).await);

        // 2. Absent changelog falls back verbatim to NO_CHANGELOG.
        let mut peer = Peer::connect(service.clone(), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "apply_update",
            "admin_token": "admin",
            "bundle_hex": encode_hex(&v2_no_changelog.to_bytes()),
            "seed": 5,
            "approved": false,
        }))
        .await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["type"], "update_approval_required", "{reply}");
        assert_eq!(reply["summary"]["changelog"], NO_CHANGELOG);
        assert!(peer.next().await.is_none());
        peer.close().await;

        // 3. Wrong-line (different name) and fork (different author with lineage)
        //    both return update_wrong_line even when approved: true.
        let wrong_name = counter_release(&author, "other-counter", 2, counter_v2_payload());
        let v1_bundle = counter_release(
            &author,
            "counter",
            1,
            include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec(),
        );
        let fork_bundle = fork_with_changelog(
            &v1_bundle,
            counter_v2_payload(),
            ProgramSpec {
                name: "counter",
                version: 2,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            Some("Independent fork"),
            &other_author,
        )
        .unwrap();
        for bad in [&wrong_name, &fork_bundle] {
            let mut peer = Peer::connect(service.clone(), SessionConfig::default());
            peer.say(serde_json::json!({
                "type": "apply_update",
                "admin_token": "admin",
                "bundle_hex": encode_hex(&bad.to_bytes()),
                "seed": 5,
                "approved": true,
            }))
            .await;
            let reply = peer.next().await.unwrap();
            assert_eq!(reply["type"], "error", "{reply}");
            assert_eq!(reply["code"], "update_wrong_line", "{reply}");
            assert!(peer.next().await.is_none());
            peer.close().await;
            assert_eq!(service.active_module_hash().await, Some(v1_hash.clone()));
            assert_eq!(
                service.active_bundle_provenance().await.as_ref(),
                Some(&v1_provenance)
            );
        }

        // 4. Retrying with approved: true applies and preserves Tracking policy.
        let mut peer = Peer::connect(service.clone(), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "apply_update",
            "admin_token": "admin",
            "bundle_hex": encode_hex(&v2_widened.to_bytes()),
            "seed": 5,
            "approved": true,
        }))
        .await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["type"], "update_applied", "{reply}");
        assert_eq!(reply["module_hash"], v2_widened.identity().content_hash);
        assert_eq!(reply["summary"]["changelog"], changelog);
        assert_eq!(reply["summary"]["policy"], "tracking");
        assert!(peer.next().await.is_none());
        peer.close().await;
        let after = service.active_bundle_provenance().await.unwrap();
        assert_eq!(after.program, v2_widened.identity());
        assert_eq!(after.policy, InstallPolicy::Tracking);
        assert!(shows_count(&world, &guest, 2).await);

        // 5. Pinned install requires approved: true even in-envelope, and keeps
        //    Pinned after applying.
        let (pinned_service, pinned_world, pinned_guest, pinned_v1_hash) =
            counted_bundle_world(&author, InstallPolicy::Pinned).await;
        let v2_in_envelope = export_with_changelog(
            counter_v2_payload(),
            ProgramSpec {
                name: "counter",
                version: 2,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            Some("In-envelope bugfix"),
            &author,
        )
        .unwrap();
        let mut peer = Peer::connect(pinned_service.clone(), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "apply_update",
            "admin_token": "admin",
            "bundle_hex": encode_hex(&v2_in_envelope.to_bytes()),
            "seed": 5,
        }))
        .await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["type"], "update_approval_required", "{reply}");
        assert_eq!(reply["summary"]["policy"], "pinned");
        assert_eq!(reply["summary"]["breaches"], serde_json::json!([]));
        assert_eq!(reply["summary"]["changelog"], "In-envelope bugfix");
        peer.close().await;
        assert_eq!(
            pinned_service.active_module_hash().await,
            Some(pinned_v1_hash)
        );

        let mut peer = Peer::connect(pinned_service.clone(), SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "apply_update",
            "admin_token": "admin",
            "bundle_hex": encode_hex(&v2_in_envelope.to_bytes()),
            "seed": 5,
            "approved": true,
        }))
        .await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["type"], "update_applied", "{reply}");
        assert_eq!(reply["summary"]["policy"], "pinned");
        peer.close().await;
        let pinned_after = pinned_service.active_bundle_provenance().await.unwrap();
        assert_eq!(pinned_after.program, v2_in_envelope.identity());
        assert_eq!(pinned_after.policy, InstallPolicy::Pinned);
        assert!(shows_count(&pinned_world, &pinned_guest, 2).await);
    }

    /// #8546 + #1067 (F12.10 + F12.9): apply-time storage quota re-check
    /// refuses over-quota updates cleanly (both direct `WorldService` and
    /// networked `WorldHub` `apply_update`), admits once quota headroom is
    /// freed, and releases the storage charge back to pre-attempt state on
    /// F12.9 migration rollback.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn apply_update_enforces_f12_10_storage_quota_and_f12_9_rollback() {
        use crate::program_update::{BundleUpdate, BundleUpdateError};
        use crate::world::InstallPolicy;

        let author = SigningKey::from_bytes(&[74; 32]);
        let v2_payload = counter_v2_payload();
        let v2_bytes_len = u64::try_from(v2_payload.len()).unwrap();
        let v2 = counter_release(&author, "counter", 2, v2_payload);

        // Part 1: Direct WorldService::update_bundle with AccountStorageQuota.
        let (direct_service, direct_world, direct_guest, direct_v1_hash) =
            counted_bundle_world(&author, InstallPolicy::Tracking).await;
        let direct_quota = Arc::new(std::sync::Mutex::new(
            crate::account_charge::AccountStorageQuota::new(v2_bytes_len),
        ));
        direct_quota.lock().unwrap().try_charge("alice", 1).unwrap();
        let direct_service = direct_service.with_storage_quota(Arc::clone(&direct_quota), "alice");
        let direct_prov_before = direct_service.active_bundle_provenance().await;
        let direct_seq_before = direct_world
            .snapshot(direct_guest.clone())
            .await
            .unwrap()
            .current_sequence;

        match direct_service
            .update_bundle(Some("admin"), &v2.to_bytes(), 5, false)
            .await
        {
            Err(BundleUpdateError::QuotaExceeded(refusal)) => {
                assert_eq!(refusal.account, "alice");
                assert_eq!(refusal.limit_bytes, v2_bytes_len);
                assert_eq!(refusal.charged_bytes, 1);
                assert_eq!(refusal.requested_bytes, v2_bytes_len);
            }
            other => panic!("expected QuotaExceeded, got {other:?}"),
        }
        assert_eq!(
            direct_service.active_module_hash().await,
            Some(direct_v1_hash)
        );
        assert_eq!(
            direct_service.active_bundle_provenance().await,
            direct_prov_before
        );
        assert_eq!(
            direct_world
                .snapshot(direct_guest.clone())
                .await
                .unwrap()
                .current_sequence,
            direct_seq_before
        );
        assert_eq!(direct_quota.lock().unwrap().charged_by("alice"), 1);
        assert!(shows_count(&direct_world, &direct_guest, 2).await);

        // Free 1 byte so the update fits exactly.
        direct_quota.lock().unwrap().release("alice", 1);
        assert!(matches!(
            direct_service
                .update_bundle(Some("admin"), &v2.to_bytes(), 5, false)
                .await,
            Ok(BundleUpdate::Applied { .. })
        ));
        assert_eq!(
            direct_quota.lock().unwrap().charged_by("alice"),
            v2_bytes_len
        );

        // Part 2: Networked apply_update via WorldHub with HubLimits
        // max_storage_bytes_per_account, including F12.9 rollback charge release.
        let grid = include_bytes!("../../../../examples/roc-grid/roc-grid.wasm").to_vec();
        let grid_len = u64::try_from(grid.len()).unwrap();
        let cap = v2_bytes_len.max(grid_len) + 100;
        let (service, world, guest, v1_hash) =
            counted_bundle_world(&author, InstallPolicy::Tracking).await;
        let (hub, _) = bundle_hub_with_limits(
            "lobby",
            service.clone(),
            crate::world_hub::HubLimits {
                max_storage_bytes_per_account: cap,
                ..crate::world_hub::HubLimits::default()
            },
        );
        // Pre-charge so v2 overflows the cap by 1 byte.
        let precharge = cap - v2_bytes_len + 1;
        hub.try_charge_storage_as("alice", precharge).unwrap();

        let prov_before = service.active_bundle_provenance().await;
        let seq_before = world
            .snapshot(guest.clone())
            .await
            .unwrap()
            .current_sequence;
        let history_before = admin_history(service.clone()).await;

        let mut peer = Peer::connect_hub_with_account(
            hub.clone(),
            SessionConfig::default(),
            Some("alice".to_owned()),
        );
        peer.say(serde_json::json!({
            "type": "apply_update",
            "world": "lobby",
            "admin_token": "admin",
            "bundle_hex": encode_hex(&v2.to_bytes()),
            "seed": 5,
            "approved": false,
        }))
        .await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["type"], "error", "{reply}");
        assert_eq!(reply["code"], "update_quota_exceeded", "{reply}");
        assert!(
            reply["message"]
                .as_str()
                .unwrap()
                .contains("update_quota_exceeded"),
            "{reply}"
        );
        assert!(peer.next().await.is_none());
        peer.close().await;

        assert_eq!(service.active_module_hash().await, Some(v1_hash.clone()));
        assert_eq!(service.active_bundle_provenance().await, prov_before);
        assert_eq!(
            world
                .snapshot(guest.clone())
                .await
                .unwrap()
                .current_sequence,
            seq_before
        );
        assert_eq!(admin_history(service.clone()).await, history_before);
        assert_eq!(hub.storage_charged_by("alice"), precharge);
        assert!(shows_count(&world, &guest, 2).await);

        // Release precharge so incompatible roc-grid.wasm fits quota, then
        // verify F12.9 rollback restores BOTH world state AND quota ledger!
        hub.release_storage_as("alice", precharge);
        assert_eq!(hub.storage_charged_by("alice"), 0);
        let incompatible = counter_release(&author, "counter", 3, grid);
        let mut peer = Peer::connect_hub_with_account(
            hub.clone(),
            SessionConfig::default(),
            Some("alice".to_owned()),
        );
        peer.say(serde_json::json!({
            "type": "apply_update",
            "world": "lobby",
            "admin_token": "admin",
            "bundle_hex": encode_hex(&incompatible.to_bytes()),
            "seed": 5,
            "approved": true,
        }))
        .await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["type"], "error", "{reply}");
        assert_eq!(reply["code"], "update_rolled_back", "{reply}");
        assert!(
            reply["message"]
                .as_str()
                .unwrap()
                .contains("migration_failure"),
            "{reply}"
        );
        assert!(peer.next().await.is_none());
        peer.close().await;

        assert_eq!(service.active_module_hash().await, Some(v1_hash));
        assert_eq!(service.active_bundle_provenance().await, prov_before);
        assert_eq!(
            world
                .snapshot(guest.clone())
                .await
                .unwrap()
                .current_sequence,
            seq_before
        );
        assert_eq!(admin_history(service.clone()).await, history_before);
        assert_eq!(
            hub.storage_charged_by("alice"),
            0,
            "failed migration rollback must release the F12.10 storage charge"
        );
        assert!(shows_count(&world, &guest, 2).await);

        // Now applying valid v2 succeeds and charges exactly v2_bytes_len.
        let mut peer = Peer::connect_hub_with_account(
            hub.clone(),
            SessionConfig::default(),
            Some("alice".to_owned()),
        );
        peer.say(serde_json::json!({
            "type": "apply_update",
            "world": "lobby",
            "admin_token": "admin",
            "bundle_hex": encode_hex(&v2.to_bytes()),
            "seed": 5,
            "approved": false,
        }))
        .await;
        let reply = peer.next().await.unwrap();
        assert_eq!(reply["type"], "update_applied", "{reply}");
        assert_eq!(reply["module_hash"], v2.identity().content_hash);
        assert_eq!(hub.storage_charged_by("alice"), v2_bytes_len);
        assert!(shows_count(&world, &guest, 2).await);
        peer.close().await;
    }

    /// #8546 path-independence oracle: the same signed bundle with changelog
    /// offered as local file bytes vs published to and fetched from a
    /// [`crate::program_registry::Registry`] produces identical `update_applied`
    /// replies, provenance, policy, and running state.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn apply_update_path_independence_local_file_vs_registry_oracle() {
        use crate::program_bundle::{ProgramSpec, export_with_changelog};
        use crate::program_registry::{AdmitAll, ListQuery, Registry};
        use crate::world::InstallPolicy;

        let author = SigningKey::from_bytes(&[75; 32]);
        let notes = "Deterministic release v2 changelog.";
        let v2 = export_with_changelog(
            counter_v2_payload(),
            ProgramSpec {
                name: "counter",
                version: 2,
                licence: Some("MIT"),
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            Some(notes),
            &author,
        )
        .unwrap();
        let local_bytes = v2.to_bytes();

        // Publish into a real Registry, discover record, fetch bytes back.
        let mut registry = Registry::in_memory(AdmitAll);
        let published = registry.publish(&local_bytes).unwrap();
        let listed = registry.list(&ListQuery::default());
        assert_eq!(listed, vec![published.clone()]);
        let registry_bytes = registry
            .fetch(&published.verify().unwrap().content_hash)
            .unwrap();

        let (local_service, local_world, local_guest, _) =
            counted_bundle_world(&author, InstallPolicy::Tracking).await;
        let (reg_service, reg_world, reg_guest, _) =
            counted_bundle_world(&author, InstallPolicy::Tracking).await;

        let mut local_peer = Peer::connect(local_service.clone(), SessionConfig::default());
        local_peer
            .say(serde_json::json!({
                "type": "apply_update",
                "admin_token": "admin",
                "bundle_hex": encode_hex(&local_bytes),
                "seed": 5,
                "approved": false,
            }))
            .await;
        let local_reply = local_peer.next().await.unwrap();
        local_peer.close().await;

        let mut reg_peer = Peer::connect(reg_service.clone(), SessionConfig::default());
        reg_peer
            .say(serde_json::json!({
                "type": "apply_update",
                "admin_token": "admin",
                "bundle_hex": encode_hex(&registry_bytes),
                "seed": 5,
                "approved": false,
            }))
            .await;
        let reg_reply = reg_peer.next().await.unwrap();
        reg_peer.close().await;

        assert_eq!(local_reply["type"], "update_applied");
        assert_eq!(local_reply, reg_reply);
        assert_eq!(local_reply["summary"]["changelog"], notes);
        assert_eq!(
            local_service.active_bundle_provenance().await,
            reg_service.active_bundle_provenance().await
        );
        assert_eq!(
            local_service
                .active_bundle_provenance()
                .await
                .unwrap()
                .policy,
            InstallPolicy::Tracking
        );
        assert_eq!(
            local_world.view(local_guest.clone()).await.unwrap(),
            reg_world.view(reg_guest.clone()).await.unwrap()
        );
        assert!(shows_count(&local_world, &local_guest, 2).await);
        assert!(shows_count(&reg_world, &reg_guest, 2).await);
    }

    /// #8546 + #1067 (F12.9 + F12.10 durable `ModuleDir` parity): when a
    /// migration fails on a durable `WorldService` (`with_module_dir`),
    /// rollback must BOTH release the F12.10 storage quota charge AND delete
    /// the newly-written orphan `<hash>.wasm` file from `ModuleDir`.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn apply_update_durable_module_dir_rollback_cleans_up_orphan_and_releases_quota() {
        use crate::account_charge::AccountStorageQuota;
        use crate::program_update::{BundleUpdate, BundleUpdateError};
        use crate::world::InstallPolicy;
        use crate::world_store::ModuleDir;
        use iroh_blobs::store::mem::MemStore;

        let author = SigningKey::from_bytes(&[76; 32]);
        let v1_wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let v2_wasm = counter_v2_payload();
        let v2_len = u64::try_from(v2_wasm.len()).unwrap();
        let grid_wasm = include_bytes!("../../../../examples/roc-grid/roc-grid.wasm").to_vec();
        let grid_len = u64::try_from(grid_wasm.len()).unwrap();

        let dir = tempfile::tempdir().unwrap();
        let modules = ModuleDir::new(dir.path().to_path_buf());
        let quota = Arc::new(std::sync::Mutex::new(AccountStorageQuota::new(
            v2_len.max(grid_len),
        )));

        let world =
            WorldHandle::spawn(WorldCore::new("durable-a", WorldLimits::default()).unwrap());
        let service = WorldService::new(world.clone(), Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_dir(modules.clone())
            .with_module_trust_keys(vec![author.verifying_key().to_bytes()])
            .with_storage_quota(Arc::clone(&quota), "alice");

        let v1 = counter_release(&author, "counter", 1, v1_wasm);
        let (v1_hash, _) = service
            .install_bundle_with_policy(Some("admin"), &v1.to_bytes(), 5, InstallPolicy::Tracking)
            .await
            .expect("v1 durable install");
        let (_, guest) = world
            .issue("ada".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        world.input(guest.clone(), b"inc".to_vec()).await.unwrap();
        world.input(guest.clone(), b"inc".to_vec()).await.unwrap();
        assert!(modules.path_of(&v1_hash).unwrap().exists());

        let incompatible = counter_release(&author, "counter", 2, grid_wasm);
        let grid_hash = incompatible.identity().content_hash.clone();
        assert!(!modules.path_of(&grid_hash).unwrap().exists());

        match service
            .update_bundle(Some("admin"), &incompatible.to_bytes(), 5, true)
            .await
        {
            Err(BundleUpdateError::RolledBack(summary)) => {
                assert!(
                    summary
                        .breaches
                        .iter()
                        .any(|breach| breach.term() == "migration_failure"),
                    "{summary:?}"
                );
            }
            other => panic!("expected RolledBack, got {other:?}"),
        }

        assert_eq!(
            quota.lock().unwrap().charged_by("alice"),
            0,
            "rolled-back durable update must release quota charge"
        );
        assert!(
            !modules.path_of(&grid_hash).unwrap().exists(),
            "rolled-back durable update must remove newly-written orphan .wasm file"
        );
        assert!(
            modules.path_of(&v1_hash).unwrap().exists(),
            "existing v1 module file must stay intact on disk"
        );
        assert_eq!(service.active_module_hash().await, Some(v1_hash));
        assert!(shows_count(&world, &guest, 2).await);

        // Subsequent valid v2 update commits, persists `<v2_hash>.wasm`, and charges `v2_len`.
        let v2 = counter_release(&author, "counter", 2, v2_wasm);
        let v2_hash = v2.identity().content_hash.clone();
        assert!(matches!(
            service
                .update_bundle(Some("admin"), &v2.to_bytes(), 5, false)
                .await,
            Ok(BundleUpdate::Applied { .. })
        ));
        assert!(modules.path_of(&v2_hash).unwrap().exists());
        assert_eq!(quota.lock().unwrap().charged_by("alice"), v2_len);
        assert!(shows_count(&world, &guest, 2).await);
    }

    /// #8546 (F12.9 durable pre-existing module preservation): if
    /// `<hash>.wasm` ALREADY existed in `ModuleDir` before a migration-failing
    /// update, rollback must preserve the pre-existing file intact on disk so
    /// other worlds or prior journal entries relying on it stay replayable.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn apply_update_durable_module_dir_rollback_preserves_preexisting_module() {
        use crate::account_charge::AccountStorageQuota;
        use crate::program_update::BundleUpdateError;
        use crate::world::InstallPolicy;
        use crate::world_store::ModuleDir;
        use iroh_blobs::store::mem::MemStore;

        let author = SigningKey::from_bytes(&[77; 32]);
        let v1_wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let grid_wasm = include_bytes!("../../../../examples/roc-grid/roc-grid.wasm").to_vec();
        let grid_len = u64::try_from(grid_wasm.len()).unwrap();

        let dir = tempfile::tempdir().unwrap();
        let modules = ModuleDir::new(dir.path().to_path_buf());
        // Pre-seed `<grid_hash>.wasm` as already stored by another world.
        let preexisting_hash = modules.save(&grid_wasm).unwrap();
        assert!(modules.path_of(&preexisting_hash).unwrap().exists());

        let quota = Arc::new(std::sync::Mutex::new(AccountStorageQuota::new(grid_len)));
        let world =
            WorldHandle::spawn(WorldCore::new("durable-preserve", WorldLimits::default()).unwrap());
        let service = WorldService::new(world.clone(), Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_dir(modules.clone())
            .with_module_trust_keys(vec![author.verifying_key().to_bytes()])
            .with_storage_quota(Arc::clone(&quota), "alice");

        let v1 = counter_release(&author, "counter", 1, v1_wasm);
        let (v1_hash, _) = service
            .install_bundle_with_policy(Some("admin"), &v1.to_bytes(), 5, InstallPolicy::Tracking)
            .await
            .expect("v1 durable install");
        let (_, guest) = world
            .issue("ada".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        world.input(guest.clone(), b"inc".to_vec()).await.unwrap();
        world.input(guest.clone(), b"inc".to_vec()).await.unwrap();

        let incompatible = counter_release(&author, "counter", 2, grid_wasm.clone());
        assert_eq!(incompatible.identity().content_hash, preexisting_hash);
        assert!(matches!(
            service
                .update_bundle(Some("admin"), &incompatible.to_bytes(), 5, true)
                .await,
            Err(BundleUpdateError::RolledBack(_))
        ));

        assert!(
            modules.path_of(&preexisting_hash).unwrap().exists(),
            "rollback must NOT delete a module file that already existed prior to the failed update"
        );
        assert_eq!(modules.load(&preexisting_hash).unwrap(), grid_wasm);
        assert_eq!(quota.lock().unwrap().charged_by("alice"), 0);
        assert_eq!(service.active_module_hash().await, Some(v1_hash));
        assert!(shows_count(&world, &guest, 2).await);
    }

    /// #8546 + #1067 (F12.10 shared-`ModuleDir` zero-headroom quota-bypass
    /// regression): bouncing a candidate `v2` off an incompatible World A
    /// (causing F12.9 `RolledBack`) must NOT leave `<v2_hash>.wasm` behind in
    /// the shared `ModuleDir` to let an account at 0 remaining quota headroom
    /// bypass F12.10 when applying `v2` to World B.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn apply_update_durable_shared_module_dir_blocks_zero_headroom_quota_bypass() {
        use crate::account_charge::AccountStorageQuota;
        use crate::program_update::{BundleUpdate, BundleUpdateError};
        use crate::world::InstallPolicy;
        use crate::world_store::ModuleDir;
        use iroh_blobs::store::mem::MemStore;

        let author = SigningKey::from_bytes(&[78; 32]);
        let v1_counter = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let v1_grid = include_bytes!("../../../../examples/roc-grid/roc-grid.wasm").to_vec();
        let v2_payload = counter_v2_payload();
        let v2_len = u64::try_from(v2_payload.len()).unwrap();
        let v2 = counter_release(&author, "counter", 2, v2_payload);
        let v2_hash = v2.identity().content_hash.clone();

        let dir = tempfile::tempdir().unwrap();
        let shared_modules = ModuleDir::new(dir.path().to_path_buf());
        let shared_quota = Arc::new(std::sync::Mutex::new(AccountStorageQuota::new(v2_len)));

        // World A: durable world running roc-grid.wasm as "counter" v1 with mutated state.
        let world_a =
            WorldHandle::spawn(WorldCore::new("world-a", WorldLimits::default()).unwrap());
        let service_a = WorldService::new(world_a.clone(), Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_dir(shared_modules.clone())
            .with_module_trust_keys(vec![author.verifying_key().to_bytes()])
            .with_storage_quota(Arc::clone(&shared_quota), "alice");
        let grid_v1 = counter_release(&author, "counter", 1, v1_grid);
        service_a
            .install_bundle_with_policy(
                Some("admin"),
                &grid_v1.to_bytes(),
                5,
                InstallPolicy::Tracking,
            )
            .await
            .expect("world A grid v1 installs");
        let (_, guest_a) = world_a
            .issue("ada".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        world_a
            .input(guest_a.clone(), b"right".to_vec())
            .await
            .unwrap();

        // World B: durable world running counter.wasm as "counter" v1 sharing ModuleDir & quota.
        let world_b =
            WorldHandle::spawn(WorldCore::new("world-b", WorldLimits::default()).unwrap());
        let service_b = WorldService::new(world_b.clone(), Some("admin".to_owned()))
            .with_blob_store(MemStore::new().into())
            .with_module_dir(shared_modules.clone())
            .with_module_trust_keys(vec![author.verifying_key().to_bytes()])
            .with_storage_quota(Arc::clone(&shared_quota), "alice");
        let counter_v1 = counter_release(&author, "counter", 1, v1_counter);
        let (world_b_v1_hash, _) = service_b
            .install_bundle_with_policy(
                Some("admin"),
                &counter_v1.to_bytes(),
                5,
                InstallPolicy::Tracking,
            )
            .await
            .expect("world B counter v1 installs");
        let (_, guest_b) = world_b
            .issue("ada".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        world_b
            .input(guest_b.clone(), b"inc".to_vec())
            .await
            .unwrap();
        world_b
            .input(guest_b.clone(), b"inc".to_vec())
            .await
            .unwrap();
        let world_b_prov_before = service_b.active_bundle_provenance().await;
        let world_b_seq_before = world_b
            .snapshot(guest_b.clone())
            .await
            .unwrap()
            .current_sequence;

        // Step 1: Bounce v2 off incompatible World A -> RolledBack, 0 charge, no orphan file.
        assert!(!shared_modules.path_of(&v2_hash).unwrap().exists());
        assert!(matches!(
            service_a
                .update_bundle(Some("admin"), &v2.to_bytes(), 5, true)
                .await,
            Err(BundleUpdateError::RolledBack(_))
        ));
        assert_eq!(shared_quota.lock().unwrap().charged_by("alice"), 0);
        assert!(
            !shared_modules.path_of(&v2_hash).unwrap().exists(),
            "World A rollback must clean up <v2_hash>.wasm from shared ModuleDir"
        );

        // Step 2: Fill alice's storage quota to 100% (0 bytes headroom remaining).
        shared_quota
            .lock()
            .unwrap()
            .try_charge("alice", v2_len)
            .unwrap();
        assert_eq!(shared_quota.lock().unwrap().charged_by("alice"), v2_len);

        // Step 3: Applying v2 to World B at 0 headroom MUST fail with QuotaExceeded.
        match service_b
            .update_bundle(Some("admin"), &v2.to_bytes(), 5, false)
            .await
        {
            Err(BundleUpdateError::QuotaExceeded(refusal)) => {
                assert_eq!(refusal.account, "alice");
                assert_eq!(refusal.limit_bytes, v2_len);
                assert_eq!(refusal.charged_bytes, v2_len);
                assert_eq!(refusal.requested_bytes, v2_len);
            }
            other => panic!("expected QuotaExceeded (no 0-headroom bypass), got {other:?}"),
        }
        assert_eq!(service_b.active_module_hash().await, Some(world_b_v1_hash));
        assert_eq!(
            service_b.active_bundle_provenance().await,
            world_b_prov_before
        );
        assert_eq!(
            world_b
                .snapshot(guest_b.clone())
                .await
                .unwrap()
                .current_sequence,
            world_b_seq_before
        );
        assert!(shows_count(&world_b, &guest_b, 2).await);
        assert!(!shared_modules.path_of(&v2_hash).unwrap().exists());

        // Step 4: After releasing v2_len, applying v2 to World B succeeds,
        // writes `<v2_hash>.wasm`, and charges `v2_len`.
        shared_quota.lock().unwrap().release("alice", v2_len);
        assert!(matches!(
            service_b
                .update_bundle(Some("admin"), &v2.to_bytes(), 5, false)
                .await,
            Ok(BundleUpdate::Applied { .. })
        ));
        assert!(shared_modules.path_of(&v2_hash).unwrap().exists());
        assert_eq!(shared_quota.lock().unwrap().charged_by("alice"), v2_len);
        assert!(shows_count(&world_b, &guest_b, 2).await);
    }

    /// Polls `fut` until it returns `Poll::Pending` `stop_at` times, then drops it.
    #[cfg(feature = "sandbox-exec")]
    async fn run_until_pending_then_drop<F, T>(fut: F, stop_at: usize) -> (bool, usize)
    where
        F: Future<Output = T>,
    {
        let mut fut = std::pin::pin!(fut);
        let mut pending_seen = 0usize;
        std::future::poll_fn(|cx| match fut.as_mut().poll(cx) {
            std::task::Poll::Ready(_) => std::task::Poll::Ready((true, pending_seen)),
            std::task::Poll::Pending => {
                pending_seen += 1;
                if pending_seen >= stop_at {
                    std::task::Poll::Ready((false, pending_seen))
                } else {
                    std::task::Poll::Pending
                }
            }
        })
        .await
    }

    #[cfg(feature = "sandbox-exec")]
    async fn run_until_predicate_then_drop<F, T, P>(fut: F, mut should_cancel: P) -> bool
    where
        F: Future<Output = T>,
        P: FnMut() -> bool,
    {
        let mut fut = std::pin::pin!(fut);
        std::future::poll_fn(|cx| match fut.as_mut().poll(cx) {
            std::task::Poll::Ready(_) => std::task::Poll::Ready(true),
            std::task::Poll::Pending => {
                if should_cancel() {
                    std::task::Poll::Ready(false)
                } else {
                    std::task::Poll::Pending
                }
            }
        })
        .await
    }

    #[cfg(feature = "sandbox-exec")]
    fn module_dir_entries(dir: &std::path::Path) -> BTreeSet<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }

    #[cfg(feature = "sandbox-exec")]
    fn journal_committed_hash(journal: &CapturingJournal, hash: &str) -> bool {
        use crate::world::JournalEntry;
        journal.entries().iter().any(|entry| {
            matches!(
                entry,
                JournalEntry::Committed { event }
                    if matches!(
                        &event.kind,
                        WorldEventKind::ProgramInstalled { module_hash, .. }
                            if module_hash == hash
                    )
            )
        })
    }

    /// Durable async cancellation regression (#8546, zero-sleep deterministic):
    /// dropping `WorldService::update_bundle` at ANY `Poll::Pending` boundary
    /// (both pre-spawn and post-spawn) must preserve the durable invariant:
    /// - if `ProgramInstalled` committed -> `<hash>.wasm` exists, quota == len,
    ///   active module metadata matches the committed hash;
    /// - if not committed -> `<hash>.wasm` (and any `.tmp`) is deleted and
    ///   quota == 0;
    /// - `profile_operation.lock().await` is an exact happens-before barrier.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn apply_update_durable_async_cancellation_preserves_file_journal_and_quota_invariants() {
        use crate::account_charge::AccountStorageQuota;
        use crate::world::InstallPolicy;
        use crate::world_store::ModuleDir;
        use iroh_blobs::store::mem::MemStore;

        let author = SigningKey::from_bytes(&[79; 32]);
        let v1_wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let v2_wasm = counter_v2_payload();
        let v2_len = u64::try_from(v2_wasm.len()).unwrap();
        let grid_wasm = include_bytes!("../../../../examples/roc-grid/roc-grid.wasm").to_vec();
        let grid_len = u64::try_from(grid_wasm.len()).unwrap();

        let v1_bytes = counter_release(&author, "counter", 1, v1_wasm).to_bytes();
        let incompatible = counter_release(&author, "counter", 2, grid_wasm);
        let grid_hash = incompatible.identity().content_hash.clone();
        let incompatible_bytes = incompatible.to_bytes();
        let v2 = counter_release(&author, "counter", 2, v2_wasm);
        let v2_hash = v2.identity().content_hash.clone();
        let v2_bytes = v2.to_bytes();

        // Part 1: Full `stop_at = 1..=20` sweep for incompatible rollback (`grid_wasm`).
        let mut rollback_completed_at = None;
        for stop_at in 1..=20 {
            let dir = tempfile::tempdir().unwrap();
            let modules = ModuleDir::new(dir.path().to_path_buf());
            let journal = CapturingJournal::default();
            let world = WorldHandle::spawn_durable(
                WorldCore::new("cancel-rollback", WorldLimits::default()).unwrap(),
                Box::new(NoProgram),
                Some(Box::new(journal.clone())),
            );
            let quota = Arc::new(std::sync::Mutex::new(AccountStorageQuota::new(grid_len)));
            let service = WorldService::new(world.clone(), Some("admin".to_owned()))
                .with_blob_store(MemStore::new().into())
                .with_module_dir(modules)
                .with_module_trust_keys(vec![author.verifying_key().to_bytes()])
                .with_storage_quota(Arc::clone(&quota), "alice");

            let (v1_hash, _) = service
                .install_bundle_with_policy(Some("admin"), &v1_bytes, 5, InstallPolicy::Tracking)
                .await
                .expect("v1 installs");
            let (_, guest) = world
                .issue("ada".to_owned(), WorldScopes::GUEST)
                .await
                .unwrap();
            world.input(guest.clone(), b"inc".to_vec()).await.unwrap();
            world.input(guest.clone(), b"inc".to_vec()).await.unwrap();

            let (completed, _) = run_until_pending_then_drop(
                service.update_bundle(Some("admin"), &incompatible_bytes, 5, true),
                stop_at,
            )
            .await;
            let barrier = service.profile_operation.lock().await;
            drop(barrier);

            assert!(
                !journal_committed_hash(&journal, &grid_hash),
                "stop_at={stop_at}: incompatible candidate must never commit"
            );
            assert_eq!(
                module_dir_entries(dir.path()),
                BTreeSet::from([format!("{v1_hash}.wasm")]),
                "stop_at={stop_at}: cancelled incompatible update leaked orphan/tmp file"
            );
            assert_eq!(
                quota.lock().unwrap().charged_by("alice"),
                0,
                "stop_at={stop_at}: cancelled incompatible update leaked storage quota"
            );
            assert_eq!(service.active_module_hash().await, Some(v1_hash));
            assert_eq!(
                service.upload_slots.available_permits(),
                MAX_CONCURRENT_MODULE_UPLOADS
            );
            assert!(shows_count(&world, &guest, 2).await);

            if completed {
                rollback_completed_at = Some(stop_at);
                break;
            }
        }
        assert!(
            rollback_completed_at.is_some_and(|n| n >= 4),
            "rollback sweep should exercise all suspension points before completing: {rollback_completed_at:?}"
        );

        // Part 2: Full `stop_at = 1..=20` sweep for valid `v2_wasm`.
        let mut valid_completed_at = None;
        let mut saw_uncommitted_cancel = false;
        for stop_at in 1..=20 {
            let dir = tempfile::tempdir().unwrap();
            let modules = ModuleDir::new(dir.path().to_path_buf());
            let journal = CapturingJournal::default();
            let world = WorldHandle::spawn_durable(
                WorldCore::new("cancel-valid", WorldLimits::default()).unwrap(),
                Box::new(NoProgram),
                Some(Box::new(journal.clone())),
            );
            let quota = Arc::new(std::sync::Mutex::new(AccountStorageQuota::new(v2_len)));
            let service = WorldService::new(world.clone(), Some("admin".to_owned()))
                .with_blob_store(MemStore::new().into())
                .with_module_dir(modules)
                .with_module_trust_keys(vec![author.verifying_key().to_bytes()])
                .with_storage_quota(Arc::clone(&quota), "alice");

            let (v1_hash, _) = service
                .install_bundle_with_policy(Some("admin"), &v1_bytes, 5, InstallPolicy::Tracking)
                .await
                .expect("v1 installs");
            let (_, guest) = world
                .issue("ada".to_owned(), WorldScopes::GUEST)
                .await
                .unwrap();
            world.input(guest.clone(), b"inc".to_vec()).await.unwrap();
            world.input(guest.clone(), b"inc".to_vec()).await.unwrap();

            let (completed, _) = run_until_pending_then_drop(
                service.update_bundle(Some("admin"), &v2_bytes, 5, false),
                stop_at,
            )
            .await;
            let barrier = service.profile_operation.lock().await;
            drop(barrier);

            let committed = journal_committed_hash(&journal, &v2_hash);
            let charged = quota.lock().unwrap().charged_by("alice");

            if committed {
                assert_eq!(
                    module_dir_entries(dir.path()),
                    BTreeSet::from([format!("{v1_hash}.wasm"), format!("{v2_hash}.wasm")]),
                    "stop_at={stop_at}: journal committed v2 with mismatched ModuleDir entries"
                );
                assert_eq!(
                    charged, v2_len,
                    "stop_at={stop_at}: journal committed v2 with wrong quota charge ({charged} != {v2_len})"
                );
                assert_eq!(
                    service.active_module_hash().await,
                    Some(v2_hash.clone()),
                    "stop_at={stop_at}: service metadata out of sync with committed v2"
                );
            } else {
                assert!(
                    !completed,
                    "stop_at={stop_at}: valid v2 update completed without committing"
                );
                saw_uncommitted_cancel = true;
                assert_eq!(
                    module_dir_entries(dir.path()),
                    BTreeSet::from([format!("{v1_hash}.wasm")]),
                    "stop_at={stop_at}: uncommitted cancelled v2 leaked orphan/tmp file"
                );
                assert_eq!(
                    charged, 0,
                    "stop_at={stop_at}: uncommitted cancelled v2 leaked quota charge ({charged})"
                );
                assert_eq!(service.active_module_hash().await, Some(v1_hash));
            }
            assert_eq!(
                service.upload_slots.available_permits(),
                MAX_CONCURRENT_MODULE_UPLOADS
            );
            assert!(shows_count(&world, &guest, 2).await);

            if completed {
                valid_completed_at = Some(stop_at);
                break;
            }
        }
        assert!(
            valid_completed_at.is_some_and(|n| n >= 4),
            "valid v2 sweep should exercise all suspension points before completing: {valid_completed_at:?}"
        );
        assert!(
            saw_uncommitted_cancel,
            "sweep must exercise pre-spawn cancellation points"
        );

        // Part 3: Deterministic predicate-driven post-spawn commit cancellation (valid `v2_wasm`).
        {
            let dir = tempfile::tempdir().unwrap();
            let modules = ModuleDir::new(dir.path().to_path_buf());
            let journal = CapturingJournal::default();
            let world = WorldHandle::spawn_durable(
                WorldCore::new("cancel-post-spawn-commit", WorldLimits::default()).unwrap(),
                Box::new(NoProgram),
                Some(Box::new(journal.clone())),
            );
            let quota = Arc::new(std::sync::Mutex::new(AccountStorageQuota::new(v2_len)));
            let service = WorldService::new(world.clone(), Some("admin".to_owned()))
                .with_blob_store(MemStore::new().into())
                .with_module_dir(modules)
                .with_module_trust_keys(vec![author.verifying_key().to_bytes()])
                .with_storage_quota(Arc::clone(&quota), "alice");

            let (v1_hash, _) = service
                .install_bundle_with_policy(Some("admin"), &v1_bytes, 5, InstallPolicy::Tracking)
                .await
                .expect("v1 installs");
            let (_, guest) = world
                .issue("ada".to_owned(), WorldScopes::GUEST)
                .await
                .unwrap();
            world.input(guest.clone(), b"inc".to_vec()).await.unwrap();
            world.input(guest.clone(), b"inc".to_vec()).await.unwrap();

            let baseline_strong = Arc::strong_count(&service.module_hash);
            let completed = run_until_predicate_then_drop(
                service.update_bundle(Some("admin"), &v2_bytes, 5, false),
                || Arc::strong_count(&service.module_hash) > baseline_strong,
            )
            .await;
            assert!(
                !completed,
                "deterministic post-spawn probe must cancel outer future while commit task is pending"
            );
            assert!(
                service.profile_operation.try_lock().is_err(),
                "detached commit task must hold profile_operation across caller cancellation"
            );
            assert_eq!(
                quota.lock().unwrap().charged_by("alice"),
                v2_len,
                "detached commit task must retain F12.10 quota charge across caller cancellation"
            );
            assert_eq!(
                service.upload_slots.available_permits(),
                MAX_CONCURRENT_MODULE_UPLOADS - 1,
                "detached commit task must retain upload permit across caller cancellation"
            );

            let barrier = service.profile_operation.lock().await;
            drop(barrier);

            assert!(journal_committed_hash(&journal, &v2_hash));
            assert_eq!(
                module_dir_entries(dir.path()),
                BTreeSet::from([format!("{v1_hash}.wasm"), format!("{v2_hash}.wasm")])
            );
            assert_eq!(quota.lock().unwrap().charged_by("alice"), v2_len);
            assert_eq!(service.active_module_hash().await, Some(v2_hash.clone()));
            assert_eq!(
                service.upload_slots.available_permits(),
                MAX_CONCURRENT_MODULE_UPLOADS
            );
            assert!(shows_count(&world, &guest, 2).await);
        }

        // Part 4: Deterministic predicate-driven post-spawn rollback cancellation (`grid_wasm`).
        {
            let dir = tempfile::tempdir().unwrap();
            let modules = ModuleDir::new(dir.path().to_path_buf());
            let journal = CapturingJournal::default();
            let world = WorldHandle::spawn_durable(
                WorldCore::new("cancel-post-spawn-rollback", WorldLimits::default()).unwrap(),
                Box::new(NoProgram),
                Some(Box::new(journal.clone())),
            );
            let quota = Arc::new(std::sync::Mutex::new(AccountStorageQuota::new(grid_len)));
            let service = WorldService::new(world.clone(), Some("admin".to_owned()))
                .with_blob_store(MemStore::new().into())
                .with_module_dir(modules)
                .with_module_trust_keys(vec![author.verifying_key().to_bytes()])
                .with_storage_quota(Arc::clone(&quota), "alice");

            let (v1_hash, _) = service
                .install_bundle_with_policy(Some("admin"), &v1_bytes, 5, InstallPolicy::Tracking)
                .await
                .expect("v1 installs");
            let (_, guest) = world
                .issue("ada".to_owned(), WorldScopes::GUEST)
                .await
                .unwrap();
            world.input(guest.clone(), b"inc".to_vec()).await.unwrap();
            world.input(guest.clone(), b"inc".to_vec()).await.unwrap();

            let baseline_strong = Arc::strong_count(&service.module_hash);
            let completed = run_until_predicate_then_drop(
                service.update_bundle(Some("admin"), &incompatible_bytes, 5, true),
                || Arc::strong_count(&service.module_hash) > baseline_strong,
            )
            .await;
            assert!(
                !completed,
                "deterministic post-spawn probe must cancel outer future while rollback task is pending"
            );
            assert!(
                service.profile_operation.try_lock().is_err(),
                "detached rollback task must hold profile_operation across caller cancellation"
            );
            assert_eq!(
                quota.lock().unwrap().charged_by("alice"),
                grid_len,
                "detached rollback task must retain F12.10 quota charge until cleanup completes"
            );
            assert_eq!(
                service.upload_slots.available_permits(),
                MAX_CONCURRENT_MODULE_UPLOADS - 1,
                "detached rollback task must retain upload permit until cleanup completes"
            );

            let barrier = service.profile_operation.lock().await;
            drop(barrier);

            assert!(!journal_committed_hash(&journal, &grid_hash));
            assert_eq!(
                module_dir_entries(dir.path()),
                BTreeSet::from([format!("{v1_hash}.wasm")])
            );
            assert_eq!(quota.lock().unwrap().charged_by("alice"), 0);
            assert_eq!(service.active_module_hash().await, Some(v1_hash));
            assert_eq!(
                service.upload_slots.available_permits(),
                MAX_CONCURRENT_MODULE_UPLOADS
            );
            assert!(shows_count(&world, &guest, 2).await);
        }
    }

    /// Zero-sleep concurrency & TOCTOU regression (#8546): a second concurrent
    /// `update_bundle` arriving immediately after a cancelled in-flight update
    /// must serialize behind the detached task's `profile_operation` lock so
    /// tight F12.10 quota and `already_stored` / provenance checks never race.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn apply_update_cancelled_in_flight_serializes_concurrent_update_without_toctou() {
        use crate::account_charge::AccountStorageQuota;
        use crate::world::InstallPolicy;
        use crate::world_store::ModuleDir;
        use iroh_blobs::store::mem::MemStore;

        let author = SigningKey::from_bytes(&[83; 32]);
        let v1_wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let v2_wasm = counter_v2_payload();
        let v2_len = u64::try_from(v2_wasm.len()).unwrap();
        let grid_wasm = include_bytes!("../../../../examples/roc-grid/roc-grid.wasm").to_vec();
        let grid_len = u64::try_from(grid_wasm.len()).unwrap();

        let v1_bytes = counter_release(&author, "counter", 1, v1_wasm).to_bytes();
        let incompatible = counter_release(&author, "counter", 2, grid_wasm);
        let grid_hash = incompatible.identity().content_hash.clone();
        let incompatible_bytes = incompatible.to_bytes();
        let v2 = counter_release(&author, "counter", 2, v2_wasm);
        let v2_hash = v2.identity().content_hash.clone();
        let v2_bytes = v2.to_bytes();

        // Subtest A: Tight quota (`v2_len.max(grid_len)`) — cancelled incompatible
        // Request 1 followed immediately by concurrent valid `v2` Request 2.
        {
            let dir = tempfile::tempdir().unwrap();
            let modules = ModuleDir::new(dir.path().to_path_buf());
            let journal = CapturingJournal::default();
            let world = WorldHandle::spawn_durable(
                WorldCore::new("toctou-tight-quota", WorldLimits::default()).unwrap(),
                Box::new(NoProgram),
                Some(Box::new(journal.clone())),
            );
            let quota = Arc::new(std::sync::Mutex::new(AccountStorageQuota::new(
                v2_len.max(grid_len),
            )));
            let service = WorldService::new(world.clone(), Some("admin".to_owned()))
                .with_blob_store(MemStore::new().into())
                .with_module_dir(modules)
                .with_module_trust_keys(vec![author.verifying_key().to_bytes()])
                .with_storage_quota(Arc::clone(&quota), "alice");

            let (v1_hash, _) = service
                .install_bundle_with_policy(Some("admin"), &v1_bytes, 5, InstallPolicy::Tracking)
                .await
                .expect("v1 installs");
            let (_, guest) = world
                .issue("ada".to_owned(), WorldScopes::GUEST)
                .await
                .unwrap();
            world.input(guest.clone(), b"inc".to_vec()).await.unwrap();
            world.input(guest.clone(), b"inc".to_vec()).await.unwrap();

            let baseline_strong = Arc::strong_count(&service.module_hash);
            let completed = run_until_predicate_then_drop(
                service.update_bundle(Some("admin"), &incompatible_bytes, 5, true),
                || Arc::strong_count(&service.module_hash) > baseline_strong,
            )
            .await;
            assert!(!completed);
            assert!(service.profile_operation.try_lock().is_err());
            assert_eq!(quota.lock().unwrap().charged_by("alice"), grid_len);

            let res2 = service
                .update_bundle(Some("admin"), &v2_bytes, 5, false)
                .await;
            assert!(
                matches!(
                    res2,
                    Ok(crate::program_update::BundleUpdate::Applied { .. })
                ),
                "concurrent v2 update must serialize behind cancelled rollback, wait for quota release, and apply cleanly: {res2:?}"
            );

            assert!(journal_committed_hash(&journal, &v2_hash));
            assert!(!journal_committed_hash(&journal, &grid_hash));
            assert_eq!(
                module_dir_entries(dir.path()),
                BTreeSet::from([format!("{v1_hash}.wasm"), format!("{v2_hash}.wasm")])
            );
            assert_eq!(quota.lock().unwrap().charged_by("alice"), v2_len);
            assert_eq!(service.active_module_hash().await, Some(v2_hash.clone()));
            assert_eq!(
                service.upload_slots.available_permits(),
                MAX_CONCURRENT_MODULE_UPLOADS
            );
            assert!(shows_count(&world, &guest, 2).await);
        }

        // Subtest B: Cancelled valid `v2` Request 1 followed immediately by
        // concurrent identical `v2` Request 2 -> refuses cleanly without double-charge.
        {
            let dir = tempfile::tempdir().unwrap();
            let modules = ModuleDir::new(dir.path().to_path_buf());
            let journal = CapturingJournal::default();
            let world = WorldHandle::spawn_durable(
                WorldCore::new("toctou-duplicate-v2", WorldLimits::default()).unwrap(),
                Box::new(NoProgram),
                Some(Box::new(journal.clone())),
            );
            let quota = Arc::new(std::sync::Mutex::new(AccountStorageQuota::new(v2_len)));
            let service = WorldService::new(world.clone(), Some("admin".to_owned()))
                .with_blob_store(MemStore::new().into())
                .with_module_dir(modules)
                .with_module_trust_keys(vec![author.verifying_key().to_bytes()])
                .with_storage_quota(Arc::clone(&quota), "alice");

            let (v1_hash, _) = service
                .install_bundle_with_policy(Some("admin"), &v1_bytes, 5, InstallPolicy::Tracking)
                .await
                .expect("v1 installs");
            let (_, guest) = world
                .issue("ada".to_owned(), WorldScopes::GUEST)
                .await
                .unwrap();
            world.input(guest.clone(), b"inc".to_vec()).await.unwrap();
            world.input(guest.clone(), b"inc".to_vec()).await.unwrap();

            let baseline_strong = Arc::strong_count(&service.module_hash);
            let completed = run_until_predicate_then_drop(
                service.update_bundle(Some("admin"), &v2_bytes, 5, false),
                || Arc::strong_count(&service.module_hash) > baseline_strong,
            )
            .await;
            assert!(!completed);
            assert!(service.profile_operation.try_lock().is_err());
            assert_eq!(quota.lock().unwrap().charged_by("alice"), v2_len);

            let res2 = service
                .update_bundle(Some("admin"), &v2_bytes, 5, false)
                .await;
            assert!(
                matches!(
                    res2,
                    Err(crate::program_update::BundleUpdateError::Refused(_))
                ),
                "concurrent identical v2 update must wait for Request 1 commit and refuse cleanly without duplicate apply/charge: {res2:?}"
            );

            assert!(journal_committed_hash(&journal, &v2_hash));
            assert_eq!(
                module_dir_entries(dir.path()),
                BTreeSet::from([format!("{v1_hash}.wasm"), format!("{v2_hash}.wasm")])
            );
            assert_eq!(quota.lock().unwrap().charged_by("alice"), v2_len);
            assert_eq!(service.active_module_hash().await, Some(v2_hash));
            assert_eq!(
                service.upload_slots.available_permits(),
                MAX_CONCURRENT_MODULE_UPLOADS
            );
            assert!(shows_count(&world, &guest, 2).await);
        }
    }

    /// Durable async cancellation & drop-order regression for
    /// `WorldService::install_wasm_authorized` (zero-sleep deterministic):
    /// covers full suspension-point sweeps for denied (`GUEST`) and authorized
    /// (`builder`) capabilities, post-spawn commit cancellation, and post-spawn
    /// revocation rollback proving `module_file_guard` unlinks `<hash>.wasm`
    /// strictly before `_profile_operation` unlocks.
    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn install_wasm_authorized_durable_async_cancellation_preserves_file_and_journal_invariants()
     {
        use crate::world_store::ModuleDir;
        use iroh_blobs::store::mem::MemStore;

        let counter_wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
        let counter_hash = module_hash(&counter_wasm);

        // Part 1a: Full `stop_at = 1..=20` sweep for denied `GUEST` capability.
        let mut denied_completed_at = None;
        for stop_at in 1..=20 {
            let dir = tempfile::tempdir().unwrap();
            let modules = ModuleDir::new(dir.path().to_path_buf());
            let journal = CapturingJournal::default();
            let world = WorldHandle::spawn_durable(
                WorldCore::new("auth-cancel-denied", WorldLimits::default()).unwrap(),
                Box::new(NoProgram),
                Some(Box::new(journal.clone())),
            );
            let service = WorldService::new(world.clone(), Some("admin".to_owned()))
                .with_blob_store(MemStore::new().into())
                .with_module_dir(modules);
            let (_, guest_token) = world
                .issue("guest".to_owned(), WorldScopes::GUEST)
                .await
                .unwrap();
            let permit = service.try_reserve_module_upload().unwrap();

            let (completed, _) = run_until_pending_then_drop(
                service.install_wasm_authorized(
                    guest_token,
                    counter_wasm.clone(),
                    5,
                    &counter_hash,
                    permit,
                    None,
                ),
                stop_at,
            )
            .await;
            let barrier = service.profile_operation.lock().await;
            drop(barrier);

            assert!(
                !journal_committed_hash(&journal, &counter_hash),
                "stop_at={stop_at}: denied GUEST install must never commit"
            );
            assert!(
                module_dir_entries(dir.path()).is_empty(),
                "stop_at={stop_at}: denied GUEST install leaked orphan/tmp file"
            );
            assert_eq!(service.active_module_hash().await, None);
            assert_eq!(
                service.upload_slots.available_permits(),
                MAX_CONCURRENT_MODULE_UPLOADS
            );

            if completed {
                denied_completed_at = Some(stop_at);
                break;
            }
        }
        assert!(
            denied_completed_at.is_some_and(|n| n >= 3),
            "denied sweep should exercise all suspension points before completing: {denied_completed_at:?}"
        );

        // Part 1b: Full `stop_at = 1..=20` sweep for authorized `builder` capability.
        let mut authorized_completed_at = None;
        let mut saw_uncommitted_cancel = false;
        for stop_at in 1..=20 {
            let dir = tempfile::tempdir().unwrap();
            let modules = ModuleDir::new(dir.path().to_path_buf());
            let journal = CapturingJournal::default();
            let world = WorldHandle::spawn_durable(
                WorldCore::new("auth-cancel-builder", WorldLimits::default()).unwrap(),
                Box::new(NoProgram),
                Some(Box::new(journal.clone())),
            );
            let service = WorldService::new(world.clone(), Some("admin".to_owned()))
                .with_blob_store(MemStore::new().into())
                .with_module_dir(modules);
            let (_, builder_token) = world
                .issue("bob".to_owned(), WorldScopes::from_role("builder").unwrap())
                .await
                .unwrap();
            let permit = service.try_reserve_module_upload().unwrap();

            let (completed, _) = run_until_pending_then_drop(
                service.install_wasm_authorized(
                    builder_token,
                    counter_wasm.clone(),
                    5,
                    &counter_hash,
                    permit,
                    None,
                ),
                stop_at,
            )
            .await;
            let barrier = service.profile_operation.lock().await;
            drop(barrier);

            let committed = journal_committed_hash(&journal, &counter_hash);
            if committed {
                assert_eq!(
                    module_dir_entries(dir.path()),
                    BTreeSet::from([format!("{counter_hash}.wasm")]),
                    "stop_at={stop_at}: committed builder install missing module file"
                );
                assert_eq!(
                    service.active_module_hash().await,
                    Some(counter_hash.clone())
                );
            } else {
                assert!(
                    !completed,
                    "stop_at={stop_at}: builder install completed without committing"
                );
                saw_uncommitted_cancel = true;
                assert!(
                    module_dir_entries(dir.path()).is_empty(),
                    "stop_at={stop_at}: uncommitted cancelled builder install leaked orphan/tmp file"
                );
                assert_eq!(service.active_module_hash().await, None);
            }
            assert_eq!(
                service.upload_slots.available_permits(),
                MAX_CONCURRENT_MODULE_UPLOADS
            );

            if completed {
                authorized_completed_at = Some(stop_at);
                break;
            }
        }
        assert!(
            authorized_completed_at.is_some_and(|n| n >= 3),
            "authorized sweep should exercise all suspension points before completing: {authorized_completed_at:?}"
        );
        assert!(
            saw_uncommitted_cancel,
            "authorized sweep must exercise pre-spawn cancellation points"
        );

        // Part 2: Deterministic post-spawn authorized commit cancellation (`builder` token).
        {
            let dir = tempfile::tempdir().unwrap();
            let modules = ModuleDir::new(dir.path().to_path_buf());
            let journal = CapturingJournal::default();
            let world = WorldHandle::spawn_durable(
                WorldCore::new("auth-post-spawn-commit", WorldLimits::default()).unwrap(),
                Box::new(NoProgram),
                Some(Box::new(journal.clone())),
            );
            let service = WorldService::new(world.clone(), Some("admin".to_owned()))
                .with_blob_store(MemStore::new().into())
                .with_module_dir(modules);
            let (_, builder_token) = world
                .issue("bob".to_owned(), WorldScopes::from_role("builder").unwrap())
                .await
                .unwrap();
            let permit = service.try_reserve_module_upload().unwrap();

            let baseline_strong = Arc::strong_count(&service.module_hash);
            let completed = run_until_predicate_then_drop(
                service.install_wasm_authorized(
                    builder_token,
                    counter_wasm.clone(),
                    5,
                    &counter_hash,
                    permit,
                    None,
                ),
                || Arc::strong_count(&service.module_hash) > baseline_strong,
            )
            .await;
            assert!(!completed);
            assert!(service.profile_operation.try_lock().is_err());
            assert_eq!(
                service.upload_slots.available_permits(),
                MAX_CONCURRENT_MODULE_UPLOADS - 1
            );

            let barrier = service.profile_operation.lock().await;
            drop(barrier);

            assert!(journal_committed_hash(&journal, &counter_hash));
            assert_eq!(
                module_dir_entries(dir.path()),
                BTreeSet::from([format!("{counter_hash}.wasm")])
            );
            assert_eq!(
                service.active_module_hash().await,
                Some(counter_hash.clone())
            );
            assert_eq!(
                service.upload_slots.available_permits(),
                MAX_CONCURRENT_MODULE_UPLOADS
            );
        }

        // Part 3: Deterministic post-spawn revocation rollback (proves `module_file_guard`
        // unlinks `<hash>.wasm` strictly before `_profile_operation` releases).
        {
            let dir = tempfile::tempdir().unwrap();
            let modules = ModuleDir::new(dir.path().to_path_buf());
            let journal = CapturingJournal::default();
            let world = WorldHandle::spawn_durable(
                WorldCore::new("auth-post-spawn-revoke", WorldLimits::default()).unwrap(),
                Box::new(NoProgram),
                Some(Box::new(journal.clone())),
            );
            let service = WorldService::new(world.clone(), Some("admin".to_owned()))
                .with_blob_store(MemStore::new().into())
                .with_module_dir(modules);
            let (builder, builder_token) = world
                .issue("bob".to_owned(), WorldScopes::from_role("builder").unwrap())
                .await
                .unwrap();
            let permit = service.try_reserve_module_upload().unwrap();

            let baseline_strong = Arc::strong_count(&service.module_hash);
            let completed = run_until_predicate_then_drop(
                service.install_wasm_authorized(
                    builder_token,
                    counter_wasm,
                    5,
                    &counter_hash,
                    permit,
                    None,
                ),
                || Arc::strong_count(&service.module_hash) > baseline_strong,
            )
            .await;
            assert!(!completed);
            assert!(service.profile_operation.try_lock().is_err());
            assert_eq!(
                service.upload_slots.available_permits(),
                MAX_CONCURRENT_MODULE_UPLOADS - 1
            );

            // Revoke before the spawned commit task sends its actor commands.
            assert!(world.revoke(builder.id).await.unwrap());

            let barrier = service.profile_operation.lock().await;
            drop(barrier);

            assert!(!journal_committed_hash(&journal, &counter_hash));
            assert!(
                module_dir_entries(dir.path()).is_empty(),
                "revoked post-spawn install must unlink <hash>.wasm before releasing profile_operation"
            );
            assert_eq!(service.active_module_hash().await, None);
            assert_eq!(
                service.upload_slots.available_permits(),
                MAX_CONCURRENT_MODULE_UPLOADS
            );
        }
    }

    /// Defense-in-depth unit test for `save_module_with_cleanup_guard`:
    /// verifies with zero sleeps on a `max_blocking_threads(1)` runtime that
    /// dropping the outer future while the blocking save is in flight still
    /// unlinks the newly-written `<hash>.wasm` once the blocking task finishes.
    #[cfg(feature = "sandbox-exec")]
    #[test]
    fn save_module_with_cleanup_guard_cancellation_unlinks_orphan_file() {
        use crate::world_store::ModuleDir;

        let runtime = tokio::runtime::Builder::new_current_thread()
            .max_blocking_threads(1)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let modules = ModuleDir::new(dir.path().to_path_buf());
            let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm").to_vec();
            let hash = module_hash(&wasm);

            // Occupy the sole blocking thread briefly so the first poll of
            // `save_module_with_cleanup_guard` is 100% deterministically
            // `Poll::Pending` regardless of OS scheduling.
            let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
            let blocker = tokio::task::spawn_blocking(move || {
                let _ = release_rx.recv();
            });

            let (completed, _) = run_until_pending_then_drop(
                service::save_module_with_cleanup_guard(modules, wasm, &hash),
                1,
            )
            .await;
            assert!(
                !completed,
                "first poll of save_module_with_cleanup_guard must suspend while blocking pool is occupied"
            );

            // Release the blocker so the detached save task runs to completion
            // on the sole blocking thread and drops its unread `(saved, guard)`.
            release_tx.send(()).unwrap();
            blocker.await.unwrap();

            // Deterministic blocking-pool fence: cannot run until the detached
            // save task has finished `modules.save` AND dropped its guard.
            tokio::task::spawn_blocking(|| ()).await.unwrap();

            assert!(
                module_dir_entries(dir.path()).is_empty(),
                "cancelled save_module_with_cleanup_guard leaked orphan file(s): {:?}",
                module_dir_entries(dir.path())
            );
        });
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn joined_guest_install_is_actor_denied_and_journals_nothing() {
        let (world, service, journal) = durable_service();
        let (_, guest_token) = world
            .issue("guest".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let mut peer = join_as(&service, &guest_token).await;

        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm");
        peer.say(serde_json::json!({
            "type": "install_begin",
            "total_bytes": wasm.len(),
            "module_hash": module_hash(wasm),
            "seed": 12,
        }))
        .await;
        let denied = next_of_type(&mut peer, "error").await;
        assert_eq!(denied["code"], "actor_denied", "{denied}");
        assert_eq!(denied["message"], "module install denied");

        // A denial is not a disconnect: the session still serves the
        // participant's ordinary frames.
        peer.say(serde_json::json!({
            "type": "metrics",
            "capability": guest_token.expose(),
        }))
        .await;
        assert_eq!(next_of_type(&mut peer, "metrics").await["type"], "metrics");

        assert!(
            !journal
                .entries()
                .iter()
                .any(|entry| matches!(entry, crate::world::JournalEntry::BuilderInstalled { .. })),
            "a denied install must not journal a BuilderInstalled entry"
        );
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn joined_builder_install_begin_with_admin_token_is_mixed_credentials() {
        let (world, service, journal) = durable_service();
        let (_, builder_token) = world
            .issue(
                "builder".to_owned(),
                WorldScopes::from_role("builder").unwrap(),
            )
            .await
            .unwrap();
        let mut peer = join_as(&service, &builder_token).await;

        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm");
        peer.say(serde_json::json!({
            "type": "install_begin",
            "admin_token": "admin",
            "total_bytes": wasm.len(),
            "module_hash": module_hash(wasm),
            "seed": 12,
        }))
        .await;
        let refused = next_of_type(&mut peer, "error").await;
        assert_eq!(
            refused["message"],
            "install_begin in a joined session must omit the admin token"
        );
        assert!(
            refused["code"].is_null(),
            "mixed credentials is not a role denial: {refused}"
        );
        assert!(
            !journal
                .entries()
                .iter()
                .any(|entry| matches!(entry, crate::world::JournalEntry::BuilderInstalled { .. })),
            "a mixed-credentials frame must not install anything"
        );
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn joined_builder_revoked_mid_upload_cannot_activate() {
        let (world, service, journal) = durable_service();
        let (builder, builder_token) = world
            .issue(
                "builder".to_owned(),
                WorldScopes::from_role("builder").unwrap(),
            )
            .await
            .unwrap();
        let mut peer = join_as(&service, &builder_token).await;

        let wasm = include_bytes!("../../../../examples/roc-counter/counter.wasm");
        peer.say(serde_json::json!({
            "type": "install_begin",
            "total_bytes": wasm.len(),
            "module_hash": module_hash(wasm),
            "seed": 12,
        }))
        .await;
        let ready = next_of_type(&mut peer, "upload_ready").await;

        // The revocation lands while the upload is in flight; the
        // session is inside the upload, so only the install's effect
        // boundary can still refuse — and it must.
        assert!(world.revoke(builder.id).await.unwrap());
        upload_chunks(&mut peer, &ready, wasm).await;
        let denied = next_of_type(&mut peer, "error").await;
        assert_eq!(denied["code"], "actor_denied", "{denied}");
        assert!(
            !journal
                .entries()
                .iter()
                .any(|entry| matches!(entry, crate::world::JournalEntry::BuilderInstalled { .. })),
            "a revoked builder's upload must not activate or journal"
        );
    }

    #[cfg(feature = "sandbox-exec")]
    #[tokio::test]
    async fn joined_builder_native_upload_is_refused() {
        let (world, service, journal) = durable_service();
        let service = service.with_native_enabled();
        let (_, builder_token) = world
            .issue(
                "builder".to_owned(),
                WorldScopes::from_role("builder").unwrap(),
            )
            .await
            .unwrap();
        let mut peer = join_as(&service, &builder_token).await;

        // An ELF image: builder authority is Wasm-only, even on hosts
        // where the admin path may install native artifacts.
        let mut elf = b"\x7fELF".to_vec();
        elf.extend_from_slice(&[0u8; 60]);
        peer.say(serde_json::json!({
            "type": "install_begin",
            "total_bytes": elf.len(),
            "module_hash": module_hash(&elf),
            "seed": 12,
        }))
        .await;
        let ready = next_of_type(&mut peer, "upload_ready").await;
        upload_chunks(&mut peer, &ready, &elf).await;
        let refused = next_of_type(&mut peer, "error").await;
        assert_eq!(
            refused["message"],
            "Wasm module failed validation or initialization"
        );
        assert!(
            !journal
                .entries()
                .iter()
                .any(|entry| matches!(entry, crate::world::JournalEntry::BuilderInstalled { .. })),
            "a native upload must not install or journal"
        );
    }

    #[tokio::test]
    async fn prejoin_install_begin_without_admin_token_is_denied() {
        let (_world, service, _journal) = durable_service();
        let mut peer = Peer::connect(service, SessionConfig::default());
        peer.say(serde_json::json!({
            "type": "install_begin",
            "total_bytes": 4,
            "module_hash": null,
            "seed": 12,
        }))
        .await;
        let denied = peer.next().await.unwrap();
        assert_eq!(denied["type"], "error");
        assert_eq!(denied["message"], "module install denied");
        assert!(
            peer.next().await.is_none(),
            "the pre-join path ends the session after the refusal"
        );
    }

    #[tokio::test]
    async fn joined_moderator_revoke_disconnects_and_journals() {
        let (world, service, journal) = durable_service();
        let (moderator, moderator_token) = world
            .issue(
                "mod".to_owned(),
                WorldScopes::from_role("moderator").unwrap(),
            )
            .await
            .unwrap();
        let (victim, victim_token) = world
            .issue("victim".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let mut mod_peer = join_as(&service, &moderator_token).await;
        let mut victim_peer = join_as(&service, &victim_token).await;

        mod_peer
            .say(serde_json::json!({"type": "revoke", "participant_id": victim.id}))
            .await;
        let ack = next_of_type(&mut mod_peer, "revoked").await;
        assert_eq!(ack["participant_id"], victim.id);
        assert_eq!(ack["revoked"], true);

        // The victim's session is closed by the revocation.
        let closed = next_of_type(&mut victim_peer, "error").await;
        assert_eq!(closed["message"], "world capability revoked");

        let entries = journal.entries();
        assert!(
            entries.iter().any(|entry| matches!(
                entry,
                crate::world::JournalEntry::Revoked { participant_id, by: Some(by), .. }
                if *participant_id == victim.id && *by == moderator.id
            )),
            "revoke must be journal-attributed to the moderator: {entries:?}"
        );

        // Revoking an inactive target is a no-op reply, not an error,
        // and writes no second journal record.
        mod_peer
            .say(serde_json::json!({"type": "revoke", "participant_id": victim.id}))
            .await;
        let noop = next_of_type(&mut mod_peer, "revoked").await;
        assert_eq!(noop["revoked"], false);
        assert_eq!(
            journal
                .entries()
                .iter()
                .filter(|entry| matches!(entry, crate::world::JournalEntry::Revoked { .. }))
                .count(),
            1,
            "a no-op revoke must not journal"
        );
    }

    #[tokio::test]
    async fn joined_moderator_revoke_journal_failure_reports_error_but_still_revokes() {
        let mut core = WorldCore::new("lobby", WorldLimits::default()).unwrap();
        let (victim, victim_token) = core
            .issue_capability(
                "victim",
                WorldScopes::GUEST,
                crate::world::CapabilityBounds::default(),
            )
            .unwrap();
        let (_, moderator_token) = core
            .issue_capability(
                "moderator",
                WorldScopes::from_role("moderator").unwrap(),
                crate::world::CapabilityBounds::default(),
            )
            .unwrap();
        let (world, service, journal) = durable_service_with_failing_journal(core);
        let mut victim_peer = join_as(&service, &victim_token).await;
        let mut moderator_peer = join_as(&service, &moderator_token).await;

        moderator_peer
            .say(serde_json::json!({"type": "revoke", "participant_id": victim.id}))
            .await;
        let failed = next_error_before(&mut moderator_peer, "revoked").await;
        assert!(
            failed["message"]
                .as_str()
                .is_some_and(|message| message.contains("revoke failed")),
            "a failed audit append must not be reported as a successful revoke: {failed}"
        );
        assert_eq!(
            journal.attempts(),
            1,
            "the revoke journal append must be attempted"
        );
        assert!(
            world
                .authorize(victim_token, WorldScopes::JOIN)
                .await
                .is_err(),
            "the in-memory revocation must remain effective after persistence fails"
        );
        let victim_closed = next_of_type(&mut victim_peer, "error").await;
        assert_eq!(victim_closed["message"], "world capability revoked");
    }

    #[tokio::test]
    async fn joined_guest_revoke_is_actor_denied() {
        let (world, service, journal) = durable_service();
        let (moderator, moderator_token) = world
            .issue(
                "mod".to_owned(),
                WorldScopes::from_role("moderator").unwrap(),
            )
            .await
            .unwrap();
        let (_, guest_token) = world
            .issue("guest".to_owned(), WorldScopes::GUEST)
            .await
            .unwrap();
        let mut mod_peer = join_as(&service, &moderator_token).await;
        let mut guest_peer = join_as(&service, &guest_token).await;

        guest_peer
            .say(serde_json::json!({"type": "revoke", "participant_id": moderator.id}))
            .await;
        let denied = next_of_type(&mut guest_peer, "error").await;
        assert_eq!(denied["code"], "actor_denied", "{denied}");

        // The target is untouched: the moderator session still serves.
        mod_peer
            .say(serde_json::json!({
                "type": "metrics",
                "capability": moderator_token.expose(),
            }))
            .await;
        assert_eq!(
            next_of_type(&mut mod_peer, "metrics").await["type"],
            "metrics"
        );
        assert!(
            !journal
                .entries()
                .iter()
                .any(|entry| matches!(entry, crate::world::JournalEntry::Revoked { .. })),
            "a denied revoke must not journal"
        );
    }

    #[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    mod resume_tests {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU64, Ordering};

        use super::*;
        use crate::world::{Participant, WorldCore, WorldHandle, WorldLimits, WorldScopes};

        /// A 2x1 screen whose contents the test advances with `step`.
        struct StepScreen(Arc<AtomicU64>);

        impl crate::world::WorldProgram for StepScreen {
            fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
                let step = self.0.load(Ordering::Relaxed);
                Ok(Some(format!(
                    r#"{{"kind":"screen","version":1,"width":2,"height":1,"rows":["{step:02}"]}}"#
                )))
            }
        }

        fn screen_of(frame: &serde_json::Value) -> crate::world_presentation::ScreenSurface {
            let surface = serde_json::from_value::<crate::world_presentation::WorldSurface>(
                frame["surface"].clone(),
            )
            .expect("a full view carries a typed surface");
            match surface {
                crate::world_presentation::WorldSurface::Screen(screen) => screen,
                other => panic!("expected a screen surface, got {other:?}"),
            }
        }

        async fn next_view(peer: &mut Peer) -> serde_json::Value {
            loop {
                let frame = peer.next().await.expect("a frame");
                if frame["type"] == "view" {
                    return frame;
                }
            }
        }

        #[tokio::test]
        async fn retained_resume_token_is_a_catch_up_patch_with_full_view_parity() {
            let step = Arc::new(AtomicU64::new(0));
            let world = WorldHandle::spawn_with_program(
                WorldCore::new("lobby", WorldLimits::default()).unwrap(),
                Box::new(StepScreen(Arc::clone(&step))),
            );
            let svc = WorldService::new(world.clone(), None);
            let scopes = WorldScopes::from_names(["join", "input"]).unwrap();
            let (_, capability) = world.issue("player".to_owned(), scopes).await.unwrap();
            let (_, writer) = world
                .issue("writer".to_owned(), WorldScopes::GUEST)
                .await
                .unwrap();

            let mut first = Peer::connect(svc.clone(), SessionConfig::default());
            first
                .say(serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                    "screen_patches": true,
                }))
                .await;
            assert_eq!(first.next().await.unwrap()["type"], "snapshot");
            let opening = next_view(&mut first).await;
            let mut applied = screen_of(&opening);
            assert!(opening["patch"].is_null(), "the first frame is a full view");
            assert!(
                opening["resume_token"].is_string(),
                "a patch-aware session receives a resume token"
            );

            // A redraw under a known viewport refreshes the retained baseline.
            step.store(1, Ordering::Relaxed);
            first
                .say(serde_json::json!({"type": "resize", "width": 2, "height": 1}))
                .await;
            let resized = next_view(&mut first).await;
            assert!(resized["patch"].is_null(), "a resize resets to a full view");
            applied = screen_of(&resized);
            assert_eq!(applied.width, 2);
            let token = resized["resume_token"].as_str().unwrap().to_owned();
            let base_revision = resized["view_revision"].as_u64().unwrap();

            // A reconnect that presents the token resumes with a catch-up patch.
            step.store(2, Ordering::Relaxed);
            let mut resumed = Peer::connect(svc.clone(), SessionConfig::default());
            resumed
                .say(serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                    "screen_patches": true,
                    "resume_token": token,
                }))
                .await;
            assert_eq!(resumed.next().await.unwrap()["type"], "snapshot");
            let catch_up = next_view(&mut resumed).await;
            assert!(
                !catch_up["patch"].is_null(),
                "a retained token yields a patch, not a snapshot: {catch_up}"
            );
            assert_eq!(
                catch_up["base_view_revision"].as_u64().unwrap(),
                base_revision
            );
            applied = serde_json::from_value::<crate::world_presentation::ScreenPatch>(
                catch_up["patch"].clone(),
            )
            .unwrap()
            .apply(&applied)
            .expect("the catch-up patch applies to its base");

            // Parity: the resumed client holds exactly a full-frame client's screen.
            let mut fresh = Peer::connect(svc, SessionConfig::default());
            fresh
                .say(serde_json::json!({"type": "join", "capability": capability.expose()}))
                .await;
            assert_eq!(fresh.next().await.unwrap()["type"], "snapshot");
            let full = next_view(&mut fresh).await;
            assert!(full["patch"].is_null());
            assert_eq!(
                applied,
                screen_of(&full),
                "patched client matches a full-frame client"
            );
        }

        /// The authoritative world program's accepted input count, rendered
        /// as a one-cell screen for a compact resume oracle.
        struct AcceptedInputScreen(Arc<AtomicU64>);

        impl crate::world::WorldProgram for AcceptedInputScreen {
            fn update(&mut self, event: &crate::world::WorldEvent) -> anyhow::Result<()> {
                if matches!(
                    &event.kind,
                    crate::world::WorldEventKind::Input(input) if input == b"advance"
                ) {
                    self.0.fetch_add(1, Ordering::SeqCst);
                }
                Ok(())
            }

            fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
                let accepted = self.0.load(Ordering::SeqCst);
                Ok(Some(
                    serde_json::json!({
                        "kind": "screen",
                        "version": 1,
                        "width": 1,
                        "height": 1,
                        "rows": [accepted.to_string()],
                    })
                    .to_string(),
                ))
            }
        }

        #[tokio::test]
        async fn world_session_resume_rejoins_authoritative_world() {
            // Oracle: exactly one accepted `advance` input is in the world's
            // event stream, and the resumed screen must equal the current
            // authoritative program view after that event.
            let accepted = Arc::new(AtomicU64::new(0));
            let world = WorldHandle::spawn_with_program(
                WorldCore::new("lobby", WorldLimits::default()).unwrap(),
                Box::new(AcceptedInputScreen(Arc::clone(&accepted))),
            );
            let service = WorldService::new(world.clone(), None);
            let (_, player) = world.issue("player", WorldScopes::GUEST).await.unwrap();

            let mut dropped = Peer::connect(service.clone(), SessionConfig::default());
            dropped
                .say(serde_json::json!({
                    "type": "join",
                    "capability": player.expose(),
                    "screen_patches": true,
                }))
                .await;
            assert_eq!(dropped.next().await.unwrap()["type"], "snapshot");
            let baseline_view = next_view(&mut dropped).await;
            assert!(baseline_view["patch"].is_null());
            let baseline = screen_of(&baseline_view);
            assert_eq!(baseline.cells[0].symbol, "0");
            let resume_token = baseline_view["resume_token"].as_str().unwrap().to_owned();

            // The player submits an input that the world accepts. The event
            // acknowledgement arrives, but the session drops before the
            // client consumes a view for that new state.
            dropped
                .say(serde_json::json!({
                    "type": "input",
                    "data_hex": "616476616e6365",
                }))
                .await;
            let acknowledged = next_of_type(&mut dropped, "event").await;
            assert_eq!(acknowledged["event"]["kind"]["kind"], "input");
            assert_eq!(accepted.load(Ordering::SeqCst), 1);
            dropped.close().await;

            let page = world.events_after(player.clone(), 0).await.unwrap();
            assert_eq!(
                page.events
                    .iter()
                    .filter(|event| matches!(&event.kind, crate::world::WorldEventKind::Input(_)))
                    .count(),
                1,
                "the authority committed the accepted input exactly once"
            );

            let mut resumed = Peer::connect(service.clone(), SessionConfig::default());
            resumed
                .say(serde_json::json!({
                    "type": "join",
                    "capability": player.clone().expose(),
                    "screen_patches": true,
                    "resume_token": resume_token,
                }))
                .await;
            let rejoin = resumed.next().await.unwrap();
            assert_eq!(rejoin["type"], "snapshot");
            assert_eq!(rejoin["snapshot"]["world_id"], "lobby");
            let catch_up = next_view(&mut resumed).await;
            assert!(
                !catch_up["patch"].is_null(),
                "a dropped participant catches up from its retained view: {catch_up}"
            );
            let patch = serde_json::from_value::<crate::world_presentation::ScreenPatch>(
                catch_up["patch"].clone(),
            )
            .unwrap();
            let resumed_screen = patch
                .apply(&baseline)
                .expect("the resumed view patch uses the retained baseline");
            let authoritative = world
                .view(player)
                .await
                .unwrap()
                .expect("the authoritative world still has a view");
            let authoritative_surface = crate::world_presentation::parse_surface(&authoritative)
                .unwrap()
                .unwrap();
            let crate::world_presentation::WorldSurface::Screen(authoritative_screen) =
                authoritative_surface
            else {
                panic!("the authoritative view is a screen");
            };
            assert_eq!(resumed_screen, authoritative_screen);
            assert_eq!(resumed_screen.cells[0].symbol, "1");
            assert_eq!(
                accepted.load(Ordering::SeqCst),
                1,
                "rejoining does not replay already accepted activity"
            );
        }

        #[tokio::test]
        async fn unknown_resume_tokens_fall_back_to_a_full_view() {
            let world = WorldHandle::spawn_with_program(
                WorldCore::new("lobby", WorldLimits::default()).unwrap(),
                Box::new(StepScreen(Arc::new(AtomicU64::new(0)))),
            );
            let svc = WorldService::new(world.clone(), None);
            let (_, capability) = world.issue("player", WorldScopes::GUEST).await.unwrap();

            let tokens = ["", "deadbeef", "00000000000000000000000000000000"]
                .into_iter()
                .map(str::to_owned)
                .chain(std::iter::once(
                    "x".repeat(crate::world_session::MAX_RESUME_TOKEN_BYTES + 1),
                ));
            for token in tokens {
                let mut peer = Peer::connect(svc.clone(), SessionConfig::default());
                peer.say(serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                    "screen_patches": true,
                    "resume_token": token,
                }))
                .await;
                assert_eq!(peer.next().await.unwrap()["type"], "snapshot");
                let view = next_view(&mut peer).await;
                assert!(view["patch"].is_null(), "a miss sends a full view: {view}");
                assert!(view["surface"].is_object());
                assert!(
                    view["resume_token"].is_string(),
                    "a full view issues a fresh token"
                );
            }
        }

        /// A 3x1 program: its default view is 3x1, a 2x1 viewport fits it to 2x1.
        struct WideScreen(Arc<AtomicU64>);

        impl crate::world::WorldProgram for WideScreen {
            fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
                let first = if self.0.load(Ordering::Relaxed) == 0 {
                    "a"
                } else {
                    "x"
                };
                Ok(Some(
                    serde_json::json!({
                        "kind": "screen",
                        "version": 1,
                        "width": 3,
                        "height": 1,
                        "rows": [format!("{first}bc")],
                    })
                    .to_string(),
                ))
            }
        }

        #[tokio::test]
        async fn a_resume_token_restores_the_viewport_before_catching_up() {
            let step = Arc::new(AtomicU64::new(0));
            let world = WorldHandle::spawn_with_program(
                WorldCore::new("lobby", WorldLimits::default()).unwrap(),
                Box::new(WideScreen(Arc::clone(&step))),
            );
            let svc = WorldService::new(world.clone(), None);
            let (_, capability) = world.issue("player", WorldScopes::GUEST).await.unwrap();

            let mut first = Peer::connect(svc.clone(), SessionConfig::default());
            first
                .say(serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                    "screen_patches": true,
                }))
                .await;
            assert_eq!(first.next().await.unwrap()["type"], "snapshot");
            assert_eq!(screen_of(&next_view(&mut first).await).width, 3);

            // The token is issued for the 2x1 viewport this session resized to.
            first
                .say(serde_json::json!({"type": "resize", "width": 2, "height": 1}))
                .await;
            let resized = next_view(&mut first).await;
            let base = screen_of(&resized);
            assert_eq!(base.width, 2);
            let token = resized["resume_token"].as_str().unwrap().to_owned();
            let base_revision = resized["view_revision"].as_u64().unwrap();

            // The next session restores that viewport before rendering and
            // consuming the resume token; without the restore the retained
            // baseline is the wrong shape and the resume is a miss.
            step.store(1, Ordering::Relaxed);
            let mut resumed = Peer::connect(svc, SessionConfig::default());
            resumed
                .say(serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                    "screen_patches": true,
                    "resume_token": token,
                }))
                .await;
            assert_eq!(resumed.next().await.unwrap()["type"], "snapshot");
            let catch_up = next_view(&mut resumed).await;
            assert!(
                !catch_up["patch"].is_null(),
                "a retained viewport token yields a catch-up patch: {catch_up}"
            );
            assert_eq!(catch_up["base_view_revision"].as_u64(), Some(base_revision));
            let patch = serde_json::from_value::<crate::world_presentation::ScreenPatch>(
                catch_up["patch"].clone(),
            )
            .unwrap();
            let applied = patch
                .apply(&base)
                .expect("the catch-up patch uses its retained base");
            assert_eq!(applied.width, 2);
            assert_eq!(applied.cells[0].symbol, "x");
        }

        #[tokio::test]
        async fn a_resume_token_never_bypasses_join_authorization() {
            let mut peer = Peer::connect(service(None), SessionConfig::default());
            peer.say(serde_json::json!({
                "type": "join",
                "capability": "not-a-capability",
                "screen_patches": true,
                "resume_token": "deadbeef",
            }))
            .await;
            let frame = peer.next().await.unwrap();
            assert_eq!(frame["type"], "error");
            assert!(frame.get("view").is_none());
            assert!(peer.next().await.is_none());
        }

        /// One frame a byte-capable transport delivered, text and
        /// binary kept apart the way a real transport reports them.
        #[derive(Debug)]
        enum SentFrame {
            Text(String),
            Bytes(Vec<u8>),
        }

        /// In-memory byte-capable transport: like [`ChannelIo`], but
        /// it carries binary frames and says so.
        struct ByteChannelIo {
            inbound: mpsc::Receiver<Inbound>,
            outbound: mpsc::Sender<SentFrame>,
        }

        impl SessionIo for ByteChannelIo {
            async fn recv(&mut self) -> Inbound {
                self.inbound.recv().await.unwrap_or(Inbound::Closed)
            }

            async fn send(&mut self, frame: String) -> bool {
                self.outbound.send(SentFrame::Text(frame)).await.is_ok()
            }

            fn supports_bytes(&self) -> bool {
                true
            }

            async fn send_bytes(&mut self, frame: Vec<u8>) -> bool {
                self.outbound.send(SentFrame::Bytes(frame)).await.is_ok()
            }
        }

        struct BytePeer {
            to_server: mpsc::Sender<Inbound>,
            from_server: mpsc::Receiver<SentFrame>,
            task: tokio::task::JoinHandle<()>,
        }

        impl BytePeer {
            fn connect(service: WorldService) -> Self {
                let (to_server, inbound) = mpsc::channel(16);
                let (outbound, from_server) = mpsc::channel(64);
                let hub = WorldHub::single(service);
                let task = tokio::spawn(async move {
                    let mut io = ByteChannelIo { inbound, outbound };
                    run_session_with(&hub, &mut io, SessionConfig::default()).await;
                });
                Self {
                    to_server,
                    from_server,
                    task,
                }
            }

            async fn say(&self, frame: serde_json::Value) {
                self.to_server
                    .send(Inbound::Text(frame.to_string()))
                    .await
                    .unwrap();
            }

            async fn say_bytes(&self, frame: Vec<u8>) {
                self.to_server.send(Inbound::Bytes(frame)).await.unwrap();
            }

            async fn next(&mut self) -> Option<SentFrame> {
                tokio::time::timeout(Duration::from_mins(1), self.from_server.recv())
                    .await
                    .expect("timed out waiting for a server frame")
            }

            async fn next_text(&mut self) -> serde_json::Value {
                match self.next().await {
                    Some(SentFrame::Text(text)) => serde_json::from_str(&text).unwrap(),
                    other => panic!("expected a text frame, got {other:?}"),
                }
            }

            /// The next view-shaped frame, in whichever representation
            /// the session negotiated.
            async fn next_view_frame(&mut self) -> SentFrame {
                loop {
                    let frame = self.next().await.expect("a frame");
                    match &frame {
                        SentFrame::Text(text) => {
                            let value: serde_json::Value = serde_json::from_str(text).unwrap();
                            if value["type"] == "view" {
                                return frame;
                            }
                        }
                        SentFrame::Bytes(_) => return frame,
                    }
                }
            }

            async fn close(self) {
                let Self {
                    to_server,
                    from_server,
                    task,
                } = self;
                let _ = to_server.send(Inbound::Closed).await;
                drop(from_server);
                task.await.unwrap();
            }
        }

        /// Drives the two-session resume dance on a byte-capable
        /// transport and returns the retained token, the base
        /// revision, and the screen the first session ended on.
        async fn retained_token_on_byte_transport(
            svc: &WorldService,
            capability: &crate::world::JoinCapability,
            step: &AtomicU64,
        ) -> (String, u64, crate::world_presentation::ScreenSurface) {
            let mut first = BytePeer::connect(svc.clone());
            first
                .say(serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                    "screen_patches": true,
                    "screen_msgpack": true,
                }))
                .await;
            assert_eq!(first.next_text().await["type"], "snapshot");
            let opening: serde_json::Value = match first.next_view_frame().await {
                SentFrame::Text(text) => serde_json::from_str(&text).unwrap(),
                other => panic!("the first frame is a full text view, got {other:?}"),
            };
            assert!(opening["patch"].is_null(), "the first frame is a full view");
            first
                .say(serde_json::json!({"type": "resize", "width": 2, "height": 1}))
                .await;
            let resized: serde_json::Value = match first.next_view_frame().await {
                SentFrame::Text(text) => serde_json::from_str(&text).unwrap(),
                other => panic!("a resize resets to a full text view, got {other:?}"),
            };
            assert!(resized["patch"].is_null(), "a resize resets to a full view");
            let applied = screen_of(&resized);
            let token = resized["resume_token"].as_str().unwrap().to_owned();
            let base_revision = resized["view_revision"].as_u64().unwrap();
            step.store(2, Ordering::Relaxed);
            first.close().await;
            (token, base_revision, applied)
        }

        #[tokio::test]
        async fn msgpack_negotiated_resume_patch_arrives_as_a_binary_frame() {
            let step = Arc::new(AtomicU64::new(0));
            let world = WorldHandle::spawn_with_program(
                WorldCore::new("lobby", WorldLimits::default()).unwrap(),
                Box::new(StepScreen(Arc::clone(&step))),
            );
            let svc = WorldService::new(world.clone(), None);
            let (_, capability) = world
                .issue("player".to_owned(), WorldScopes::GUEST)
                .await
                .unwrap();
            let (token, base_revision, mut applied) =
                retained_token_on_byte_transport(&svc, &capability, &step).await;

            let mut resumed = BytePeer::connect(svc.clone());
            resumed
                .say(serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                    "screen_patches": true,
                    "screen_msgpack": true,
                    "resume_token": token,
                }))
                .await;
            assert_eq!(resumed.next_text().await["type"], "snapshot");
            let bytes = match resumed.next_view_frame().await {
                SentFrame::Bytes(bytes) => bytes,
                other => panic!("a negotiated catch-up patch is binary, got {other:?}"),
            };
            let frame = id_core::screen_codec::decode_view_patch(&bytes)
                .expect("the binary frame is a versioned view patch");
            assert_eq!(frame.base_view_revision, Some(base_revision));
            assert!(
                frame.resume_token.is_some(),
                "the binary frame names its target revision with a token"
            );
            applied = frame
                .patch
                .apply(&applied)
                .expect("the binary patch applies to its base");

            // Parity: the binary-patched client holds exactly a
            // full-frame client's screen.
            let mut fresh = Peer::connect(svc, SessionConfig::default());
            fresh
                .say(serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                }))
                .await;
            assert_eq!(fresh.next().await.unwrap()["type"], "snapshot");
            let full = next_view(&mut fresh).await;
            assert_eq!(applied, screen_of(&full));
        }

        /// A 120x50 screen of varied rows; step 2 rewrites the last
        /// three rows, a sparse redraw big enough for DEFLATE to win.
        struct BigScreen(Arc<AtomicU64>);

        impl crate::world::WorldProgram for BigScreen {
            fn view(&mut self, _viewer: &Participant) -> anyhow::Result<Option<String>> {
                const ALPHABET: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
                let step = self.0.load(Ordering::Relaxed);
                let mut rows = Vec::new();
                for row in 0..50 {
                    let mut line = String::with_capacity(120);
                    for col in 0..120 {
                        let byte = if step >= 2 && row >= 47 {
                            b'#'
                        } else {
                            ALPHABET[(row * 7 + col * 13) % ALPHABET.len()]
                        };
                        line.push(byte as char);
                    }
                    rows.push(line);
                }
                Ok(Some(format!(
                    "{{\"kind\":\"screen\",\"version\":1,\"width\":120,\"height\":50,\"rows\":{}}}",
                    serde_json::to_string(&rows).unwrap()
                )))
            }
        }

        #[tokio::test]
        async fn compressed_resume_patch_arrives_as_a_version_two_binary_frame() {
            let step = Arc::new(AtomicU64::new(0));
            let world = WorldHandle::spawn_with_program(
                WorldCore::new("lobby", WorldLimits::default()).unwrap(),
                Box::new(BigScreen(Arc::clone(&step))),
            );
            let svc = WorldService::new(world.clone(), None);
            let (_, capability) = world
                .issue("player".to_owned(), WorldScopes::GUEST)
                .await
                .unwrap();

            // Establish a retained baseline on a byte transport that
            // offered compression, at the full 120x50 viewport.
            let mut first = BytePeer::connect(svc.clone());
            first
                .say(serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                    "screen_patches": true,
                    "screen_msgpack": true,
                    "screen_compress": true,
                }))
                .await;
            assert_eq!(first.next_text().await["type"], "snapshot");
            let opening: serde_json::Value = match first.next_view_frame().await {
                SentFrame::Text(text) => serde_json::from_str(&text).unwrap(),
                other => panic!("the first frame is a full text view, got {other:?}"),
            };
            assert!(opening["patch"].is_null(), "the first frame is a full view");
            first
                .say(serde_json::json!({"type": "resize", "width": 120, "height": 50}))
                .await;
            let resized: serde_json::Value = match first.next_view_frame().await {
                SentFrame::Text(text) => serde_json::from_str(&text).unwrap(),
                other => panic!("a resize resets to a full text view, got {other:?}"),
            };
            assert!(resized["patch"].is_null(), "a resize resets to a full view");
            let mut applied = screen_of(&resized);
            let token = resized["resume_token"].as_str().unwrap().to_owned();
            let base_revision = resized["view_revision"].as_u64().unwrap();

            step.store(2, Ordering::Relaxed);
            first.close().await;
            let mut resumed = BytePeer::connect(svc.clone());
            resumed
                .say(serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                    "screen_patches": true,
                    "screen_msgpack": true,
                    "screen_compress": true,
                    "resume_token": token,
                }))
                .await;
            assert_eq!(resumed.next_text().await["type"], "snapshot");
            let bytes = match resumed.next_view_frame().await {
                SentFrame::Bytes(bytes) => bytes,
                other => panic!("a negotiated catch-up patch is binary, got {other:?}"),
            };
            let frame = id_core::screen_codec::decode_view_patch(&bytes)
                .expect("the binary frame is a versioned view patch");
            assert_eq!(frame.base_view_revision, Some(base_revision));
            // The session sent the compressed form, not the plain
            // version-1 encoding of the same frame.
            assert_eq!(
                bytes.len(),
                id_core::screen_codec::encode_view_patch_compressed(&frame)
                    .unwrap()
                    .len(),
                "the session sends exactly the compressed encoding"
            );
            assert!(
                bytes.len()
                    < id_core::screen_codec::encode_view_patch(&frame)
                        .unwrap()
                        .len(),
                "the compressed frame is smaller than its version-1 form"
            );
            applied = frame
                .patch
                .apply(&applied)
                .expect("the binary patch applies to its base");

            // Parity: the compressed-patched client holds exactly a
            // full-frame client's screen.
            let mut fresh = Peer::connect(svc, SessionConfig::default());
            fresh
                .say(serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                }))
                .await;
            assert_eq!(fresh.next().await.unwrap()["type"], "snapshot");
            let full = next_view(&mut fresh).await;
            assert_eq!(applied, screen_of(&full));
        }

        #[tokio::test]
        async fn msgpack_offer_on_a_text_only_transport_keeps_json_patches() {
            let step = Arc::new(AtomicU64::new(0));
            let world = WorldHandle::spawn_with_program(
                WorldCore::new("lobby", WorldLimits::default()).unwrap(),
                Box::new(StepScreen(Arc::clone(&step))),
            );
            let svc = WorldService::new(world.clone(), None);
            let (_, capability) = world
                .issue("player".to_owned(), WorldScopes::GUEST)
                .await
                .unwrap();

            // The plain ChannelIo cannot carry bytes, so the offer
            // cannot be taken up: the session negotiates down to the
            // JSON patch path instead of failing or guessing.
            let mut first = Peer::connect(svc.clone(), SessionConfig::default());
            first
                .say(serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                    "screen_patches": true,
                    "screen_msgpack": true,
                }))
                .await;
            assert_eq!(first.next().await.unwrap()["type"], "snapshot");
            assert!(next_view(&mut first).await["patch"].is_null());
            first
                .say(serde_json::json!({"type": "resize", "width": 2, "height": 1}))
                .await;
            let resized = next_view(&mut first).await;
            let token = resized["resume_token"].as_str().unwrap().to_owned();
            let base_revision = resized["view_revision"].as_u64().unwrap();

            step.store(2, Ordering::Relaxed);
            let mut resumed = Peer::connect(svc, SessionConfig::default());
            resumed
                .say(serde_json::json!({
                    "type": "join",
                    "capability": capability.expose(),
                    "screen_patches": true,
                    "screen_msgpack": true,
                    "resume_token": token,
                }))
                .await;
            assert_eq!(resumed.next().await.unwrap()["type"], "snapshot");
            let catch_up = next_view(&mut resumed).await;
            assert!(
                !catch_up["patch"].is_null(),
                "the catch-up is a JSON patch frame: {catch_up}"
            );
            assert_eq!(
                catch_up["base_view_revision"].as_u64().unwrap(),
                base_revision
            );
        }

        #[tokio::test]
        async fn a_binary_first_frame_fails_safely() {
            let world = WorldHandle::spawn_with_program(
                WorldCore::new("lobby", WorldLimits::default()).unwrap(),
                Box::new(StepScreen(Arc::new(AtomicU64::new(0)))),
            );
            let svc = WorldService::new(world, None);
            let mut peer = BytePeer::connect(svc);
            peer.say_bytes(vec![0xc1, 0x00, 0xff]).await;
            let frame = peer.next_text().await;
            assert_eq!(frame["type"], "error");
            assert_eq!(frame["message"], "frames must be UTF-8 text");
            assert!(peer.next().await.is_none(), "the session ends");
        }

        #[tokio::test]
        async fn a_binary_frame_after_join_fails_safely() {
            let world = WorldHandle::spawn_with_program(
                WorldCore::new("lobby", WorldLimits::default()).unwrap(),
                Box::new(StepScreen(Arc::new(AtomicU64::new(0)))),
            );
            let svc = WorldService::new(world.clone(), None);
            let (_, capability) = world
                .issue("player".to_owned(), WorldScopes::GUEST)
                .await
                .unwrap();
            let mut peer = BytePeer::connect(svc);
            peer.say(serde_json::json!({
                "type": "join",
                "capability": capability.expose(),
                "screen_patches": true,
                "screen_msgpack": true,
            }))
            .await;
            assert_eq!(peer.next_text().await["type"], "snapshot");
            assert!(matches!(peer.next_view_frame().await, SentFrame::Text(_)));

            // A binary client frame is malformed input: an error, and
            // the session carries on — it is not silently decoded.
            peer.say_bytes(vec![0x82, 0xa7, b'v']).await;
            let frame = peer.next_text().await;
            assert_eq!(frame["type"], "error");
            assert_eq!(frame["message"], "frames must be UTF-8 text");
            peer.say(serde_json::json!({"type": "resize", "width": 2, "height": 1}))
                .await;
            assert!(matches!(peer.next_view_frame().await, SentFrame::Text(_)));
        }
    }
}
