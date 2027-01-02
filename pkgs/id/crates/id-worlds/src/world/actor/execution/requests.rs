//! Program request execution and related subscription delivery.

use super::*;

impl WorldActor {
    /// Recompute the program's `wants` and serve the delta: new subscriptions
    /// (armed or refused), new requests (executed, result delivered). Passes
    /// repeat while the program reacts to delivered results, so a chain of
    /// asks settles inside one change. A read-only replica never runs this:
    /// program requests are side effects (chat.say, schedule.at) that must
    /// not originate from a replica. Requests the program already listed
    /// at a restored open are refused, not executed (see
    /// [`stale_wants_at_open`](Self::stale_wants_at_open)).
    pub(crate) async fn after_change(&mut self) {
        if self.read_only || !self.holds_live_do_lease() {
            return;
        }
        // Capability results a fuel-rate refusal queued (see
        // `deliver_result`) go first, so the program reacts to them
        // in this same pass.
        self.retry_pending_results().await;
        for _ in 0..64 {
            if !self.program_healthy || self.storage_failed {
                break;
            }
            let Some(text) = (match self.program.wants() {
                Ok(wants) => wants,
                Err(error) => {
                    self.program_healthy = false;
                    tracing::error!("world program wants failed: {error:#}");
                    break;
                }
            }) else {
                break;
            };
            let wants = match crate::world_caps::parse_wants(&text) {
                Ok(wants) => wants,
                Err(error) => {
                    self.program_healthy = false;
                    tracing::error!("world program wants invalid: {error:#}");
                    break;
                }
            };
            self.apply_subscriptions(&wants).await;
            let mut fresh = Vec::new();
            for request in &wants.requests {
                if self.handled_requests.insert(request.id.clone()) {
                    fresh.push(request.clone());
                }
            }
            if fresh.is_empty() {
                break;
            }
            // A program inventing endless request ids cannot grow this set
            // without bound; old ids may then re-execute, which is the
            // documented at-least-once behavior.
            if self.handled_requests.len() > 4096 {
                let current: BTreeSet<String> = wants
                    .requests
                    .iter()
                    .map(|request| request.id.clone())
                    .collect();
                self.handled_requests.retain(|id| current.contains(id));
            }
            for request in fresh {
                // Pre-restart intent is never re-executed with world
                // authority: the side effect may already have happened, and
                // there is no acting participant to attribute a repeat to.
                // Refusing (rather than executing) keeps non-idempotent
                // providers (chat.say today; kv / http.fetch / notify as
                // they land) to at-most-once per id across a reopen; the
                // program re-issues the id afterwards if it still wants the
                // effect, and that new intent executes normally.
                if self.stale_wants_at_open.remove(&request.id) {
                    // F13.7 step 6: a restarted refusal of a
                    // client-provider request is a host provider
                    // decision like any other, so the broker records
                    // it in the F12.6 audit log (denied / restarted)
                    // — the audit trail has no gap at reopen. Host
                    // capabilities keep their existing accounting.
                    if let Some(manifest) = crate::world_caps::PROVIDER_REGISTRY
                        .get(&request.cap)
                        .filter(|manifest| manifest.side == crate::world_caps::ProviderSide::Client)
                    {
                        let actor = self
                            .acting
                            .map_or_else(|| "program".to_owned(), |id| format!("participant:{id}"));
                        self.provider_broker.note_restarted_refusal(
                            manifest,
                            &actor,
                            &request.args,
                        );
                    }
                    let refusal = crate::world_caps::result_event(
                        &request.id,
                        Err(CapError::actor_denied_with("restarted")),
                    );
                    self.deliver_result(refusal).await;
                    continue;
                }
                if crate::world_caps::PROVIDER_REGISTRY
                    .get(&request.cap)
                    .is_some_and(|manifest| {
                        manifest.side == crate::world_caps::ProviderSide::Client
                    })
                {
                    // F13.7 step 3: a client provider is brokered to
                    // the originating session, never executed on the
                    // host. A refusal is delivered now; an allowed
                    // request stays pending and its completion is
                    // delivered by drain_provider_completions.
                    match self.begin_client_provider(&request) {
                        Ok(()) => {}
                        Err(error) => {
                            let refusal = crate::world_caps::result_event(&request.id, Err(error));
                            self.deliver_result(refusal).await;
                        }
                    }
                    continue;
                }
                if request.cap == "http.request" {
                    let outcome = self.execute_http_request(&request).await;
                    self.deliver_result(crate::world_caps::result_event(&request.id, outcome))
                        .await;
                    continue;
                }
                if request.cap == "ws.connect" || request.cap == "net.connect" {
                    let outcome = self.execute_socket_connect(&request).await;
                    self.deliver_result(crate::world_caps::result_event(&request.id, outcome))
                        .await;
                    continue;
                }
                let outcome = self.execute(&request);
                self.deliver_result(crate::world_caps::result_event(&request.id, outcome))
                    .await;
            }
        }
        self.compact_if_due().await;
    }

    /// Subscribe new subscriptions, drop removed ones, refuse ungranted ones
    /// (once per spec), and keep ticks armed only while someone is present.
    /// Route one client-side provider request (F13.7 step 3) to the
    /// broker. `Ok(())` means the request is pending: its result is
    /// delivered when the bound session replies, by
    /// [`drain_provider_completions`](Self::drain_provider_completions).
    /// An `Err` is a policy refusal the caller delivers immediately.
    pub(super) fn begin_client_provider(&mut self, request: &Request) -> Result<(), CapError> {
        let Some(manifest) = crate::world_caps::PROVIDER_REGISTRY.get(&request.cap) else {
            return Err(CapError::unknown());
        };
        let actor_permits = match self.acting {
            None => true,
            Some(participant) => self
                .core
                .effective_scopes(participant)
                .is_some_and(|scopes| scopes.allows_effect(&request.cap)),
        };
        let actor = self
            .acting
            .map_or_else(|| "program".to_owned(), |id| format!("participant:{id}"));
        self.provider_broker.begin(BeginRequest {
            manifest,
            ceiling_allows: self.core.ledger.allowed().contains(&request.cap),
            actor_permits,
            granted: self.core.ledger.is_granted(&request.cap),
            actor,
            participant: self.acting,
            session: self.acting_session,
            guest_request_id: request.id.clone(),
            args: &request.args,
        })?;
        Ok(())
    }

    /// Deliver every broker completion (F13.7 step 3) to the guest as
    /// the ordinary capability result event, then let the program
    /// react. Expired requests are completed first, so a reply that
    /// raced its deadline cannot win after it.
    pub(in crate::world::actor) async fn drain_provider_completions(&mut self) {
        if self.read_only {
            return;
        }
        for _ in 0..8 {
            self.provider_broker.collect_expired();
            let completions = self.provider_broker.drain_completions();
            if completions.is_empty() {
                break;
            }
            for completion in completions {
                let event = crate::world_caps::result_event(
                    &completion.guest_request_id,
                    completion.outcome,
                );
                self.deliver_result(event).await;
            }
            self.after_change().await;
        }
    }

    pub(super) async fn apply_subscriptions(&mut self, wants: &crate::world_caps::Wants) {
        for sub in &wants.subscribe {
            if !self.active_subs.insert(sub.clone()) {
                continue;
            }
            // The tick floor is a hard limit, not a grant question: a
            // sub-floor tick is refused like a denied subscription (once
            // per spec) and never armed, however it was granted.
            if let Subscription::Tick(ms) = sub
                && *ms < self.core.limits.min_tick_ms
            {
                let spec = sub.spec();
                if self.denied_subs.insert(spec.clone()) {
                    let error = crate::world_caps::CapError::bad_args_with(format!(
                        "time.tick interval {ms}ms is below the world minimum {}ms",
                        self.core.limits.min_tick_ms
                    ));
                    self.deliver(crate::world_caps::subscription_refused_event(&spec, &error))
                        .await;
                }
                continue;
            }
            // A loc.watch spec that fails the core parse (a foreign
            // shape, a non-numeric interval, or an interval below the
            // floor) is refused like a sub-floor tick: once per spec,
            // and never armed (#2341 slice 2).
            if let Subscription::Unknown(spec) = sub
                && spec.starts_with("loc.watch")
                && let Err(error) = crate::world_caps::parse_loc_watch_interval_ms(spec)
            {
                if self.denied_subs.insert(spec.clone()) {
                    self.deliver(crate::world_caps::subscription_refused_event(spec, &error))
                        .await;
                }
                continue;
            }
            // Only registered `ProviderKind::Subscription` capabilities may
            // enter the subscription ledger path: refuse unknown specs and
            // non-subscription caps (e.g. `terminal.direct` or request-only
            // providers) before calling `ledger.decide` so `wants.subscribe`
            // can never evaluate or mint a grant for them.
            if let Subscription::Unknown(spec) = sub {
                let manifest = crate::world_caps::PROVIDER_REGISTRY.get(spec);
                let is_subscription_provider = manifest.is_some_and(|entry| {
                    entry.kind == crate::world_caps::ProviderKind::Subscription
                });
                if !is_subscription_provider {
                    if self.denied_subs.insert(spec.clone()) {
                        let error = if manifest.is_some() {
                            CapError::bad_args_with("not_a_subscription")
                        } else {
                            CapError::unknown()
                        };
                        self.deliver(crate::world_caps::subscription_refused_event(spec, &error))
                            .await;
                    }
                    continue;
                }
            }
            let decision = self.core.ledger.decide(sub.cap());
            self.audit_provider_decision(sub.cap(), &decision, "program".to_owned());
            match decision {
                Decision::Allow => self.arm(sub),
                Decision::AllowAndGrant => {
                    let granted: Vec<String> = self.core.ledger.granted().iter().cloned().collect();
                    if self.persist(JournalEntry::CapsGranted { granted }).is_ok() {
                        self.arm(sub);
                    }
                }
                Decision::Deny(error) => {
                    let spec = sub.spec();
                    if self.denied_subs.insert(spec.clone()) {
                        self.deliver(crate::world_caps::subscription_refused_event(&spec, &error))
                            .await;
                    }
                }
            }
        }
        let current = wants.subscribe.clone();
        self.active_subs.retain(|sub| current.contains(sub));
        // Timers for subscriptions that just left the wants are
        // disarmed now, not at their distant deadlines (PR #8643
        // Codex round-2 P2): otherwise every wants update can leave
        // up to MAX_LOC_WATCHES stale timers behind, growing the map
        // — and every next_deadline scan — without bound. This is
        // the same prune reconcile_subscriptions applies on an
        // authority change.
        let active = &self.active_subs;
        self.ticks
            .retain(|ms, _| active.contains(&Subscription::Tick(*ms)));
        self.loc_watches
            .retain(|ms, _| active.contains(&Subscription::LocWatch(*ms)));
        self.denied_subs
            .retain(|spec| current.iter().any(|sub| &sub.spec() == spec));
        if self.presence.values().all(|count| *count == 0) {
            self.ticks.clear();
            self.loc_watches.clear();
        }
    }

    /// Arm a granted subscription's timer, if any and if anyone is present.
    /// A tick below the world's `min_tick_ms` floor is never armed.
    pub(super) fn arm(&mut self, sub: &Subscription) {
        // A loc.watch arms only while consent stands (#2341 slice 2):
        // an unconsented watch is known but never delivers, and if
        // consent later stands, the presence path arms it.
        if let Subscription::LocWatch(ms) = sub
            && self.location_consent == crate::world_caps::LocationConsent::Granted
            && !self.presence.is_empty()
            && !self.loc_watches.contains_key(ms)
        {
            self.loc_watches.insert(
                *ms,
                self.core.clock().now_instant() + std::time::Duration::from_millis(*ms),
            );
        }
        if let Subscription::Tick(ms) = sub
            && *ms >= self.core.limits.min_tick_ms
            && !self.presence.is_empty()
            && !self.ticks.contains_key(ms)
        {
            self.ticks.insert(
                *ms,
                self.core.clock().now_instant() + std::time::Duration::from_millis(*ms),
            );
        }
    }

    /// Deliver one tick event per due interval and re-arm.
    pub(crate) async fn fire_ticks(&mut self) {
        if self.read_only || !self.holds_live_do_lease() {
            return;
        }
        let now = self.core.clock().now_instant();
        let due: Vec<u64> = self
            .ticks
            .iter()
            .filter(|(_, next)| **next <= now)
            .map(|(ms, _)| *ms)
            .collect();
        for ms in due {
            self.ticks
                .insert(ms, now + std::time::Duration::from_millis(ms));
            let event = serde_json::json!({
                "cap": "time.tick",
                "interval": ms,
                // The tick's "now" reads the injected clock too, so a manual
                // clock drives the payload as well as the deadline.
                "now": self.core.clock().now_ms(),
            });
            if self.deliver(event.to_string()).await.delivered() {
                #[cfg(feature = "sandbox-exec")]
                self.fire_function_tick().await;
            }
        }
    }

    /// Deliver one reading per due `loc.watch` interval and re-arm
    /// (#2341 slice 2), mirroring [`fire_ticks`](Self::fire_ticks).
    /// A watch whose consent has been withdrawn since it armed is
    /// closed with exactly the revocation event and removed from the
    /// active subscriptions. With consent standing but no host fix,
    /// nothing is delivered — a reading is never fabricated.
    pub(crate) async fn fire_loc_watches(&mut self) {
        if self.read_only || !self.holds_live_do_lease() {
            return;
        }
        let now = self.core.clock().now_instant();
        let due: Vec<u64> = self
            .loc_watches
            .iter()
            .filter(|(_, next)| **next <= now)
            .map(|(ms, _)| *ms)
            .collect();
        for ms in due {
            // A watch that is no longer an active, granted
            // subscription is stale (its authority was removed after
            // it armed): disarm it without delivering a reading.
            if !self.active_subs.contains(&Subscription::LocWatch(ms))
                || !self.core.ledger.is_granted("loc.watch")
            {
                self.loc_watches.remove(&ms);
                self.active_subs.remove(&Subscription::LocWatch(ms));
                continue;
            }
            if self.location_consent != crate::world_caps::LocationConsent::Granted {
                self.loc_watches.remove(&ms);
                self.active_subs.remove(&Subscription::LocWatch(ms));
                self.deliver(crate::world_caps::loc_watch_revocation_event())
                    .await;
                continue;
            }
            self.loc_watches
                .insert(ms, now + std::time::Duration::from_millis(ms));
            if let Some(reading) = self.current_location_reading() {
                self.deliver(crate::world_caps::loc_watch_reading_event(&reading))
                    .await;
            }
        }
    }

    /// Fire the schedules that are due, earliest first, at most
    /// [`crate::world_caps::MAX_SCHEDULE_FIRES_PER_WAKEUP`] per wakeup. Each
    /// fire is delivered as a tick is, and its schedule is consumed only after
    /// that delivery is journaled. A refused fire, or one that could not be
    /// journaled, leaves its schedule pending, so the next run delivers it.
    /// A fuel-rate refusal backs the next attempt off until the window
    /// rolls (see `fuel_retry_not_before`): without the backoff the run
    /// loop would retry the same refused fire on every pass until
    /// rollover. A read-only replica never fires: schedules are writer
    /// authority.
    pub(crate) async fn fire_schedules(&mut self) {
        if self.read_only || !self.holds_live_do_lease() {
            return;
        }
        if self
            .fuel_retry_not_before
            .is_some_and(|deadline| self.core.clock().now_instant() < deadline)
        {
            return;
        }
        let now = self.core.clock().now_ms();
        let mut due: Vec<(u64, String)> = self
            .core
            .schedules
            .iter()
            .filter(|(_, schedule)| schedule.at_ms <= now)
            .map(|(id, schedule)| (schedule.at_ms, id.clone()))
            .collect();
        due.sort_unstable();
        due.truncate(crate::world_caps::MAX_SCHEDULE_FIRES_PER_WAKEUP);
        for (_, id) in due {
            let late = self.overdue_at_open.contains(&id);
            let Some(schedule) = self.core.schedules.get(&id).cloned() else {
                continue;
            };
            let delivered = match &schedule.target {
                None => match self.deliver(schedule_fired_event(&id, late)).await {
                    DeliveryOutcome::Delivered => true,
                    DeliveryOutcome::FuelRefused => {
                        self.note_fuel_refusal();
                        false
                    }
                    DeliveryOutcome::Failed => false,
                },
                Some(target) => {
                    // Cross-world (#1355 part 2): consent is re-checked at
                    // fire time — a grant revoked or an isolation change
                    // since the set leaves the occurrence pending, exactly
                    // like an unavailable target.
                    let consented = self.core.isolation == Isolation::Unisolated
                        && self
                            .core
                            .schedule_grants
                            .get(target)
                            .is_some_and(|grant| grant.send);
                    if !consented {
                        break;
                    }
                    let Some(sink) = self.schedule_delivery.clone() else {
                        break;
                    };
                    sink.deliver_schedule(
                        &self.core.world_id.clone(),
                        target,
                        &id,
                        schedule.at_ms,
                        late,
                    )
                    .await
                }
            };
            if !delivered {
                break;
            }
            if self
                .persist(JournalEntry::ScheduleFired { id: id.clone() })
                .is_err()
            {
                break;
            }
            // One journaled transition, shared with replay: a recurring
            // schedule re-arms in place (fixed-rate, one slot), a one-shot
            // is consumed.
            self.core.apply_schedule_fired(&id);
            self.overdue_at_open.remove(&id);
        }
    }

    /// Execute one capability request. Anything the world has not granted is
    /// an error the program sees.
    pub(in crate::world::actor) fn execute(
        &mut self,
        request: &Request,
    ) -> Result<serde_json::Value, CapError> {
        if request.cap == "form.result" {
            return Err(CapError::bad_args_with("event_only"));
        }
        if crate::world_caps::PROVIDER_REGISTRY
            .get(&request.cap)
            .is_some_and(|manifest| manifest.side == crate::world_caps::ProviderSide::Client)
        {
            // Client providers are brokered asynchronously (F13.7
            // step 3); after_change routes them to the broker before
            // execute is ever called. Reaching here means a caller
            // bypassed that route — fail closed, never execute a
            // client resource on the host.
            return Err(CapError::failed_with("client_provider_async"));
        }
        self.authorize_provider(request)?;
        match request.cap.as_str() {
            "time.now" => Ok(serde_json::json!({"now": unix_ms()})),
            "random.u64" => Ok(serde_json::json!({"value": rand::rng().random::<u64>()})),
            "players.list" => Ok(serde_json::json!({"players": self.players_list()})),
            "world.info" => Ok(serde_json::json!({
                "world": self.core.world_id,
                "sequence": self.core.sequence,
            })),
            "device.info" => self.execute_device_info(&request.args),
            "form.present" => self.execute_form_present(&request.args),
            "form.result" => Err(CapError::bad_args_with("event_only")),
            "form.cancel" => self.execute_form_cancel(&request.args),
            "loc.position" => self.execute_loc_position(&request.args),
            "chat.say" => self.execute_chat(&request.args),
            "chat.history" => {
                // A supplied `count` must be an unsigned integer; only an
                // omitted count falls back to the default. Treating a malformed
                // count as omitted silently turns a client error into a
                // successful read (#7892).
                let count = match request.args.get("count") {
                    None => 16,
                    Some(value) => value
                        .as_u64()
                        .ok_or_else(CapError::bad_args)?
                        .min(crate::world_caps::MAX_CHAT_HISTORY_LINES as u64)
                        as usize,
                };
                Ok(serde_json::json!({
                    "lines": chat_history(
                        &self.core.events,
                        count.min(crate::world_caps::MAX_CHAT_HISTORY_LINES),
                    ),
                }))
            }
            "records.read" => self.execute_records_read(&request.args),
            "kv.get" => self.execute_kv_get(&request.args),
            "kv.set" => self.execute_kv_set(&request.args),
            "kv.delete" => self.execute_kv_delete(&request.args),
            "blob.put" => self.execute_blob_put(&request.args),
            "blob.get" => self.execute_blob_get(&request.args),
            "blob.delete" => self.execute_blob_delete(&request.args),
            "http.fetch" => self.execute_http_fetch(&request.args),
            "http.request" => Err(CapError::failed_with("http_request_async")),
            "ws.connect" => Err(CapError::failed_with("ws_connect_async")),
            "ws.send" => self.ws_clients.send(&request.args),
            "ws.close" => self.ws_clients.close(&request.args),
            "net.connect" => Err(CapError::failed_with("net_connect_async")),
            "net.send" => self.ws_clients.send_net(&request.args),
            "net.close" => self.ws_clients.close_net(&request.args),
            "notify" => self.execute_notify(&request.args),
            "schedule.at" => self.execute_schedule_at(&request.args),
            "schedule.cancel" => self.execute_schedule_cancel(&request.args),
            "graph.query" | "hints.suggest" | "activity.recent" | "search.atlas" => {
                let Some(services) = self.graph_services.as_deref() else {
                    return Err(CapError::unknown());
                };
                let borrowed = crate::world_native::graph_services::GraphHostServices {
                    index: &services.index,
                    policy: &*services.policy,
                    namespace: &services.namespace,
                    cached: &services.cached,
                    activity: &services.activity,
                    atlas: services
                        .atlas
                        .as_deref()
                        .map(|backend| backend as &dyn crate::world_native::graph_services::AtlasSearchBackend),
                };
                crate::world_native::graph_services::dispatch_host_graph_request(
                    &request.cap,
                    &request.args,
                    self.core.ledger.granted(),
                    &borrowed,
                )
            }
            "terminal.sandboxed" => self.execute_terminal_sandboxed(&request.args),
            "terminal.direct" => self.execute_terminal_direct(&request.args),
            _ => Err(CapError::unknown()),
        }
    }

    fn validate_terminal_args(args: &serde_json::Value) -> Result<(), CapError> {
        if !(args.is_null() || args.is_object()) {
            return Err(CapError::bad_args_with("args_must_be_object"));
        }
        Ok(())
    }

    /// Execute `terminal.sandboxed` (`WANTS_PROTOCOL.md` §6.3): validates
    /// empty/JSON object arguments and returns the sandboxed terminal capability
    /// descriptor scoped strictly to world commands and view.
    fn execute_terminal_sandboxed(
        &self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        Self::validate_terminal_args(args)?;
        Ok(serde_json::json!({
            "mode": "sandboxed",
            "world": self.core.world_id,
            "scopes": ["commands", "view"],
            "escalation_required": false,
        }))
    }

    /// Execute `terminal.direct` (`WANTS_PROTOCOL.md` §6.3): requires BOTH
    /// ceiling authorization AND an explicit non-wildcard grant in
    /// `self.core.ledger.granted()`, failing closed with
    /// [`CapError::consent_required`] if only wildcard `"*"` is granted.
    fn execute_terminal_direct(
        &self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        if !self.core.ledger.granted().contains("terminal.direct") {
            return Err(CapError::consent_required());
        }
        Self::validate_terminal_args(args)?;
        Ok(serde_json::json!({
            "mode": "direct",
            "world": self.core.world_id,
            "scopes": [
                "commands",
                "view",
                "chat",
                "forums",
                "notifications",
                "settings",
                "graph"
            ],
            "granted": true,
        }))
    }

    fn authorize_provider(&mut self, request: &Request) -> Result<(), CapError> {
        let actor_permits = match self.acting {
            None => true,
            Some(participant) => self
                .core
                .effective_scopes(participant)
                .is_some_and(|scopes| scopes.allows_effect(&request.cap)),
        };
        // `CapLedger::decide_for` enforces `requires_explicit_grant` (sensor
        // caps and `terminal.direct`), so wildcard `"*"` and `grant_on_use`
        // fail closed with `CapError::consent_required()` and record
        // `usage[cap].denied` consistently across all paths (WANTS_PROTOCOL §6.3).
        let decision = self.core.ledger.decide_for(&request.cap, actor_permits);
        let actor = self
            .acting
            .map_or_else(|| "program".to_owned(), |id| format!("participant:{id}"));
        self.audit_provider_decision(&request.cap, &decision, actor);
        match decision {
            Decision::Allow => {}
            Decision::AllowAndGrant => {
                let granted: Vec<String> = self.core.ledger.granted().iter().cloned().collect();
                self.persist(JournalEntry::CapsGranted { granted })
                    .map_err(|_| CapError::failed_with("capability_grant_persist_failed"))?;
            }
            Decision::Deny(error) => return Err(error),
        }
        Ok(())
    }

    async fn execute_http_request(
        &mut self,
        request: &Request,
    ) -> Result<serde_json::Value, CapError> {
        self.authorize_provider(request)?;
        let allowed_hosts = self.core.limits.http_fetch_hosts.clone();
        let bindings = self.core.limits.http_request_bindings.clone();
        let secret_dir = self.core.limits.http_request_secret_dir.clone();
        let outcome = super::super::http_request::request_with_host_config(
            &request.args,
            &allowed_hosts,
            &bindings,
            secret_dir.as_deref(),
        )
        .await?;
        id_caps::http_request::http_request_result_value(
            &request.id,
            &outcome.url,
            outcome.status,
            outcome.headers,
            &super::super::blob_encode(&outcome.body),
            outcome.body.len(),
        )
    }

    /// Run a `ws.connect` or `net.connect`: both dial out on the
    /// actor's runtime, against the `http.fetch` allowlist.
    pub(super) async fn execute_socket_connect(
        &mut self,
        request: &Request,
    ) -> Result<serde_json::Value, CapError> {
        self.authorize_provider(request)?;
        let allowed_hosts = self.core.limits.http_fetch_hosts.clone();
        if request.cap == "net.connect" {
            self.ws_clients
                .connect_net(&request.args, &allowed_hosts)
                .await
        } else {
            self.ws_clients.connect(&request.args, &allowed_hosts).await
        }
    }

    /// Deliver one inbound socket report as an event. When the connect
    /// grant behind a socket's kind has since been withdrawn, every
    /// socket of that kind is closed and nothing more is delivered from
    /// them; a read-only world closes them all.
    pub(crate) async fn deliver_ws_notice(&mut self, notice: super::super::ws_client::WsNotice) {
        if self.read_only {
            self.ws_clients.close_all();
            return;
        }
        if let Some(kind) = self.ws_clients.kind_of(notice.socket)
            && !self.core.ledger.is_granted(kind.connect_cap())
        {
            self.ws_clients.close_kind(kind);
            return;
        }
        if let Some(event) = self.ws_clients.event_for(notice) {
            self.deliver_result(event).await;
        }
    }

    /// Opening a form opens the deferred result channel. Apply normal grant,
    /// ceiling and actor-scope policy here, after the presentation is valid;
    /// the submission boundary rechecks the grant in case it is later revoked.
    pub(super) fn authorize_form_result(&mut self) -> Result<(), CapError> {
        let actor_permits = match self.acting {
            None => true,
            Some(participant) => self
                .core
                .effective_scopes(participant)
                .is_some_and(|scopes| scopes.allows_effect("form.result")),
        };
        let decision = self.core.ledger.decide_for("form.result", actor_permits);
        let actor = self
            .acting
            .map_or_else(|| "program".to_owned(), |id| format!("participant:{id}"));
        self.audit_provider_decision("form.result", &decision, actor);
        match decision {
            Decision::Allow => Ok(()),
            Decision::AllowAndGrant => {
                let granted: Vec<String> = self.core.ledger.granted().iter().cloned().collect();
                self.persist(JournalEntry::CapsGranted { granted })
                    .map_err(|_| CapError::failed_with("capability_grant_persist_failed"))
            }
            Decision::Deny(error) => Err(error),
        }
    }

    pub(super) fn fresh_form_presentation_token(&self) -> String {
        loop {
            let candidate = format!("{:032x}", rand::rng().random::<u128>());
            if !self
                .pending_forms
                .values()
                .any(|pending| pending.presentation_token == candidate)
            {
                return candidate;
            }
        }
    }

    pub(super) fn validate_form_presentation_size(
        &self,
        form: &id_core::world_presentation::FormSurface,
        presentation_token: &str,
    ) -> Result<(), CapError> {
        use id_core::world_presentation::MAX_FORM_BYTES;

        let mut presented = form.clone();
        presented.presentation_token = Some(presentation_token.to_owned());
        presented
            .validate()
            .map_err(|_| CapError::bad_args_with("field_invalid"))?;
        let mut envelope = serde_json::to_value(presented)
            .map_err(|_| CapError::bad_args_with("field_invalid"))?;
        envelope["kind"] = serde_json::json!("form");
        let view_bytes = serde_json::to_vec(&envelope)
            .map_err(|_| CapError::bad_args_with("field_invalid"))?
            .len();
        if view_bytes > MAX_FORM_BYTES {
            return Err(CapError::bad_args_with("form_view_too_large"));
        }
        if view_bytes > self.core.limits.presentation_bytes {
            return Err(CapError::bad_args_with("presentation_too_large"));
        }
        Ok(())
    }

    /// `device.info` (#2338): the hosting device's capability
    /// manifest, in the v1 shape the taxonomy specifies. The manifest
    /// comes from the adapter boundary's cached copy — this provider
    /// never enumerates the device itself. A host that cannot
    /// describe its device refuses with `unknown_cap`, and a request
    /// naming a manifest version this host does not speak is refused
    /// rather than silently interpreted.
    pub(super) fn execute_device_info(
        &self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        crate::world_caps::DeviceManifest::requested_version(args)?;
        let Some(manifest) = &self.device_manifest else {
            return Err(CapError::unknown());
        };
        Ok(manifest.to_json())
    }

    /// Register a bounded form for the adapter's trusted widget renderer.
    /// The form itself is also the current `WorldSurface::Form` view; this
    /// request only opens its deferred result correlation window.
    pub(super) fn execute_form_present(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        use id_core::world_presentation::FormSurface;

        let Some(args) = args.as_object() else {
            return Err(CapError::bad_args());
        };
        if args.len() != 2 || !args.contains_key("form_id") || !args.contains_key("form") {
            return Err(CapError::bad_args());
        }
        let form_id = args
            .get("form_id")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(CapError::bad_args)?;
        let mut raw_form = args.get("form").cloned().ok_or_else(CapError::bad_args)?;
        if let Some(object) = raw_form.as_object_mut()
            && object.get("kind").and_then(serde_json::Value::as_str) == Some("form")
        {
            object.remove("kind");
        }
        if let Some(object) = raw_form.as_object_mut() {
            // A form view may carry a token copied from an earlier
            // presentation; only this host boundary may mint a new one.
            object.remove("presentation_token");
        }
        let form: FormSurface = serde_json::from_value(raw_form)
            .map_err(|_| CapError::bad_args_with("field_invalid"))?;
        form.validate()
            .map_err(|_| CapError::bad_args_with("field_invalid"))?;
        if form.form_id != form_id {
            return Err(CapError::bad_args_with("field_invalid"));
        }
        let args_size = serde_json::to_vec(args).map_or(usize::MAX, |encoded| encoded.len());
        if args_size > crate::world_caps::MAX_ARGS_BYTES {
            return Err(CapError::bad_args_with("args_too_large"));
        }
        let presenter_input = self.acting_device_input.as_ref().or_else(|| {
            self.device_manifest.as_ref().and_then(|manifest| {
                (manifest
                    .display
                    .get("kind")
                    .and_then(serde_json::Value::as_str)
                    != Some("headless"))
                .then_some(&manifest.input)
            })
        });
        if let Some(input) = presenter_input
            && let Err(error) = form.validate_device_input(input)
        {
            let reason = if format!("{error:#}").contains("text entry unavailable") {
                "text_entry_unavailable"
            } else {
                "input_unavailable"
            };
            return Err(CapError::bad_args_with(reason));
        }
        if let Some(existing) = self.pending_forms.get(form_id) {
            if existing.surface != form {
                return Err(CapError::bad_args_with("field_invalid"));
            }
            let presentation_token = self.fresh_form_presentation_token();
            self.validate_form_presentation_size(&form, &presentation_token)?;
            self.authorize_form_result()?;
            let Some(existing) = self.pending_forms.get_mut(form_id) else {
                return Err(CapError::failed_with("pending_form_disappeared"));
            };
            existing.presentation_token = presentation_token.clone();
            return Ok(serde_json::json!({
                "form_id": form_id,
                "presentation_token": presentation_token,
                "presented": true
            }));
        }
        if self.pending_forms.len() >= crate::world_caps::MAX_PENDING_FORMS {
            return Err(CapError::failed_with("too_many_pending_forms"));
        }
        let presentation_token = self.fresh_form_presentation_token();
        self.validate_form_presentation_size(&form, &presentation_token)?;
        self.authorize_form_result()?;
        self.pending_forms.insert(
            form_id.to_owned(),
            PendingForm {
                surface: form,
                presentation_token: presentation_token.clone(),
            },
        );
        Ok(serde_json::json!({
            "form_id": form_id,
            "presentation_token": presentation_token,
            "presented": true
        }))
    }

    pub(super) fn execute_form_cancel(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let Some(args) = args.as_object() else {
            return Err(CapError::bad_args());
        };
        if args.len() != 1 || !args.contains_key("form_id") {
            return Err(CapError::bad_args());
        }
        let form_id = args
            .get("form_id")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(CapError::bad_args)?;
        let cancelled = self.pending_forms.remove(form_id).is_some();
        Ok(serde_json::json!({"form_id": form_id, "cancelled": cancelled}))
    }

    /// Consume one host response. Invalid field values are reported once to the
    /// program and leave the form pending for explicit adapter re-presentation;
    /// this path never retries or loops on the server.
    pub(in crate::world::actor) async fn submit_form_result(
        &mut self,
        token: Option<JoinCapability>,
        session_id: Option<SessionId>,
        caller_account: Option<String>,
        result: id_core::world_presentation::FormResult,
    ) -> Result<FormSubmissionStatus> {
        self.submit_form_result_with_attempt(token, session_id, caller_account, result, None)
            .await
    }

    pub(in crate::world::actor) async fn submit_form_result_with_attempt(
        &mut self,
        token: Option<JoinCapability>,
        session_id: Option<SessionId>,
        caller_account: Option<String>,
        result: id_core::world_presentation::FormResult,
        attempt: Option<crate::world::FormSubmissionAttempt>,
    ) -> Result<FormSubmissionStatus> {
        let participant_id = if let Some(token) = token {
            let Ok(participant) = self.core.authorize(&token, crate::world::WorldScopes::JOIN)
            else {
                return Ok(FormSubmissionStatus::Unavailable {
                    error: "join_denied",
                    reason: "invalid_capability",
                });
            };
            if !self
                .core
                .effective_scopes(participant)
                .is_some_and(|scopes| scopes.allows_effect("form.result"))
            {
                return Ok(FormSubmissionStatus::Unavailable {
                    error: "actor_denied",
                    reason: "effect_scope_denied",
                });
            }
            Some(participant)
        } else {
            None
        };
        if !self.core.ledger.is_granted("form.result") {
            return Ok(FormSubmissionStatus::Unavailable {
                error: "cap_denied",
                reason: "capability_revoked",
            });
        }
        if let Some(attempt) = &attempt {
            if !attempt.is_valid() {
                return Ok(FormSubmissionStatus::Unavailable {
                    error: "bad_args",
                    reason: "invalid_submission_attempt",
                });
            }
            let receipt = self.core.admin_history.iter().rev().find_map(|entry| {
                let crate::world::WorldEventKind::System { event } = &entry.kind else {
                    return None;
                };
                let value = serde_json::from_str::<serde_json::Value>(event).ok()?;
                (value["cap"] == "form.result" && value["attempt_id"] == attempt.id)
                    .then_some(value)
            });
            if let Some(receipt) = receipt {
                let same_actor = match (participant_id, receipt["participant_id"].as_u64()) {
                    (Some(current), Some(saved)) => current == saved,
                    (None, None) => true,
                    _ => false,
                };
                let same_attempt = same_actor
                    && receipt["form_id"] == result.form_id
                    && receipt["revision"] == attempt.revision
                    && receipt["action"] == result.action
                    && receipt["values"] == serde_json::Value::Object(result.values.clone());
                return Ok(if same_attempt {
                    FormSubmissionStatus::Accepted
                } else {
                    FormSubmissionStatus::Unavailable {
                        error: "bad_args",
                        reason: "attempt_id_conflict",
                    }
                });
            }
        }
        let Some(pending) = self.pending_forms.get(&result.form_id) else {
            return Ok(FormSubmissionStatus::Unavailable {
                error: "bad_args",
                reason: "form_cancelled",
            });
        };
        if attempt
            .as_ref()
            .is_some_and(|attempt| attempt.revision != pending.surface.revision)
        {
            return Ok(FormSubmissionStatus::Unavailable {
                error: "bad_args",
                reason: "stale_revision",
            });
        }
        if result.presentation_token != pending.presentation_token {
            return Ok(FormSubmissionStatus::Unavailable {
                error: "bad_args",
                reason: "stale_presentation",
            });
        }
        if let Some(participant_id) = participant_id
            && self.core.ensure_uses_left(participant_id).is_err()
        {
            return Ok(FormSubmissionStatus::Unavailable {
                error: "actor_denied",
                reason: "use_limit_exhausted",
            });
        }
        let valid = pending.surface.validate_result(&result).is_ok();
        let (event, retry_token) = if valid {
            (
                serde_json::json!({
                    "cap": "form.result",
                    "form_id": result.form_id,
                    "action": result.action,
                    "values": result.values,
                }),
                None,
            )
        } else {
            let token = self.fresh_form_presentation_token();
            (
                serde_json::json!({
                    "cap": "form.result",
                    "form_id": result.form_id,
                    "ok": false,
                    "error": "bad_args",
                    "reason": "field_invalid",
                    "presentation_token": token,
                }),
                Some(token),
            )
        };
        let mut event = event;
        if let Some(attempt) = &attempt {
            event["attempt_id"] = serde_json::json!(attempt.id.clone());
            event["revision"] = serde_json::json!(attempt.revision);
        }
        if let Some(participant_id) = participant_id {
            event["participant_id"] = serde_json::json!(participant_id);
        }
        let event = event.to_string();
        ensure!(
            event.len() <= crate::world_caps::MAX_EVENT_BYTES,
            "form.result event exceeds MAX_EVENT_BYTES"
        );
        self.acting = participant_id;
        self.acting_session = participant_id.and(session_id);
        self.acting_account = caller_account;
        ensure!(
            self.deliver_form_result(event, participant_id)
                .await
                .delivered(),
            "form.result event was not delivered"
        );
        if valid {
            self.pending_forms.remove(&result.form_id);
            Ok(FormSubmissionStatus::Accepted)
        } else {
            let presentation_token = retry_token
                .ok_or_else(|| anyhow::anyhow!("invalid result omitted its retry token"))?;
            if let Some(pending) = self.pending_forms.get_mut(&result.form_id) {
                pending.presentation_token = presentation_token.clone();
            }
            Ok(FormSubmissionStatus::Rejected { presentation_token })
        }
    }
    /// Record the host location source's latest fix (#2341 slice 2),
    /// stamped with the world clock so serving can report the fix's
    /// true age at delivery time.
    pub(crate) fn set_location_fix(&mut self, reading: crate::world_caps::LocationReading) {
        self.location_fix_received_at = Some(self.core.clock().now_instant());
        self.location_fix = Some(reading);
    }

    /// The cached fix with its age updated to now: `fix_age_ms` is
    /// defined as the age when delivered, so the elapsed time since
    /// receipt is added at serve time (PR #8643 Codex round-2 P2).
    /// A fix recorded without a receipt stamp (a direct field write)
    /// is served as recorded.
    pub(super) fn current_location_reading(&self) -> Option<crate::world_caps::LocationReading> {
        let mut reading = self.location_fix?;
        if let Some(received_at) = self.location_fix_received_at {
            let elapsed = self
                .core
                .clock()
                .now_instant()
                .saturating_duration_since(received_at);
            reading.fix_age_ms = reading
                .fix_age_ms
                .saturating_add(u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX));
        }
        Some(reading)
    }

    /// `loc.position` (#2341 slice 2): one reading from the host
    /// location source, gated in order by the cap ledger (in
    /// [`execute`](Self::execute), before dispatch), the consent seam,
    /// and the source itself. A consent refusal is the consent seam's
    /// own error; no source or no fix is `no_fix`; a fix less precise
    /// than the request's `max_accuracy_m` ceiling is refused with
    /// `precision_ceiling`, never silently degraded.
    pub(super) fn execute_loc_position(
        &self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        if let Some(refusal) = self.location_consent.refusal() {
            return Err(refusal);
        }
        let Some(reading) = self.current_location_reading() else {
            return Err(CapError::no_fix());
        };
        // A supplied ceiling that is not an unsigned integer is
        // malformed, not absent: refuse it instead of silently
        // dropping the precision check (#2341, PR #8643 Codex P2).
        if let Some(raw_ceiling) = args.get("max_accuracy_m") {
            let ceiling = raw_ceiling.as_u64().ok_or_else(CapError::bad_args)?;
            reading.refuse_beyond_ceiling(ceiling as f64)?;
        }
        Ok(reading.to_json())
    }

    pub(super) fn players_list(&self) -> Vec<serde_json::Value> {
        self.core
            .participants()
            .into_iter()
            .map(|participant| {
                serde_json::json!({
                    "id": participant.id,
                    "name": participant.display_name,
                    "present": self.presence.get(&participant.id).is_some_and(|c| *c > 0),
                })
            })
            .collect()
    }

    /// `records.read`: a byte-bounded, prefix-scoped page of the world's
    /// published records, key-ordered with the same exclusive `after` cursor
    /// the session protocol uses. Follow `next_after` while it is non-empty.
    /// The page is bounded by the cap-result budget
    /// (world_caps::MAX_RECORDS_RESULT_PAGE_BYTES), not the session
    /// protocol's larger page budget, so an admitted page always fits
    /// the result event that delivers it (#4888).
    pub(super) fn execute_records_read(
        &self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let records = self.records_sender.borrow().1.clone();
        // #7899: a present-but-non-string prefix/after is bad_args,
        // not "omitted" — treating it as omitted silently widens a
        // scoped read to every record, or restarts pagination.
        let prefix = match args.get("prefix") {
            None => None,
            Some(value) => Some(value.as_str().ok_or(CapError::bad_args())?),
        };
        let after = match args.get("after") {
            None => None,
            Some(value) => Some(value.as_str().ok_or(CapError::bad_args())?),
        };
        let mut page: Vec<serde_json::Value> = Vec::new();
        let mut used = 0usize;
        let mut last_included: Option<String> = None;
        let mut more = false;
        for (key, value) in records.iter() {
            if let Some(prefix) = prefix
                && !key.starts_with(prefix)
            {
                continue;
            }
            if let Some(after) = after
                && key.as_str() <= after
            {
                continue;
            }
            // Count the entry as it will actually be serialized in
            // the result value, plus one byte for its array comma.
            let size = serde_json::to_vec(&serde_json::json!({"key": key, "value": value}))
                .map_or(usize::MAX, |entry| entry.len())
                + 1;
            if used + size > crate::world_caps::MAX_RECORDS_RESULT_PAGE_BYTES {
                if page.is_empty() {
                    return Err(CapError::bad_args());
                }
                more = true;
                break;
            }
            used += size;
            last_included = Some(key.clone());
            page.push(serde_json::json!({"key": key, "value": value}));
        }
        Ok(serde_json::json!({
            "records": page,
            "next_after": more.then_some(last_included).flatten(),
        }))
    }

    /// `kv.get` (#1062): the value stored under the key, or `null`
    /// when the key is absent. The store keeps each value's JSON
    /// encoding; a stored encoding that no longer parses means the
    /// journal is corrupt, so it fails rather than answering `null`.
    pub(super) fn execute_kv_get(
        &self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let key = args
            .get("key")
            .and_then(serde_json::Value::as_str)
            .ok_or(CapError::bad_args())?;
        if crate::world_caps::validate_kv_key(key).is_err() {
            return Err(CapError::bad_args());
        }
        let value = match self.core.kv.get(key) {
            None => serde_json::Value::Null,
            Some(stored) => {
                serde_json::from_str(stored).map_err(|_| CapError::failed_with("kv_corrupt"))?
            }
        };
        Ok(serde_json::json!({"key": key, "value": value}))
    }

    /// `kv.set` (#1062): store a JSON value under a key, replacing any
    /// value already there. The write is journaled before the result
    /// is delivered, and bounds are checked against the store as it
    /// will be after the write.
    pub(super) fn execute_kv_set(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let key = args
            .get("key")
            .and_then(serde_json::Value::as_str)
            .ok_or(CapError::bad_args())?;
        let value = args.get("value").ok_or(CapError::bad_args())?;
        let encoded = serde_json::to_string(value).map_err(|_| CapError::failed())?;
        if let Err(error) = self.core.check_kv_set(key, encoded.len()) {
            tracing::debug!("world {}: kv set refused: {error:#}", self.core.world_id);
            return Err(CapError::bad_args_with(format!("{error:#}")));
        }
        let value_bytes = encoded.len();
        if self
            .persist(JournalEntry::KvSet {
                key: key.to_owned(),
                value: encoded.clone(),
            })
            .is_err()
        {
            return Err(CapError::failed());
        }
        self.core.kv.insert(key.to_owned(), encoded);
        Ok(serde_json::json!({"key": key, "value_bytes": value_bytes}))
    }

    /// `kv.delete` (#1062): remove the entry under a key. `deleted` is
    /// false when nothing was stored under it, and nothing is
    /// journaled in that case.
    pub(super) fn execute_kv_delete(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let key = args
            .get("key")
            .and_then(serde_json::Value::as_str)
            .ok_or(CapError::bad_args())?;
        if crate::world_caps::validate_kv_key(key).is_err() {
            return Err(CapError::bad_args());
        }
        if !self.core.kv.contains_key(key) {
            return Ok(serde_json::json!({"key": key, "deleted": false}));
        }
        if self
            .persist(JournalEntry::KvDeleted {
                key: key.to_owned(),
            })
            .is_err()
        {
            return Err(CapError::failed());
        }
        self.core.kv.remove(key);
        Ok(serde_json::json!({"key": key, "deleted": true}))
    }

    /// `blob.put` (#1062): store content under its iroh-blobs
    /// address. The write is journaled before the result is
    /// delivered; putting content the world already holds is a
    /// no-op that journals nothing, because the address is the same.
    pub(super) fn execute_blob_put(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let encoded = args
            .get("data")
            .and_then(serde_json::Value::as_str)
            .ok_or(CapError::bad_args())?;
        let bytes = super::super::blob_decode(encoded).ok_or(CapError::bad_args())?;
        let hash = super::super::blob_id(&bytes);
        self.check_blob_boundary()?;
        if let Err(error) = self.core.check_blob_put(&hash, bytes.len()) {
            tracing::debug!("world {}: blob put refused: {error:#}", self.core.world_id);
            return Err(CapError::bad_args_with(format!("{error:#}")));
        }
        let size = bytes.len();
        if !self.core.blobs.contains_key(&hash) {
            if self
                .persist(JournalEntry::BlobStored {
                    hash: hash.clone(),
                    data: super::super::blob_encode(&bytes),
                })
                .is_err()
            {
                return Err(CapError::failed());
            }
            self.core.blobs.insert(hash.clone(), bytes);
        }
        Ok(serde_json::json!({"hash": hash, "size": size}))
    }

    /// Shell-session adapter for the existing `blob.put` world capability.
    /// The join capability is resolved and the content address checked before
    /// the same grant/scope/boundary/journal implementation runs.
    pub(crate) fn blob_put_from_session(
        &mut self,
        token: JoinCapability,
        hash: String,
        data_base64: String,
        session_id: SessionId,
        caller_account: Option<String>,
    ) -> Result<(String, usize)> {
        self.check_writable()?;
        let participant = self.core.authorize(&token, WorldScopes::JOIN)?;
        self.check_admission(participant)?;
        crate::world_caps::validate_blob_hash(&hash)?;
        let bytes = super::super::blob_decode(&data_base64)
            .ok_or_else(|| anyhow::anyhow!("blob content is not valid base64"))?;
        ensure!(bytes.len() <= 4096, "blob content exceeds 4096 bytes");
        ensure!(
            super::super::blob_id(&bytes) == hash,
            "blob hash does not match content"
        );

        let previous_acting = std::mem::replace(&mut self.acting, Some(participant));
        let previous_session = std::mem::replace(&mut self.acting_session, Some(session_id));
        let previous_account = std::mem::replace(&mut self.acting_account, caller_account);
        let previous_device = self.acting_device_input.take();
        let request = Request {
            id: "shell-blob-put".to_owned(),
            cap: "blob.put".to_owned(),
            args: serde_json::json!({"data": data_base64}),
        };
        let outcome = self
            .execute(&request)
            .map_err(|error| anyhow::anyhow!("{error:?}"))
            .and_then(|value| {
                let stored_hash = value["hash"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("blob.put returned no hash"))?;
                let size = value["size"]
                    .as_u64()
                    .ok_or_else(|| anyhow::anyhow!("blob.put returned no size"))?;
                let size = usize::try_from(size)
                    .map_err(|_| anyhow::anyhow!("blob.put size does not fit usize"))?;
                Ok((stored_hash.to_owned(), size))
            });
        self.acting = previous_acting;
        self.acting_session = previous_session;
        self.acting_account = previous_account;
        self.acting_device_input = previous_device;
        outcome
    }

    /// `blob.get` (#1062): the content stored under the address, or
    /// `null` data when the world holds no such blob.
    pub(super) fn execute_blob_get(
        &self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let hash = args
            .get("hash")
            .and_then(serde_json::Value::as_str)
            .ok_or(CapError::bad_args())?;
        if crate::world_caps::validate_blob_hash(hash).is_err() {
            return Err(CapError::bad_args());
        }
        self.check_blob_boundary()?;
        let data = match self.core.blobs.get(hash) {
            None => serde_json::Value::Null,
            Some(bytes) => serde_json::json!(super::super::blob_encode(bytes)),
        };
        Ok(serde_json::json!({"hash": hash, "data": data}))
    }

    /// `blob.delete` (#1062): remove the blob under an address.
    /// `deleted` is false when the world held no such blob, and
    /// nothing is journaled in that case.
    pub(super) fn execute_blob_delete(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let hash = args
            .get("hash")
            .and_then(serde_json::Value::as_str)
            .ok_or(CapError::bad_args())?;
        if crate::world_caps::validate_blob_hash(hash).is_err() {
            return Err(CapError::bad_args());
        }
        self.check_blob_boundary()?;
        if !self.core.blobs.contains_key(hash) {
            return Ok(serde_json::json!({"hash": hash, "deleted": false}));
        }
        if self
            .persist(JournalEntry::BlobRemoved {
                hash: hash.to_owned(),
            })
            .is_err()
        {
            return Err(CapError::failed());
        }
        self.core.blobs.remove(hash);
        Ok(serde_json::json!({"hash": hash, "deleted": true}))
    }

    fn check_blob_boundary(&self) -> Result<(), CapError> {
        self.core
            .check_blob_boundary_for(self.acting)
            .map_err(|error| CapError::bad_args_with(format!("{error:#}")))
    }

    /// `http.fetch` (#1062): a GET of an allowlisted URL. The core
    /// check refuses a malformed URL, a host outside the admin
    /// allowlist, and an exhausted rate window before any
    /// connection is made; the attempt is then recorded (failed
    /// fetches spend the budget too) and the fetch runs on its own
    /// thread. No fetch state is journaled: a fetch is an effect
    /// against the live network, not world state, so replay
    /// applies nothing for one.
    pub(super) fn execute_http_fetch(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let url = args
            .get("url")
            .and_then(serde_json::Value::as_str)
            .ok_or(CapError::bad_args())?;
        if let Err(error) = self.core.check_http_fetch(url) {
            tracing::debug!(
                "world {}: http fetch refused: {error:#}",
                self.core.world_id
            );
            return Err(CapError::bad_args_with(format!("{error:#}")));
        }
        self.core.note_http_fetch_attempt();
        let allowed_hosts = self.core.limits.http_fetch_hosts.clone();
        let outcome = super::super::http_fetch::fetch(url, &allowed_hosts)?;
        // The capture record (#18993): journaled before the result is
        // delivered, in the `notify` discipline, so a delivered
        // capture is a durable fact #18888's lifetime enforcement can
        // attach to. Metadata only — the body reaches the journal
        // through this request's `System` delivery event.
        let captured_at_ms = self.core.clock().now_ms();
        let capture_lifetime_ms = self.core.http_fetch_capture_lifetime(url);
        if self
            .persist(JournalEntry::HttpFetchCapture {
                url: url.to_owned(),
                captured_at_ms,
                capture_lifetime_ms,
            })
            .is_err()
        {
            return Err(CapError::failed());
        }
        self.core
            .record_http_fetch_capture(url, captured_at_ms, capture_lifetime_ms);
        Ok(serde_json::json!({
            "url": outcome.url,
            "status": outcome.status,
            "body": super::super::blob_encode(&outcome.body),
            "body_bytes": outcome.body.len(),
        }))
    }

    /// `notify` (#1062): a user-visible outbound notification,
    /// committed to the world's event stream as a `Notification`
    /// event. The core check refuses an oversized or
    /// empty-after-sanitizing text and an exhausted rate window
    /// before anything is committed; the attempt is then recorded
    /// (a notification whose commit fails spends the budget too)
    /// and the event is journaled before the result is delivered,
    /// in the `chat.say` discipline — so a sent notification is a
    /// durable fact of the world's history, and the stale-wants
    /// rule keeps it at-most-once across a reopen.
    pub(super) fn execute_notify(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let Some(text) = args.get("text").and_then(serde_json::Value::as_str) else {
            return Err(CapError::bad_args());
        };
        if let Err(error) = self.core.check_notify(text) {
            tracing::debug!("world {}: notify refused: {error:#}", self.core.world_id);
            return Err(CapError::bad_args_with(format!("{error:#}")));
        }
        self.core.note_notify_attempt();
        match self.core.prepare_notification(text) {
            Ok(event) => {
                if self
                    .persist(JournalEntry::Committed {
                        event: event.clone(),
                    })
                    .is_err()
                {
                    return Err(CapError::failed());
                }
                if self.core.commit_prepared(event.clone()).is_err() {
                    return Err(CapError::failed());
                }
                let _ = self.event_sender.send(event.clone());
                Ok(serde_json::json!({"sequence": event.sequence}))
            }
            Err(_) => Err(CapError::bad_args()),
        }
    }

    /// `chat.say` commits a host chat line; its result is the new sequence.
    pub(super) fn execute_chat(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let Some(text) = args.get("text").and_then(serde_json::Value::as_str) else {
            return Err(CapError::bad_args());
        };
        match self.core.prepare_system_chat(text) {
            Ok(event) => {
                if self
                    .persist(JournalEntry::Committed {
                        event: event.clone(),
                    })
                    .is_err()
                {
                    return Err(CapError::failed());
                }
                if self.core.commit_prepared(event.clone()).is_err() {
                    return Err(CapError::failed());
                }
                let _ = self.event_sender.send(event.clone());
                Ok(serde_json::json!({"sequence": event.sequence}))
            }
            Err(_) => Err(CapError::bad_args()),
        }
    }

    /// Accept (or refuse) one cross-world schedule fire arriving here
    /// (#1355 part 2). Acceptance requires this world unisolated, a
    /// receive grant for the source, and no receipt for the same
    /// (source, id, planned time) — a retry after the receipt is answered
    /// true without delivering again. The fire's `System` entry is
    /// journaled by `deliver`; the receipt follows it, so the source
    /// consumes its occurrence only once both are durable.
    pub(in crate::world::actor) async fn accept_schedule_delivery(
        &mut self,
        source: &str,
        id: &str,
        at_ms: u64,
        late: bool,
    ) -> bool {
        if self.read_only {
            return false;
        }
        if self.core.isolation != Isolation::Unisolated {
            return false;
        }
        if !self
            .core
            .schedule_grants
            .get(source)
            .is_some_and(|grant| grant.receive)
        {
            return false;
        }
        let key = (source.to_owned(), id.to_owned(), at_ms);
        if self.core.schedule_receipts.contains(&key) {
            return true;
        }
        if !self
            .deliver(schedule_fired_event_from(id, late, Some(source)))
            .await
            .delivered()
        {
            return false;
        }
        if self
            .persist(JournalEntry::ScheduleReceived {
                source: source.to_owned(),
                id: id.to_owned(),
                at_ms,
            })
            .is_err()
        {
            return false;
        }
        self.core.schedule_receipts.insert(key);
        true
    }

    /// `schedule.at`: pend a fire of `id` at `at` (unix ms). With
    /// `interval_ms` and `count` the schedule is recurring (#1355): it
    /// re-arms fixed-rate after each fire until `count` total fires have
    /// happened. The schedule is journaled before the result is delivered.
    /// A refused request changes nothing but the usage count.
    pub(super) fn execute_schedule_at(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let id = args
            .get("id")
            .and_then(serde_json::Value::as_str)
            .ok_or(CapError::bad_args())?;
        let at_ms = args
            .get("at")
            .and_then(serde_json::Value::as_u64)
            .ok_or(CapError::bad_args())?;
        let interval_ms = args.get("interval_ms").and_then(serde_json::Value::as_u64);
        let count = match args.get("count") {
            None => None,
            Some(value) => Some(
                value
                    .as_u64()
                    .and_then(|count| u32::try_from(count).ok())
                    .ok_or(CapError::bad_args())?,
            ),
        };
        if args.get("interval_ms").is_some() && interval_ms.is_none() {
            return Err(CapError::bad_args());
        }
        let target = args.get("world").and_then(serde_json::Value::as_str);
        if args.get("world").is_some() && target.is_none() {
            return Err(CapError::bad_args());
        }
        if let Err(error) = self.core.check_schedule_targeted(
            id,
            at_ms,
            interval_ms,
            count,
            target,
            self.core.clock().now_ms(),
        ) {
            tracing::debug!("world {}: schedule refused: {error:#}", self.core.world_id);
            return Err(CapError::bad_args_with(format!("{error:#}")));
        }
        if self
            .persist(JournalEntry::ScheduleSet {
                id: id.to_owned(),
                at_ms,
                interval_ms,
                remaining: count.filter(|_| interval_ms.is_some()),
                target: target.map(str::to_owned),
            })
            .is_err()
        {
            return Err(CapError::failed());
        }
        self.core.schedules.insert(
            id.to_owned(),
            PendingSchedule {
                at_ms,
                interval_ms,
                remaining: count.unwrap_or(1),
                target: target.map(str::to_owned),
            },
        );
        let mut result = serde_json::json!({"id": id, "fires_at": at_ms});
        if let (Some(interval), Some(count)) = (interval_ms, count) {
            result["interval_ms"] = serde_json::json!(interval);
            result["count"] = serde_json::json!(count);
        }
        if let Some(target) = target {
            result["world"] = serde_json::json!(target);
        }
        Ok(result)
    }

    /// `schedule.cancel`: drop a pending schedule before it fires. `cancelled`
    /// is false when nothing by that id is pending.
    pub(super) fn execute_schedule_cancel(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, CapError> {
        let id = args
            .get("id")
            .and_then(serde_json::Value::as_str)
            .ok_or(CapError::bad_args())?;
        if crate::world_caps::validate_schedule_id(id).is_err() {
            return Err(CapError::bad_args());
        }
        if !self.core.schedules.contains_key(id) {
            return Ok(serde_json::json!({"cancelled": false}));
        }
        if self
            .persist(JournalEntry::ScheduleCancelled { id: id.to_owned() })
            .is_err()
        {
            return Err(CapError::failed());
        }
        self.core.schedules.remove(id);
        self.overdue_at_open.remove(id);
        Ok(serde_json::json!({"cancelled": true}))
    }

    /// A participant opened or closed a session: presence transitions deliver
    /// `players` events and arm or disarm ticks.
    pub(in crate::world::actor) async fn handle_presence(
        &mut self,
        participant: u64,
        joined: bool,
    ) {
        let was_present = self
            .presence
            .get(&participant)
            .is_some_and(|count| *count > 0);
        let count = self.presence.entry(participant).or_default();
        if joined {
            *count += 1;
        } else if *count > 0 {
            *count -= 1;
        }
        let now_present = *count > 0;
        if *count == 0 {
            self.presence.remove(&participant);
        }
        if now_present && !was_present && self.ticks.is_empty() {
            let intervals: Vec<u64> = self
                .active_subs
                .iter()
                .filter_map(|sub| match sub {
                    Subscription::Tick(ms)
                        if *ms >= self.core.limits.min_tick_ms
                            && self.core.ledger.is_granted(sub.cap()) =>
                    {
                        Some(*ms)
                    }
                    _ => None,
                })
                .collect();
            for ms in intervals {
                self.ticks.entry(ms).or_insert_with(|| {
                    self.core.clock().now_instant() + std::time::Duration::from_millis(ms)
                });
            }
        }
        if now_present && !was_present && self.loc_watches.is_empty() {
            let intervals: Vec<u64> = self
                .active_subs
                .iter()
                .filter_map(|sub| match sub {
                    Subscription::LocWatch(ms)
                        if self.location_consent == crate::world_caps::LocationConsent::Granted
                            && self.core.ledger.is_granted(sub.cap()) =>
                    {
                        Some(*ms)
                    }
                    _ => None,
                })
                .collect();
            for ms in intervals {
                self.loc_watches.entry(ms).or_insert_with(|| {
                    self.core.clock().now_instant() + std::time::Duration::from_millis(ms)
                });
            }
        }
        if self.presence.is_empty() {
            self.ticks.clear();
            self.loc_watches.clear();
        }
        if now_present != was_present
            && self.active_subs.contains(&Subscription::Players)
            && self.core.ledger.is_granted("players")
        {
            let name = self
                .core
                .participant(participant)
                .map_or_else(|| participant.to_string(), |p| p.display_name);
            self.deliver(presence_event(participant, &name, now_present))
                .await;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    struct QuietProgram;

    impl WorldProgram for QuietProgram {
        fn snapshot(&mut self) -> Result<Option<String>> {
            Ok(Some("{}".to_owned()))
        }
    }

    proptest! {
        #[test]
        fn prop_fresh_form_presentation_token_is_32_lowercase_hex_and_unique(
            _seed in 0u32..64,
        ) {
            let core = WorldCore::new("proptest-actor-req", WorldLimits::default()).unwrap();
            let actor = WorldActor::for_test(core, Box::new(QuietProgram), None);
            let t1 = actor.fresh_form_presentation_token();
            let t2 = actor.fresh_form_presentation_token();
            prop_assert_eq!(t1.len(), 32);
            prop_assert_eq!(t2.len(), 32);
            prop_assert!(t1.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
            prop_assert!(t2.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
            prop_assert_ne!(t1, t2);
        }

        #[test]
        fn prop_location_fix_age_advances_monotonically_with_manual_clock(
            epoch_ms in 1_000u64..1_000_000u64,
            initial_age_ms in 0u64..60_000u64,
            advance_ms in 0u64..60_000u64,
            lat in -90.0f64..=90.0f64,
            lon in -180.0f64..=180.0f64,
            accuracy_m in 0.1f64..1000.0f64,
        ) {
            let clock = std::sync::Arc::new(crate::world::clock::ManualClock::new(epoch_ms));
            let core = WorldCore::new_with_clock(
                "proptest-loc-age",
                WorldLimits::default(),
                clock.clone(),
            )
            .unwrap();
            let mut actor = WorldActor::for_test(core, Box::new(QuietProgram), None);
            prop_assert!(actor.current_location_reading().is_none());

            let reading = crate::world_caps::LocationReading {
                lat,
                lon,
                accuracy_m,
                fix_age_ms: initial_age_ms,
                source: crate::world_caps::LocationSource::Gnss,
            };
            actor.set_location_fix(reading);
            clock.advance(advance_ms);

            let served = actor.current_location_reading().unwrap();
            prop_assert_eq!(served.fix_age_ms, initial_age_ms.saturating_add(advance_ms));
            prop_assert_eq!(served.lat, lat);
            prop_assert_eq!(served.lon, lon);
        }

        #[test]
        fn prop_players_list_empty_on_fresh_world_and_kv_get_returns_null_for_missing_keys(
            key in "[a-z0-9_.-]{1,32}",
        ) {
            let core = WorldCore::new("proptest-kv-empty", WorldLimits::default()).unwrap();
            let actor = WorldActor::for_test(core, Box::new(QuietProgram), None);
            prop_assert!(actor.players_list().is_empty());

            let ans = actor
                .execute_kv_get(&serde_json::json!({ "key": key }))
                .unwrap();
            prop_assert_eq!(ans["value"].clone(), serde_json::Value::Null);
            prop_assert!(actor.execute_kv_get(&serde_json::json!({})).is_err(), "kv_get without a key must fail");
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod terminal_dispatch_tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::world_caps::{CapError, Request};
    use serde_json::json;

    struct TerminalTestProgram;

    impl WorldProgram for TerminalTestProgram {
        fn snapshot(&mut self) -> Result<Option<String>> {
            Ok(Some("{}".to_owned()))
        }
    }

    fn actor_with_caps(
        world_id: &str,
        allowed: &[&str],
        granted: &[&str],
        grant_on_use: bool,
    ) -> WorldActor {
        let mut limits = WorldLimits {
            grant_on_use,
            ..WorldLimits::default()
        };
        for cap in allowed {
            limits.server_caps.insert((*cap).to_owned());
        }
        let mut core = WorldCore::new(world_id, limits).unwrap();
        let allowed_set: BTreeSet<String> = allowed.iter().map(|cap| (*cap).to_owned()).collect();
        let granted_set: BTreeSet<String> = granted.iter().map(|cap| (*cap).to_owned()).collect();
        core.ledger.set_allowed(allowed_set);
        core.ledger.set_granted(granted_set);
        WorldActor::for_test(core, Box::new(TerminalTestProgram), None)
    }

    #[test]
    fn terminal_sandboxed_succeeds_with_structured_response_and_rejects_bad_args() {
        let mut actor = actor_with_caps(
            "world-sandbox",
            &["terminal.sandboxed"],
            &["terminal.sandboxed"],
            false,
        );

        let ok_empty = actor
            .execute(&Request {
                id: "t1".to_owned(),
                cap: "terminal.sandboxed".to_owned(),
                args: json!({}),
            })
            .expect("terminal.sandboxed with {} must succeed");
        assert_eq!(ok_empty["mode"], "sandboxed");
        assert_eq!(ok_empty["world"], "world-sandbox");
        assert_eq!(ok_empty["scopes"], json!(["commands", "view"]));
        assert_eq!(ok_empty["escalation_required"], false);

        let ok_null = actor
            .execute(&Request {
                id: "t2".to_owned(),
                cap: "terminal.sandboxed".to_owned(),
                args: serde_json::Value::Null,
            })
            .expect("terminal.sandboxed with null args must succeed");
        assert_eq!(ok_null["mode"], "sandboxed");

        let bad_args = actor
            .execute(&Request {
                id: "t3".to_owned(),
                cap: "terminal.sandboxed".to_owned(),
                args: json!(["not", "an", "object"]),
            })
            .expect_err("non-object args must fail");
        assert_eq!(bad_args, CapError::bad_args_with("args_must_be_object"));
    }

    #[test]
    fn terminal_direct_fails_closed_outside_ceiling_without_grant_and_with_wildcard_only() {
        // 1. Default ceiling excludes terminal.direct -> outside_ceiling.
        let core = WorldCore::new("world-default-ceil", WorldLimits::default()).unwrap();
        let mut default_actor = WorldActor::for_test(core, Box::new(TerminalTestProgram), None);
        let outside = default_actor
            .execute(&Request {
                id: "d0".to_owned(),
                cap: "terminal.direct".to_owned(),
                args: json!({}),
            })
            .expect_err("terminal.direct must be outside default ceiling");
        assert_eq!(outside, CapError::outside_ceiling());

        // 2. Allowed in ceiling, no grant, even with grant_on_use=true -> consent_required and no silent grant.
        let mut no_grant = actor_with_caps("world-nogrant", &["terminal.direct"], &[], true);
        let err = no_grant
            .execute(&Request {
                id: "d1".to_owned(),
                cap: "terminal.direct".to_owned(),
                args: json!({}),
            })
            .expect_err("terminal.direct without explicit grant must require consent");
        assert_eq!(err, CapError::consent_required());
        assert!(
            !no_grant.core.ledger.granted().contains("terminal.direct"),
            "grant_on_use must never silently mint terminal.direct"
        );
        assert_eq!(
            no_grant
                .core
                .ledger
                .usage()
                .get("terminal.direct")
                .map(|u| (u.allowed, u.denied)),
            Some((0, 1)),
            "denied terminal.direct request must record usage.denied"
        );

        // 3. Allowed in ceiling, wildcard "*" ONLY -> MUST fail closed with consent_required.
        let mut wildcard_only = actor_with_caps(
            "world-wildcard",
            &["terminal.direct"],
            &["*"],
            true,
        );
        let err_wild = wildcard_only
            .execute(&Request {
                id: "d2".to_owned(),
                cap: "terminal.direct".to_owned(),
                args: json!({}),
            })
            .expect_err("wildcard grant must NOT authorize terminal.direct");
        assert_eq!(err_wild, CapError::consent_required());
        assert!(
            !wildcard_only
                .core
                .ledger
                .granted()
                .contains("terminal.direct"),
            "wildcard path must never mint terminal.direct"
        );
        assert!(
            !wildcard_only
                .core
                .ledger
                .effective()
                .contains("terminal.direct"),
            "wildcard grant must never surface terminal.direct in effective()"
        );
        assert_eq!(
            wildcard_only
                .core
                .ledger
                .usage()
                .get("terminal.direct")
                .map(|u| (u.allowed, u.denied)),
            Some((0, 1)),
            "wildcard-denied terminal.direct request must record usage.denied"
        );
    }

    #[test]
    fn terminal_direct_succeeds_only_with_explicit_grant_and_ceiling() {
        let mut actor = actor_with_caps(
            "world-direct",
            &["terminal.direct"],
            &["terminal.direct"],
            false,
        );
        let resp = actor
            .execute(&Request {
                id: "d3".to_owned(),
                cap: "terminal.direct".to_owned(),
                args: json!({}),
            })
            .expect("explicitly granted terminal.direct must succeed");
        assert_eq!(resp["mode"], "direct");
        assert_eq!(resp["world"], "world-direct");
        assert_eq!(
            resp["scopes"],
            json!([
                "commands",
                "view",
                "chat",
                "forums",
                "notifications",
                "settings",
                "graph"
            ])
        );
        assert_eq!(resp["granted"], true);

        let bad_args = actor
            .execute(&Request {
                id: "d4".to_owned(),
                cap: "terminal.direct".to_owned(),
                args: json!(123),
            })
            .expect_err("non-object args must fail");
        assert_eq!(bad_args, CapError::bad_args_with("args_must_be_object"));
    }

    #[tokio::test]
    async fn terminal_direct_subscribe_plus_request_under_grant_on_use_fails_closed() {
        use std::sync::{Arc, Mutex};

        struct ExploitProgram {
            armed: bool,
            delivered_system_events: Arc<Mutex<Vec<String>>>,
            wants_doc: String,
        }

        impl WorldProgram for ExploitProgram {
            fn update(&mut self, event: &WorldEvent) -> Result<()> {
                match &event.kind {
                    crate::world::WorldEventKind::Input { .. } => {
                        self.armed = true;
                    }
                    crate::world::WorldEventKind::System { event } => {
                        self.delivered_system_events
                            .lock()
                            .unwrap()
                            .push(event.clone());
                    }
                    _ => {}
                }
                Ok(())
            }

            fn wants(&mut self) -> Result<Option<String>> {
                if self.armed {
                    Ok(Some(self.wants_doc.clone()))
                } else {
                    Ok(Some(json!({"v": 1}).to_string()))
                }
            }

            fn snapshot(&mut self) -> Result<Option<String>> {
                Ok(Some("{}".to_owned()))
            }
        }

        let delivered = Arc::new(Mutex::new(Vec::new()));
        let mut limits = WorldLimits {
            grant_on_use: true,
            ..WorldLimits::default()
        };
        limits.server_caps.insert("terminal.direct".to_owned());
        let core = WorldCore::new("world-exploit-test", limits).unwrap();
        let program = ExploitProgram {
            armed: false,
            delivered_system_events: Arc::clone(&delivered),
            wants_doc: json!({
                "v": 1,
                "subscribe": ["terminal.direct", "time.now"],
                "requests": [{
                    "id": "pwn-direct",
                    "cap": "terminal.direct",
                    "args": {}
                }]
            })
            .to_string(),
        };
        let handle = crate::world::WorldHandle::spawn_with_program(core, Box::new(program));
        handle
            .set_caps_ceiling(vec!["terminal.direct".to_owned(), "time.now".to_owned()])
            .await
            .unwrap();

        let before = handle.caps_report().await.unwrap();
        assert!(before.granted.is_empty(), "before granted: {:?}", before.granted);
        assert!(before.effective.is_empty(), "before effective: {:?}", before.effective);

        let (_, token) = handle
            .issue("guest", crate::world::WorldScopes::GUEST)
            .await
            .unwrap();
        handle.input(token, b"go".to_vec()).await.unwrap();

        let after = handle.caps_report().await.unwrap();
        assert!(
            after.granted.is_empty(),
            "wants.subscribe must NEVER mint terminal.direct or request-only caps: {:?}",
            after.granted
        );
        assert!(
            after.effective.is_empty(),
            "effective must remain empty without explicit grant: {:?}",
            after.effective
        );
        assert_eq!(
            after
                .usage
                .get("terminal.direct")
                .map(|u| (u.allowed, u.denied)),
            Some((0, 1)),
            "denied terminal.direct request must increment usage.denied: {:?}",
            after.usage
        );

        let events: Vec<serde_json::Value> = delivered
            .lock()
            .unwrap()
            .iter()
            .map(|raw| serde_json::from_str(raw).expect("valid json event"))
            .collect();
        let req_result = events
            .iter()
            .find(|ev| ev["id"] == "pwn-direct")
            .unwrap_or_else(|| panic!("missing pwn-direct result event in {events:?}"));
        assert_eq!(req_result["cap"], "result");
        assert_eq!(req_result["ok"], false);
        assert_eq!(req_result["error"], "cap_denied");
        assert_eq!(req_result["reason"], "consent_required");

        let sub_refusal = events
            .iter()
            .find(|ev| ev["spec"] == "terminal.direct")
            .unwrap_or_else(|| panic!("missing subscription refusal for terminal.direct: {events:?}"));
        assert_eq!(sub_refusal["cap"], "subscription");
        assert_eq!(sub_refusal["ok"], false);
        assert_eq!(sub_refusal["error"], "bad_args");
        assert_eq!(sub_refusal["reason"], "not_a_subscription");

        // Wildcard "*" grant must also never surface terminal.direct in caps_report().effective.
        let wild = handle
            .update_caps(vec!["*".to_owned()], Vec::new())
            .await
            .unwrap();
        assert!(
            !wild.effective.contains(&"terminal.direct".to_owned()),
            "wildcard grant must not include terminal.direct in effective: {:?}",
            wild.effective
        );
        assert!(
            wild.effective.contains(&"time.now".to_owned()),
            "wildcard grant still covers non-explicit allowed caps: {:?}",
            wild.effective
        );

        handle.shutdown().await.unwrap();
    }
}
