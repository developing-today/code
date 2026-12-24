use super::*;

pub(crate) use crate::text::sanitize_chat;

use std::sync::Arc;

use sha2::{Digest, Sha256};
use tokio::sync::watch;

/// Incremental event page for an authorized participant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventPage {
    /// Latest committed sequence at response time.
    pub current_sequence: u64,
    /// Earliest retained sequence.
    pub oldest_retained_sequence: u64,
    /// The event cursor fell behind retention and a full snapshot is required.
    pub needs_snapshot: bool,
    /// Events newer than the requested cursor, if it is still retained.
    pub events: Vec<WorldEvent>,
}

pub(crate) fn token_digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

pub(crate) fn constant_time_eq(left: &[u8; 32], right: &[u8; 32]) -> bool {
    bool::from(left.ct_eq(right))
}

/// Lower-case hex encoding of a byte slice; the definition lives
/// in `id-core` ([`id_core::hex::hex_encode`], crate split step 6a,
/// #4409) and is re-exported at its historical path.
pub use id_core::hex::hex_encode;

/// Publish a new records snapshot through the watch channel when it differs.
pub fn publish_records(
    sender: &watch::Sender<(u64, Arc<Records>)>,
    sequence: u64,
    records: Records,
) {
    sender.send_if_modified(|current| {
        if *current.1 == records {
            false
        } else {
            *current = (sequence, Arc::new(records));
            true
        }
    });
}

/// The content address of a blob (#1062): the iroh-blobs hash of the
/// content in its canonical lowercase-hex spelling — the same
/// address the node's iroh-blobs store gives the same bytes
/// (`world_records` addresses stored content with `Hash::new` too).
pub(crate) fn blob_id(data: &[u8]) -> String {
    iroh_blobs::Hash::new(data).to_string()
}

/// Base64 encoding of blob content (#1062): content travels inside
/// JSON strings on the wire and in the journal, so it rides as text
/// in both.
pub(crate) fn blob_encode(data: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(data)
}

/// Inverse of [`blob_encode`]; `None` on malformed base64.
pub(crate) fn blob_decode(encoded: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()
}

/// Lower-case hex decoding of an arbitrary-length byte string, the
/// inverse of [`hex_encode`]. `None` on odd length or a non-hex digit.
pub(crate) fn hex_decode(encoded: &str) -> Option<Vec<u8>> {
    let bytes = encoded.as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for &[hi, lo] in bytes.as_chunks::<2>().0 {
        let nibble = |b: u8| char::from(b).to_digit(16);
        out.push(u8::try_from(nibble(hi)? << 4 | nibble(lo)?).ok()?);
    }
    Some(out)
}

pub(crate) fn hex_decode_32(encoded: &str) -> Option<[u8; 32]> {
    let bytes = encoded.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut out = [0_u8; 32];
    for (slot, &[hi, lo]) in out.iter_mut().zip(bytes.as_chunks::<2>().0.iter()) {
        let nibble = |b: u8| char::from(b).to_digit(16);
        *slot = u8::try_from(nibble(hi)? << 4 | nibble(lo)?).ok()?;
    }
    Some(out)
}

pub(crate) fn sanitize_display_name(name: &str) -> String {
    // #4711: trim again after the 48-char cap. The pre-cap trim alone
    // let truncation land on a whitespace character, minting a 48-char
    // name ending in whitespace — a fixed point of neither sanitizer,
    // which the #2960 restore check then refused, leaving the journal
    // unrestorable. The final trim makes every minted name a fixed
    // point of this function.
    pre_fix_sanitize_display_name(name).trim().to_owned()
}

/// The display-name sanitizer as it existed before #4711 added the
/// post-truncation trim: control and format characters stripped,
/// trimmed, then capped at 48 chars — with no trim after the cap, so a
/// name whose 48th character was whitespace was minted with trailing
/// whitespace. Journals written by that mint can legitimately carry
/// such names, and restore accepts those for journal compatibility
/// (see the #2960 check in `WorldCore::restore`).
pub(crate) fn pre_fix_sanitize_display_name(name: &str) -> String {
    name.chars()
        .filter(|ch| !ch.is_control() && !crate::petname::is_format_char(*ch))
        .collect::<String>()
        .trim()
        .chars()
        .take(48)
        .collect()
}

/// The display-name sanitizer as it existed before #2112 (commit
/// 872aa09f) added format-character stripping: control characters
/// stripped, 48-char cap, trimmed. Journals written by that earlier
/// mint can legitimately carry names that are fixed points of this
/// version but not of the current one — ZWJ/ZWNJ sequences such as
/// family emoji are the common case — and restore accepts those for
/// journal compatibility (see the #2960 check in `WorldCore::restore`).
pub(crate) fn legacy_sanitize_display_name(name: &str) -> String {
    name.chars()
        .filter(|ch| !ch.is_control())
        .take(48)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Whether `name` is a display name the pre-#4711 mint could have
/// produced. That mint returned the first 48 chars of a control- and
/// format-stripped, trimmed string, so a producible name contains no
/// stripped characters, never starts with whitespace, is at most 48
/// chars, and — unless it fills the whole 48-char budget — is fully
/// trimmed: trailing whitespace was only possible when truncation
/// landed on it at exactly 48 chars. (Such names are not fixed points
/// of the pre-fix sanitizer — re-applying it trims them — so restore
/// cannot recognize them by equality; see the #2960 check in
/// `WorldCore::restore`.)
pub(crate) fn is_pre_fix_mint_display_name(name: &str) -> bool {
    if name
        .chars()
        .next()
        .is_none_or(|first| first.is_whitespace())
    {
        return false;
    }
    if name
        .chars()
        .any(|ch| ch.is_control() || crate::petname::is_format_char(ch))
    {
        return false;
    }
    let count = name.chars().count();
    count == 48 || (count < 48 && name.trim() == name)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{
        blob_decode, blob_encode, blob_id, constant_time_eq, hex_decode, hex_decode_32, hex_encode,
        is_pre_fix_mint_display_name, legacy_sanitize_display_name, pre_fix_sanitize_display_name,
        sanitize_chat, sanitize_display_name, token_digest,
    };

    #[test]
    fn display_name_strips_bidi_override() {
        assert_eq!(sanitize_display_name("evil\u{202e}name"), "evilname");
    }

    #[test]
    fn display_name_strips_zero_width_only_name_to_empty() {
        assert_eq!(sanitize_display_name("\u{200b}\u{200b}"), "");
    }

    #[test]
    fn display_name_strips_joiners() {
        assert_eq!(sanitize_display_name("a\u{200d}b"), "ab");
        assert_eq!(sanitize_display_name("a\u{200c}b"), "ab");
    }

    #[test]
    fn legacy_display_name_keeps_joiners_but_strips_controls() {
        let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        assert_eq!(legacy_sanitize_display_name(family), family);
        assert_eq!(legacy_sanitize_display_name("a\u{7}b"), "ab");
        assert_eq!(legacy_sanitize_display_name("  Ada  "), "Ada");
    }

    #[test]
    fn display_name_strips_control_chars() {
        assert_eq!(sanitize_display_name("a\u{7}b"), "ab");
    }

    #[test]
    fn display_name_trims_before_applying_character_budget() {
        for spaces in [48, 47, 46] {
            let padded = format!("{}Bob", " ".repeat(spaces));
            assert_eq!(sanitize_display_name(&padded), "Bob");
        }

        let exactly_48 = "x".repeat(48);
        assert_eq!(sanitize_display_name(&format!(" {exactly_48}")), exactly_48);
        assert_eq!(
            sanitize_display_name(&format!("\u{7}{exactly_48}")),
            exactly_48
        );
    }

    #[test]
    fn display_name_truncation_never_leaves_trailing_whitespace() {
        // #4711 boundary shapes: whitespace landing exactly on the
        // 48-char cap is trimmed after truncation, and every minted
        // name is a fixed point of the sanitizer.
        let cases = [
            (
                format!("{} {}", "a".repeat(47), "b".repeat(10)),
                "a".repeat(47),
            ),
            (
                format!("{}  {}", "a".repeat(46), "b".repeat(10)),
                "a".repeat(46),
            ),
            (
                format!("{}\u{a0}{}", "a".repeat(47), "b".repeat(10)),
                "a".repeat(47),
            ),
        ];
        for (input, expected) in cases {
            let minted = sanitize_display_name(&input);
            assert_eq!(minted, expected, "input: {input:?}");
            assert_eq!(sanitize_display_name(&minted), minted);
        }
        // A full 48-char name with no boundary whitespace is untouched.
        let exactly_48 = "x".repeat(48);
        assert_eq!(sanitize_display_name(&exactly_48), exactly_48);
    }

    #[test]
    fn pre_fix_sanitizer_reproduces_boundary_names_restore_must_accept() {
        // The pre-#4711 mint produced exactly this 48-char name ending
        // in a space; journals carrying it must remain restorable.
        let boundary = format!("{} ", "a".repeat(47));
        assert_eq!(
            pre_fix_sanitize_display_name(&format!("{} {}", "a".repeat(47), "b".repeat(10))),
            boundary
        );
        // It is recognizable as a pre-fix mint output even though it
        // is not a fixed point of the pre-fix sanitizer (re-applying
        // that sanitizer trims it), and the current sanitizer maps it
        // to its trim.
        assert!(is_pre_fix_mint_display_name(&boundary));
        assert_eq!(sanitize_display_name(&boundary), "a".repeat(47));
        // Names no mint path could produce are not pre-fix outputs:
        // short-but-untrimmed, over-length, control-bearing, or
        // leading-whitespace names.
        assert!(!is_pre_fix_mint_display_name("Ada "));
        assert!(!is_pre_fix_mint_display_name(&"a".repeat(49)));
        assert!(!is_pre_fix_mint_display_name("a\u{7}b"));
        assert!(!is_pre_fix_mint_display_name(" Ada"));
        assert!(is_pre_fix_mint_display_name("Ada"));
    }

    #[test]
    fn chat_strips_bidi_isolates() {
        assert_eq!(sanitize_chat("a\u{2066}b\u{2069}c"), "abc");
    }

    #[test]
    fn chat_preserves_zwj_emoji_and_zwnj() {
        let family = "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}";
        assert_eq!(sanitize_chat(family), family);
        assert_eq!(sanitize_chat("a\u{200c}b"), "a\u{200c}b");
    }

    #[test]
    fn chat_strips_other_format_and_control_chars() {
        assert_eq!(sanitize_chat("a\u{200b}b"), "ab");
        assert_eq!(sanitize_chat("a\u{202e}b"), "ab");
        assert_eq!(sanitize_chat("a\u{7}b"), "ab");
    }

    #[test]
    fn chat_preserves_newline_and_tab() {
        assert_eq!(sanitize_chat("a\nb\tc"), "a\nb\tc");
    }

    proptest! {
        #[test]
        fn prop_hex_encode_decode_round_trips(
            bytes in proptest::collection::vec(any::<u8>(), 0..256),
        ) {
            let encoded = hex_encode(&bytes);
            prop_assert_eq!(encoded.len(), bytes.len() * 2);
            prop_assert!(
                encoded
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            );
            prop_assert_eq!(hex_decode(&encoded), Some(bytes));
        }

        #[test]
        fn prop_hex_decode_rejects_odd_length(
            bytes in proptest::collection::vec(any::<u8>(), 0..64),
            extra in prop::sample::select(vec!['0', '9', 'a', 'f']),
        ) {
            let mut encoded = hex_encode(&bytes);
            encoded.push(extra);
            prop_assert_eq!(hex_decode(&encoded), None);
        }

        #[test]
        fn prop_hex_decode_32_round_trips_and_rejects_wrong_length(
            arr in any::<[u8; 32]>(),
            wrong_len in (0_usize..80).prop_filter("not 32 bytes", |&n| n != 32),
        ) {
            let encoded = hex_encode(&arr);
            prop_assert_eq!(hex_decode_32(&encoded), Some(arr));
            let wrong = "ab".repeat(wrong_len);
            prop_assert_eq!(hex_decode_32(&wrong), None);
        }

        #[test]
        fn prop_blob_encode_decode_round_trips_and_id_is_canonical(
            data in proptest::collection::vec(any::<u8>(), 0..512),
        ) {
            let encoded = blob_encode(&data);
            prop_assert_eq!(blob_decode(&encoded), Some(data.clone()));
            let id = blob_id(&data);
            prop_assert_eq!(id.len(), 64);
            prop_assert!(
                id.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            );
            prop_assert_eq!(id, blob_id(&data));
        }

        #[test]
        fn prop_token_digest_and_constant_time_eq_laws(
            a in r"\PC{0,64}",
            b in r"\PC{0,64}",
        ) {
            let da = token_digest(&a);
            let db = token_digest(&b);
            prop_assert!(constant_time_eq(&da, &da));
            prop_assert_eq!(constant_time_eq(&da, &db), constant_time_eq(&db, &da));
            if a == b {
                prop_assert!(constant_time_eq(&da, &db));
            }
        }

        #[test]
        fn prop_sanitize_display_name_is_idempotent_bounded_and_clean(
            raw in r"\PC{0,128}",
        ) {
            let sanitized = sanitize_display_name(&raw);
            prop_assert!(sanitized.chars().count() <= 48);
            prop_assert_eq!(sanitized.trim(), sanitized.as_str());
            prop_assert!(
                !sanitized
                    .chars()
                    .any(|ch| ch.is_control() || crate::petname::is_format_char(ch))
            );
            prop_assert_eq!(sanitize_display_name(&sanitized), sanitized.clone());
            if !sanitized.is_empty() {
                prop_assert!(is_pre_fix_mint_display_name(&sanitized));
            }
        }

        #[test]
        fn prop_pre_fix_and_legacy_display_name_sanitizers_preserve_invariants(
            raw in r"\PC{0,128}",
        ) {
            let pre_fix = pre_fix_sanitize_display_name(&raw);
            prop_assert!(pre_fix.chars().count() <= 48);
            if !pre_fix.is_empty() {
                prop_assert!(is_pre_fix_mint_display_name(&pre_fix));
            }

            let legacy = legacy_sanitize_display_name(&raw);
            prop_assert!(legacy.chars().count() <= 48);
            prop_assert_eq!(legacy.trim(), legacy.as_str());
            prop_assert!(!legacy.chars().any(char::is_control));
            prop_assert_eq!(legacy_sanitize_display_name(&legacy), legacy);
        }

        #[test]
        fn prop_sanitize_chat_is_idempotent(raw in r"\PC{0,128}") {
            let cleaned = sanitize_chat(&raw);
            prop_assert_eq!(sanitize_chat(&cleaned), cleaned);
        }
    }
}

#[cfg(test)]
mod proptest_invariants {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn hex_and_blob_codecs_round_trip_and_reject_odd_or_wrong_len(
            bytes in prop::collection::vec(any::<u8>(), 0..256),
            fixed in any::<[u8; 32]>(),
        ) {
            let encoded_hex = hex_encode(&bytes);
            prop_assert_eq!(hex_decode(&encoded_hex), Some(bytes.clone()));
            prop_assert_eq!(hex_decode(&encoded_hex.to_ascii_uppercase()), Some(bytes.clone()));
            let odd = format!("{encoded_hex}0");
            prop_assert_eq!(hex_decode(&odd), None);

            let encoded_blob = blob_encode(&bytes);
            prop_assert_eq!(blob_decode(&encoded_blob), Some(bytes));

            let fixed_hex = hex_encode(&fixed);
            prop_assert_eq!(hex_decode_32(&fixed_hex), Some(fixed));
            prop_assert_eq!(hex_decode_32(&fixed_hex[..62]), None);
        }

        #[test]
        fn constant_time_eq_and_token_digest_invariants(
            left in any::<[u8; 32]>(),
            right in any::<[u8; 32]>(),
            token in ".*",
        ) {
            prop_assert!(constant_time_eq(&left, &left));
            prop_assert_eq!(constant_time_eq(&left, &right), left == right);
            let digest_a = token_digest(&token);
            let digest_b = token_digest(&token);
            prop_assert!(constant_time_eq(&digest_a, &digest_b));
        }

        #[test]
        fn sanitize_display_name_is_fixed_point_bounded_and_clean(raw in ".*") {
            let minted = sanitize_display_name(&raw);
            prop_assert_eq!(sanitize_display_name(&minted), minted.clone());
            prop_assert!(minted.chars().count() <= 48);
            prop_assert_eq!(minted.trim(), minted.as_str());
            prop_assert!(
                !minted
                    .chars()
                    .any(|ch| ch.is_control() || crate::petname::is_format_char(ch))
            );
            if !minted.is_empty() {
                prop_assert!(is_pre_fix_mint_display_name(&minted));
            }
        }

        #[test]
        fn pre_fix_and_legacy_display_name_sanitizers_preserve_restore_compatibility(raw in ".*") {
            let pre = pre_fix_sanitize_display_name(&raw);
            prop_assert!(pre.chars().count() <= 48);
            if !pre.is_empty() {
                prop_assert!(is_pre_fix_mint_display_name(&pre));
            }
            prop_assert_eq!(sanitize_display_name(&pre), pre.trim());

            let legacy = legacy_sanitize_display_name(&raw);
            prop_assert!(legacy.chars().count() <= 48);
            prop_assert_eq!(legacy.trim(), legacy.as_str());
            prop_assert!(!legacy.chars().any(char::is_control));
            prop_assert_eq!(legacy_sanitize_display_name(&legacy), legacy);
        }

        #[test]
        fn sanitize_chat_is_idempotent_and_strips_unsafe_controls_and_bidi(raw in ".*") {
            let cleaned = sanitize_chat(&raw);
            prop_assert_eq!(sanitize_chat(&cleaned), cleaned.clone());
            prop_assert!(
                !cleaned
                    .chars()
                    .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
            );
            prop_assert!(!cleaned.contains('\u{202e}'), "bidi override must be stripped");
            prop_assert!(!cleaned.contains('\u{2066}'), "bidi isolate must be stripped");
            prop_assert!(!cleaned.contains('\u{2069}'), "bidi isolate end must be stripped");
        }
    }
}
