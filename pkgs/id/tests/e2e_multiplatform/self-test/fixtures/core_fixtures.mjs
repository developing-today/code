import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  buildCompliantGitAndDriveFixture,
} from './base_fixtures.mjs';
import {
  createMockGeminiServer,
  generateSelfSignedCert,
} from '../../lib/probes/gemini.mjs';
import { createMockGopherServer } from '../../lib/probes/gopher.mjs';
import { startMockHttpServer } from '../../lib/probes/http.mjs';
import { createMockSshBannerServer } from '../../lib/probes/ssh.mjs';
import {
  TELNET,
  TELNET_OPT,
  TTYPE,
  TelnetStreamParser,
  createMockTelnetServer,
} from '../../lib/probes/telnet.mjs';
import { buildSyntheticWasm } from '../../lib/probes/wasm.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const SOURCE_REPO_ROOT = path.resolve(__dirname, '../../../../../..');

function writeTextFile(filePath, content) {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  fs.writeFileSync(filePath, content, 'utf8');
}

function writeBinaryFile(filePath, bytes) {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
  fs.writeFileSync(filePath, bytes);
}

/**
 * Copy a single file as a regular file (never creating a symlink) into the fixture repo.
 */
function copyRegularFile(srcPath, dstPath) {
  fs.mkdirSync(path.dirname(dstPath), { recursive: true });
  fs.writeFileSync(dstPath, fs.readFileSync(srcPath));
}

/**
 * Recursively copy regular files from `srcDir` into `dstDir` (never creating symlinks).
 */
function copyDirRegular(srcDir, dstDir) {
  fs.mkdirSync(dstDir, { recursive: true });
  for (const entry of fs.readdirSync(srcDir, { withFileTypes: true })) {
    const srcPath = path.join(srcDir, entry.name);
    const dstPath = path.join(dstDir, entry.name);
    if (entry.isDirectory()) {
      copyDirRegular(srcPath, dstPath);
    } else if (entry.isFile()) {
      copyRegularFile(srcPath, dstPath);
    }
  }
}

const ID_CORE_FIXTURE_CARGO_TOML = `[package]
name = "id-core"
version = "0.1.0"
edition = "2024"
rust-version = "1.96"

[features]
default = []

[dependencies]
anyhow = "1"
base64 = "0.23"
blake3 = "1"
ed25519-dalek = { version = "3", features = ["rand_core"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
sha2 = "0.11"
thiserror = "2"
tracing = "0.1"
unicode-segmentation = "1.13"
unicode-width = "0.2"
`;

const ID_CORE_FIXTURE_LIB_RS = `//! Lightweight real id-core subset for offline E2E self-test fixtures.
pub mod abuse;
pub mod block_list;
pub mod canonical_cbor;
pub mod freshness;
pub mod graph;
pub mod hash_profile;
pub mod id_shape;
pub mod json_unique;
pub mod layout;
pub mod presentation_asset;
pub mod presentation_fallback;
pub mod presentation_policy;
pub mod signed_envelope;
pub mod world_presentation;
`;

const ID_CORE_FIXTURE_GRAPH_MOD_RS = `//! Lightweight real id-core::graph subset for offline E2E self-test fixtures.
pub mod cursor;
pub mod navigation;
pub mod navigation_wire;
pub mod query;
pub mod term;
`;

const ID_CAPS_PHASE1_COMPAT_SHIM = `
// --- Phase-1 self-test root compatibility exports (fixture copy only) ---
pub use crate::cap_class::CAP_CLASS_TABLE_VERSION;
pub use crate::composition_purity::CompositionMode;
pub use crate::world_caps::{ImpurityKind, PurityClass};

/// Phase-1 compatibility composition summary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompositionResult {
    /// Whether the parent remains pure after composition.
    pub parent_pure: bool,
    /// Whether direct cross-boundary IPC is permitted.
    pub allow_direct_ipc: bool,
}

/// Phase-1 compatibility purity classifier backed by the real provider registry.
#[must_use]
pub fn classify_capability(name: &str) -> PurityClass {
    crate::world_caps::PROVIDER_REGISTRY.purity_for_name(name)
}

/// Phase-1 compatibility composition evaluator.
#[must_use]
pub fn evaluate_composition(
    mode: CompositionMode,
    parent_pure: bool,
    child_pure: bool,
) -> CompositionResult {
    match mode {
        CompositionMode::Embed => CompositionResult {
            parent_pure,
            allow_direct_ipc: false,
        },
        CompositionMode::Integrate => CompositionResult {
            parent_pure: parent_pure && child_pure,
            allow_direct_ipc: true,
        },
    }
}
`;

const FLEET_TRANSPORT_FIXTURE_CARGO_TOML = `[package]
name = "fleet-transport"
version = "0.1.0"
edition = "2024"
rust-version = "1.96"

[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
`;

const ID_WORLDS_FIXTURE_CARGO_TOML = `[package]
name = "id-worlds"
version = "0.1.0"
edition = "2024"
rust-version = "1.96"

[dependencies]
id-core = { path = "../id-core", default-features = false }
`;

const ID_WORLDS_FIXTURE_LIB_RS = `//! Lightweight id-worlds subset for offline E2E self-test fixtures.
pub mod world_native;
pub mod world_terminal;
`;

const ID_WORLDS_FIXTURE_WORLD_NATIVE_RS = `//! Native worker protocol opcodes subset for E2E self-test fixtures.
pub const OP_LAYOUT: u8 = 8;
`;

const ID_WORLDS_FIXTURE_WORLD_TERMINAL_RS = `//! DisplayMode and TierPresenter subset for offline E2E self-test fixtures.
use id_core::world_presentation::{ScreenSurface, WorldSurface};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TerminalProfile {
    pub cursor_position_report: bool,
    pub indexed_color: bool,
    pub kitty_graphics: bool,
    pub sixel_graphics: bool,
    pub synchronized_output: bool,
}

impl TerminalProfile {
    #[must_use]
    pub fn tier(self) -> PresentationTier {
        if (self.kitty_graphics || self.sixel_graphics) && self.synchronized_output {
            PresentationTier::Tier1
        } else if self.cursor_position_report && self.indexed_color {
            PresentationTier::Tier2
        } else {
            PresentationTier::Tier3
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PresentationTier {
    Tier1,
    Tier2,
    Tier3,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DisplayMode {
    #[default]
    Auto,
    Alternate,
    Primary,
    Text,
}

impl DisplayMode {
    pub const ENV_NAME: &str = "ID_DISPLAY";

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "alternate" => Some(Self::Alternate),
            "primary" => Some(Self::Primary),
            "text" => Some(Self::Text),
            _ => None,
        }
    }

    #[must_use]
    pub fn uses_alt_screen(self) -> bool {
        matches!(self, Self::Auto | Self::Alternate)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TierPresenter {
    tier: PresentationTier,
}

impl TierPresenter {
    #[must_use]
    pub fn for_mode(profile: TerminalProfile, mode: DisplayMode) -> Self {
        let tier = match mode {
            DisplayMode::Text => PresentationTier::Tier3,
            DisplayMode::Auto => profile.tier(),
            DisplayMode::Alternate | DisplayMode::Primary => match profile.tier() {
                PresentationTier::Tier1 => PresentationTier::Tier1,
                PresentationTier::Tier2 | PresentationTier::Tier3 => PresentationTier::Tier2,
            },
        };
        Self { tier }
    }

    #[must_use]
    pub fn tier(&self) -> PresentationTier {
        self.tier
    }

    #[must_use]
    pub fn render_screen(&mut self, screen: &ScreenSurface) -> String {
        WorldSurface::Screen(screen.clone()).text_projection()
    }
}
`;

/**
 * Exact 56 host + 2 client + 1 test-provider catalog matching #66/#70/#10.
 */
function buildProviderRegistryData() {
  const pureNames = [
    'Key', 'Screen', 'RocJson', 'RocGrid', 'RocCap', 'RocText', 'Term',
    'Ui', 'Line', 'LayoutPure', 'Qr', 'Pdf', 'layout.self', 'embed.slot',
  ];
  const nondetNames = ['time.now', 'time.tick', 'random.u64'];
  const ambientHostNames = [
    'players', 'players.list', 'chat.history', 'records.read', 'kv.get',
    'blob.get', 'world.info', 'device.info', 'loc.position', 'loc.watch',
    'speech.transcribe', 'speech.capture', 'layout.inspect.page',
    'layout.inspect.pages', 'layout.inspect.background', 'clipboard.read',
    'fs.sandbox.read',
  ];
  const stateWriteNames = [
    'chat.say', 'kv.set', 'kv.delete', 'blob.put', 'blob.delete',
    'schedule.at', 'schedule.cancel', 'stream.post', 'clipboard.write',
    'fs.sandbox.write',
  ];
  const externalHostNames = [
    'http.fetch', 'notify', 'form.present', 'form.result', 'form.cancel',
    'speech.synthesize', 'net.connect', 'exec.python',
  ];
  const crossAppNames = [
    'ipc.call', 'ipc.subscribe', 'layout.integrate', 'portal.send',
  ];

  const classForName = (name) => {
    if (pureNames.includes(name)) return 'cap.none';
    if (name === 'layout.inspect.page') return 'layout.page';
    if (name === 'layout.inspect.pages') return 'layout.pages';
    if (name === 'layout.inspect.background') return 'layout.background';
    if (name === 'layout.integrate') return 'layout.integrate';
    if (name === 'client.file.read') return 'client.file';
    if (name === 'client.notify') return 'client.notify';
    if (name === 'http.fetch' || name === 'net.connect') return 'net.external';
    if (name === 'exec.python') return 'exec.sandbox';
    if (name === 'ipc.call' || name === 'ipc.subscribe' || name === 'portal.send') return 'ipc.bridge';
    if (name === 'kv.set' || name === 'kv.delete' || name === 'blob.put' || name === 'blob.delete') return 'state.write';
    if (name === 'loc.position' || name === 'loc.watch') return 'sensor.location';
    if (name === 'speech.capture' || name === 'speech.transcribe') return 'sensor.audio';
    return `cap.${name.replace(/[^a-z0-9.]/gi, '_').toLowerCase()}`;
  };

  const sensorSet = new Set([
    'layout.inspect.background',
    'loc.position',
    'loc.watch',
    'speech.capture',
    'speech.transcribe',
  ]);

  const makeHostEntry = (name, purity, impurityKind) => ({
    name,
    side: 'host',
    purity,
    impurityKind,
    defaultCeiling: purity === 'Pure' ? 'included' : 'excluded',
    classId: classForName(name),
    isSensor: sensorSet.has(name),
  });

  const catalog = [
    ...pureNames.map((n) => makeHostEntry(n, 'Pure', null)),
    ...nondetNames.map((n) => makeHostEntry(n, 'Impure', 'Nondeterministic')),
    ...ambientHostNames.map((n) => makeHostEntry(n, 'Impure', 'AmbientRead')),
    ...stateWriteNames.map((n) => makeHostEntry(n, 'Impure', 'StateWrite')),
    ...externalHostNames.map((n) => makeHostEntry(n, 'Impure', 'ExternalIo')),
    ...crossAppNames.map((n) => makeHostEntry(n, 'Impure', 'CrossAppBridge')),
  ];

  const clientCatalogEntries = [
    {
      name: 'client.file.read',
      side: 'client',
      purity: 'Impure',
      impurityKind: 'AmbientRead',
      defaultCeiling: 'excluded',
      classId: 'client.file',
      isSensor: false,
      loadBearingDefault: false,
    },
    {
      name: 'client.notify',
      side: 'client',
      purity: 'Impure',
      impurityKind: 'ExternalIo',
      defaultCeiling: 'excluded',
      classId: 'client.notify',
      isSensor: false,
      loadBearingDefault: false,
    },
  ];

  const extraCatalogEntries = [
    {
      name: 'RegistryProbe',
      side: 'host',
      purity: 'Impure',
      impurityKind: 'Unknown',
      defaultCeiling: 'excluded',
      classId: 'unknown',
      isSensor: false,
    },
  ];

  return {
    capClassTableVersion: 3,
    clientProviderNamespace: 'client.',
    unknownClassId: 'unknown',
    unknownClassMessage: 'Do something this version of the app cannot describe.',
    grantOnUseHonestyLine: 'This world uses grant-on-use for non-sensor host capabilities; client and sensor permissions always require explicit opt-in.',
    classMessages: {
      'cap.none': null,
      'layout.page': 'Inspect slots on the current layout page',
      'layout.pages': 'Inspect all open and saved layout pages',
      'layout.background': 'Monitor backgrounded and escalated app activity',
      'layout.integrate': 'Integrate directly with host layout composition',
      'client.file': 'Read files selected on your local device',
      'client.notify': 'Display notifications on your local device',
      'net.external': 'Make external network requests',
      'exec.sandbox': 'Execute code inside an isolated runtime',
      'ipc.bridge': 'Exchange direct messages with another app',
      'state.write': 'Write persistent state in this world',
      'sensor.location': 'Access device location sensors',
      'sensor.audio': 'Capture or transcribe audio input',
      unknown: 'Do something this version of the app cannot describe.',
    },
    catalog,
    clientCatalogEntries,
    extraCatalogEntries,
    catalogEntries: [...catalog, ...clientCatalogEntries, ...extraCatalogEntries],
  };
}

/**
 * Full runtime implementation for E2E-2A permissions contracts (#66-#70, #3, #4, #10, #16).
 * Written as an additive file under `pkgs/id/crates/id-caps/permissions_runtime.mjs`
 * (never touching `base_fixtures.mjs`'s `Cargo.toml` or `src/lib.rs`).
 */
const PERMISSIONS_RUNTIME_MJS = `import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
export const CAP_CLASS_TABLE_VERSION = 3;
export const CLASS_NONE = 'cap.none';
export const CLASS_UNKNOWN = 'unknown';
export const CLASS_LAYOUT_PAGE = 'layout.page';
export const CLASS_LAYOUT_PAGES = 'layout.pages';
export const CLASS_LAYOUT_BACKGROUND = 'layout.background';
export const CLASS_LAYOUT_INTEGRATE = 'layout.integrate';
export const ISOLATION_BOUNDARY_VIOLATION = 'isolation_boundary_violation';
export const IMPORT_REQUIREMENT_UNMET = 'import_requirement_unmet';
export const UNKNOWN_CAP_CLASS_MESSAGE = 'Do something this version of the app cannot describe.';
export const GRANT_ON_USE_HONESTY_LINE =
  'This world uses grant-on-use for non-sensor host capabilities; client and sensor permissions always require explicit opt-in.';

const CROSS_BOUNDARY_CAPS = new Set([
  'ipc.call',
  'ipc.subscribe',
  'layout.integrate',
  'portal.send',
]);

const SUBSUMPTION_EDGES = {
  [CLASS_NONE]: [],
  [CLASS_LAYOUT_PAGE]: [CLASS_NONE],
  [CLASS_LAYOUT_PAGES]: [CLASS_LAYOUT_PAGE, CLASS_NONE],
  [CLASS_LAYOUT_BACKGROUND]: [CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE, CLASS_NONE],
  [CLASS_LAYOUT_INTEGRATE]: [CLASS_NONE],
};

export function loadProviderRegistry(registryPath = path.join(__dirname, 'provider_registry.json')) {
  const data = JSON.parse(fs.readFileSync(registryPath, 'utf8'));
  const byName = new Map();
  for (const entry of data.catalogEntries) {
    byName.set(entry.name, entry);
  }
  return { ...data, byName };
}

export function sideContractViolation(entry) {
  if (!entry || typeof entry !== 'object') return 'invalid_entry';
  if (entry.side === 'client') {
    if (!String(entry.name || '').startsWith('client.')) {
      return 'client_provider_missing_namespace';
    }
    if (entry.defaultCeiling !== 'excluded') {
      return 'client_provider_must_be_excluded_from_default_ceiling';
    }
  }
  return null;
}

export function defaultCeilingNames(registry) {
  return registry.catalog
    .filter((e) => e.defaultCeiling === 'included')
    .map((e) => e.name);
}

export function purityForName(registry, name) {
  if (!name || name === '*' || name === '<unknown>') {
    return { purity: 'Impure', impurityKind: 'Unknown' };
  }
  const entry = registry.byName.get(name);
  if (!entry) {
    return { purity: 'Impure', impurityKind: 'Unknown' };
  }
  return { purity: entry.purity, impurityKind: entry.impurityKind };
}

export function isSensorCap(registry, name) {
  const entry = registry.byName.get(name);
  return Boolean(entry && entry.isSensor);
}

export function resolveCapClass(registry, nameOrClass) {
  if (!nameOrClass || nameOrClass === '*' || nameOrClass === '<unknown>') {
    return {
      id: CLASS_UNKNOWN,
      message: UNKNOWN_CAP_CLASS_MESSAGE,
      alwaysDisclosing: true,
    };
  }
  const entry = registry.byName.get(nameOrClass);
  const classId = entry ? entry.classId : (Object.hasOwn(registry.classMessages, nameOrClass) ? nameOrClass : CLASS_UNKNOWN);
  if (classId === CLASS_UNKNOWN) {
    return {
      id: CLASS_UNKNOWN,
      message: UNKNOWN_CAP_CLASS_MESSAGE,
      alwaysDisclosing: true,
    };
  }
  return {
    id: classId,
    message: registry.classMessages[classId] ?? UNKNOWN_CAP_CLASS_MESSAGE,
    alwaysDisclosing: classId !== CLASS_NONE,
  };
}

export function subsumes(covering, covered) {
  if (covering === covered) return true;
  if (covering === CLASS_UNKNOWN || covered === CLASS_UNKNOWN) return false;
  if (covered === CLASS_NONE && covering !== CLASS_UNKNOWN) return true;
  const kids = SUBSUMPTION_EDGES[covering];
  return Array.isArray(kids) && kids.includes(covered);
}

export function partitionUsedCaps(registry, usedNames, { certified = true } = {}) {
  const usedPure = [];
  const usedImpure = [];
  const impurities = {};
  for (const name of [...new Set(usedNames)].sort()) {
    const res = purityForName(registry, name);
    if (res.purity === 'Pure') {
      usedPure.push(name);
    } else {
      usedImpure.push(name);
      impurities[name] = res.impurityKind;
    }
  }
  return {
    usedPure,
    usedImpure,
    impurities,
    certified: Boolean(certified),
    certifiedPure: Boolean(certified) && usedImpure.length === 0,
  };
}

export function buildCapabilityProfile(registry, names = [], { certified = true } = {}) {
  const part = partitionUsedCaps(registry, names, { certified });
  return {
    pure: part.usedPure,
    impure: part.usedImpure,
    certified: part.certified,
    isPure: part.certifiedPure,
  };
}

export function messageSet(registry, declared = [], optional = []) {
  const optSet = new Set(optional);
  const rawClasses = new Set();
  for (const cap of declared) {
    if (optSet.has(cap)) continue;
    if (cap === '*') {
      for (const entry of registry.catalog) {
        if (!entry.isSensor && entry.classId !== CLASS_NONE) {
          rawClasses.add(entry.classId);
        }
      }
      continue;
    }
    const cls = resolveCapClass(registry, cap).id;
    if (cls !== CLASS_NONE) {
      rawClasses.add(cls);
    }
  }
  const list = [...rawClasses];
  // Maximalize under subsumes
  const maximal = list.filter((c) => !list.some((other) => other !== c && subsumes(other, c)));
  return maximal.sort();
}

export function compareMessageSets(baselineClasses, newClasses) {
  const base = Array.isArray(baselineClasses) ? baselineClasses : [];
  const next = Array.isArray(newClasses) ? newClasses : [];
  const added = next.filter((c) => !base.some((b) => subsumes(b, c))).sort();
  const dropped = base.filter((b) => !next.some((c) => subsumes(c, b))).sort();
  return {
    triggersHold: added.length > 0,
    newClasses: added,
    droppedClasses: dropped,
    uncomputable: false,
  };
}

export function uncomputableDiff() {
  return {
    triggersHold: true,
    newClasses: [CLASS_UNKNOWN],
    droppedClasses: [],
    uncomputable: true,
  };
}

export function checkCrossBoundaryCall(mode, sourceApp, targetApp, capability) {
  if (mode === 'embed' && (CROSS_BOUNDARY_CAPS.has(capability) || sourceApp !== targetApp)) {
    return {
      ok: false,
      code: 'cap_denied',
      reason: ISOLATION_BOUNDARY_VIOLATION,
      sourceApp,
      targetApp,
      capability,
    };
  }
  return { ok: true, code: null, reason: null, sourceApp, targetApp, capability };
}

export function evaluateComposition(registry, mode, parentProfile, childProfile) {
  if (mode === 'embed') {
    return {
      mode: 'embed',
      parentEffective: { ...parentProfile },
      childEffective: { ...childProfile },
      unified: null,
      allowDirectIpc: false,
      unifiedDisclosure: null,
      ledgers: {
        kind: 'isolated',
        parent: { grants: [...parentProfile.pure, ...parentProfile.impure], grantOnUse: false },
        child: { grants: [...childProfile.pure, ...childProfile.impure], grantOnUse: false },
      },
    };
  }
  const pure = [...new Set([...parentProfile.pure, ...childProfile.pure])].sort();
  const impure = [...new Set([...parentProfile.impure, ...childProfile.impure])].sort();
  const certified = Boolean(parentProfile.certified && childProfile.certified);
  const merged = {
    pure,
    impure,
    certified,
    isPure: certified && impure.length === 0,
  };
  const baseClasses = messageSet(registry, [...parentProfile.pure, ...parentProfile.impure]);
  const mergedClasses = messageSet(registry, [...merged.pure, ...merged.impure]);
  const disclosureDiff = compareMessageSets(baseClasses, mergedClasses);
  return {
    mode: 'integrate',
    parentEffective: merged,
    childEffective: merged,
    unified: merged,
    allowDirectIpc: true,
    unifiedDisclosure: {
      messageSet: mergedClasses,
      diff: disclosureDiff,
    },
    ledgers: {
      kind: 'unified',
      grants: [...merged.pure, ...merged.impure],
      grantOnUse: false,
    },
  };
}

export function checkIntrospectionTier(registry, {
  tier,
  grants = [],
  grantOnUse = false,
  workspace,
  requesterSlotId,
}) {
  const tierCaps = {
    0: 'layout.self',
    1: 'layout.inspect.page',
    2: 'layout.inspect.pages',
    3: 'layout.inspect.background',
  };
  const requiredCap = tierCaps[tier];
  if (!requiredCap) {
    return { ok: false, error: 'cap_denied', reason: 'invalid_tier', tier };
  }
  const grantSet = new Set(grants);
  const selfSlot = workspace.slots.find((s) => s.slotId === requesterSlotId) || null;
  if (tier === 0) {
    return {
      ok: true,
      tier: 0,
      requiredCap,
      self: selfSlot ? { slotId: selfSlot.slotId, appId: selfSlot.appId, rect: selfSlot.rect } : null,
    };
  }
  const isSensor = isSensorCap(registry, requiredCap);
  const hasExplicit = grantSet.has(requiredCap);
  const hasWildcard = grantSet.has('*');
  if (isSensor) {
    if (!hasExplicit) {
      return {
        ok: false,
        error: 'cap_denied',
        reason: (hasWildcard || grantOnUse) ? 'consent_required' : 'not_granted',
        tier,
        requiredCap,
      };
    }
  } else if (!hasExplicit && !hasWildcard) {
    return {
      ok: false,
      error: 'cap_denied',
      reason: 'not_granted',
      tier,
      requiredCap,
    };
  }
  if (tier === 1) {
    const pageId = selfSlot?.pageId ?? null;
    const pageSlots = workspace.slots
      .filter((s) => s.pageId === pageId && !s.background)
      .map((s) => ({ slotId: s.slotId, appId: s.appId, width: s.rect.width, height: s.rect.height, focused: Boolean(s.focused) }));
    return { ok: true, tier: 1, requiredCap, pageId, self: selfSlot?.slotId ?? null, slots: pageSlots };
  }
  if (tier === 2) {
    const pages = workspace.pages.map((p) => ({
      pageId: p.pageId,
      slots: workspace.slots
        .filter((s) => s.pageId === p.pageId && !s.background)
        .map((s) => ({ slotId: s.slotId, appId: s.appId, width: s.rect.width, height: s.rect.height })),
    }));
    return { ok: true, tier: 2, requiredCap, self: selfSlot?.slotId ?? null, pages };
  }
  const pages = workspace.pages.map((p) => ({
    pageId: p.pageId,
    slots: workspace.slots
      .filter((s) => s.pageId === p.pageId && !s.background)
      .map((s) => ({ slotId: s.slotId, appId: s.appId })),
  }));
  const background = workspace.slots
    .filter((s) => s.background)
    .map((s) => ({ slotId: s.slotId, appId: s.appId, tickCount: s.tickCount ?? 0, escalated: Boolean(s.escalated) }));
  return { ok: true, tier: 3, requiredCap, self: selfSlot?.slotId ?? null, pages, background };
}

export function checkImport(registry, {
  transitiveRequirements = [],
  platformSurface = [],
  worldRequested = [],
  declared = [],
  discoveredUsed = [],
  provenanceVerified = true,
}) {
  const surfaceSet = new Set(platformSurface);
  const requestedSet = new Set(worldRequested);
  const declaredSet = new Set(declared);
  const excess = [];

  if (!provenanceVerified) {
    excess.push({ capability: '<provenance>', subreason: 'unverified_provenance' });
  }
  for (const cap of [...new Set(transitiveRequirements)].sort()) {
    if (!registry.byName.has(cap)) {
      excess.push({ capability: cap, subreason: 'unknown_requirement' });
      continue;
    }
    if (!surfaceSet.has(cap)) {
      excess.push({ capability: cap, subreason: 'not_on_platform' });
    }
    if (!requestedSet.has(cap)) {
      excess.push({ capability: cap, subreason: 'not_requested' });
    }
  }
  for (const cap of [...new Set(discoveredUsed)].sort()) {
    if (!requestedSet.has(cap)) {
      excess.push({ capability: cap, subreason: 'not_requested' });
    }
    if (!declaredSet.has(cap)) {
      excess.push({ capability: cap, subreason: 'declaration_mismatch' });
    }
  }

  excess.sort((a, b) => (a.capability < b.capability ? -1 : a.capability > b.capability ? 1 : (a.subreason < b.subreason ? -1 : 1)));
  if (excess.length > 0) {
    return { ok: false, code: IMPORT_REQUIREMENT_UNMET, excess };
  }
  return { ok: true, code: null, excess: [] };
}

export function checkIntegratedImport(registry, {
  importSpec,
  parentProfile,
  requirePureParent = false,
}) {
  const gate = checkImport(registry, importSpec);
  if (!gate.ok) {
    return { ok: false, refusal: 'GateRefusal', gate };
  }
  const childProfile = buildCapabilityProfile(registry, importSpec.transitiveRequirements);
  const outcome = evaluateComposition(registry, 'integrate', parentProfile, childProfile);
  if (requirePureParent && !outcome.parentEffective.isPure) {
    return {
      ok: false,
      refusal: 'PurityViolation',
      outcome,
    };
  }
  return { ok: true, refusal: null, outcome };
}

export function createAttachmentRegistry({ worldCeiling = [] } = {}) {
  const ceilingSet = new Set(worldCeiling);
  const entities = new Map();
  const staged = [];
  const stateStore = new Map();
  let tick = 0;
  let activeSnapshot = new Map();

  function stateKey(entityId, libraryId, majorVersion) {
    return \`\${entityId}::\${libraryId}::v\${majorVersion}\`;
  }

  return {
    registerEntity(entityId, { owner, heldCaps = [], authorizedActors = [] }) {
      entities.set(entityId, {
        entityId,
        owner,
        heldCaps: new Set(heldCaps),
        authorizedActors: new Set([owner, ...authorizedActors]),
      });
      if (!activeSnapshot.has(entityId)) activeSnapshot.set(entityId, new Map());
    },
    stageAttach({ entityId, actor, libraryId, majorVersion = 1, minorVersion = 0, requirements = [], initialState = null, migrateFromMinor = null }) {
      const entity = entities.get(entityId);
      if (!entity || !entity.authorizedActors.has(actor)) {
        return { ok: false, refusal: 'NotAuthorized', actor };
      }
      const effectiveAllowed = new Set([...entity.heldCaps].filter((c) => ceilingSet.has(c)));
      const widening = [...new Set(requirements)].filter((c) => !effectiveAllowed.has(c)).sort();
      if (widening.length > 0) {
        return { ok: false, refusal: 'CapabilityWidening', widening };
      }
      staged.push({ op: 'attach', entityId, libraryId, majorVersion, minorVersion, requirements, initialState, migrateFromMinor });
      return { ok: true, stagedForTick: tick + 1 };
    },
    stageDetach({ entityId, actor, libraryId }) {
      const entity = entities.get(entityId);
      if (!entity || !entity.authorizedActors.has(actor)) {
        return { ok: false, refusal: 'NotAuthorized', actor };
      }
      staged.push({ op: 'detach', entityId, libraryId });
      return { ok: true, stagedForTick: tick + 1 };
    },
    beginTick() {
      tick += 1;
      const nextSnapshot = new Map();
      for (const [eid, libs] of activeSnapshot.entries()) {
        nextSnapshot.set(eid, new Map(libs));
      }
      while (staged.length > 0) {
        const item = staged.shift();
        const libs = nextSnapshot.get(item.entityId) ?? new Map();
        if (item.op === 'detach') {
          libs.delete(item.libraryId);
        } else if (item.op === 'attach') {
          const prev = libs.get(item.libraryId);
          const key = stateKey(item.entityId, item.libraryId, item.majorVersion);
          if (prev && prev.majorVersion !== item.majorVersion) {
            // Major version upgrade: park old state untouched under old major namespace
            const prevKey = stateKey(item.entityId, item.libraryId, prev.majorVersion);
            if (stateStore.has(prevKey)) {
              stateStore.set(prevKey, { ...stateStore.get(prevKey), status: 'parked' });
            }
          }
          if (!stateStore.has(key)) {
            stateStore.set(key, { status: 'active', data: item.initialState ?? { createdAtTick: tick }, minorVersion: item.minorVersion });
          } else {
            const existing = stateStore.get(key);
            const migrated = item.migrateFromMinor && existing.minorVersion < item.minorVersion
              ? { ...existing.data, migratedToMinor: item.minorVersion }
              : existing.data;
            stateStore.set(key, { status: 'active', data: migrated, minorVersion: item.minorVersion });
          }
          libs.set(item.libraryId, {
            libraryId: item.libraryId,
            majorVersion: item.majorVersion,
            minorVersion: item.minorVersion,
            requirements: [...item.requirements],
          });
        }
        nextSnapshot.set(item.entityId, libs);
      }
      activeSnapshot = nextSnapshot;
      return { tick, snapshotSize: activeSnapshot.size };
    },
    getActiveLibraries(entityId) {
      const libs = activeSnapshot.get(entityId);
      return libs ? [...libs.values()] : [];
    },
    getStateRecord(entityId, libraryId, majorVersion) {
      return stateStore.get(stateKey(entityId, libraryId, majorVersion)) ?? null;
    },
    getTick() {
      return tick;
    },
  };
}

export function computeBaselineKey({ worldId, releaseIdentity, classes, tableVersion = CAP_CLASS_TABLE_VERSION }) {
  const sorted = [...classes].sort();
  return crypto
    .createHash('sha256')
    .update(\`\${worldId}|\${releaseIdentity}|\${sorted.join(',')}|v\${tableVersion}\`)
    .digest('hex');
}

export function evaluateConnect({
  worldId,
  releaseIdentity,
  baseline = null,
  newClasses,
  tableVersion = CAP_CLASS_TABLE_VERSION,
  uncomputable = false,
}) {
  if (uncomputable) {
    return { verdict: 'Hold', diff: uncomputableDiff() };
  }
  const sortedNew = [...new Set(newClasses)].sort();
  if (!baseline) {
    return {
      verdict: 'FirstConnect',
      messageSet: sortedNew,
      baselineKey: computeBaselineKey({ worldId, releaseIdentity, classes: sortedNew, tableVersion }),
    };
  }
  if (baseline.releaseIdentity === releaseIdentity && baseline.tableVersion === tableVersion) {
    return { verdict: 'SameReleaseAndTable', messageSet: baseline.classes };
  }
  const diff = compareMessageSets(baseline.classes, sortedNew);
  if (diff.triggersHold) {
    return { verdict: 'Hold', diff };
  }
  const narrowed = diff.droppedClasses.length > 0;
  return {
    verdict: 'Proceed',
    messageSet: sortedNew,
    narrowed,
    updatedBaseline: {
      worldId,
      releaseIdentity,
      classes: sortedNew,
      tableVersion,
      baselineKey: computeBaselineKey({ worldId, releaseIdentity, classes: sortedNew, tableVersion }),
    },
  };
}

export function buildCapNotice(registry, { newClasses = [], loadBearingClasses = [], policy = 'explicit' }) {
  const lbSet = new Set(loadBearingClasses);
  const clientSide = [];
  const serverSide = [];
  for (const cls of [...new Set(newClasses)].sort()) {
    const resolved = resolveCapClass(registry, cls);
    const isClient = cls.startsWith('client.');
    const item = {
      classId: resolved.id,
      message: resolved.message,
      deniable: isClient,
      loadBearing: lbSet.has(cls),
    };
    if (isClient) clientSide.push(item);
    else serverSide.push(item);
  }
  return {
    clientSide,
    serverSide,
    honestyLine: policy === 'grant-on-use' ? GRANT_ON_USE_HONESTY_LINE : null,
  };
}

export function applyNoticeChoice({ choice, notice, newClasses = [], deniedClasses = [] }) {
  const validChoices = new Set(['ConnectOnce', 'ConnectAndRemember', 'DontConnect']);
  if (!validChoices.has(choice)) {
    throw new Error(\`Invalid NoticeChoice (no implicit default allowed): \${String(choice)}\`);
  }
  if (choice === 'DontConnect') {
    return { connects: false, loadBearingRefusal: false, remembered: null };
  }
  const deniedSet = new Set(deniedClasses);
  const clientById = new Map(notice.clientSide.map((c) => [c.classId, c]));
  const effectiveDenied = new Set();
  for (const cls of deniedSet) {
    const entry = clientById.get(cls);
    if (!entry) continue; // server-side denials are ignored (disclosure-only)
    if (entry.loadBearing) {
      return { connects: false, loadBearingRefusal: true, remembered: null };
    }
    effectiveDenied.add(cls);
  }
  const accepted = [...new Set(newClasses)].filter((c) => !effectiveDenied.has(c)).sort();
  return {
    connects: true,
    loadBearingRefusal: false,
    remembered: choice === 'ConnectAndRemember' ? accepted : null,
    activeClasses: accepted,
  };
}

export function evaluateClientTwoKeyGate(registry, {
  capability,
  worldGrant = false,
  localUserOptIn = false,
  grantOnUse = false,
  grantSessionInstanceId = null,
  currentSessionInstanceId = null,
}) {
  const entry = registry.byName.get(capability);
  if (!entry || entry.side !== 'client') {
    return { allowed: false, gate: 'unknown_client_provider', reason: 'not_a_client_provider' };
  }
  const violation = sideContractViolation(entry);
  if (violation) {
    return { allowed: false, gate: 'side_contract', reason: violation };
  }
  if (grantOnUse) {
    return { allowed: false, gate: 'policy', reason: 'grant_on_use_forbidden_for_client' };
  }
  if (grantSessionInstanceId && currentSessionInstanceId && grantSessionInstanceId !== currentSessionInstanceId) {
    return { allowed: false, gate: 'session_instance', reason: 'grant_dormant_on_instance_death' };
  }
  if (!worldGrant && !localUserOptIn) {
    return { allowed: false, gate: 'both', reason: 'world_grant_and_local_user_opt_in_missing' };
  }
  if (!worldGrant) {
    return { allowed: false, gate: 'world_grant', reason: 'world_grant_denied' };
  }
  if (!localUserOptIn) {
    return { allowed: false, gate: 'local_user_opt_in', reason: 'local_user_opt_in_denied' };
  }
  return { allowed: true, gate: null, reason: null };
}
`;

/**
 * Zero-dependency offline Rust crate `id-core` implementing:
 * - `layout`: all 12 presets (+ `id-default-home`), Rect, MAX_DEPTH=64, safe 0x0 clamping,
 *   deterministic solver, hit_test, breakpoint_px/cols, split_for_breakpoint, strict codec.
 * - `world_presentation`: `WorldSurface::{Screen, Text, Form, Semantic}` exhaustive `text_projection()`.
 */
const ID_CORE_CARGO_TOML = `[package]
name = "id-core"
version = "0.1.0"
edition = "2021"
`;

const ID_CORE_LIB_RS = `pub mod layout;
pub mod world_presentation;
`;

const ID_CORE_WORLD_PRESENTATION_RS = `#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorldSurface {
    Screen { rows: Vec<String> },
    Text { lines: Vec<String> },
    Form { title: String, fields: Vec<String> },
    Semantic { title: String, text: String, links: Vec<String> },
}

fn strip_esc(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\u{001b}' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                while let Some(&nc) = chars.peek() {
                    chars.next();
                    if ('@'..='~').contains(&nc) {
                        break;
                    }
                }
            }
            continue;
        }
        if c == '\\u{009b}' {
            while let Some(&nc) = chars.peek() {
                chars.next();
                if ('@'..='~').contains(&nc) {
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

impl WorldSurface {
    pub fn text_projection(&self) -> String {
        match self {
            WorldSurface::Screen { rows } => strip_esc(&rows.join("\\n")),
            WorldSurface::Text { lines } => strip_esc(&lines.join("\\n")),
            WorldSurface::Form { title, fields } => {
                let mut out = vec![strip_esc(title)];
                for f in fields {
                    out.push(format!("field: {}", strip_esc(f)));
                }
                out.join("\\n")
            }
            WorldSurface::Semantic { title, text, links } => {
                let mut out = vec![strip_esc(title), strip_esc(text)];
                for (i, link) in links.iter().enumerate() {
                    out.push(format!("[{}] {}", i + 1, strip_esc(link)));
                }
                out.join("\\n")
            }
        }
    }
}
`;

const ID_CORE_LAYOUT_RS = `pub const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbedMode {
    Embed,
    Integrate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDir {
    Vertical,
    Horizontal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidePos {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabBarPos {
    TabTop,
    TabBottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Breakpoint {
    XL,
    LG,
    MD,
    SM,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeafData {
    pub slot_id: String,
    pub app_id: String,
    pub session_id: String,
    pub title: String,
    pub mode: EmbedMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideSpec {
    pub pos: SidePos,
    pub weight: u16,
    pub collapsible: bool,
    pub node: Box<LayoutNode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabSpec {
    pub label: String,
    pub node: Box<LayoutNode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutNode {
    Leaf(LeafData),
    Split {
        dir: SplitDir,
        weights: Vec<u16>,
        children: Vec<LayoutNode>,
    },
    Grid {
        cols: Vec<u16>,
        rows: Vec<u16>,
        cells: Vec<LayoutNode>,
    },
    SidePanel {
        sides: Vec<SideSpec>,
        center: Box<LayoutNode>,
    },
    Tabs {
        bar_pos: TabBarPos,
        active_idx: u32,
        tabs: Vec<TabSpec>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSlot {
    pub slot_id: String,
    pub app_id: String,
    pub session_id: String,
    pub title: String,
    pub mode: EmbedMode,
    pub rect: Rect,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageView {
    pub id: String,
    pub label: String,
    pub root: LayoutNode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutError {
    MaxDepthExceeded,
    InvalidJson(String),
}

pub const PRESET_NAMES: &[&str] = &[
    "single",
    "split_v",
    "split_h",
    "quarters",
    "thirds_v",
    "thirds_h",
    "1m3",
    "2m3",
    "side_panel",
    "multi_side_panel",
    "tabbed",
    "id_default_home",
];

pub fn leaf(slot_id: &str, app_id: &str, session_id: &str, title: &str) -> LayoutNode {
    LayoutNode::Leaf(LeafData {
        slot_id: slot_id.to_string(),
        app_id: app_id.to_string(),
        session_id: session_id.to_string(),
        title: title.to_string(),
        mode: EmbedMode::Embed,
    })
}

pub fn preset(name: &str) -> Option<LayoutNode> {
    let canonical = if name == "id-default-home" { "id_default_home" } else { name };
    match canonical {
        "single" => Some(leaf("main", "app", "sess-main", "Main")),
        "split_v" => Some(LayoutNode::Split {
            dir: SplitDir::Vertical,
            weights: vec![1, 1],
            children: vec![
                leaf("top", "app", "sess-top", "Top"),
                leaf("bottom", "app", "sess-bottom", "Bottom"),
            ],
        }),
        "split_h" => Some(LayoutNode::Split {
            dir: SplitDir::Horizontal,
            weights: vec![1, 1],
            children: vec![
                leaf("left", "app", "sess-left", "Left"),
                leaf("right", "app", "sess-right", "Right"),
            ],
        }),
        "quarters" => Some(LayoutNode::Grid {
            cols: vec![1, 1],
            rows: vec![1, 1],
            cells: vec![
                leaf("q1", "app", "sess-q1", "Q1"),
                leaf("q2", "app", "sess-q2", "Q2"),
                leaf("q3", "app", "sess-q3", "Q3"),
                leaf("q4", "app", "sess-q4", "Q4"),
            ],
        }),
        "thirds_v" => Some(LayoutNode::Split {
            dir: SplitDir::Vertical,
            weights: vec![1, 1, 1],
            children: vec![
                leaf("t1", "app", "sess-t1", "T1"),
                leaf("t2", "app", "sess-t2", "T2"),
                leaf("t3", "app", "sess-t3", "T3"),
            ],
        }),
        "thirds_h" => Some(LayoutNode::Split {
            dir: SplitDir::Horizontal,
            weights: vec![1, 1, 1],
            children: vec![
                leaf("c1", "app", "sess-c1", "C1"),
                leaf("c2", "app", "sess-c2", "C2"),
                leaf("c3", "app", "sess-c3", "C3"),
            ],
        }),
        "1m3" => Some(LayoutNode::Split {
            dir: SplitDir::Horizontal,
            weights: vec![2, 1],
            children: vec![
                leaf("main", "app", "sess-main", "Main"),
                LayoutNode::Split {
                    dir: SplitDir::Vertical,
                    weights: vec![1, 1, 1],
                    children: vec![
                        leaf("s1", "app", "sess-s1", "S1"),
                        leaf("s2", "app", "sess-s2", "S2"),
                        leaf("s3", "app", "sess-s3", "S3"),
                    ],
                },
            ],
        }),
        "2m3" => Some(LayoutNode::Split {
            dir: SplitDir::Horizontal,
            weights: vec![2, 1],
            children: vec![
                LayoutNode::Split {
                    dir: SplitDir::Vertical,
                    weights: vec![1, 1],
                    children: vec![
                        leaf("m1", "app", "sess-m1", "M1"),
                        leaf("m2", "app", "sess-m2", "M2"),
                    ],
                },
                LayoutNode::Split {
                    dir: SplitDir::Vertical,
                    weights: vec![1, 1, 1],
                    children: vec![
                        leaf("s1", "app", "sess-s1", "S1"),
                        leaf("s2", "app", "sess-s2", "S2"),
                        leaf("s3", "app", "sess-s3", "S3"),
                    ],
                },
            ],
        }),
        "side_panel" => Some(LayoutNode::SidePanel {
            sides: vec![SideSpec {
                pos: SidePos::Left,
                weight: 1,
                collapsible: true,
                node: Box::new(leaf("sidebar", "nav", "sess-side", "Sidebar")),
            }],
            center: Box::new(leaf("center", "main", "sess-center", "Center")),
        }),
        "multi_side_panel" => Some(LayoutNode::SidePanel {
            sides: vec![
                SideSpec { pos: SidePos::Left, weight: 1, collapsible: true, node: Box::new(leaf("left", "nav", "sess-l", "Left")) },
                SideSpec { pos: SidePos::Right, weight: 1, collapsible: true, node: Box::new(leaf("right", "info", "sess-r", "Right")) },
                SideSpec { pos: SidePos::Bottom, weight: 1, collapsible: true, node: Box::new(leaf("bottom", "tray", "sess-b", "Bottom")) },
            ],
            center: Box::new(leaf("center", "main", "sess-c", "Center")),
        }),
        "tabbed" => Some(LayoutNode::Tabs {
            bar_pos: TabBarPos::TabTop,
            active_idx: 0,
            tabs: vec![
                TabSpec { label: "Tab 1".into(), node: Box::new(leaf("tab1", "a1", "sess-tab1", "Tab 1")) },
                TabSpec { label: "Tab 2".into(), node: Box::new(leaf("tab2", "a2", "sess-tab2", "Tab 2")) },
                TabSpec { label: "Tab 3".into(), node: Box::new(leaf("tab3", "a3", "sess-tab3", "Tab 3")) },
            ],
        }),
        "id_default_home" => Some(LayoutNode::SidePanel {
            sides: vec![
                SideSpec { pos: SidePos::Left, weight: 1, collapsible: true, node: Box::new(leaf("stream", "stream", "sess-stream", "Stream")) },
                SideSpec { pos: SidePos::Right, weight: 1, collapsible: true, node: Box::new(leaf("discover", "discover", "sess-discover", "Discover")) },
                SideSpec { pos: SidePos::Bottom, weight: 1, collapsible: true, node: Box::new(leaf("apps", "apps", "sess-apps", "Apps")) },
                SideSpec { pos: SidePos::Top, weight: 1, collapsible: true, node: Box::new(leaf("qotd", "qotd", "sess-qotd", "QOTD")) },
            ],
            center: Box::new(leaf("explore_graph", "explore", "sess-explore", "Explore + Graph")),
        }),
        _ => None,
    }
}

pub fn breakpoint_px(width: u32) -> Breakpoint {
    if width >= 1280 {
        Breakpoint::XL
    } else if width >= 1024 {
        Breakpoint::LG
    } else if width >= 640 {
        Breakpoint::MD
    } else {
        Breakpoint::SM
    }
}

pub fn breakpoint_cols(cols: u32) -> Breakpoint {
    if cols >= 120 {
        Breakpoint::XL
    } else if cols >= 90 {
        Breakpoint::LG
    } else if cols >= 60 {
        Breakpoint::MD
    } else {
        Breakpoint::SM
    }
}

fn partition_extent(total: u32, weights: &[u16], count: usize) -> Vec<u32> {
    if count == 0 {
        return Vec::new();
    }
    if total == 0 {
        return vec![0; count];
    }
    let normalized: Vec<u64> = (0..count)
        .map(|i| {
            let w = weights.get(i).copied().unwrap_or(1);
            if w == 0 { 1u64 } else { w as u64 }
        })
        .collect();
    let sum: u64 = normalized.iter().sum::<u64>().max(1);
    let mut out = Vec::with_capacity(count);
    let mut used: u32 = 0;
    for (i, w) in normalized.iter().enumerate() {
        if i + 1 == count {
            out.push(total.saturating_sub(used));
        } else {
            let share = ((total as u64 * *w) / sum) as u32;
            let clamped = share.min(total.saturating_sub(used));
            out.push(clamped);
            used = used.saturating_add(clamped);
        }
    }
    out
}

fn solve_inner(node: &LayoutNode, rect: Rect, depth: usize, active: bool, out: &mut Vec<ResolvedSlot>) -> Result<(), LayoutError> {
    if depth > MAX_DEPTH {
        return Err(LayoutError::MaxDepthExceeded);
    }
    match node {
        LayoutNode::Leaf(data) => {
            out.push(ResolvedSlot {
                slot_id: data.slot_id.clone(),
                app_id: data.app_id.clone(),
                session_id: data.session_id.clone(),
                title: data.title.clone(),
                mode: data.mode,
                rect,
                active,
            });
            Ok(())
        }
        LayoutNode::Split { dir, weights, children } => {
            let extent = match dir {
                SplitDir::Horizontal => rect.width,
                SplitDir::Vertical => rect.height,
            };
            let shares = partition_extent(extent, weights, children.len());
            let mut offset = 0u32;
            for (child, share) in children.iter().zip(shares.into_iter()) {
                let child_rect = match dir {
                    SplitDir::Horizontal => Rect { x: rect.x.saturating_add(offset), y: rect.y, width: share, height: rect.height },
                    SplitDir::Vertical => Rect { x: rect.x, y: rect.y.saturating_add(offset), width: rect.width, height: share },
                };
                offset = offset.saturating_add(share);
                solve_inner(child, child_rect, depth + 1, active, out)?;
            }
            Ok(())
        }
        LayoutNode::Grid { cols, rows, cells } => {
            let col_count = cols.len().max(1);
            let row_count = rows.len().max(1);
            let col_widths = partition_extent(rect.width, cols, col_count);
            let row_heights = partition_extent(rect.height, rows, row_count);
            let mut y_off = 0u32;
            let mut idx = 0usize;
            for rh in &row_heights {
                let mut x_off = 0u32;
                for cw in &col_widths {
                    if let Some(cell) = cells.get(idx) {
                        let cell_rect = Rect {
                            x: rect.x.saturating_add(x_off),
                            y: rect.y.saturating_add(y_off),
                            width: *cw,
                            height: *rh,
                        };
                        solve_inner(cell, cell_rect, depth + 1, active, out)?;
                    }
                    x_off = x_off.saturating_add(*cw);
                    idx += 1;
                }
                y_off = y_off.saturating_add(*rh);
            }
            Ok(())
        }
        LayoutNode::SidePanel { sides, center } => {
            let mut rem = rect;
            let mut side_rects: Vec<(&SideSpec, Rect)> = Vec::with_capacity(sides.len());
            for side in sides {
                let srect = match side.pos {
                    SidePos::Left => {
                        let w = (rem.width / 4).min(rem.width);
                        let r = Rect { x: rem.x, y: rem.y, width: w, height: rem.height };
                        rem.x = rem.x.saturating_add(w);
                        rem.width = rem.width.saturating_sub(w);
                        r
                    }
                    SidePos::Right => {
                        let w = (rem.width / 4).min(rem.width);
                        rem.width = rem.width.saturating_sub(w);
                        Rect { x: rem.x.saturating_add(rem.width), y: rem.y, width: w, height: rem.height }
                    }
                    SidePos::Top => {
                        let h = (rem.height / 5).min(rem.height);
                        let r = Rect { x: rem.x, y: rem.y, width: rem.width, height: h };
                        rem.y = rem.y.saturating_add(h);
                        rem.height = rem.height.saturating_sub(h);
                        r
                    }
                    SidePos::Bottom => {
                        let h = (rem.height / 5).min(rem.height);
                        rem.height = rem.height.saturating_sub(h);
                        Rect { x: rem.x, y: rem.y.saturating_add(rem.height), width: rem.width, height: h }
                    }
                };
                side_rects.push((side, srect));
            }
            solve_inner(center, rem, depth + 1, active, out)?;
            for (side, srect) in side_rects {
                solve_inner(&side.node, srect, depth + 1, active, out)?;
            }
            Ok(())
        }
        LayoutNode::Tabs { active_idx, tabs, .. } => {
            for (i, tab) in tabs.iter().enumerate() {
                let is_active = active && (i as u32 == *active_idx);
                solve_inner(&tab.node, rect, depth + 1, is_active, out)?;
            }
            Ok(())
        }
    }
}

pub fn solve(node: &LayoutNode, rect: Rect) -> Result<Vec<ResolvedSlot>, LayoutError> {
    let mut out = Vec::new();
    solve_inner(node, rect, 0, true, &mut out)?;
    Ok(out)
}

pub fn hit_test(slots: &[ResolvedSlot], x: u32, y: u32) -> Option<&ResolvedSlot> {
    slots.iter().find(|s| {
        s.active
            && s.rect.width > 0
            && s.rect.height > 0
            && x >= s.rect.x
            && x < s.rect.x.saturating_add(s.rect.width)
            && y >= s.rect.y
            && y < s.rect.y.saturating_add(s.rect.height)
    })
}

pub fn collect_slots(node: &LayoutNode) -> Vec<LeafData> {
    let mut out = Vec::new();
    fn walk(n: &LayoutNode, out: &mut Vec<LeafData>) {
        match n {
            LayoutNode::Leaf(d) => out.push(d.clone()),
            LayoutNode::Split { children, .. } => {
                for c in children { walk(c, out); }
            }
            LayoutNode::Grid { cells, .. } => {
                for c in cells { walk(c, out); }
            }
            LayoutNode::SidePanel { sides, center } => {
                walk(center, out);
                for s in sides { walk(&s.node, out); }
            }
            LayoutNode::Tabs { tabs, .. } => {
                for t in tabs { walk(&t.node, out); }
            }
        }
    }
    walk(node, &mut out);
    out
}

pub fn split_for_breakpoint(node: &LayoutNode, bp: Breakpoint) -> Vec<PageView> {
    if bp == Breakpoint::XL {
        return vec![PageView { id: "page-0".into(), label: "Main".into(), root: node.clone() }];
    }
    match node {
        LayoutNode::SidePanel { sides, center } => {
            if bp == Breakpoint::SM {
                let mut pages = Vec::new();
                let center_label = collect_slots(center).first().map(|l| l.slot_id.clone()).unwrap_or_else(|| "center".into());
                pages.push(PageView { id: center_label.clone(), label: center_label, root: (**center).clone() });
                let order = [SidePos::Left, SidePos::Right, SidePos::Bottom, SidePos::Top];
                for pos in order {
                    for s in sides.iter().filter(|x| x.pos == pos) {
                        let lbl = collect_slots(&s.node).first().map(|l| l.slot_id.clone()).unwrap_or_else(|| "side".into());
                        pages.push(PageView { id: lbl.clone(), label: lbl, root: (*s.node).clone() });
                    }
                }
                pages
            } else if bp == Breakpoint::LG {
                let mut kept = Vec::new();
                let mut drawer = Vec::new();
                for s in sides {
                    if s.pos == SidePos::Right && s.collapsible {
                        drawer.push(s.clone());
                    } else {
                        kept.push(s.clone());
                    }
                }
                let mut pages = vec![PageView {
                    id: "main".into(),
                    label: "Main".into(),
                    root: LayoutNode::SidePanel { sides: kept, center: center.clone() },
                }];
                for d in drawer {
                    let lbl = collect_slots(&d.node).first().map(|l| l.slot_id.clone()).unwrap_or_else(|| "drawer".into());
                    pages.push(PageView { id: lbl.clone(), label: lbl, root: (*d.node).clone() });
                }
                pages
            } else {
                let mut kept = Vec::new();
                let mut detached = Vec::new();
                for s in sides {
                    if s.pos == SidePos::Left || s.pos == SidePos::Right {
                        detached.push(s.clone());
                    } else {
                        kept.push(s.clone());
                    }
                }
                let mut pages = vec![PageView {
                    id: "main".into(),
                    label: "Main".into(),
                    root: LayoutNode::SidePanel { sides: kept, center: center.clone() },
                }];
                for d in detached {
                    let lbl = collect_slots(&d.node).first().map(|l| l.slot_id.clone()).unwrap_or_else(|| "side".into());
                    pages.push(PageView { id: lbl.clone(), label: lbl, root: (*d.node).clone() });
                }
                pages
            }
        }
        _ => vec![PageView { id: "page-0".into(), label: "Main".into(), root: node.clone() }],
    }
}

fn escape_json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\\\\""),
            '\\\\' => out.push_str("\\\\\\\\"),
            '\\n' => out.push_str("\\\\n"),
            '\\r' => out.push_str("\\\\r"),
            '\\t' => out.push_str("\\\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn encode_leaf(d: &LeafData) -> String {
    format!(
        "{{\\"type\\":\\"leaf\\",\\"slot_id\\":{},\\"app_id\\":{},\\"session_id\\":{},\\"title\\":{}}}",
        escape_json_str(&d.slot_id),
        escape_json_str(&d.app_id),
        escape_json_str(&d.session_id),
        escape_json_str(&d.title),
    )
}

pub fn validate_and_decode_strict_json(raw: &str) -> Result<String, LayoutError> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
        return Err(LayoutError::InvalidJson("expected JSON object".into()));
    }
    if trimmed.contains(",}") || trimmed.contains(",]") {
        return Err(LayoutError::InvalidJson("trailing comma forbidden".into()));
    }
    // Check numeric bounds for weight (u16) and active_idx (u32)
    for (field, max_val) in [("\\"weight\\":", u16::MAX as u128), ("\\"active_idx\\":", u32::MAX as u128)] {
        if let Some(pos) = trimmed.find(field) {
            let rest = trimmed[pos + field.len()..].trim_start();
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
            if digits.starts_with('-') {
                return Err(LayoutError::InvalidJson(format!("negative value for {}", field)));
            }
            let parsed = digits.parse::<u128>().map_err(|_| LayoutError::InvalidJson("invalid integer".into()))?;
            if parsed > max_val {
                return Err(LayoutError::InvalidJson(format!("integer overflow for {}", field)));
            }
        }
    }
    // Decode \\uXXXX escapes, validating surrogate pairs and rejecting lone surrogates
    let bytes = trimmed.as_bytes();
    let mut out = String::with_capacity(trimmed.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\\\\' && i + 5 < bytes.len() && bytes[i + 1] == b'u' {
            let hex = &trimmed[i + 2..i + 6];
            let code = u16::from_str_radix(hex, 16)
                .map_err(|_| LayoutError::InvalidJson("invalid unicode escape".into()))?;
            if (0xD800..=0xDBFF).contains(&code) {
                if i + 11 < bytes.len() && bytes[i + 6] == b'\\\\' && bytes[i + 7] == b'u' {
                    let low_hex = &trimmed[i + 8..i + 12];
                    let low = u16::from_str_radix(low_hex, 16)
                        .map_err(|_| LayoutError::InvalidJson("invalid low surrogate".into()))?;
                    if !(0xDC00..=0xDFFF).contains(&low) {
                        return Err(LayoutError::InvalidJson("lone high surrogate".into()));
                    }
                    let cp = 0x10000 + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                    let ch = char::from_u32(cp).ok_or_else(|| LayoutError::InvalidJson("invalid surrogate pair".into()))?;
                    out.push(ch);
                    i += 12;
                    continue;
                } else {
                    return Err(LayoutError::InvalidJson("lone high surrogate".into()));
                }
            } else if (0xDC00..=0xDFFF).contains(&code) {
                return Err(LayoutError::InvalidJson("lone low surrogate".into()));
            } else {
                let ch = char::from_u32(code as u32).ok_or_else(|| LayoutError::InvalidJson("invalid scalar".into()))?;
                out.push(ch);
                i += 6;
                continue;
            }
        }
        let ch = trimmed[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    Ok(out)
}
`;

/**
 * Zero-dependency offline Rust crate `id-render` implementing #13 semantic safety
 * and terminal/gopher/gemini lowering.
 */
const ID_RENDER_CARGO_TOML = `[package]
name = "id-render"
version = "0.1.0"
edition = "2021"
`;

const ID_RENDER_LIB_RS = `#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    ImportantForbidden,
    UnnamedControl(String),
    UnsafeUrl(String),
    ForbiddenPresentationAttr(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContrastClampReport {
    pub requested: f64,
    pub clamped: f64,
    pub clamped_applied: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverrideReport {
    pub unmapped_assertions: Vec<String>,
    pub raw_css_overrides: Vec<String>,
    pub silent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlSpec {
    pub kind: String,
    pub label: Option<String>,
    pub action: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticDoc {
    pub title: String,
    pub body: String,
    pub links: Vec<(String, String)>,
}

pub fn validate_author_css(css: &str) -> Result<(), ValidationError> {
    if css.to_ascii_lowercase().contains("!important") {
        return Err(ValidationError::ImportantForbidden);
    }
    Ok(())
}

pub fn validate_control(spec: &ControlSpec) -> Result<(), ValidationError> {
    let label_ok = spec.label.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false);
    let action_ok = spec.action.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false);
    match spec.kind.as_str() {
        "button" => {
            if !label_ok || !action_ok {
                return Err(ValidationError::UnnamedControl("button requires label and action".into()));
            }
        }
        "field" | "dialog" | "menu" | "toolbar" => {
            if !label_ok {
                return Err(ValidationError::UnnamedControl(format!("{} requires non-empty label/title", spec.kind)));
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn is_safe_url(url: &str) -> bool {
    let cleaned: String = url.chars().filter(|c| !c.is_control() && !c.is_whitespace()).collect();
    let lower = cleaned.to_ascii_lowercase();
    if lower.starts_with("javascript:") || lower.starts_with("vbscript:") || lower.starts_with("data:") {
        return false;
    }
    true
}

pub fn validate_url(url: &str) -> Result<(), ValidationError> {
    if !is_safe_url(url) {
        return Err(ValidationError::UnsafeUrl(url.to_string()));
    }
    Ok(())
}

pub fn clamp_contrast(requested_ratio: f64, min_wcag_aa: f64) -> ContrastClampReport {
    if requested_ratio < min_wcag_aa {
        ContrastClampReport {
            requested: requested_ratio,
            clamped: min_wcag_aa,
            clamped_applied: true,
        }
    } else {
        ContrastClampReport {
            requested: requested_ratio,
            clamped: requested_ratio,
            clamped_applied: false,
        }
    }
}

pub fn report_unmapped_assertions(assertions: &[&str], supported: &[&str]) -> OverrideReport {
    let unmapped: Vec<String> = assertions
        .iter()
        .filter(|a| !supported.contains(a))
        .map(|a| (*a).to_string())
        .collect();
    OverrideReport {
        unmapped_assertions: unmapped,
        raw_css_overrides: Vec::new(),
        silent: false,
    }
}

fn sanitize_esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\u{001b}' {
            if matches!(chars.peek(), Some('[')) {
                chars.next();
                while let Some(&nc) = chars.peek() {
                    chars.next();
                    if ('@'..='~').contains(&nc) {
                        break;
                    }
                }
            }
            continue;
        }
        if c == '\\u{009b}' {
            while let Some(&nc) = chars.peek() {
                chars.next();
                if ('@'..='~').contains(&nc) {
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

pub fn lower_terminal(doc: &SemanticDoc) -> String {
    let mut lines = vec![sanitize_esc(&doc.title), sanitize_esc(&doc.body)];
    for (i, (label, target)) in doc.links.iter().enumerate() {
        lines.push(format!("[{}] {} -> {}", i + 1, sanitize_esc(label), sanitize_esc(target)));
    }
    lines.join("\\n")
}

pub fn lower_gopher(doc: &SemanticDoc, host: &str, port: u16) -> String {
    let mut lines = vec![format!("i{}\\tfake\\t{}\\t0", sanitize_esc(&doc.title), host)];
    lines.push(format!("i{}\\tfake\\t{}\\t0", sanitize_esc(&doc.body), host));
    for (label, sel) in &doc.links {
        lines.push(format!("1{}\\t{}\\t{}\\t{}", sanitize_esc(label), sanitize_esc(sel), host, port));
    }
    lines.push(".".into());
    format!("{}\\r\\n", lines.join("\\r\\n"))
}

pub fn lower_gemini(doc: &SemanticDoc) -> String {
    let mut lines = vec![format!("# {}", sanitize_esc(&doc.title)), sanitize_esc(&doc.body)];
    for (label, target) in &doc.links {
        lines.push(format!("=> {} {}", sanitize_esc(target), sanitize_esc(label)));
    }
    format!("{}\\n", lines.join("\\n"))
}
`;

/**
 * Zero-dependency offline Rust crate `id-worlds` implementing DisplayMode, OP_LAYOUT=8,
 * shell contract version, and `multi_transport` S2 router (#47/#14).
 */
const ID_WORLDS_CARGO_TOML = `[package]
name = "id-worlds"
version = "0.1.0"
edition = "2021"
`;

const ID_WORLDS_LIB_RS = `pub const OP_LAYOUT: u8 = 8;
pub const SHELL_CONTRACT_VERSION: u32 = 1;
pub const DISPLAY_MODE_ENV_NAME: &str = "ID_DISPLAY";
pub const UNKNOWN_DISPLAY_REFUSAL: &str = "world: ID_DISPLAY must be one of: auto, alternate, primary, text\\r\\n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayMode {
    Auto,
    Alternate,
    Primary,
    Text,
}

impl DisplayMode {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "auto" => Some(Self::Auto),
            "alternate" => Some(Self::Alternate),
            "primary" => Some(Self::Primary),
            "text" => Some(Self::Text),
            _ => None,
        }
    }
}

pub fn display_enter_bytes(mode: DisplayMode) -> &'static str {
    match mode {
        DisplayMode::Text => "",
        DisplayMode::Alternate => "\\u{001b}[?1049h",
        DisplayMode::Primary => "\\u{001b}[H\\u{001b}[2J",
        DisplayMode::Auto => "\\u{001b}[?1049h",
    }
}

pub fn display_exit_bytes(mode: DisplayMode) -> &'static str {
    match mode {
        DisplayMode::Text => "",
        DisplayMode::Alternate => "\\u{001b}[?1049l",
        DisplayMode::Primary => "",
        DisplayMode::Auto => "\\u{001b}[?1049l",
    }
}

pub mod multi_transport {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Level {
        None,
        Read,
        Bidirectional,
        WriteCapable,
        SyncEquivalent,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Direction {
        Send,
        Receive,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct AdapterDecl {
        pub name: String,
        pub version: u32,
        pub send_level: Level,
        pub receive_level: Level,
        pub has_send_gate: bool,
        pub is_proxy: bool,
        pub has_custody: bool,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct RouteTarget {
        pub adapter_name: String,
        pub version: u32,
        pub address: String,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ReplyRoute {
        pub target: RouteTarget,
        pub required_level: Level,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct RoutePlan {
        pub send: RouteTarget,
        pub receive: RouteTarget,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum RouteError {
        UnknownAdapter(String),
        VersionMismatch(String),
        InsufficientLevel { adapter: String, direction: Direction, declared: Level, required: Level },
        MissingSendGate(String),
        EmptyAddress(Direction),
        InvalidCustody(String),
        CarrierHeaderNotIdentityProof,
        RevokedAtReceipt,
    }

    pub fn supports(direction: Direction, declared: Level, required: Level) -> bool {
        match (direction, required) {
            (Direction::Send, Level::Read | Level::None) => false,
            (Direction::Receive, Level::WriteCapable | Level::None) => false,
            (Direction::Send, Level::Bidirectional) => matches!(
                declared,
                Level::Bidirectional | Level::WriteCapable | Level::SyncEquivalent
            ),
            (Direction::Receive, Level::Bidirectional) => {
                matches!(declared, Level::Bidirectional | Level::SyncEquivalent)
            }
            (Direction::Send, Level::WriteCapable) => {
                matches!(declared, Level::WriteCapable | Level::SyncEquivalent)
            }
            (Direction::Receive, Level::Read) => {
                matches!(declared, Level::Read | Level::Bidirectional | Level::SyncEquivalent)
            }
            (Direction::Send | Direction::Receive, Level::SyncEquivalent) => {
                declared == Level::SyncEquivalent
            }
        }
    }

    pub fn validate_decl(decl: &AdapterDecl) -> Result<(), RouteError> {
        if decl.is_proxy && !decl.has_custody {
            return Err(RouteError::InvalidCustody(decl.name.clone()));
        }
        if !decl.is_proxy && decl.has_custody {
            return Err(RouteError::InvalidCustody(decl.name.clone()));
        }
        Ok(())
    }

    pub fn resolve(
        adapters: &[AdapterDecl],
        send: RouteTarget,
        send_level: Level,
        reply: ReplyRoute,
    ) -> Result<RoutePlan, RouteError> {
        if send.address.trim().is_empty() {
            return Err(RouteError::EmptyAddress(Direction::Send));
        }
        if reply.target.address.trim().is_empty() {
            return Err(RouteError::EmptyAddress(Direction::Receive));
        }
        let s_decl = adapters
            .iter()
            .find(|a| a.name == send.adapter_name)
            .ok_or_else(|| RouteError::UnknownAdapter(send.adapter_name.clone()))?;
        validate_decl(s_decl)?;
        if s_decl.version != send.version {
            return Err(RouteError::VersionMismatch(send.adapter_name.clone()));
        }
        if !supports(Direction::Send, s_decl.send_level, send_level) {
            return Err(RouteError::InsufficientLevel {
                adapter: s_decl.name.clone(),
                direction: Direction::Send,
                declared: s_decl.send_level,
                required: send_level,
            });
        }
        if send_level == Level::WriteCapable && !s_decl.has_send_gate {
            return Err(RouteError::MissingSendGate(s_decl.name.clone()));
        }

        let r_decl = adapters
            .iter()
            .find(|a| a.name == reply.target.adapter_name)
            .ok_or_else(|| RouteError::UnknownAdapter(reply.target.adapter_name.clone()))?;
        validate_decl(r_decl)?;
        if r_decl.version != reply.target.version {
            return Err(RouteError::VersionMismatch(reply.target.adapter_name.clone()));
        }
        if !supports(Direction::Receive, r_decl.receive_level, reply.required_level) {
            return Err(RouteError::InsufficientLevel {
                adapter: r_decl.name.clone(),
                direction: Direction::Receive,
                declared: r_decl.receive_level,
                required: reply.required_level,
            });
        }

        Ok(RoutePlan {
            send,
            receive: reply.target,
        })
    }

    pub fn verify_envelope_identity(
        _carrier_from_header: &str,
        crypto_sig_valid: bool,
    ) -> Result<(), RouteError> {
        if !crypto_sig_valid {
            return Err(RouteError::CarrierHeaderNotIdentityProof);
        }
        Ok(())
    }

    pub fn check_receipt_revocation(
        sent_at: u64,
        received_at: u64,
        revoked_at: Option<u64>,
    ) -> Result<(), RouteError> {
        let _ = sent_at;
        if let Some(rev) = revoked_at {
            if received_at >= rev {
                return Err(RouteError::RevokedAtReceipt);
            }
        }
        Ok(())
    }
}
`;

const MULTI_TRANSPORT_SCHEMA_JSON = JSON.stringify({
  $schema: 'https://json-schema.org/draft/2020-12/schema',
  $id: 'https://developing-today.github.io/code/schemas/transport-adapters-v1.json',
  title: 'Transport Adapter Declaration Registry v1',
  type: 'object',
  required: ['schema_version', 'adapters'],
  additionalProperties: false,
  properties: {
    schema_version: { const: 1 },
    adapters: {
      type: 'array',
      minItems: 1,
      items: {
        type: 'object',
        required: [
          'name', 'version', 'shape', 'addressing', 'levels',
          'delivery', 'identity_binding', 'capability_gating', 'metering',
        ],
      },
    },
  },
}, null, 2);

const MULTI_TRANSPORT_REGISTRY_JSON = JSON.stringify({
  schema_version: 1,
  adapters: [
    {
      name: 'bridge-http',
      version: 1,
      shape: 'proxy',
      addressing: { carrier_address: 'https://bridge.example.invalid/v1', identity_mapping: 'signed-envelope-key' },
      levels: { send: 'write-capable', receive: 'bidirectional' },
      delivery: {
        guarantee: 'at-least-once',
        ordering: 'causal',
        causal_metadata: 'vector-clock',
        latency: 'low',
        size_limit: '4MiB',
        offline_behavior: 'queue',
      },
      identity_binding: 'cryptographic',
      capability_gating: { send: 'cap-token-ed25519', receive: 'envelope-verify', revocation: 'crl-receipt' },
      metering: { counted: ['messages', 'bytes'], counter_location: 'proxy-edge' },
      custody: {
        credential_holder: 'bridge-operator',
        translation_boundary: 'http-to-id-envelope',
        trust_statement: 'Proxy holds transport credentials only; payload integrity stays end-to-end signed.',
        authority_ceiling: 'write-capable',
      },
    },
    {
      name: 'mcpx-door',
      version: 1,
      shape: 'transport',
      addressing: { carrier_address: 'mcpx://door.local', identity_mapping: 'direct-ed25519' },
      levels: { send: 'sync-equivalent', receive: 'sync-equivalent' },
      delivery: {
        guarantee: 'at-least-once',
        ordering: 'total',
        causal_metadata: 'iroh-blob-hash',
        latency: 'interactive',
        size_limit: '64MiB',
        offline_behavior: 'sync-on-reconnect',
      },
      identity_binding: 'cryptographic',
      capability_gating: { send: 'alpn-grant', receive: 'alpn-grant', revocation: 'immediate-session' },
      metering: { counted: ['messages', 'bytes', 'actions'], counter_location: 'host' },
    },
    {
      name: 'email-bootstrap',
      version: 1,
      shape: 'proxy',
      addressing: { carrier_address: 'mailbox@example.invalid', identity_mapping: 'payload-sig-only' },
      levels: { send: 'bidirectional', receive: 'read' },
      delivery: {
        guarantee: 'best-effort',
        ordering: 'unordered',
        causal_metadata: 'envelope-parent-hash',
        latency: 'store-and-forward',
        size_limit: '10MiB',
        offline_behavior: 'spool',
      },
      identity_binding: 'mapped',
      capability_gating: { send: 'signed-bootstrap-cap', receive: 'receipt-revocation-check', revocation: 'receipt-time' },
      metering: { counted: ['messages', 'bytes'], counter_location: 'gateway' },
      custody: {
        credential_holder: 'mail-gateway',
        translation_boundary: 'smtp-mime-to-envelope',
        trust_statement: 'Carrier From header never confers identity; verified at receipt time.',
        authority_ceiling: 'bidirectional',
      },
    },
    {
      name: 'sneakernet-bundle',
      version: 1,
      shape: 'transport',
      addressing: { carrier_address: 'bundle://offline-media', identity_mapping: 'payload-sig-only' },
      levels: { send: 'bidirectional', receive: 'read' },
      delivery: {
        guarantee: 'at-most-once',
        ordering: 'batch',
        causal_metadata: 'manifest-merkle-root',
        latency: 'async-days',
        size_limit: '1GiB',
        offline_behavior: 'archive',
      },
      identity_binding: 'cryptographic',
      capability_gating: { send: 'offline-signed-cap', receive: 'import-time-revocation', revocation: 'receipt-time' },
      metering: { counted: ['bytes'], counter_location: 'importer' },
    },
  ],
}, null, 2);

const MULTI_TRANSPORT_ROUTER_MJS = `import fs from 'node:fs';

const VALID_LEVELS = new Set(['none', 'read', 'bidirectional', 'write-capable', 'sync-equivalent']);
const VALID_SHAPES = new Set(['transport', 'proxy']);

export function validateRegistryDocument(doc) {
  const errors = [];
  if (!doc || typeof doc !== 'object') {
    return { ok: false, errors: ['registry must be object'] };
  }
  if (doc.schema_version !== 1) {
    errors.push('schema_version must be 1');
  }
  if (!Array.isArray(doc.adapters) || doc.adapters.length === 0) {
    errors.push('adapters must be non-empty array');
    return { ok: false, errors };
  }
  const seen = new Set();
  for (const a of doc.adapters) {
    if (!a.name || !/^[a-z][a-z0-9-]*$/.test(a.name)) errors.push(\`invalid adapter name: \${a.name}\`);
    if (seen.has(a.name)) errors.push(\`duplicate adapter: \${a.name}\`);
    seen.add(a.name);
    if (!Number.isInteger(a.version) || a.version < 1) errors.push(\`invalid version on \${a.name}\`);
    if (!VALID_SHAPES.has(a.shape)) errors.push(\`invalid shape on \${a.name}\`);
    if (!a.levels || !VALID_LEVELS.has(a.levels.send) || !VALID_LEVELS.has(a.levels.receive)) {
      errors.push(\`invalid levels on \${a.name}\`);
    }
    if (a.shape === 'proxy') {
      const c = a.custody;
      if (!c || !c.credential_holder || !c.translation_boundary || !c.trust_statement || !c.authority_ceiling) {
        errors.push(\`proxy adapter \${a.name} missing required custody declaration\`);
      }
    } else if (a.shape === 'transport' && a.custody !== undefined) {
      errors.push(\`transport adapter \${a.name} must not declare custody\`);
    }
  }
  return { ok: errors.length === 0, errors };
}

export function loadAndValidateRegistry(registryPath) {
  const doc = JSON.parse(fs.readFileSync(registryPath, 'utf8'));
  const check = validateRegistryDocument(doc);
  return { doc, ...check };
}
`;

const SHELL_CONTRACT_V1_JSON = JSON.stringify({
  name: 'id-shell',
  version: 1,
  alpn: '/id-world/1',
  phases: ['opening', 'query', 'install', 'joined', 'closed'],
  sides: ['client', 'server'],
  frame_classes: ['event', 'ephemeral', 'query', 'control', 'admin', 'delegation', 'durable', 'reply'],
  unknown_server_frame_policy: 'ignore-forward-compatible',
}, null, 2);

const LAYOUT_RUNTIME_MJS = `import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, '..', '..', '..', '..');

export async function loadPermissionsRuntime() {
  const rtPath = path.join(REPO_ROOT, 'pkgs', 'id', 'crates', 'id-caps', 'permissions_runtime.mjs');
  const mod = await import(\`\${pathToFileURL(rtPath).href}?v=\${Date.now()}_\${Math.random()}\`);
  const regPath = path.join(REPO_ROOT, 'pkgs', 'id', 'crates', 'id-caps', 'provider_registry.json');
  const registry = mod.loadProviderRegistry(regPath);
  return { mod, registry };
}

export async function createLayoutWorkspaceHost({ preset = 'id_default_home' } = {}) {
  const { mod, registry } = await loadPermissionsRuntime();
  let currentPreset = preset;
  let currentBreakpoint = 'XL';
  let hostProfile = mod.buildCapabilityProfile(registry, ['layout.self', 'embed.slot']);
  const sessions = new Map();
  const pages = new Map([
    ['page-main', { pageId: 'page-main', label: 'Main' }],
  ]);

  function ensurePage(pageId, label = pageId) {
    if (!pages.has(pageId)) pages.set(pageId, { pageId, label });
  }

  return {
    isPure() {
      return hostProfile.isPure;
    },
    getPreset() {
      return currentPreset;
    },
    getBreakpoint() {
      return currentBreakpoint;
    },
    mountSlot({
      slotId,
      appId,
      sessionId = \`sess-\${slotId}\`,
      pageId = 'page-main',
      mode = 'embed',
      childCaps = ['layout.self'],
      grants = ['layout.self'],
      rect = { x: 0, y: 0, width: 400, height: 300 },
      focused = false,
      background = false,
      crashesOnUpdate = false,
    }) {
      ensurePage(pageId);
      const childProfile = mod.buildCapabilityProfile(registry, childCaps);
      const comp = mod.evaluateComposition(registry, mode, hostProfile, childProfile);
      hostProfile = comp.parentEffective;
      const session = {
        slotId,
        appId,
        sessionId,
        pageId,
        mode,
        childCaps: [...childCaps],
        grants: [...grants],
        rect: { ...rect },
        focused,
        background,
        status: 'running',
        counter: 0,
        tickCount: 0,
        restartCount: 0,
        escalated: false,
        crashesOnUpdate,
        lastError: null,
      };
      sessions.set(slotId, session);
      return session;
    },
    updateSlot(slotId, delta = 1) {
      const s = sessions.get(slotId);
      if (!s) throw new Error(\`Unknown slot: \${slotId}\`);
      if (s.crashesOnUpdate) {
        s.status = 'crashed';
        s.lastError = 'wasm_guest_trap: unreachable executed in child slot';
        return { ok: false, slotId, status: s.status, error: s.lastError };
      }
      if (s.status !== 'running') {
        return { ok: false, slotId, status: s.status, error: s.lastError };
      }
      s.counter += delta;
      return { ok: true, slotId, counter: s.counter, status: s.status };
    },
    switchPreset(nextPreset, foregroundSlotIds = []) {
      currentPreset = nextPreset;
      const fgSet = new Set(foregroundSlotIds);
      for (const s of sessions.values()) {
        if (fgSet.size > 0) {
          s.background = !fgSet.has(s.slotId);
        } else {
          s.background = false;
        }
      }
      return { preset: currentPreset, liveSessions: sessions.size };
    },
    switchBreakpoint(nextBp) {
      currentBreakpoint = nextBp;
      return { breakpoint: currentBreakpoint, liveSessions: sessions.size };
    },
    tickBackground() {
      let ticked = 0;
      for (const s of sessions.values()) {
        if (s.background && s.status === 'running') {
          s.tickCount += 1;
          s.counter += 1;
          ticked += 1;
        }
      }
      return ticked;
    },
    getSession(slotId) {
      return sessions.get(slotId) ?? null;
    },
    listSessions() {
      return [...sessions.values()];
    },
    inspect(requesterSlotId, tier, { grantOnUse = false } = {}) {
      const requester = sessions.get(requesterSlotId);
      if (!requester) {
        return { ok: false, error: 'cap_denied', reason: 'unknown_requester' };
      }
      return mod.checkIntrospectionTier(registry, {
        tier,
        grants: requester.grants,
        grantOnUse,
        requesterSlotId,
        workspace: {
          pages: [...pages.values()],
          slots: [...sessions.values()],
        },
      });
    },
  };
}
`;

const CORE_STDIO_APP_MJS = `import readline from 'node:readline';

const VALID_DISPLAY_MODES = new Set(['auto', 'alternate', 'primary', 'text']);
const displayMode = (process.env.ID_DISPLAY ?? 'text').trim();

if (!VALID_DISPLAY_MODES.has(displayMode)) {
  process.stderr.write('world: ID_DISPLAY must be one of: auto, alternate, primary, text\\r\\n');
  process.exit(2);
}

function stripEscapes(text) {
  return String(text)
    .replace(/\\x1b\\[[0-?]*[ -/]*[@-~]/g, '')
    .replace(/\\x1b\\][^\\x07\\x1b]*(?:\\x07|\\x1b\\\\)/g, '')
    .replace(/[\\x1b\\x9b]/g, '');
}

process.stdout.write('READY mode=' + displayMode + ' utf8=♛┛🚀\\n');

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  const clean = stripEscapes(line).trim();
  if (clean === 'quit') {
    process.stdout.write('BYE\\n');
    rl.close();
    process.exit(0);
  }
  process.stdout.write('ACK: ' + clean + '\\n');
});
rl.on('close', () => {
  process.exit(0);
});
`;

const CORE_PLATFORM_DEMO_APP_TOML = `[app]
id = "core-platform-demo"
name = "Core Platform Demo"
abi = 1
purity = "pure"
default_composition_mode = "embed"
capabilities = ["layout.self"]
`;

const LAYOUT_APP_TOML = `[app]
id = "layout"
name = "Recursive Layout Meta-App"
abi = 1
purity = "pure"
default_composition_mode = "embed"
capabilities = ["layout.self", "embed.slot"]
`;

const ID_LAYOUT_PACKAGE_ROC = `package [Layout] {}
`;

const ID_LAYOUT_ROC = `module [
    Rect,
    EmbedMode,
    SplitDir,
    SidePos,
    TabBarPos,
    Breakpoint,
    LeafData,
    LayoutNode,
    ResolvedSlot,
    PageView,
    max_depth,
    preset_names,
    preset,
    solve,
    hit_test,
    collect_slots,
    breakpoint_px,
    breakpoint_cols,
    split_for_breakpoint,
    encode,
    decode,
]

max_depth : U32
max_depth = 64

preset_names : List Str
preset_names = [
    "single",
    "split_v",
    "split_h",
    "quarters",
    "thirds_v",
    "thirds_h",
    "1m3",
    "2m3",
    "side_panel",
    "multi_side_panel",
    "tabbed",
    "id_default_home",
]
# Alias supported: "id-default-home" -> "id_default_home"
`;

const ROC_WORLD_PACKAGE_ROC = `package [Screen, Key, RocJson, RocGrid, RocCap, RocText, Term, Ui, Line] {}
`;

const ROC_WORLD_PLATFORM_PURE_ROC = `platform "roc-world-pure"
    requires {} {
        program : {
            init : U64 -> model,
            update : model, U32, Str -> model,
            view : model -> Str,
        },
    }
    exposes [Screen, Key, RocJson, RocGrid, RocText, Term, Ui, Line]
    packages {}
    imports []
    provides [
        plaza_abi_version,
        plaza_alloc,
        plaza_free,
        plaza_init,
        plaza_update,
        plaza_view,
        plaza_layout,
        plaza_records,
        plaza_snapshot,
        plaza_restore,
        plaza_out_len,
        plaza_error_ptr,
        plaza_error_len,
    ]
`;

const ROC_WORLD_UI_ROC = `module [render_json, text_projection, with_attr, EmbedSlotSpec]
# Semantic JSON v1: {"kind":"semantic","version":1,"title":"...","root":{...},"actions":[...]}
# Supports all 32 #5849 elements plus additive: panel, split, status-bar, embed-slot
`;

const ROC_WORLD_LINE_ROC = `module [default_width, max_width, max_lines, sanitize, has_escape, has_control, parse_line, render_text_json]
default_width = 80
max_width = 120
max_lines = 1000
`;

const ROC_STDIO_PLATFORM_ROC = `platform "roc-stdio"
    requires {} {
        main : {
            init : U64 -> model,
            update : model, Str -> model,
            view : model -> Str,
        },
    }
    exposes []
    packages {}
    imports []
    provides [stdio_main]
`;

function buildMinimalPlatformCrate(crateName) {
  return {
    cargoToml: `[package]\nname = "${crateName}"\nversion = "0.1.0"\nedition = "2021"\n`,
    libRs: `pub const PLATFORM_NAME: &str = "${crateName}";\npub const ABI_VERSION: u32 = 1;\n`,
  };
}

function buildCoreHttpHandler() {
  return (req, res) => {
    const urlPath = (req.url || '/').split('?')[0];

    if (urlPath === '/native/core-platform-demo') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Core Platform Demo — Native Semantic HTML</title></head>
<body>
  <header><nav aria-label="Primary"><a href="/native/core-platform-demo">Home</a></nav></header>
  <main>
    <h1>Core Platform Demo</h1>
    <section>
      <table>
        <thead><tr><th>Surface</th><th>Mode</th></tr></thead>
        <tbody><tr><td>HTML5</td><td>Zero-WASM Semantic</td></tr></tbody>
      </table>
      <form method="post" action="/native/core-platform-demo">
        <label for="move-input">Command</label>
        <input id="move-input" name="command" type="text" />
        <button type="submit">Send Command</button>
      </form>
    </section>
  </main>
</body>
</html>`);
      return;
    }

    if (urlPath === '/embed/core-platform-demo') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Core Platform Demo — WASM-in-HTML Embed</title></head>
<body>
  <main>
    <h1>Embedded WASM Slot</h1>
    <roc-wasm-app app="core-platform-demo" slot="main" mode="embed" src="/apps/core-platform-demo-web.wasm" caps="layout.self">
      <noscript><p>Semantic fallback: Core Platform Demo is available without JavaScript.</p></noscript>
    </roc-wasm-app>
  </main>
</body>
</html>`);
      return;
    }

    if (urlPath === '/compat/gopher/core-platform-demo/') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Gopher Compat Gateway</title></head>
<body>
  <header><nav><a href="/compat/gopher/core-platform-demo/">[1] Root Menu</a></nav></header>
  <main>
    <h1>Gopher Compat Gateway</h1>
    <ul>
      <li><a href="/compat/gopher/core-platform-demo/doc/1">[2] Read Document</a></li>
    </ul>
  </main>
</body>
</html>`);
      return;
    }

    if (urlPath === '/compat/gemini/core-platform-demo/') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Gemini Compat Gateway</title></head>
<body>
  <header><nav><a href="/compat/gemini/core-platform-demo/">[1] Capsule Root</a></nav></header>
  <main>
    <h1>Gemini Compat Gateway</h1>
    <ul>
      <li><a href="/compat/gemini/core-platform-demo/apps">[2] Apps Index</a></li>
    </ul>
  </main>
</body>
</html>`);
      return;
    }

    if (urlPath === '/layout/responsive') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Core Layout Responsive Breakpoints</title>
  <style>
    * { box-sizing: border-box; }
    html, body { margin: 0; padding: 0; width: 100%; max-width: 100%; overflow-x: hidden; font-family: sans-serif; }
    .workspace { display: grid; grid-template-columns: 1fr 2fr 1fr; gap: 8px; width: 100%; padding: 8px; }
    .pane { min-width: 0; border: 1px solid #444; padding: 8px; overflow-wrap: anywhere; }
    .mobile-nav { display: none; padding: 6px; gap: 6px; border-bottom: 1px solid #444; }
    @media (max-width: 639px) {
      .workspace { display: block; }
      .mobile-nav { display: flex; flex-wrap: wrap; }
    }
  </style>
</head>
<body>
  <nav class="mobile-nav" aria-label="Mobile Pages">
    <button type="button">Explore</button>
    <button type="button">Stream</button>
    <button type="button">Discover</button>
    <button type="button">Apps</button>
    <button type="button">QOTD</button>
  </nav>
  <main class="workspace">
    <section class="pane" data-slot="stream">Stream</section>
    <section class="pane" data-slot="explore_graph">Explore + Graph</section>
    <section class="pane" data-slot="discover">Discover</section>
  </main>
</body>
</html>`);
      return;
    }

    if (urlPath.startsWith('/static/roc-web-wasm/')) {
      const asset = urlPath.slice('/static/roc-web-wasm/'.length);
      if (['embed.mjs', 'runtime.mjs', 'renderer.mjs', 'styles.css'].includes(asset)) {
        const assetPath = path.join(SOURCE_REPO_ROOT, 'pkgs', 'id', 'examples', 'roc-web-wasm', 'web', asset);
        const ct = asset.endsWith('.css') ? 'text/css; charset=utf-8' : 'text/javascript; charset=utf-8';
        res.writeHead(200, { 'content-type': ct, 'x-content-type-options': 'nosniff' });
        res.end(fs.readFileSync(assetPath));
        return;
      }
    }

    if ((urlPath.startsWith('/apps/') || urlPath.startsWith('/static/')) && urlPath.endsWith('-web.wasm')) {
      const prefix = urlPath.startsWith('/apps/') ? '/apps/' : '/static/';
      const appId = urlPath.slice(prefix.length, -'-web.wasm'.length);
      const wasmBytes = buildSyntheticWasm({
        prefix: 'web',
        wantsJson: { v: 1, subscribe: appId === 'asteroids' ? ['time.tick:100'] : [], requests: [] },
        screenJson: {
          kind: 'screen',
          version: 1,
          width: 24,
          height: 2,
          rows: [`${appId} live`, 'ready'],
          styles: [[], []],
        },
      });
      res.writeHead(200, { 'content-type': 'application/wasm', 'x-content-type-options': 'nosniff' });
      res.end(Buffer.from(wasmBytes));
      return;
    }

    if (req.method === 'POST' && urlPath === '/api/layout/solve') {
      req.resume();
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ ok: true, rects: [] }));
      return;
    }

    if (urlPath === '/api/sessions') {
      req.resume();
      res.writeHead(req.method === 'POST' ? 201 : 200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ ok: true, sessions: [] }));
      return;
    }

    if (urlPath === '/layout/workspace') {
      res.writeHead(200, { 'content-type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Core Layout Workspace Session Pool</title>
  <style>
    .hidden { display: none; }
    roc-wasm-app { display: block; max-width: 100%; overflow: auto; }
  </style>
</head>
<body>
  <header>
    <button id="preset-home" type="button">Home Preset</button>
    <button id="preset-single" type="button">Single Preset</button>
    <button id="tick-bg" type="button">Tick Background</button>
  </header>
  <main>
    <section id="pane-a">
      <h2>Pane A</h2>
      <span id="pane-a-count">0</span>
      <button id="pane-a-inc" type="button">Increment A</button>
      <roc-wasm-app id="pane-a-wasm" app="asteroids" slot="pane-a" page-id="workspace" session-id="sess-pane-a-001" mode="embed" caps="layout.self time.tick" src="/apps/asteroids-web.wasm"><noscript>Semantic fallback for Pane A (asteroids).</noscript></roc-wasm-app>
    </section>
    <section id="pane-b">
      <h2>Pane B</h2>
      <span id="pane-b-status">foreground</span>
      <roc-wasm-app id="pane-b-wasm" app="default-view" slot="pane-b" page-id="workspace" session-id="sess-pane-b-001" mode="embed" caps="layout.self" src="/apps/default-view-web.wasm"><noscript>Semantic fallback for Pane B (default-view).</noscript></roc-wasm-app>
    </section>
  </main>
  <script type="module">
    import { defaultSessionPool, WasmSessionPool } from '/static/roc-web-wasm/embed.mjs';

    const paneASid = 'sess-pane-a-001';
    const paneBSid = 'sess-pane-b-001';
    const paneAEl = document.getElementById('pane-a');
    const paneAWasm = document.getElementById('pane-a-wasm');
    const paneBWasm = document.getElementById('pane-b-wasm');
    const countEl = document.getElementById('pane-a-count');
    const paneBStatusEl = document.getElementById('pane-b-status');

    let currentPreset = 'id_default_home';
    let lastSolvedRects = [];
    let paneAInputs = 0;
    const freshMountCounts = new Map();
    const pendingOps = new Set();

    function trackOp(promise) {
      pendingOps.add(promise);
      promise.finally(() => pendingOps.delete(promise));
      return promise;
    }

    function persistSession(sessionId, appId, slotId, status) {
      return trackOp(
        fetch('/api/sessions', {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({ session_id: sessionId, app_id: appId, slot_id: slotId, page_id: 'workspace', mode: 'embed', status }),
        }).catch(() => {}),
      );
    }

    function solvePreset(preset) {
      return trackOp(
        fetch('/api/layout/solve', {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({ preset, width: window.innerWidth || 1280, height: window.innerHeight || 800 }),
        })
          .then((r) => (r.ok ? r.json() : null))
          .then((d) => { if (d && Array.isArray(d.rects)) lastSolvedRects = d.rects; })
          .catch(() => {}),
      );
    }

    function trackElement(el, sid) {
      const alreadyReady = el.sessionState === 'ready' && defaultSessionPool.has(sid);
      if (alreadyReady) freshMountCounts.set(sid, Math.max(freshMountCounts.get(sid) ?? 0, 1));
      let resolveReady = null;
      let rejectReady = null;
      const promise = alreadyReady
        ? Promise.resolve(el)
        : new Promise((resolve, reject) => { resolveReady = resolve; rejectReady = reject; });
      el.addEventListener('roc-wasm-ready', (ev) => {
        const reused = Boolean(ev.detail && ev.detail.reused);
        if (!reused) freshMountCounts.set(sid, (freshMountCounts.get(sid) ?? 0) + 1);
        else if (!freshMountCounts.has(sid)) freshMountCounts.set(sid, 1);
        if (resolveReady) { const fn = resolveReady; resolveReady = null; fn(el); }
      });
      el.addEventListener('roc-wasm-error', (ev) => {
        if (rejectReady) { const fn = rejectReady; rejectReady = null; fn(new Error(ev.detail?.error || 'mount error')); }
      });
      return promise;
    }

    function getDescriptor(sid) {
      return defaultSessionPool.listSessions().find((s) => s.sessionId === sid) ?? null;
    }

    function renderCounters() {
      const desc = getDescriptor(paneASid);
      const ticks = desc?.tickCount ?? 0;
      if (countEl) countEl.textContent = String(paneAInputs + ticks);
      const isBg = desc?.status === 'background';
      if (paneAEl) paneAEl.classList.toggle('hidden', isBg);
      if (paneBStatusEl) paneBStatusEl.textContent = isBg ? 'foreground (pane-a background)' : 'foreground';
    }

    const readyPromise = Promise.all([
      trackElement(paneAWasm, paneASid),
      trackElement(paneBWasm, paneBSid),
    ]).then(() => {
      renderCounters();
      persistSession(paneASid, 'asteroids', 'pane-a', 'foreground');
      persistSession(paneBSid, 'default-view', 'pane-b', 'foreground');
      solvePreset(currentPreset);
      return true;
    });

    document.getElementById('pane-a-inc')?.addEventListener('click', () => {
      paneAWasm.sendInput(' ', 1);
      paneAInputs += 1;
      renderCounters();
    });
    document.getElementById('preset-single')?.addEventListener('click', () => {
      currentPreset = 'single';
      paneAWasm.background();
      renderCounters();
      solvePreset('single');
      persistSession(paneASid, 'asteroids', 'pane-a', 'background');
    });
    document.getElementById('tick-bg')?.addEventListener('click', () => {
      defaultSessionPool.tickBackground(Date.now(), { onlyBackground: true, respectInterval: false });
      renderCounters();
    });
    document.getElementById('preset-home')?.addEventListener('click', () => {
      currentPreset = 'id_default_home';
      paneAWasm.foreground();
      renderCounters();
      solvePreset('id_default_home');
      persistSession(paneASid, 'asteroids', 'pane-a', 'foreground');
    });

    window.__idWorkspace = Object.freeze({
      ready: readyPromise,
      whenIdle: async () => { await readyPromise; await Promise.all([...pendingOps]); },
      isRealSessionPool: () => WasmSessionPool.isSessionPool(defaultSessionPool),
      getPreset: () => currentPreset,
      getSolvedSlots: () => lastSolvedRects,
      getPaneState: (sid = paneASid) => {
        const desc = getDescriptor(sid);
        return {
          inPool: defaultSessionPool.has(sid),
          sessionId: desc?.sessionId ?? null,
          appId: desc?.appId ?? null,
          status: desc?.status ?? null,
          background: desc?.status === 'background',
          tickCount: desc?.tickCount ?? 0,
          inputCount: sid === paneASid ? paneAInputs : 0,
          restartCount: Math.max(0, (freshMountCounts.get(sid) ?? 0) - 1),
          snapshot: defaultSessionPool.has(sid) ? defaultSessionPool.getSnapshot(sid) : null,
          viewLen: defaultSessionPool.has(sid) ? defaultSessionPool.getView(sid).length : 0,
        };
      },
    });
  </script>
</body>
</html>`);
      return;
    }

    res.writeHead(404, { 'content-type': 'text/plain; charset=utf-8' });
    res.end('Not found');
  };
}

/**
 * E2E-2A Core compliant fixtures plugin.
 * Strictly additive: NEVER mutates `base_fixtures.mjs` commits/files/endpoints/targets.
 */
export async function setupFixtures(fixtureRoot, sharedCtx) {
  fs.mkdirSync(fixtureRoot, { recursive: true });
  if (!Array.isArray(sharedCtx.cleanups)) sharedCtx.cleanups = [];
  if (!sharedCtx.endpoints) sharedCtx.endpoints = {};
  if (!sharedCtx.targets) sharedCtx.targets = {};

  const repoRoot = sharedCtx.repoRoot;
  if (!repoRoot || !fs.existsSync(repoRoot)) {
    throw new Error('core_fixtures requires base_fixtures to initialize sharedCtx.repoRoot first');
  }

  // 1. Additive files under pkgs/id/apps/core-platform-demo/
  const demoScreen = {
    kind: 'screen',
    version: 1,
    width: 12,
    height: 1,
    rows: ['Core E2E OK!'],
    styles: [[
      { x: 0, length: 4, fg: 196, bg: 21, bold: true },
      { x: 5, length: 3, fg: 46, bg: 21, bold: false },
    ]],
  };
  const demoAppDir = path.join(repoRoot, 'pkgs', 'id', 'apps', 'core-platform-demo');
  writeTextFile(path.join(demoAppDir, 'app.toml'), CORE_PLATFORM_DEMO_APP_TOML);
  writeBinaryFile(
    path.join(demoAppDir, 'web', 'core-platform-demo-web.wasm'),
    buildSyntheticWasm({
      prefix: 'web',
      screenJson: demoScreen,
      layoutJson: demoScreen,
      recordsJson: { app: 'core-platform-demo', ticks: 1 },
      wantsJson: { version: 1, wants: [] },
      snapshotJson: { version: 1, state: 'core-demo-ready' },
    }),
  );
  writeBinaryFile(
    path.join(demoAppDir, 'program', 'core-platform-demo.wasm'),
    buildSyntheticWasm({
      prefix: 'plaza',
      screenJson: demoScreen,
      layoutJson: demoScreen,
      recordsJson: { app: 'core-platform-demo', sdk: 'roc' },
      wantsJson: { version: 1, wants: [] },
      snapshotJson: { version: 1, state: 'core-demo-plaza' },
    }),
  );

  // 2. Additive files under pkgs/id/apps/layout/
  const layoutAppDir = path.join(repoRoot, 'pkgs', 'id', 'apps', 'layout');
  const layoutScreen = {
    kind: 'screen',
    version: 1,
    width: 12,
    height: 1,
    rows: ['Layout Meta!'],
    styles: [[{ x: 0, length: 6, fg: 46, bg: 21, bold: true }]],
  };
  writeTextFile(path.join(layoutAppDir, 'app.toml'), LAYOUT_APP_TOML);
  writeBinaryFile(
    path.join(layoutAppDir, 'web', 'layout-web.wasm'),
    buildSyntheticWasm({
      prefix: 'web',
      screenJson: layoutScreen,
      layoutJson: layoutScreen,
      recordsJson: { app: 'layout', preset: 'id_default_home' },
      wantsJson: { version: 1, wants: [] },
      snapshotJson: { version: 1, preset: 'id_default_home' },
    }),
  );
  writeBinaryFile(
    path.join(layoutAppDir, 'program', 'layout.wasm'),
    buildSyntheticWasm({
      prefix: 'plaza',
      omitExport: 'plaza_wants',
      screenJson: layoutScreen,
      layoutJson: layoutScreen,
      recordsJson: { app: 'layout', preset: 'id_default_home' },
      snapshotJson: { version: 1, preset: 'id_default_home' },
    }),
  );
  const layoutRuntimePath = path.join(layoutAppDir, 'layout_runtime.mjs');
  writeTextFile(layoutRuntimePath, LAYOUT_RUNTIME_MJS);

  // 3. Additive pure Roc package under pkgs/id/packages/id-layout/
  const idLayoutDir = path.join(repoRoot, 'pkgs', 'id', 'packages', 'id-layout');
  writeTextFile(path.join(idLayoutDir, 'package.roc'), ID_LAYOUT_PACKAGE_ROC);
  writeTextFile(path.join(idLayoutDir, 'Layout.roc'), ID_LAYOUT_ROC);

  // 4. Copy real JS/JSON/Cargo lock & toolchain assets as regular files (never symlinks)
  // NOTE: Do NOT overwrite `pkgs/id/examples/roc-web-wasm/web/renderer.mjs` (committed by base_fixtures.mjs);
  // instead copy real renderer.mjs to sibling `renderer_embed_impl.mjs` and wire copied `embed.mjs` to it.
  for (const relPath of [
    'pkgs/id/examples/roc-web-wasm/web/runtime.mjs',
    'pkgs/id/contract/shell-contract.v1.json',
    'config/transport-adapters/schema.json',
    'config/transport-adapters/registry.json',
    'pkgs/id/Cargo.lock',
    'pkgs/id/rust-toolchain.toml',
  ]) {
    copyRegularFile(path.join(SOURCE_REPO_ROOT, relPath), path.join(repoRoot, relPath));
  }
  copyRegularFile(
    path.join(SOURCE_REPO_ROOT, 'pkgs/id/examples/roc-web-wasm/web/renderer.mjs'),
    path.join(repoRoot, 'pkgs/id/examples/roc-web-wasm/web/renderer_embed_impl.mjs'),
  );
  const embedSrc = fs.readFileSync(
    path.join(SOURCE_REPO_ROOT, 'pkgs/id/examples/roc-web-wasm/web/embed.mjs'),
    'utf8',
  );
  writeTextFile(
    path.join(repoRoot, 'pkgs/id/examples/roc-web-wasm/web/embed.mjs'),
    embedSrc.replace('from "./renderer.mjs";', 'from "./renderer_embed_impl.mjs";'),
  );

  // 5. Lightweight real id-core (closed transitive subset) + real id-caps (+ Phase-1 compat shim)
  const idCoreDir = path.join(repoRoot, 'pkgs', 'id', 'crates', 'id-core');
  writeTextFile(path.join(idCoreDir, 'Cargo.toml'), ID_CORE_FIXTURE_CARGO_TOML);
  writeTextFile(path.join(idCoreDir, 'src', 'lib.rs'), ID_CORE_FIXTURE_LIB_RS);
  for (const rsFile of [
    'abuse.rs',
    'block_list.rs',
    'canonical_cbor.rs',
    'freshness.rs',
    'hash_profile.rs',
    'id_shape.rs',
    'json_unique.rs',
    'layout.rs',
    'presentation_asset.rs',
    'presentation_fallback.rs',
    'presentation_policy.rs',
    'signed_envelope.rs',
    'world_presentation.rs',
  ]) {
    copyRegularFile(
      path.join(SOURCE_REPO_ROOT, 'pkgs', 'id', 'crates', 'id-core', 'src', rsFile),
      path.join(idCoreDir, 'src', rsFile),
    );
  }
  writeTextFile(path.join(idCoreDir, 'src', 'graph', 'mod.rs'), ID_CORE_FIXTURE_GRAPH_MOD_RS);
  for (const graphFile of [
    'cursor.rs',
    'navigation.rs',
    'navigation_wire.rs',
    'query.rs',
    'term.rs',
  ]) {
    copyRegularFile(
      path.join(SOURCE_REPO_ROOT, 'pkgs', 'id', 'crates', 'id-core', 'src', 'graph', graphFile),
      path.join(idCoreDir, 'src', 'graph', graphFile),
    );
  }
  copyDirRegular(
    path.join(SOURCE_REPO_ROOT, 'pkgs', 'id', 'crates', 'id-core', 'src', 'world_presentation'),
    path.join(idCoreDir, 'src', 'world_presentation'),
  );

  const idCapsDir = path.join(repoRoot, 'pkgs', 'id', 'crates', 'id-caps');
  copyRegularFile(
    path.join(SOURCE_REPO_ROOT, 'pkgs', 'id', 'crates', 'id-caps', 'Cargo.toml'),
    path.join(idCapsDir, 'Cargo.toml'),
  );
  copyDirRegular(
    path.join(SOURCE_REPO_ROOT, 'pkgs', 'id', 'crates', 'id-caps', 'src'),
    path.join(idCapsDir, 'src'),
  );
  const idCapsLibRsPath = path.join(idCapsDir, 'src', 'lib.rs');
  fs.writeFileSync(
    idCapsLibRsPath,
    `${fs.readFileSync(idCapsLibRsPath, 'utf8')}\n${ID_CAPS_PHASE1_COMPAT_SHIM}`,
    'utf8',
  );
  const providerRegistryPath = path.join(idCapsDir, 'provider_registry.json');
  const permissionsRuntimePath = path.join(idCapsDir, 'permissions_runtime.mjs');
  writeTextFile(providerRegistryPath, JSON.stringify(buildProviderRegistryData(), null, 2));
  writeTextFile(permissionsRuntimePath, PERMISSIONS_RUNTIME_MJS);

  // 6. Real zero-dep id-render + real fleet-transport + lightweight id-worlds + minimal protocol platform crates
  const idRenderDir = path.join(repoRoot, 'pkgs', 'id', 'crates', 'id-render');
  copyRegularFile(
    path.join(SOURCE_REPO_ROOT, 'pkgs', 'id', 'crates', 'id-render', 'Cargo.toml'),
    path.join(idRenderDir, 'Cargo.toml'),
  );
  copyDirRegular(
    path.join(SOURCE_REPO_ROOT, 'pkgs', 'id', 'crates', 'id-render', 'src'),
    path.join(idRenderDir, 'src'),
  );

  const fleetTransportDir = path.join(repoRoot, 'pkgs', 'fleet', 'crates', 'fleet-transport');
  writeTextFile(path.join(fleetTransportDir, 'Cargo.toml'), FLEET_TRANSPORT_FIXTURE_CARGO_TOML);
  copyDirRegular(
    path.join(SOURCE_REPO_ROOT, 'pkgs', 'fleet', 'crates', 'fleet-transport', 'src'),
    path.join(fleetTransportDir, 'src'),
  );

  const idWorldsDir = path.join(repoRoot, 'pkgs', 'id', 'crates', 'id-worlds');
  writeTextFile(path.join(idWorldsDir, 'Cargo.toml'), ID_WORLDS_FIXTURE_CARGO_TOML);
  writeTextFile(path.join(idWorldsDir, 'src', 'lib.rs'), ID_WORLDS_FIXTURE_LIB_RS);
  writeTextFile(path.join(idWorldsDir, 'src', 'world_native.rs'), ID_WORLDS_FIXTURE_WORLD_NATIVE_RS);
  writeTextFile(path.join(idWorldsDir, 'src', 'world_terminal.rs'), ID_WORLDS_FIXTURE_WORLD_TERMINAL_RS);

  const shellContractPath = path.join(repoRoot, 'pkgs', 'id', 'contract', 'shell-contract.v1.json');
  const transportSchemaPath = path.join(repoRoot, 'config', 'transport-adapters', 'schema.json');
  const transportRegistryPath = path.join(repoRoot, 'config', 'transport-adapters', 'registry.json');
  const transportRouterPath = path.join(idWorldsDir, 'multi_transport', 'router.mjs');
  writeTextFile(transportRouterPath, MULTI_TRANSPORT_ROUTER_MJS);

  for (const platCrate of ['id-platform-html', 'id-platform-gopher', 'id-platform-gemini']) {
    const cDir = path.join(repoRoot, 'pkgs', 'id', 'crates', platCrate);
    const { cargoToml, libRs } = buildMinimalPlatformCrate(platCrate);
    writeTextFile(path.join(cDir, 'Cargo.toml'), cargoToml);
    writeTextFile(path.join(cDir, 'src', 'lib.rs'), libRs);
  }

  // 6. Additive examples under pkgs/id/examples/roc-{stdio,html,gopher,gemini,telnet,ssh,world}/
  const rocStdioDir = path.join(repoRoot, 'pkgs', 'id', 'examples', 'roc-stdio');
  writeTextFile(path.join(rocStdioDir, 'platform.roc'), ROC_STDIO_PLATFORM_ROC);
  writeTextFile(path.join(rocStdioDir, 'README.md'), '# roc-stdio line-oriented platform\n');
  writeTextFile(path.join(rocStdioDir, 'core-stdio-app.mjs'), CORE_STDIO_APP_MJS);

  for (const exName of ['roc-html', 'roc-gopher', 'roc-gemini', 'roc-telnet', 'roc-ssh']) {
    const exDir = path.join(repoRoot, 'pkgs', 'id', 'examples', exName);
    writeTextFile(path.join(exDir, 'README.md'), `# ${exName} platform example\n`);
  }

  const rocWorldDir = path.join(repoRoot, 'pkgs', 'id', 'examples', 'roc-world');
  writeTextFile(path.join(rocWorldDir, 'package.roc'), ROC_WORLD_PACKAGE_ROC);
  writeTextFile(path.join(rocWorldDir, 'platform-pure.roc'), ROC_WORLD_PLATFORM_PURE_ROC);
  writeTextFile(path.join(rocWorldDir, 'Ui.roc'), ROC_WORLD_UI_ROC);
  writeTextFile(path.join(rocWorldDir, 'Line.roc'), ROC_WORLD_LINE_ROC);

  const rustGuestWasmPath = path.join(rocWorldDir, 'core-rust-guest.wasm');
  const zigGuestWasmPath = path.join(rocWorldDir, 'core-zig-guest.wasm');
  const pureGuestWasmPath = path.join(rocWorldDir, 'core-pure-guest.wasm');

  writeBinaryFile(
    rustGuestWasmPath,
    buildSyntheticWasm({
      prefix: 'plaza',
      screenJson: demoScreen,
      layoutJson: demoScreen,
      recordsJson: { sdk: 'rust-world', ok: true },
      wantsJson: { version: 1, wants: [] },
      snapshotJson: { version: 1, sdk: 'rust-world' },
    }),
  );
  writeBinaryFile(
    zigGuestWasmPath,
    buildSyntheticWasm({
      prefix: 'plaza',
      screenJson: demoScreen,
      layoutJson: demoScreen,
      recordsJson: { sdk: 'zig-sdk', ok: true },
      wantsJson: { version: 1, wants: [] },
      snapshotJson: { version: 1, sdk: 'zig-sdk' },
    }),
  );
  writeBinaryFile(
    pureGuestWasmPath,
    buildSyntheticWasm({
      prefix: 'plaza',
      omitExport: 'plaza_wants',
      screenJson: demoScreen,
      layoutJson: demoScreen,
      recordsJson: { sdk: 'roc-pure', pure: true },
      snapshotJson: { version: 1, sdk: 'roc-pure' },
    }),
  );

  // 7. Namespaced stdio command (cwd-relative inside repoRoot so cloneMutatedRepoContext rebases it!)
  sharedCtx.targets.stdioCommands = {
    ...(sharedCtx.targets.stdioCommands ?? {}),
    core_stdio: {
      command: process.execPath,
      cwd: rocStdioDir,
      args: ['./core-stdio-app.mjs'],
    },
  };

  // 8. Isolated pipeline directories under fixtureRoot (outside sharedCtx.repoRoot!)
  const stageDir = path.join(fixtureRoot, '.core-pipeline-stage');
  const builtPipeline = buildCompliantGitAndDriveFixture(stageDir);
  const pipelineRepo = path.join(fixtureRoot, 'core-pipeline-repo');
  const fleetRepo = path.join(fixtureRoot, 'core-fleet-repo');
  const drivePath = path.join(fixtureRoot, 'core-drive-dir');
  const driveListingJson = path.join(fixtureRoot, 'core-drive-listing.json');
  fs.renameSync(builtPipeline.repoDir, pipelineRepo);
  fs.renameSync(builtPipeline.fleetDir, fleetRepo);
  fs.renameSync(builtPipeline.driveMirrorDir, drivePath);
  fs.renameSync(builtPipeline.driveListingJsonPath, driveListingJson);
  fs.rmSync(stageDir, { recursive: true, force: true });

  // 9. Namespaced ephemeral protocol servers (127.0.0.1:0, cleanups pushed to sharedCtx.cleanups)
  const coreHttpSrv = await startMockHttpServer(buildCoreHttpHandler());
  sharedCtx.cleanups.push(() => coreHttpSrv.close());
  sharedCtx.endpoints.coreHttp = coreHttpSrv.url;

  const coreGopherSrv = await createMockGopherServer((selector, query) => {
    if (selector === '/search' && query !== null) {
      return `iSearch hits for ${query}\tfake\t127.0.0.1\t0\r\n0Match: ${query}\t/doc/1\t127.0.0.1\t${coreGopherSrv.port}\r\n.\r\n`;
    }
    if (selector === '/doc/1') {
      return 'Core Gopher Text\r\n..leading-dot\r\n.\r\n';
    }
    return [
      'iCore Gopher Platform\tfake\t127.0.0.1\t0',
      `0Read Text\t/doc/1\t127.0.0.1\t${coreGopherSrv.port}`,
      `1Apps Menu\t/sub\t127.0.0.1\t${coreGopherSrv.port}`,
      `7Search Apps\t/search\t127.0.0.1\t${coreGopherSrv.port}`,
      `hHTML View\tURL:http://127.0.0.1/\t127.0.0.1\t${coreGopherSrv.port}`,
      '.',
      '',
    ].join('\r\n');
  });
  sharedCtx.cleanups.push(() => coreGopherSrv.close());
  sharedCtx.endpoints.coreGopher = { host: coreGopherSrv.host, port: coreGopherSrv.port };

  const coreCertDir = path.join(fixtureRoot, 'core-certs');
  fs.mkdirSync(coreCertDir, { recursive: true });
  const coreCert = await generateSelfSignedCert(coreCertDir, 'localhost');
  const coreGeminiSrv = await createMockGeminiServer({
    cert: coreCert.cert,
    key: coreCert.key,
    handler(reqUrl) {
      const u = new URL(reqUrl);
      if (u.pathname === '/input') return '10 Enter command\r\n';
      if (u.pathname === '/secret') return '11 Enter passcode\r\n';
      if (u.pathname === '/redirect') return `30 gemini://127.0.0.1:${coreGeminiSrv.port}/\r\n`;
      if (u.pathname === '/loop') return `30 gemini://127.0.0.1:${coreGeminiSrv.port}/loop\r\n`;
      if (u.pathname === '/temp-fail') return '40 Temporary failure\r\n';
      if (u.pathname === '/missing') return '51 Not found\r\n';
      if (u.pathname === '/cert-required') return '60 Client certificate required\r\n';
      return [
        '20 text/gemini; charset=utf-8\r\n',
        '# Core Gemini Platform\n',
        '## Directory\n',
        '=> /input Prompt Input\n',
        '* Gemtext list item\n',
        '> Quoted block\n',
        '```txt\n',
        'code block line\n',
        '```\n',
      ].join('');
    },
  });
  sharedCtx.cleanups.push(() => coreGeminiSrv.close());
  sharedCtx.endpoints.coreGemini = {
    host: coreGeminiSrv.host,
    port: coreGeminiSrv.port,
    fingerprint: coreGeminiSrv.fingerprint,
    certDir: coreCertDir,
  };

  const coreTelnetSrv = await createMockTelnetServer((socket) => {
    const parser = new TelnetStreamParser();
    socket.write(Buffer.from([
      TELNET.IAC, TELNET.DO, TELNET_OPT.NAWS,
      TELNET.IAC, TELNET.DO, TELNET_OPT.TTYPE,
      TELNET.IAC, TELNET.WILL, TELNET_OPT.ECHO,
      TELNET.IAC, TELNET.WILL, TELNET_OPT.SGA,
    ]));
    socket.write('WELCOME CORE-TELNET\r\n');
    socket.on('data', (chunk) => {
      const { dataBuf, newCommands } = parser.feed(chunk);
      for (const c of newCommands) {
        if (c.cmd === TELNET.WILL && c.opt === TELNET_OPT.TTYPE) {
          socket.write(Buffer.from([TELNET.IAC, TELNET.SB, TELNET_OPT.TTYPE, TTYPE.SEND, TELNET.IAC, TELNET.SE]));
        } else if (c.cmd === TELNET.SB && c.opt === TELNET_OPT.NAWS && c.payload && c.payload.length >= 4) {
          const cols = (c.payload[0] << 8) | c.payload[1];
          const rows = (c.payload[2] << 8) | c.payload[3];
          socket.write(`NAWS=${cols}x${rows}\r\n`);
        } else if (c.cmd === TELNET.SB && c.opt === TELNET_OPT.TTYPE && c.payload && c.payload[0] === TTYPE.IS) {
          const term = c.payload.subarray(1).toString('ascii');
          socket.write(`TTYPE=${term}\r\n`);
        }
      }
      if (dataBuf.length > 0) {
        const text = dataBuf.toString('utf8');
        for (const line of text.split(/\r?\n/).filter(Boolean)) {
          socket.write(`ECHO:${line}\r\n`);
        }
      }
    });
  });
  sharedCtx.cleanups.push(() => coreTelnetSrv.close());
  sharedCtx.endpoints.coreTelnet = { host: coreTelnetSrv.host, port: coreTelnetSrv.port };

  const coreSshSrv = await createMockSshBannerServer({
    banner: 'SSH-2.0-id_core_e2e_1.0',
    sendKexInit: true,
  });
  sharedCtx.cleanups.push(() => coreSshSrv.close());
  sharedCtx.endpoints.coreSsh = {
    host: coreSshSrv.host,
    port: coreSshSrv.port,
    banner: coreSshSrv.banner,
  };

  // 10. Plain JSON-compatible target metadata strictly under sharedCtx.targets.coreSuite
  sharedCtx.targets.coreSuite = {
    pipelineRepo,
    fleetRepo,
    drivePath,
    driveMode: 'local-dir',
    driveListingJson,
    baseRef: 'main',
    headRef: 'feat/id-multiplatform-suite',
    transportSchemaPath,
    transportRegistryPath,
    transportRouterPath,
    shellContractPath,
    permissionsRuntimePath,
    providerRegistryPath,
    layoutRuntimePath,
    rustGuestWasmPath,
    zigGuestWasmPath,
    pureGuestWasmPath,
  };

  return sharedCtx;
}
