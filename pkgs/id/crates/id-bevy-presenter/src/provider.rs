//! The presenter's provider face (design §5).
//!
//! The app declares what it can present in the standard v1 device
//! manifest ([`DeviceManifest`], the `device.info` shape every provider
//! class uses): a pixel display for its render surface, keys and a
//! gamepad for input, and audio output. Nothing in the declaration names
//! the engine.
//!
//! Each surface is then offered under the world's ordinary grant model:
//! the surface is usable only where the world's [`CapLedger`] allows and
//! grants the catalog provider that guards its capability class.
//!
//! | Surface              | Catalog provider    | Class            |
//! | -------------------- | ------------------- | ---------------- |
//! | [`Surface::Render`]  | `Screen`            | `device.screen`  |
//! | [`Surface::Input`]   | `Key`               | `device.keyboard`|
//! | [`Surface::AudioOut`]| `AudioOut`          | `device.speaker` |
//!
//! Older policies can continue granting the presenter through
//! `speech.synthesize`. `AudioOut` is excluded from the default world
//! ceiling and never grants speech synthesis. [`SurfaceGrants::from_ledger`]
//! always checks the grant and the corresponding provider ceiling.

use std::collections::BTreeSet;

use bevy::prelude::{Res, Resource};
use id_caps::world_caps::{CapError, CapLedger, DeviceManifest, validate_grant_names};

/// One surface the presenter can produce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Surface {
    /// The 2D render surface.
    Render,
    /// Keyboard and gamepad input.
    Input,
    /// Audio output.
    AudioOut,
}

impl Surface {
    /// Every surface, in declaration order.
    pub const ALL: [Self; 3] = [Self::Render, Self::Input, Self::AudioOut];

    /// The catalog provider whose grant enables this surface.
    #[must_use]
    pub const fn provider(self) -> &'static str {
        match self {
            Self::Render => "Screen",
            Self::Input => "Key",
            Self::AudioOut => "AudioOut",
        }
    }

    /// The surface's name in reports.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Render => "render",
            Self::Input => "input",
            Self::AudioOut => "audio_out",
        }
    }

    /// Resolve a surface from its report label (`"render"`, `"input"`, or `"audio_out"`).
    #[must_use]
    pub fn from_label(label: &str) -> Option<Self> {
        match label {
            "render" => Some(Self::Render),
            "input" => Some(Self::Input),
            "audio_out" => Some(Self::AudioOut),
            _ => None,
        }
    }
}

/// The presenter's affordances as a v1 device manifest.
///
/// `width` and `height` are the render surface in pixels.
#[must_use]
pub fn device_manifest(width: u32, height: u32) -> DeviceManifest {
    DeviceManifest {
        display: serde_json::json!({
            "kind": "pixel",
            "width": width,
            "height": height,
            "colors": 16_777_216,
        }),
        input: serde_json::json!({
            "keys": 4,
            "encoder": false,
            "pointer": false,
            "gamepad": true,
            "text_entry": "none",
        }),
        sensors: serde_json::json!({ "gnss": null, "microphone": false, "camera": false }),
        audio: serde_json::json!({ "out": "pcm", "in": null }),
        network: serde_json::json!({ "transport": "shell-contract" }),
    }
}

/// Honest v1 [`PlatformDeclaration`] for the Bevy presenter surface, backed by
/// verified `id_caps::world_caps` catalog entries and all
/// [`id_caps::platform_declaration::RESERVED_EXTENSIONS`].
#[must_use]
pub fn platform_declaration(
    identity: id_caps::declaration::ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> id_caps::platform_declaration::PlatformDeclaration {
    id_caps::session_synth::platforms::bevy_platform_declaration(identity, epoch, issued_at)
}

/// Which surfaces the world has granted this presenter.
#[derive(Resource, Debug, Clone, PartialEq, Eq, Default)]
pub struct SurfaceGrants {
    granted: BTreeSet<Surface>,
}

impl SurfaceGrants {
    /// The surfaces whose provider `ledger` allows and grants.
    #[must_use]
    pub fn from_ledger(ledger: &CapLedger) -> Self {
        Self {
            granted: Surface::ALL
                .into_iter()
                .filter(|surface| {
                    ledger.is_granted(surface.provider())
                        || (*surface == Surface::AudioOut && ledger.is_granted("speech.synthesize"))
                })
                .collect(),
        }
    }

    /// The surfaces enabled by the presenter's trusted startup config.
    /// An explicit `AudioOut` selects this surface and authorizes it in
    /// this local presenter configuration; wildcard or untrusted guest
    /// requests cannot widen a world ledger's default ceiling.
    ///
    /// # Errors
    ///
    /// The names are checked as any admin grant is: an unknown provider
    /// name is refused, never silently ignored.
    pub fn from_granted_names(granted: &[String]) -> Result<Self, CapError> {
        validate_grant_names(granted)
            .map_err(|error| CapError::bad_args_with(error.to_string()))?;
        let mut ledger = CapLedger::new(granted.iter().cloned().collect(), false);
        let audio = Surface::AudioOut.provider();
        if granted.iter().any(|name| name == audio) {
            let mut allowed = ledger.allowed().clone();
            allowed.insert(audio.to_owned());
            ledger.set_allowed(allowed);
        }
        Ok(Self::from_ledger(&ledger))
    }

    /// Every surface granted, as a world granting all three providers
    /// would.
    #[must_use]
    pub fn all() -> Self {
        Self {
            granted: Surface::ALL.into_iter().collect(),
        }
    }

    /// Whether `surface` may be produced.
    #[must_use]
    pub fn allows(&self, surface: Surface) -> bool {
        self.granted.contains(&surface)
    }

    /// The granted surfaces' labels, in declaration order.
    #[must_use]
    pub fn labels(&self) -> Vec<&'static str> {
        self.granted.iter().map(|surface| surface.label()).collect()
    }

    /// Number of granted presenter surfaces.
    #[must_use]
    pub fn len(&self) -> usize {
        self.granted.len()
    }

    /// Whether no presenter surfaces are granted.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.granted.is_empty()
    }

    /// Whether every declared presenter surface is granted.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.granted.len() == Surface::ALL.len()
    }

    /// Surfaces not granted by this set, in declaration order.
    #[must_use]
    pub fn missing(&self) -> Vec<Surface> {
        Surface::ALL
            .into_iter()
            .filter(|surface| !self.allows(*surface))
            .collect()
    }
}

fn allows(grants: Option<&SurfaceGrants>, surface: Surface) -> bool {
    grants.is_some_and(|grants| grants.allows(surface))
}

/// Run condition: the render surface is granted.
pub fn render_granted(grants: Option<Res<'_, SurfaceGrants>>) -> bool {
    allows(grants.as_deref(), Surface::Render)
}

/// Run condition: the input surface is granted.
pub fn input_granted(grants: Option<Res<'_, SurfaceGrants>>) -> bool {
    allows(grants.as_deref(), Surface::Input)
}

/// Run condition: the audio output surface is granted.
pub fn audio_granted(grants: Option<Res<'_, SurfaceGrants>>) -> bool {
    allows(grants.as_deref(), Surface::AudioOut)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use id_caps::cap_class::{CLASS_DEVICE_KEYBOARD, CLASS_DEVICE_SCREEN, CLASS_DEVICE_SPEAKER};
    use id_caps::world_caps::PROVIDER_REGISTRY;

    use super::*;

    #[test]
    fn the_manifest_is_a_standard_v1_device_manifest() {
        let manifest = device_manifest(640, 480);
        let wire = manifest.to_json();
        assert_eq!(wire["manifest"]["v"], 1);
        assert_eq!(DeviceManifest::from_json(&wire).unwrap(), manifest);
        assert_eq!(wire["display"]["kind"], "pixel");
        assert_eq!(wire["display"]["width"], 640);
        assert_eq!(wire["audio"]["out"], "pcm");
        assert_eq!(wire["input"]["gamepad"], true);
        // The declaration names no engine.
        assert!(!wire.to_string().to_lowercase().contains("bevy"));
    }

    #[test]
    fn each_surface_is_guarded_by_a_catalog_provider_of_its_device_class() {
        let expected = [
            (Surface::Render, CLASS_DEVICE_SCREEN),
            (Surface::Input, CLASS_DEVICE_KEYBOARD),
            (Surface::AudioOut, CLASS_DEVICE_SPEAKER),
        ];
        for (surface, class) in expected {
            let manifest = PROVIDER_REGISTRY.get(surface.provider()).unwrap();
            assert_eq!(manifest.class, class, "{surface:?}");
        }
    }

    #[test]
    fn plain_audio_grant_respects_its_ceiling_without_granting_speech() {
        let mut ledger = CapLedger::new(["AudioOut".to_owned()].into(), false);
        assert!(!ledger.allowed().contains("AudioOut"));
        assert!(!SurfaceGrants::from_ledger(&ledger).allows(Surface::AudioOut));
        ledger.set_allowed(["AudioOut".to_owned()].into());
        assert!(SurfaceGrants::from_ledger(&ledger).allows(Surface::AudioOut));
        assert!(!ledger.is_granted("speech.synthesize"));
        let local = SurfaceGrants::from_granted_names(&["AudioOut".to_owned()]).unwrap();
        assert_eq!(local.labels(), vec!["audio_out"]);

        ledger.set_allowed(["speech.synthesize".to_owned()].into());
        assert!(!SurfaceGrants::from_ledger(&ledger).allows(Surface::AudioOut));

        let mut legacy = CapLedger::new(["speech.synthesize".to_owned()].into(), false);
        assert!(SurfaceGrants::from_ledger(&legacy).allows(Surface::AudioOut));
        legacy.set_allowed(["AudioOut".to_owned()].into());
        assert!(!SurfaceGrants::from_ledger(&legacy).allows(Surface::AudioOut));
    }

    #[test]
    fn grants_come_from_the_ledger_alone() {
        let all = SurfaceGrants::from_granted_names(&[
            "Screen".to_owned(),
            "Key".to_owned(),
            "speech.synthesize".to_owned(),
        ])
        .unwrap();
        assert_eq!(all, SurfaceGrants::all());

        let render_only = SurfaceGrants::from_granted_names(&["Screen".to_owned()]).unwrap();
        assert!(render_only.allows(Surface::Render));
        assert!(!render_only.allows(Surface::Input));
        assert!(!render_only.allows(Surface::AudioOut));

        // The wildcard grants every surface, as it grants every allowed
        // provider that is not a sensor.
        assert_eq!(
            SurfaceGrants::from_granted_names(&["*".to_owned()]).unwrap(),
            SurfaceGrants::all()
        );

        // A ceiling that leaves a provider out disables its surface even
        // where the grant names it.
        let mut ledger = CapLedger::new(["Screen".to_owned(), "Key".to_owned()].into(), false);
        ledger.set_allowed(["Key".to_owned()].into());
        let grants = SurfaceGrants::from_ledger(&ledger);
        assert!(!grants.allows(Surface::Render));
        assert!(grants.allows(Surface::Input));

        assert!(SurfaceGrants::from_granted_names(&["Screne".to_owned()]).is_err());
        assert_eq!(SurfaceGrants::default().labels(), Vec::<&str>::new());
    }

    #[test]
    fn surface_label_round_trip_and_grant_inspection_helpers() {
        for surface in Surface::ALL {
            assert_eq!(Surface::from_label(surface.label()), Some(surface));
        }
        assert_eq!(Surface::from_label("unknown"), None);

        let empty = SurfaceGrants::default();
        assert!(empty.is_empty());
        assert_eq!(empty.len(), 0);
        assert!(!empty.is_full());
        assert_eq!(empty.missing(), Surface::ALL.to_vec());

        let full = SurfaceGrants::all();
        assert!(!full.is_empty());
        assert_eq!(full.len(), 3);
        assert!(full.is_full());
        assert!(full.missing().is_empty());

        let render_only = SurfaceGrants::from_granted_names(&["Screen".to_owned()]).unwrap();
        assert_eq!(render_only.len(), 1);
        assert!(!render_only.is_full());
        assert_eq!(
            render_only.missing(),
            vec![Surface::Input, Surface::AudioOut]
        );
    }

    #[test]
    fn platform_declaration_is_valid_and_conformant() {
        let id = id_caps::session_synth::platforms::default_surface_identity(
            id_caps::session_synth::platforms::BuiltinSurface::Bevy,
        );
        let decl = platform_declaration(id, 1, 100);
        assert_eq!(decl.platform, "bevy");
        assert!(
            id_caps::platform_declaration::validate_platform_declaration(&decl, None).is_ok()
        );
        let report = id_caps::conformance_kit::run_core_conformance_kit(&decl, &PROVIDER_REGISTRY);
        assert_eq!(report.failed, 0, "{report:?}");
    }

    /// Oracle: `platform_declaration` and `device_manifest` stay locked to the
    /// exact three surfaces implemented by `id-bevy-presenter` (`Screen`, `Key`,
    /// `AudioOut`) — no unimplemented text entry, pointer, or semantic UI claims.
    #[test]
    fn platform_declaration_matches_exact_implemented_surfaces_and_device_manifest() {
        let id = id_caps::session_synth::platforms::default_surface_identity(
            id_caps::session_synth::platforms::BuiltinSurface::Bevy,
        );
        let decl = platform_declaration(id, 1, 100);
        let synth = id_caps::session_synth::platforms::bevy_platform_declaration(id, 1, 100);
        assert_eq!(decl, synth);

        let expected_providers: Vec<String> = Surface::ALL
            .iter()
            .map(|surface| surface.provider().to_owned())
            .collect();
        assert_eq!(expected_providers, vec!["Screen", "Key", "AudioOut"]);
        assert_eq!(decl.offered_capabilities, expected_providers);

        let manifest = device_manifest(800, 600);
        assert_eq!(manifest.display["kind"], "pixel");
        assert_eq!(manifest.input["pointer"], false);
        assert_eq!(manifest.input["text_entry"], "none");
        assert_eq!(manifest.audio["out"], "pcm");
    }
}
