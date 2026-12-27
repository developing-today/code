//! Host-owned namespace keys. Pin the Rust toolchain and both Unicode tables
//! together so every caller uses the same lowercase, NFKC and UTS #39 data.

use std::cell::RefCell;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

const MAX_NAME: usize = 256;
const MAX_SKELETON: usize = 2048;
const CAPACITY: usize = MAX_NAME + MAX_SKELETON;

thread_local! {
    static BUFFER: RefCell<[u8; CAPACITY]> = const { RefCell::new([0; CAPACITY]) };
}

// Keep joiners and variation selectors in the spelling and uniqueness key.
// The visual comparison ignores them, including Hangul and Mongolian fillers.
// Directional overrides and isolates are never accepted.
fn invisible(c: char) -> bool {
    matches!(
        c as u32,
        0x00ad
            | 0x034f
            | 0x115f..=0x1160
            | 0x17b4..=0x17b5
            | 0x180b..=0x180f
            | 0x200b..=0x200d
            | 0x2060
            | 0x3164
            | 0xfe00..=0xfe0f
            | 0xfeff
            | 0xffa0
            | 0xe0100..=0xe01ef
    )
}

fn keys(raw: &str) -> Option<(String, String)> {
    // Compatibility decomposition can introduce uppercase letters and path
    // separators. Validate the final form, after locale-independent casing.
    let compatible: String = raw.nfkc().collect();
    let normalized: String = compatible.to_lowercase().nfkc().collect();
    if normalized.len() > MAX_NAME {
        return None;
    }
    let mut visible = String::new();
    for c in normalized.chars().filter(|&c| !invisible(c)) {
        if !c.is_alphanumeric() && !is_combining_mark(c) && !matches!(c, '.' | '_' | '-') {
            return None;
        }
        // Cover the §1 paypa1 example and the similar Cyrillic palochka
        // even across revisions of the confusables table.
        visible.push(match c {
            '1' | '\u{04cf}' => 'l',
            _ => c,
        });
    }
    if !visible
        .chars()
        .any(|c| c.is_alphanumeric() && !is_combining_mark(c))
    {
        return None;
    }
    let skeleton: String = unicode_security::skeleton(&visible).collect();
    if skeleton.is_empty() || skeleton.len() > MAX_SKELETON {
        return None;
    }
    Some((normalized, skeleton))
}

// SAFETY: this standalone cdylib owns both id_namespace_v1_* exports.
// The buffer is fixed-size and the caller cannot provide a pointer.
#[unsafe(no_mangle)]
pub extern "C" fn id_namespace_v1_buffer() -> usize {
    BUFFER.with_borrow_mut(|buffer| buffer.as_mut_ptr() as usize)
}

// SAFETY: the export name belongs to this cdylib. No caller-owned pointers
// are dereferenced. Zero signals refusal, otherwise return the UTF-8 lengths
// (normalized in the high 16 bits, skeleton in the low 16 bits).
#[unsafe(no_mangle)]
pub extern "C" fn id_namespace_v1_normalize(length: usize) -> u32 {
    if !(1..=MAX_NAME).contains(&length) {
        return 0;
    }
    BUFFER.with_borrow_mut(|buffer| {
        let Some((name, skeleton)) = std::str::from_utf8(&buffer[..length])
            .ok()
            .and_then(keys)
        else {
            return 0;
        };
        let split = name.len();
        buffer[..split].copy_from_slice(name.as_bytes());
        buffer[split..split + skeleton.len()].copy_from_slice(skeleton.as_bytes());
        ((split as u32) << 16) | skeleton.len() as u32
    })
}
