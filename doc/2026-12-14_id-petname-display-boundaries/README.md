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

[identity]: ../../pkgs/id-explorer/player/club/identity.mjs
[profiles]: ../../pkgs/id-explorer/src/people.mjs
[fixture]: ../../pkgs/id/e2e/people-display-identity.mjs
