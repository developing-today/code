//! Capability classes — the user-meaningful disclosure each capability
//! name maps to (#5999 §2), and the shipped class table.
//!
//! A class is one sentence of consequence a person can act on. Class
//! assignment is registry data: [`ProviderManifest`] carries a `class`
//! field naming an id in this table (#5999 §2.4 — prefix guessing is
//! explicitly rejected, so nothing here derives a class from a name).
//! Message *text* is client-side, keyed by class id: the registry entry
//! supplies the id, never the sentence, so a server cannot soften the
//! wording of the warning it triggers. The sentences below are the
//! §2.2/§2.3 semantics; final copy is #5960's wording review (#5999
//! §9.4).
//!
//! Fail-closed in both directions (#5999 §2.4): a capability name with
//! no class assignment, and a class id this table does not know, both
//! resolve to [`CLASS_UNKNOWN`] — disclosing, and subsumed by nothing,
//! so it triggers whenever it is new. Names registered after #5999's
//! table was written carried [`CLASS_UNKNOWN`] until the #13004 design
//! pass (`doc/2026-11-23T07-06-00Z_design_id_capability_class_assignments/`)
//! assigned them classes — table version 2. A name registered later
//! still carries [`CLASS_UNKNOWN`] until a design pass assigns it one;
//! the tests below pin which names those are (none, today), so the gap
//! cannot grow silently.
//!
//! The comparison that consumes these classes (message sets,
//! subsumption, trigger rules) is #5999 §6's contract, implemented by
//! #12921; this module is the vocabulary it reads.
//!
//! [`ProviderManifest`]: crate::world_caps::ProviderManifest

use crate::world_caps::{ProviderManifest, ProviderRegistry};

/// The version of the shipped class table, recorded alongside every
/// comparison a client computes (#5999 §2.4): if the version changed
/// since a baseline was accepted, the comparison is recomputed under
/// the newer table. Bump it whenever a class is added, split, or
/// merged — never for a wording-only edit.
///
/// Version 2 (#13004): eight classes added for the post-#5999
/// registrations.
///
/// Version 3: ten classes added for Tier 1-3 layout introspection,
/// layout integration, Python sandbox execution, app IPC, cross-world
/// portals, global stream writes, and device clipboard read/write.
pub const CAP_CLASS_TABLE_VERSION: u32 = 3;

/// Messageless: reading a clock, a random number, platform data types,
/// or the world's own metadata discloses nothing a person would decide
/// on (#5999 §2.2).
pub const CLASS_NONE: &str = "cap.none";
/// "See who is in this world, and when they arrive or leave."
pub const CLASS_WORLD_PRESENCE: &str = "world.presence";
/// "Read this world's chat history."
pub const CLASS_CHAT_READ: &str = "chat.read";
/// "Post messages to this world's chat as this world."
pub const CLASS_CHAT_WRITE: &str = "chat.write";
/// "Read the records this world stores."
pub const CLASS_WORLD_RECORDS: &str = "world.records";
/// "Schedule actions that run later, without you present."
pub const CLASS_WORLD_SCHEDULE: &str = "world.schedule";
/// "Draw a full-screen UI in your client."
pub const CLASS_DEVICE_SCREEN: &str = "device.screen";
/// "Interpret your keyboard input."
pub const CLASS_DEVICE_KEYBOARD: &str = "device.keyboard";
/// "Use this device's location."
pub const CLASS_DEVICE_LOCATION: &str = "device.location";
/// "Store data in this world so it persists between visits." The
/// world-storage writes — `kv.set`/`kv.delete`/`blob.put`/
/// `blob.delete` (#13004 §1). Incomparable with [`CLASS_WORLD_RECORDS`].
pub const CLASS_WORLD_STORAGE: &str = "world.storage";
/// "Send notifications to this world's users." — `notify` (#13004 §2).
/// Incomparable with [`CLASS_CHAT_WRITE`].
pub const CLASS_WORLD_NOTIFY: &str = "world.notify";
/// "Show you forms and collect what you enter in them." —
/// `form.present`/`form.result`/`form.cancel` (#13004 §4).
/// Incomparable with [`CLASS_DEVICE_SCREEN`].
pub const CLASS_DEVICE_FORM: &str = "device.form";
/// "Use this device's microphone to turn what you say into text for
/// this world." — `speech.transcribe`, on-device (#13004 §5).
/// Subsumed by [`CLASS_DEVICE_MICROPHONE_CAPTURE`].
pub const CLASS_DEVICE_MICROPHONE: &str = "device.microphone";
/// "Send this device's microphone audio to this world." —
/// `speech.capture`, raw audio leaves the device (#13004 §5).
pub const CLASS_DEVICE_MICROPHONE_CAPTURE: &str = "device.microphone.capture";
/// "Speak text aloud through this device." — `speech.synthesize`
/// (#13004 §5).
pub const CLASS_DEVICE_SPEAKER: &str = "device.speaker";
/// "Read files you choose on this device." — `client.file.read`, the
/// user's own files under a user-selected root (#13004 §6). Not
/// [`CLASS_FS_READ_ARBITRARY`] and not [`CLASS_FS_SANDBOX`]: no
/// subsumption runs between them in either direction.
pub const CLASS_FS_READ_SELECTED: &str = "fs.read.selected";
/// "Show notifications on this device." — `client.notify` (#13004 §6).
/// Incomparable with [`CLASS_WORLD_NOTIFY`].
pub const CLASS_DEVICE_NOTIFY: &str = "device.notify";
/// "See the layout, sizes, and app names of other panes on your current page."
/// — Tier 1 layout introspection (`layout.inspect.page`). Subsumed by
/// [`CLASS_LAYOUT_PAGES`] and [`CLASS_LAYOUT_BACKGROUND`].
pub const CLASS_LAYOUT_PAGE: &str = "layout.page";
/// Tier 2 layout introspection (`layout.inspect.pages`).
///
/// "See all of your open and saved layout pages, including pages that do not
/// contain this app." Subsumes [`CLASS_LAYOUT_PAGE`] and is subsumed by
/// [`CLASS_LAYOUT_BACKGROUND`].
pub const CLASS_LAYOUT_PAGES: &str = "layout.pages";
/// "See metadata and activity of backgrounded, hidden, and escalated apps
/// across your workspace." — Tier 3 layout introspection
/// (`layout.inspect.background`), sensor-like and excluded from `*`.
pub const CLASS_LAYOUT_BACKGROUND: &str = "layout.background";
/// "Integrate directly with another app and combine permissions across both
/// apps." — `layout.integrate`. Incomparable with layout inspection classes.
pub const CLASS_LAYOUT_INTEGRATE: &str = "layout.integrate";
/// "Run Python code in a sandboxed interpreter." — `exec.python`.
pub const CLASS_EXEC_PYTHON: &str = "exec.python";
/// "Communicate directly with other apps and components in your workspace." —
/// `ipc.call` and `ipc.subscribe`.
pub const CLASS_APP_IPC: &str = "app.ipc";
/// "Send messages across portals to other mutually granted worlds." —
/// `portal.send`.
pub const CLASS_WORLD_PORTAL: &str = "world.portal";
/// "Post items, replies, or app results to the global stream." —
/// `stream.post`. Incomparable with [`CLASS_CHAT_WRITE`].
pub const CLASS_STREAM_WRITE: &str = "stream.write";
/// "Read text from your clipboard." — `clipboard.read`. Incomparable with
/// [`CLASS_DEVICE_CLIPBOARD_WRITE`].
pub const CLASS_DEVICE_CLIPBOARD_READ: &str = "device.clipboard.read";
/// "Write text to your clipboard." — `clipboard.write`. Incomparable with
/// [`CLASS_DEVICE_CLIPBOARD_READ`].
pub const CLASS_DEVICE_CLIPBOARD_WRITE: &str = "device.clipboard.write";
/// Reserved (#5999 §2.3): sandboxed file read+write, a slot held ahead
/// of the provider that needs it (#5958 S12).
pub const CLASS_FS_SANDBOX: &str = "fs.sandbox";
/// Reserved (#5999 §2.3): arbitrary file read (#5958 S12). Subsumes
/// [`CLASS_FS_SANDBOX`] under #5999 §3's order.
pub const CLASS_FS_READ_ARBITRARY: &str = "fs.read.arbitrary";
/// Reserved (#5999 §2.3): arbitrary network out (#5958 S12).
pub const CLASS_NET_OUT: &str = "net.out";
/// The fail-closed class: a name with no assignment, or an id this
/// table does not know, resolves here. Always disclosing; subsumed by
/// nothing (#5999 §2.4).
pub const CLASS_UNKNOWN: &str = "unknown";

/// One class in the shipped table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapClass {
    /// The class id a manifest's `class` field names.
    pub id: &'static str,
    /// The client-side sentence for this class, or `None` when the
    /// class is messageless (it discloses nothing).
    pub message: Option<&'static str>,
    /// True for the §2.3 classes, whose slots the table holds ahead of
    /// the vocabulary that needs them.
    pub reserved: bool,
}

impl CapClass {
    /// Whether this class discloses — it has a message a person can
    /// act on. Only [`CLASS_NONE`] is messageless.
    #[must_use]
    pub const fn disclosing(&self) -> bool {
        self.message.is_some()
    }

    /// True when this class is the messageless [`CLASS_NONE`] slot.
    #[must_use]
    pub fn is_none(&self) -> bool {
        self.id == CLASS_NONE
    }

    /// True when this class is the fail-closed [`CLASS_UNKNOWN`] slot.
    #[must_use]
    pub fn is_unknown(&self) -> bool {
        self.id == CLASS_UNKNOWN
    }

    /// True when this class is a reserved §2.3 slot.
    #[must_use]
    pub const fn is_reserved(&self) -> bool {
        self.reserved
    }
}

/// The `unknown` class, as a value: the resolution target for every
/// fail-closed lookup in this module.
pub const UNKNOWN_CAP_CLASS: CapClass = CapClass {
    id: CLASS_UNKNOWN,
    message: Some("Do something this version of the app cannot describe."),
    reserved: false,
};

/// The shipped class table: #5999 §2.2's classes, then the #13004
/// classes, then §2.3's reserved classes, then `unknown`. Versioned by [`CAP_CLASS_TABLE_VERSION`].
pub const CAP_CLASSES: &[CapClass] = &[
    CapClass {
        id: CLASS_NONE,
        message: None,
        reserved: false,
    },
    CapClass {
        id: CLASS_WORLD_PRESENCE,
        message: Some("See who is in this world, and when they arrive or leave."),
        reserved: false,
    },
    CapClass {
        id: CLASS_CHAT_READ,
        message: Some("Read this world's chat history."),
        reserved: false,
    },
    CapClass {
        id: CLASS_CHAT_WRITE,
        message: Some("Post messages to this world's chat as this world."),
        reserved: false,
    },
    CapClass {
        id: CLASS_WORLD_RECORDS,
        message: Some("Read the records this world stores."),
        reserved: false,
    },
    CapClass {
        id: CLASS_WORLD_SCHEDULE,
        message: Some("Schedule actions that run later, without you present."),
        reserved: false,
    },
    CapClass {
        id: CLASS_DEVICE_SCREEN,
        message: Some("Draw a full-screen UI in your client."),
        reserved: false,
    },
    CapClass {
        id: CLASS_DEVICE_KEYBOARD,
        message: Some("Interpret your keyboard input."),
        reserved: false,
    },
    CapClass {
        id: CLASS_DEVICE_LOCATION,
        message: Some("Use this device's location."),
        reserved: false,
    },
    CapClass {
        id: CLASS_WORLD_STORAGE,
        message: Some("Store data in this world so it persists between visits."),
        reserved: false,
    },
    CapClass {
        id: CLASS_WORLD_NOTIFY,
        message: Some("Send notifications to this world's users."),
        reserved: false,
    },
    CapClass {
        id: CLASS_DEVICE_FORM,
        message: Some("Show you forms and collect what you enter in them."),
        reserved: false,
    },
    CapClass {
        id: CLASS_DEVICE_MICROPHONE,
        message: Some(
            "Use this device's microphone to turn what you say into text for this world.",
        ),
        reserved: false,
    },
    CapClass {
        id: CLASS_DEVICE_MICROPHONE_CAPTURE,
        message: Some("Send this device's microphone audio to this world."),
        reserved: false,
    },
    CapClass {
        id: CLASS_DEVICE_SPEAKER,
        message: Some("Speak text aloud through this device."),
        reserved: false,
    },
    CapClass {
        id: CLASS_FS_READ_SELECTED,
        message: Some("Read files you choose on this device."),
        reserved: false,
    },
    CapClass {
        id: CLASS_DEVICE_NOTIFY,
        message: Some("Show notifications on this device."),
        reserved: false,
    },
    CapClass {
        id: CLASS_LAYOUT_PAGE,
        message: Some("See the layout, sizes, and app names of other panes on your current page."),
        reserved: false,
    },
    CapClass {
        id: CLASS_LAYOUT_PAGES,
        message: Some(
            "See all of your open and saved layout pages, including pages that do not contain this app.",
        ),
        reserved: false,
    },
    CapClass {
        id: CLASS_LAYOUT_BACKGROUND,
        message: Some(
            "See metadata and activity of backgrounded, hidden, and escalated apps across your workspace.",
        ),
        reserved: false,
    },
    CapClass {
        id: CLASS_LAYOUT_INTEGRATE,
        message: Some(
            "Integrate directly with another app and combine permissions across both apps.",
        ),
        reserved: false,
    },
    CapClass {
        id: CLASS_EXEC_PYTHON,
        message: Some("Run Python code in a sandboxed interpreter."),
        reserved: false,
    },
    CapClass {
        id: CLASS_APP_IPC,
        message: Some("Communicate directly with other apps and components in your workspace."),
        reserved: false,
    },
    CapClass {
        id: CLASS_WORLD_PORTAL,
        message: Some("Send messages across portals to other mutually granted worlds."),
        reserved: false,
    },
    CapClass {
        id: CLASS_STREAM_WRITE,
        message: Some("Post items, replies, or app results to the global stream."),
        reserved: false,
    },
    CapClass {
        id: CLASS_DEVICE_CLIPBOARD_READ,
        message: Some("Read text from your clipboard."),
        reserved: false,
    },
    CapClass {
        id: CLASS_DEVICE_CLIPBOARD_WRITE,
        message: Some("Write text to your clipboard."),
        reserved: false,
    },
    CapClass {
        id: CLASS_FS_SANDBOX,
        message: Some("Read and write files in this world's own storage."),
        reserved: true,
    },
    CapClass {
        id: CLASS_FS_READ_ARBITRARY,
        message: Some("Read any file this server can read."),
        reserved: true,
    },
    CapClass {
        id: CLASS_NET_OUT,
        message: Some("Connect to any host on the network."),
        reserved: true,
    },
    UNKNOWN_CAP_CLASS,
];

/// Look a class id up in the shipped table. `None` for an id the table
/// does not know — callers that cannot tolerate that use
/// [`resolve_cap_class`], which fails closed.
#[must_use]
pub fn cap_class(id: &str) -> Option<&'static CapClass> {
    CAP_CLASSES.iter().find(|class| class.id == id)
}

/// Resolve a class id to a class in the shipped table, failing closed:
/// an id the table does not know (a newer registry than the client)
/// resolves to [`UNKNOWN_CAP_CLASS`] (#5999 §2.4).
#[must_use]
pub fn resolve_cap_class(id: &str) -> &'static CapClass {
    cap_class(id).unwrap_or(&UNKNOWN_CAP_CLASS)
}

/// True when `id` is registered in the shipped [`CAP_CLASSES`] table.
#[must_use]
pub fn is_known_cap_class(id: &str) -> bool {
    cap_class(id).is_some()
}

impl ProviderManifest {
    /// This provider's capability class, resolved against the shipped
    /// table. A manifest whose `class` id the table does not know
    /// resolves to the `unknown` class — fail-closed (#5999 §2.4).
    #[must_use]
    pub fn cap_class(&self) -> &'static CapClass {
        resolve_cap_class(self.class)
    }
}

impl ProviderRegistry {
    /// The capability class of the provider registered under `name`.
    /// An unregistered name resolves to the `unknown` class, mirroring
    /// the ledger's `<unknown>` usage bucket (#5999 §2.4).
    #[must_use]
    pub fn class_for_name(&self, name: &str) -> &'static CapClass {
        match self.get(name) {
            Some(manifest) => manifest.cap_class(),
            None => &UNKNOWN_CAP_CLASS,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::world_caps::{CATALOG_ENTRIES, PROVIDER_REGISTRY};

    #[test]
    fn shipped_table_is_exactly_the_5999_and_13004_table() {
        let ids: Vec<&str> = CAP_CLASSES.iter().map(|class| class.id).collect();
        assert_eq!(
            ids,
            [
                CLASS_NONE,
                CLASS_WORLD_PRESENCE,
                CLASS_CHAT_READ,
                CLASS_CHAT_WRITE,
                CLASS_WORLD_RECORDS,
                CLASS_WORLD_SCHEDULE,
                CLASS_DEVICE_SCREEN,
                CLASS_DEVICE_KEYBOARD,
                CLASS_DEVICE_LOCATION,
                CLASS_WORLD_STORAGE,
                CLASS_WORLD_NOTIFY,
                CLASS_DEVICE_FORM,
                CLASS_DEVICE_MICROPHONE,
                CLASS_DEVICE_MICROPHONE_CAPTURE,
                CLASS_DEVICE_SPEAKER,
                CLASS_FS_READ_SELECTED,
                CLASS_DEVICE_NOTIFY,
                CLASS_LAYOUT_PAGE,
                CLASS_LAYOUT_PAGES,
                CLASS_LAYOUT_BACKGROUND,
                CLASS_LAYOUT_INTEGRATE,
                CLASS_EXEC_PYTHON,
                CLASS_APP_IPC,
                CLASS_WORLD_PORTAL,
                CLASS_STREAM_WRITE,
                CLASS_DEVICE_CLIPBOARD_READ,
                CLASS_DEVICE_CLIPBOARD_WRITE,
                CLASS_FS_SANDBOX,
                CLASS_FS_READ_ARBITRARY,
                CLASS_NET_OUT,
                CLASS_UNKNOWN,
            ]
        );
        // Exactly the three §2.3 classes are reserved slots.
        let reserved: Vec<&str> = CAP_CLASSES
            .iter()
            .filter(|class| class.reserved)
            .map(|class| class.id)
            .collect();
        assert_eq!(
            reserved,
            [CLASS_FS_SANDBOX, CLASS_FS_READ_ARBITRARY, CLASS_NET_OUT]
        );
        assert_eq!(CAP_CLASS_TABLE_VERSION, 3);
    }

    #[test]
    fn section_22_assignments_hold_for_every_member() {
        // #5999 §2.2's member lists, name by name, plus http.fetch in
        // §2.3's reserved net.out slot (it is the arbitrary-network-out
        // provider the slot exists for), plus the #13004 (v2) and multi-platform (v3) assignments.
        let expected: &[(&str, &str)] = &[
            ("time.now", CLASS_NONE),
            ("time.tick", CLASS_NONE),
            ("random.u64", CLASS_NONE),
            ("world.info", CLASS_NONE),
            ("RocJson", CLASS_NONE),
            ("RocGrid", CLASS_NONE),
            ("RocText", CLASS_NONE),
            ("RocCap", CLASS_NONE),
            ("players", CLASS_WORLD_PRESENCE),
            ("players.list", CLASS_WORLD_PRESENCE),
            ("chat.history", CLASS_CHAT_READ),
            ("chat.say", CLASS_CHAT_WRITE),
            ("records.read", CLASS_WORLD_RECORDS),
            ("schedule.at", CLASS_WORLD_SCHEDULE),
            ("schedule.cancel", CLASS_WORLD_SCHEDULE),
            ("Screen", CLASS_DEVICE_SCREEN),
            ("Key", CLASS_DEVICE_KEYBOARD),
            ("loc.position", CLASS_DEVICE_LOCATION),
            ("loc.watch", CLASS_DEVICE_LOCATION),
            ("http.fetch", CLASS_NET_OUT),
            // The #13004 assignments (table version 2).
            ("kv.get", CLASS_WORLD_RECORDS),
            ("blob.get", CLASS_WORLD_RECORDS),
            ("kv.set", CLASS_WORLD_STORAGE),
            ("kv.delete", CLASS_WORLD_STORAGE),
            ("blob.put", CLASS_WORLD_STORAGE),
            ("blob.delete", CLASS_WORLD_STORAGE),
            ("notify", CLASS_WORLD_NOTIFY),
            ("device.info", CLASS_NONE),
            ("form.present", CLASS_DEVICE_FORM),
            ("form.result", CLASS_DEVICE_FORM),
            ("form.cancel", CLASS_DEVICE_FORM),
            ("speech.transcribe", CLASS_DEVICE_MICROPHONE),
            ("speech.capture", CLASS_DEVICE_MICROPHONE_CAPTURE),
            ("speech.synthesize", CLASS_DEVICE_SPEAKER),
            ("AudioOut", CLASS_DEVICE_SPEAKER),
            ("client.file.read", CLASS_FS_READ_SELECTED),
            ("client.notify", CLASS_DEVICE_NOTIFY),
            // Multi-platform, layout introspection & composition assignments (table version 3).
            ("Term", CLASS_NONE),
            ("Ui", CLASS_NONE),
            ("Line", CLASS_NONE),
            ("LayoutPure", CLASS_NONE),
            ("Qr", CLASS_NONE),
            ("Pdf", CLASS_NONE),
            ("layout.self", CLASS_NONE),
            ("embed.slot", CLASS_NONE),
            ("layout.inspect.page", CLASS_LAYOUT_PAGE),
            ("layout.inspect.pages", CLASS_LAYOUT_PAGES),
            ("layout.inspect.background", CLASS_LAYOUT_BACKGROUND),
            ("net.connect", CLASS_NET_OUT),
            ("net.send", CLASS_NET_OUT),
            ("net.close", CLASS_NET_OUT),
            ("http.request", CLASS_NET_OUT),
            ("ws.connect", CLASS_NET_OUT),
            ("ws.send", CLASS_NET_OUT),
            ("ws.close", CLASS_NET_OUT),
            ("exec.python", CLASS_EXEC_PYTHON),
            ("ipc.call", CLASS_APP_IPC),
            ("ipc.subscribe", CLASS_APP_IPC),
            ("layout.integrate", CLASS_LAYOUT_INTEGRATE),
            ("portal.send", CLASS_WORLD_PORTAL),
            ("stream.post", CLASS_STREAM_WRITE),
            ("clipboard.read", CLASS_DEVICE_CLIPBOARD_READ),
            ("clipboard.write", CLASS_DEVICE_CLIPBOARD_WRITE),
            ("fs.sandbox.read", CLASS_FS_SANDBOX),
            ("fs.sandbox.write", CLASS_FS_SANDBOX),
            // Fantasy-console and retro-hardware host capabilities (table version 3).
            ("display.framebuffer", CLASS_DEVICE_SCREEN),
            ("input.gamepad", CLASS_DEVICE_KEYBOARD),
            ("input.keypad", CLASS_DEVICE_KEYBOARD),
            ("input.pointer", CLASS_DEVICE_KEYBOARD),
            ("input.keyboard", CLASS_DEVICE_KEYBOARD),
            ("audio.tone", CLASS_DEVICE_SPEAKER),
            ("audio.beep", CLASS_DEVICE_SPEAKER),
            ("storage.disk", CLASS_WORLD_STORAGE),
            ("program.cartridge", CLASS_NONE),
            ("timer.delay", CLASS_NONE),
            ("timer.sound", CLASS_NONE),
            ("netplay.rollback", CLASS_NET_OUT),
            ("display.text-stream", CLASS_DEVICE_SCREEN),
            ("display.tile-text", CLASS_DEVICE_SCREEN),
            ("input.controller", CLASS_DEVICE_KEYBOARD),
            ("input.keyboard-text", CLASS_DEVICE_KEYBOARD),
            ("program.bundle", CLASS_NONE),
            ("program.gba", CLASS_NONE),
            ("program.rom", CLASS_NONE),
            ("program.story", CLASS_NONE),
            ("program.world", CLASS_NONE),
            ("step.frame", CLASS_NONE),
            ("step.instruction", CLASS_NONE),
            ("step.turn", CLASS_NONE),
            ("storage.memory-card", CLASS_WORLD_STORAGE),
            ("storage.snapshot", CLASS_WORLD_STORAGE),
            ("storage.sram", CLASS_WORLD_STORAGE),
            ("audio.pcm", CLASS_DEVICE_SPEAKER),
            ("program.com", CLASS_NONE),
            ("program.mz-exe", CLASS_NONE),
            ("program.snes", CLASS_NONE),
            ("program.genesis", CLASS_NONE),
            ("program.psx", CLASS_NONE),
            ("program.z64", CLASS_NONE),
        ];
        for (name, class) in expected {
            let manifest = PROVIDER_REGISTRY.get(name).expect(name);
            assert_eq!(manifest.class, *class, "{name}");
            assert_eq!(manifest.cap_class().id, *class, "{name}");
            assert_eq!(PROVIDER_REGISTRY.class_for_name(name).id, *class, "{name}");
        }
    }

    #[test]
    fn reserved_fs_classes_have_no_members_yet() {
        // fs.read.arbitrary remains unclaimed until an arbitrary-FS design lands.
        for entry in CATALOG_ENTRIES {
            assert_ne!(entry.class, CLASS_FS_READ_ARBITRARY, "{}", entry.name);
        }
        // fs.sandbox holds the sandboxed read/write providers.
        let fs_sandbox: Vec<&str> = CATALOG_ENTRIES
            .iter()
            .filter(|entry| entry.class == CLASS_FS_SANDBOX)
            .map(|entry| entry.name)
            .collect();
        assert_eq!(fs_sandbox, ["fs.sandbox.read", "fs.sandbox.write"]);
        // net.out holds http.fetch, http.request, the three raw socket and
        // three WebSocket providers, and netplay.rollback.
        let net_out: Vec<&str> = CATALOG_ENTRIES
            .iter()
            .filter(|entry| entry.class == CLASS_NET_OUT)
            .map(|entry| entry.name)
            .collect();
        assert_eq!(
            net_out,
            [
                "http.fetch",
                "net.connect",
                "net.send",
                "net.close",
                "http.request",
                "ws.connect",
                "ws.send",
                "ws.close",
                "netplay.rollback"
            ]
        );
    }

    #[test]
    fn names_without_a_designed_class_carry_unknown_until_assigned() {
        // The accounting point for registrations that outrun a design
        // pass (#13004 §8): a name registered without a designed class
        // carries CLASS_UNKNOWN and always discloses (#5959 §1), and
        // must be listed here until a design pass assigns it a class.
        // The #13004 pass assigned all sixteen post-#5999 names, so the
        // list is empty: no production manifest carries CLASS_UNKNOWN.
        let unassigned: [&str; 0] = [];
        for name in unassigned {
            let manifest = PROVIDER_REGISTRY.get(name).expect(name);
            assert_eq!(manifest.class, CLASS_UNKNOWN, "{name}");
        }
        let carrying_unknown: Vec<&str> = CATALOG_ENTRIES
            .iter()
            .filter(|entry| entry.class == CLASS_UNKNOWN)
            .map(|entry| entry.name)
            .collect();
        assert_eq!(carrying_unknown, unassigned);
    }

    #[test]
    fn every_registered_class_id_is_in_the_shipped_table() {
        for entry in CATALOG_ENTRIES {
            assert!(
                cap_class(entry.class).is_some(),
                "{} names class {} which the shipped table does not know",
                entry.name,
                entry.class
            );
            assert_eq!(entry.cap_class().id, entry.class, "{}", entry.name);
        }
    }

    #[test]
    fn unassigned_names_and_unknown_ids_fail_closed() {
        // A capability name nobody registered resolves to unknown.
        assert_eq!(
            PROVIDER_REGISTRY.class_for_name("no.such.capability").id,
            CLASS_UNKNOWN
        );
        // A class id the shipped table does not know resolves to
        // unknown, which discloses.
        assert_eq!(resolve_cap_class("some.future.class").id, CLASS_UNKNOWN);
        assert!(resolve_cap_class(CLASS_UNKNOWN).disclosing());
        // cap.none is the only messageless class in the table.
        assert!(!resolve_cap_class(CLASS_NONE).disclosing());
        for class in CAP_CLASSES {
            assert_eq!(class.disclosing(), class.id != CLASS_NONE, "{}", class.id);
        }
    }

    #[test]
    fn cap_class_predicates_and_known_lookup() {
        let none = resolve_cap_class(CLASS_NONE);
        assert!(none.is_none());
        assert!(!none.is_unknown());
        assert!(!none.is_reserved());

        let unknown = resolve_cap_class("future.unregistered.class");
        assert!(unknown.is_unknown());
        assert!(!unknown.is_none());
        assert!(!unknown.is_reserved());

        let net_out = resolve_cap_class(CLASS_NET_OUT);
        assert!(net_out.is_reserved());
        assert!(!net_out.is_unknown());
        assert!(!net_out.is_none());

        assert!(is_known_cap_class(CLASS_CHAT_READ));
        assert!(is_known_cap_class(CLASS_UNKNOWN));
        assert!(!is_known_cap_class("future.unregistered.class"));
    }
}
