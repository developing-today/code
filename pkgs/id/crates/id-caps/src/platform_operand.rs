//! A platform operand for the embed/integrate composition algebra (IDEA-0526, refs #22891).
//!
//! [`crate::composition_purity::evaluate`] composes a parent and a child. Some apps also use an
//! optional platform specialization: an accelerator, a canvas, a stills pipeline. Whether that is
//! there depends on the platform the app lands on, so the algebra takes the platform as a third
//! operand:
//!
//! - **Declared, then used.** An [`OptionalSpecialization`] names a component and the capability
//!   profile it brings. It is integrated only when the [`PlatformDeclaration`] provides that
//!   component and offers every capability in the profile. A specialization the declaration
//!   does not back is never assumed.
//! - **Degrade, don't fail.** A specialization whose component is absent takes its
//!   [`Fallback`]. Under [`Fallback::Unspecialized`] the app runs on the plain path, and the
//!   composition simply does not include the specialization's capabilities. Under
//!   [`Fallback::Refuse`] the specialization is required, and the composition is refused, naming
//!   it. Degradation removes capabilities and never adds them.
//! - **Mode-preserving.** Under [`CompositionMode::Embed`] a specialization joins the child's own
//!   sandbox and the parent is unchanged. Under [`CompositionMode::Integrate`] it joins the
//!   unified profile like any other integrated capability, so the usual purity and disclosure
//!   rules apply to it.

use std::fmt;

use crate::composition_purity::{self, CapabilityProfile, CompositionMode, CompositionOutcome};
use crate::platform_declaration::PlatformDeclaration;
use crate::world_caps::ProviderRegistry;

/// What an app does when a specialization's component is absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fallback {
    /// Run the un-specialized path.
    Unspecialized,
    /// The specialization is required: refuse the composition.
    Refuse,
}

/// One optional platform specialization a child app can use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionalSpecialization {
    /// The platform component it uses.
    pub component: String,
    /// The capabilities it brings when present.
    pub profile: CapabilityProfile,
    /// What happens when the component is absent.
    pub fallback: Fallback,
}

/// Why a specialization was not integrated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Absence {
    /// The declaration does not provide the component.
    MissingComponent,
    /// The declaration provides the component but does not offer these capabilities.
    MissingCapabilities(Vec<String>),
}

/// A specialization that was not integrated, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Degraded {
    /// The component.
    pub component: String,
    /// Why it was left out.
    pub why: Absence,
}

/// A composition refused because a required specialization is absent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredAbsent {
    /// The platform the composition was evaluated against.
    pub platform: String,
    /// Each required specialization that is absent.
    pub missing: Vec<Degraded>,
}

impl fmt::Display for RequiredAbsent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "platform {} lacks required specialization",
            self.platform
        )?;
        for (index, degraded) in self.missing.iter().enumerate() {
            f.write_str(if index == 0 { " " } else { ", " })?;
            f.write_str(&degraded.component)?;
        }
        Ok(())
    }
}

impl std::error::Error for RequiredAbsent {}

/// A composition evaluated against a platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformComposition {
    /// The composition, with every integrated specialization folded into the child.
    pub outcome: CompositionOutcome,
    /// The components integrated, in the order given.
    pub integrated: Vec<String>,
    /// The specializations left out, on the un-specialized path.
    pub degraded: Vec<Degraded>,
}

/// Whether `declaration` backs `specialization`, and if not, why.
fn absence(
    declaration: &PlatformDeclaration,
    specialization: &OptionalSpecialization,
) -> Option<Absence> {
    if !declaration.provides_component(&specialization.component) {
        return Some(Absence::MissingComponent);
    }
    let missing: Vec<String> = specialization
        .profile
        .all()
        .into_iter()
        .filter(|capability| !declaration.offers_capability(capability))
        .collect();
    (!missing.is_empty()).then_some(Absence::MissingCapabilities(missing))
}

/// Composes `parent` and `child` under `mode` on the platform `declaration` describes, with the
/// child's optional `specializations`.
///
/// # Errors
///
/// [`RequiredAbsent`] when a specialization with [`Fallback::Refuse`] is not backed by the
/// declaration. Every such specialization is named.
pub fn evaluate_on_platform(
    mode: CompositionMode,
    parent: &CapabilityProfile,
    child: &CapabilityProfile,
    specializations: &[OptionalSpecialization],
    declaration: &PlatformDeclaration,
    registry: &ProviderRegistry,
) -> Result<PlatformComposition, RequiredAbsent> {
    let mut specialized = child.clone();
    let mut integrated = Vec::new();
    let mut degraded = Vec::new();
    let mut required_missing = Vec::new();
    for specialization in specializations {
        match absence(declaration, specialization) {
            None => {
                specialized = specialized.upsert(&specialization.profile);
                integrated.push(specialization.component.clone());
            }
            Some(why) => {
                let entry = Degraded {
                    component: specialization.component.clone(),
                    why,
                };
                match specialization.fallback {
                    Fallback::Unspecialized => degraded.push(entry),
                    Fallback::Refuse => required_missing.push(entry),
                }
            }
        }
    }
    if !required_missing.is_empty() {
        return Err(RequiredAbsent {
            platform: declaration.platform.clone(),
            missing: required_missing,
        });
    }
    Ok(PlatformComposition {
        outcome: composition_purity::evaluate(mode, parent, &specialized, registry),
        integrated,
        degraded,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::declaration::{ContractVersion, ProviderIdentity};
    use crate::platform_declaration::PLATFORM_FORMAT_VERSION;
    use crate::world_caps::PROVIDER_REGISTRY;

    fn set(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn profile(pure: &[&str], impure: &[&str]) -> CapabilityProfile {
        CapabilityProfile {
            pure: set(pure),
            impure: set(impure),
            certified: true,
        }
    }

    fn platform(components: &[&str], offered: &[&str]) -> PlatformDeclaration {
        PlatformDeclaration {
            format_version: PLATFORM_FORMAT_VERSION,
            platform: "desk".to_owned(),
            identity: ProviderIdentity([5; 32]),
            epoch: 1,
            version: ContractVersion { major: 1, minor: 0 },
            issued_at: 0,
            expires_at: None,
            components: components.iter().map(|c| (*c).to_owned()).collect(),
            offered_capabilities: offered.iter().map(|c| (*c).to_owned()).collect(),
            reserved_extensions: Vec::new(),
        }
    }

    fn accelerator(fallback: Fallback) -> OptionalSpecialization {
        OptionalSpecialization {
            component: "accelerator".to_owned(),
            profile: profile(&[], &["gpu.compute"]),
            fallback,
        }
    }

    fn canvas() -> OptionalSpecialization {
        OptionalSpecialization {
            component: "canvas".to_owned(),
            profile: profile(&["canvas.draw"], &[]),
            fallback: Fallback::Unspecialized,
        }
    }

    #[test]
    fn a_backed_specialization_joins_the_unified_profile_when_integrated() {
        let parent = profile(&["layout.self"], &[]);
        let child = profile(&["Screen"], &[]);
        let desk = platform(&["accelerator"], &["gpu.compute"]);
        let composed = evaluate_on_platform(
            CompositionMode::Integrate,
            &parent,
            &child,
            &[accelerator(Fallback::Unspecialized)],
            &desk,
            &PROVIDER_REGISTRY,
        )
        .unwrap();
        assert_eq!(composed.integrated, vec!["accelerator".to_owned()]);
        assert_eq!(composed.degraded, Vec::new());
        let unified = composed.outcome.unified.unwrap();
        assert!(unified.impure.contains("gpu.compute"));
        assert!(
            !unified.is_pure(),
            "an impure specialization makes the integration impure"
        );
    }

    #[test]
    fn an_absent_component_degrades_to_the_plain_path_without_its_capabilities() {
        let parent = profile(&["layout.self"], &[]);
        let child = profile(&["Screen"], &[]);
        let bare = platform(&["tls"], &["gpu.compute"]);
        let composed = evaluate_on_platform(
            CompositionMode::Integrate,
            &parent,
            &child,
            &[accelerator(Fallback::Unspecialized)],
            &bare,
            &PROVIDER_REGISTRY,
        )
        .unwrap();
        assert_eq!(composed.integrated, Vec::<String>::new());
        assert_eq!(
            composed.degraded,
            vec![Degraded {
                component: "accelerator".to_owned(),
                why: Absence::MissingComponent,
            }]
        );
        let plain = composition_purity::evaluate(
            CompositionMode::Integrate,
            &parent,
            &child,
            &PROVIDER_REGISTRY,
        );
        assert_eq!(
            composed.outcome, plain,
            "degrading leaves exactly the plain composition"
        );
    }

    #[test]
    fn a_component_without_its_capabilities_is_not_assumed() {
        let desk = platform(&["accelerator", "canvas"], &["canvas.draw"]);
        let composed = evaluate_on_platform(
            CompositionMode::Embed,
            &profile(&[], &[]),
            &profile(&["Screen"], &[]),
            &[accelerator(Fallback::Unspecialized), canvas()],
            &desk,
            &PROVIDER_REGISTRY,
        )
        .unwrap();
        assert_eq!(composed.integrated, vec!["canvas".to_owned()]);
        assert_eq!(
            composed.degraded[0].why,
            Absence::MissingCapabilities(vec!["gpu.compute".to_owned()])
        );
    }

    #[test]
    fn embedding_keeps_a_specialization_in_the_child_sandbox() {
        let parent = profile(&["layout.self"], &[]);
        let desk = platform(&["canvas"], &["canvas.draw"]);
        let composed = evaluate_on_platform(
            CompositionMode::Embed,
            &parent,
            &profile(&["Screen"], &[]),
            &[canvas()],
            &desk,
            &PROVIDER_REGISTRY,
        )
        .unwrap();
        assert_eq!(composed.outcome.parent_effective, parent);
        assert!(
            composed
                .outcome
                .child_effective
                .pure
                .contains("canvas.draw")
        );
        assert!(composed.outcome.is_isolated());
    }

    #[test]
    fn a_required_specialization_that_is_absent_refuses_and_names_every_one() {
        let required_canvas = OptionalSpecialization {
            fallback: Fallback::Refuse,
            ..canvas()
        };
        let refusal = evaluate_on_platform(
            CompositionMode::Integrate,
            &profile(&[], &[]),
            &profile(&[], &[]),
            &[accelerator(Fallback::Refuse), required_canvas],
            &platform(&["tls"], &[]),
            &PROVIDER_REGISTRY,
        )
        .unwrap_err();
        assert_eq!(refusal.missing.len(), 2);
        assert_eq!(
            refusal.to_string(),
            "platform desk lacks required specialization accelerator, canvas"
        );
    }
}
