//! Single-use, importless decoder for the host's signed graph bundles.
//! The caller copies input into the prepared buffer before calling decode.
//! The instance owns both buffers and is discarded after one operation.

use std::cell::RefCell;

use alloc_stdlib::StandardAlloc;
use brotli_decompressor::{BrotliDecompressStream, BrotliResult, BrotliState};

const MAX_INPUT: usize = 40 << 20;
const MAX_OUTPUT: usize = 24 << 20;

struct Buffer {
    bytes: Vec<u8>,
    expected: Option<usize>,
}

thread_local! {
    static BUFFER: RefCell<Buffer> = const {
        RefCell::new(Buffer { bytes: Vec::new(), expected: None })
    };
}

// SAFETY: this standalone cdylib owns the id_brotli_* export names.
/// Return an input offset in this instance's linear memory or zero.
#[unsafe(no_mangle)]
pub extern "C" fn id_brotli_prepare(input: usize, expected: usize) -> usize {
    if !(1..=MAX_INPUT).contains(&input) || expected > MAX_OUTPUT {
        return 0;
    }
    BUFFER.with_borrow_mut(|buffer| {
        if !buffer.bytes.is_empty() {
            return 0;
        }
        buffer.bytes = vec![0; input];
        buffer.expected = Some(expected);
        buffer.bytes.as_mut_ptr() as usize
    })
}

fn expand(input: &[u8], output: &mut [u8]) -> bool {
    let mut state = BrotliState::new(
        StandardAlloc::default(),
        StandardAlloc::default(),
        StandardAlloc::default(),
    );
    let mut available_in = input.len();
    let mut available_out = output.len();
    let (mut consumed, mut written, mut total) = (0, 0, 0);
    let result = BrotliDecompressStream(
        &mut available_in,
        &mut consumed,
        input,
        &mut available_out,
        &mut written,
        output,
        &mut total,
        &mut state,
    );
    // Never retry with more input or output. Require exactly one complete
    // stream, no trailing data and precisely the size in the manifest.
    matches!(result, BrotliResult::ResultSuccess)
        && available_in == 0
        && consumed == input.len()
        && written == output.len()
        && total == written
}

// SAFETY: this standalone cdylib owns the id_brotli_* export names.
/// Return an output offset or zero. The caller cannot select a pointer.
#[unsafe(no_mangle)]
pub extern "C" fn id_brotli_decode() -> usize {
    BUFFER.with_borrow_mut(|buffer| {
        let Some(expected) = buffer.expected.take() else {
            return 0;
        };
        // Keep a real owned address for a valid zero-byte result, while
        // giving the decompressor zero bytes of writable output.
        let mut output = vec![0; expected.max(1)];
        if !expand(&buffer.bytes, &mut output[..expected]) {
            return 0;
        }
        buffer.bytes = output;
        buffer.bytes.as_ptr() as usize
    })
}
