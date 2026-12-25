//! Capability and policy layer of the `id` crate: capability catalog,
//! execution limits, declarative world manifest, library gates, and
//! MCP bridge and policy modules.
//!
//! Step 1 of the pkgs/id crate split (#3447 umbrella, #4403): the initial
//! capability modules moved here from `id-core` (`world_caps`, `world_limits`) and
//! from the facade package (`world_manifest`); the crate has since grown. The facade re-exports each
//! module at its historical `id::` path, so no call site outside the
//! moved modules changed.
//!
//! This crate depends on `id-core` for shared leaf primitives
//! (`abuse`, `canonical_cbor`, `freshness`, `graph`, `id_shape`,
//! `jini_lease`, [`id_core::json_unique`], `presentation_policy`, and
//! `signed_envelope`); the dependency points one way — `id-core` never
//! names this crate.
//!
//! ## Modules
//!
//! - **Capability catalog, scopes & execution limits:** [`world_caps`],
//!   [`world_limits`], [`world_manifest`], [`world_scopes`], [`governance`],
//!   [`world_powers`], [`world_facts`], [`app_level`], [`used_caps`],
//!   [`roc_cap_req`], [`cap_class`], [`cap_profile`], [`cap_state`],
//!   [`cap_expr`].
//! - **Agreement, disclosure & admission control:** [`cap_agreement`],
//!   [`cap_baseline`], [`cap_diff`], [`cap_disclosure`], [`cap_notice`],
//!   [`admission_lock`], [`lock_diff`], [`abuse_terms`], [`constitution`],
//!   [`constitution_workflow`], [`parcel`], [`portal`], [`membrane`],
//!   [`creation_cap`], [`revocation_freshness`], [`lease_policy`],
//!   [`ceiling_audit`], [`composition_purity`], [`embed_coupling`],
//!   [`factory_discreetness`].
//! - **Quotas, budgets & network/query/storage contracts:**
//!   [`account_quota`], [`fuel_budget`], [`population_budget`],
//!   [`quota_cap`], [`http_fetch_url`], [`http_request`], [`ws_connect`],
//!   [`query_cap`], [`query_ceiling`], [`query_policy`], [`storage_needs`],
//!   [`storage_binding`], [`transport_suitability`].
//! - **Libraries, platform declarations & pre-flight:** [`declaration`],
//!   [`library_manifest`], [`library_resolution`], [`library_gate`],
//!   [`library_attach`], [`platform_declaration`], [`platform_performance`],
//!   [`platform_performance_fixture`], [`performance_rank`],
//!   [`specialization`], [`conformance_kit`], [`preflight`],
//!   [`preflight_text`], [`session_synth`].
//! - **Agents, shared work surfaces & MCP:** [`role_config`],
//!   [`world_agents`], [`agent_delegation`], [`agent_majority`],
//!   [`agent_quota_ledger`], [`owner_review`], [`task_delegation`],
//!   [`work_surfaces`], [`surface_host`], [`shared_review`], [`mcp_attach`],
//!   [`mcp_bridge`], [`mcp_gateway`], [`mcp_policy`].

pub mod abuse_terms;
pub mod account_quota;
pub mod admission_lock;
pub mod agent_delegation;
pub mod agent_majority;
pub mod agent_quota_ledger;
pub mod app_level;
pub mod cap_agreement;
pub mod cap_baseline;
pub mod cap_class;
pub mod cap_diff;
pub mod cap_disclosure;
pub mod cap_expr;
pub mod cap_notice;
pub mod cap_profile;
pub mod cap_state;
pub mod ceiling_audit;
pub mod composition_purity;
pub mod conformance_kit;
pub mod constitution;
pub mod constitution_workflow;
pub mod creation_cap;
pub mod declaration;
pub mod embed_coupling;
pub mod factory_discreetness;
pub mod fetch_policy;
pub mod fuel_budget;
pub mod governance;
pub mod http_fetch_url;
pub mod http_request;
pub mod lease_policy;
pub mod library_attach;
pub mod library_gate;
pub mod library_manifest;
pub mod library_resolution;
pub mod lock_diff;
pub mod mcp_attach;
pub mod mcp_bridge;
pub mod mcp_gateway;
pub mod mcp_policy;
pub mod membrane;
pub mod metering_schedule;
pub mod owner_review;
pub mod parcel;
pub mod performance_rank;
pub mod pinned_deps;
pub mod platform_context;
pub mod platform_declaration;
pub mod platform_operand;
pub mod platform_performance;
pub mod platform_performance_fixture;
pub mod population_budget;
pub mod portal;
pub mod preflight;
pub mod preflight_text;
pub mod query_cap;
pub mod query_cap_terms;
pub mod query_ceiling;
pub mod query_policy;
pub mod quota_cap;
pub mod revocation_freshness;
pub mod roc_cap_req;
pub mod role_config;
pub mod session_synth;
pub mod shared_review;
pub mod specialization;
pub mod storage_binding;
pub mod storage_needs;
pub mod surface_host;
pub mod task_delegation;
pub mod transport_suitability;
pub mod used_caps;
pub mod work_surfaces;
pub mod world_agents;
pub mod world_caps;
pub mod world_facts;
pub mod world_limits;
pub mod world_manifest;
pub mod world_powers;
pub mod world_scopes;
pub mod ws_connect;
