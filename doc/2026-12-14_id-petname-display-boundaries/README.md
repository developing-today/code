# ID Explorer labels, pet names and colors

This records the current [Explorer identity helper][identity] and
[profile API][profiles] for #23086. It is not a change to identity,
login, Android theme settings, or group permissions.

| Display data | Where it comes from |
| --- | --- |
| Full account ID | The account identity, not a display preference. Use the full ID for comparison when two people look alike. |
| Short ID | A compact rendering of the full ID's first and last eight hex digits, with the account prefix. It is stable across name and palette changes, but not unique. |
| Generated label | The fallback when there is no viewer pet name and no account alias. The helper selects one of eight words and a number from 0 through 9,999. For example, the number 82 produces `Otter 82`; not everyone is assigned Otter. |
| Account alias | A name the account owner can update. Other viewers can see it without changing the full or short ID. |
| Pet name | An override set by the viewer for another account. The API returns it to that viewer rather than making it the other person's public alias. |

The order in Explorer is **viewer pet name, then account alias, then generated
label**. A label, including a chosen public alias, is never an identity key.
The generated number is taken modulo 10,000 and the word is taken modulo 8;
because 10,000 is divisible by 8, there are only 10,000 possible generated
labels, not 80,000. A shared space can have two people with the same label.

## Colors are presentation, not identity

The helper's stable color number is the final six hexadecimal digits of the
account ID interpreted as a number. The Explorer maps it to a hue modulo
360 and produces HSL colors in the standard, soft, or bold palette; it does
not display those digits directly as an RGB color. The optional public hue
is accepted unless this viewing client chooses strict colors. That client
can still choose its own palette.

Two accounts may share a stable number or hue, and nearby hues are not
guaranteed to be visually distinguishable. A display should keep text and a
way to inspect the full ID; use color as a secondary cue rather than a
unique label or a permission signal. This is not a measured contrast claim
or proof all native clients share the same palette.

The [synthetic checks][fixture] keep these distinctions explicit. They use
invented accounts and do not read profiles or call a live service.

## Proposed: versioned preset continuity

Profiles can show two separate things: the avatar and label the owner chooses
to display, and the generated preset for a named version. Viewer-local pet
names remain local. An account can pin a generated version as its active
avatar, customize individual layers, or show the preset unchanged. A new
version never changes an account's pinned or customized avatar.

Use the canonical public ID to derive two layers, without consulting a secret
or whatever the server generated most recently:

- **Stable anchors**: the base creature family, recognizable role or silhouette,
  and primary color family. Freeze their selection under one named anchor
  scheme. A dolphin wizard should still read as a dolphin wizard after a pack
  adds hats, poses, clothing, equipment or backgrounds.
- **Versioned details**: select secondary color, accents and compatible parts
  from a frozen, versioned catalogue with stable part keys. Use independent
  selectors for the name and each visual slot. A slot with no compatible part
  stays empty; it never changes the anchors to make a part fit.

Keep the shipped eight-word label recipe intact as its own version. Design
a larger next name bank with independent word selection and locale review;
a wider catalogue increases combinations but does not make them unique.
Use a small set of visibly distinct primary families and extend variety with
secondary shades, at most three accents, silhouettes and patterns. Determine
palette capacity from contrast and recognition trials at actual list-icon
sizes in dark, light and color-vision variants. Do not call every possible
mathematical shade distinguishable. A client accessibility palette may remap
presentation but must not change the preset's IDs or names.

Persist the **active preset version only when the owner pins one** or needs it
as the base for customization. A profile can show the owner-selected active
look alongside the generated defaults it can reproduce. Keep the version
manifest, algorithm and compatible assets addressable so a client can
recreate an older preset even after the server stops routinely producing it.
Expand packs with stable family and role identifiers; introducing a wholly
different base is an explicit opt-in, not an automatic migration. An unknown
version should show a neutral fallback with the full-ID inspector rather than
quietly substituting the latest pack.

Before release, require the same synthetic public IDs to generate identical
versioned descriptors on two independent clients; use fixtures with an
identical preset, an old pinned preset, a customized avatar, and an
unsupported version. Confirm that normal and accessibility palettes still
make aliases and the ID inspector usable, that public profiles never expose
viewer-local pet names, and that ID comparison still resolves collisions.
This is a compatibility proposal, not a shipped generator or a claim about
how many appearances people can distinguish.

[identity]: ../../pkgs/id-explorer/player/club/identity.mjs
[profiles]: ../../pkgs/id-explorer/src/people.mjs
[fixture]: ../../pkgs/id/e2e/people-display-identity.mjs
