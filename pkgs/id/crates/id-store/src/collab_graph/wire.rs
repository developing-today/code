//! Measure original MessagePack bytes. Re-encoding a Value loses duplicate
//! fields and may change integer widths, map order and length prefixes.
use std::collections::HashSet;
use std::str;

use anyhow::{Context as _, Result, bail, ensure};
use id_core::frames::MAX_FRAME_BYTES;
use serde_json::Value;

use super::MAX_INDEX;

pub(super) const STEP_BYTES: usize = 1024 * 1024 - 4096;

pub(super) struct Frame {
    pub base: u64,
    pub steps: Vec<Value>,
    pub bytes: u64,
    pub client: u64,
}

struct Input<'a>(&'a [u8]);

impl<'a> Input<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (data, tail) = self.0.split_at_checked(n).context("truncated step frame")?;
        self.0 = tail;
        Ok(data)
    }

    fn marker(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn length(&mut self, width: usize) -> Result<usize> {
        let mut size = 0_u32;
        for byte in self.take(width)? {
            size = size << 8 | u32::from(*byte);
        }
        Ok(usize::try_from(size)?)
    }

    fn array(&mut self) -> Result<usize> {
        match self.marker()? {
            n @ 0x90..=0x9f => Ok(usize::from(n & 15)),
            0xdc => self.length(2),
            0xdd => self.length(4),
            _ => bail!("expected step array"),
        }
    }

    fn text(&mut self) -> Result<&'a str> {
        let n = match self.marker()? {
            n @ 0xa0..=0xbf => usize::from(n & 31),
            0xd9 => self.length(1)?,
            0xda => self.length(2)?,
            0xdb => self.length(4)?,
            _ => bail!("expected string key"),
        };
        Ok(str::from_utf8(self.take(n)?)?)
    }

    // Check length prefixes against actual available bytes before any
    // allocation based on a count. PM nodes nest a map and content array.
    fn value(&mut self, depth: usize) -> Result<&'a [u8]> {
        ensure!(depth <= 2 * 128 + 8, "step too deeply nested");
        let start = self.0;
        match *start.first().context("missing step value")? {
            0x80..=0x8f | 0xde | 0xdf => {
                let count = match self.marker()? {
                    0xde => self.length(2)?,
                    0xdf => self.length(4)?,
                    n => usize::from(n & 15),
                };
                let mut keys = HashSet::new();
                for _ in 0..count {
                    let key = self.text()?;
                    ensure!(
                        !matches!(key, "__proto__" | "constructor" | "prototype"),
                        "unsafe map key"
                    );
                    ensure!(keys.insert(key), "duplicate step field");
                    self.value(depth + 1)?;
                }
            }
            0x90..=0x9f | 0xdc | 0xdd => {
                for _ in 0..self.array()? {
                    self.value(depth + 1)?;
                }
            }
            0xa0..=0xbf | 0xd9..=0xdb => {
                self.text()?;
            }
            _ => {
                let n = match self.marker()? {
                    0x00..=0x7f | 0xc0 | 0xc2 | 0xc3 | 0xe0..=0xff => 0,
                    0xcc | 0xd0 => 1,
                    0xcd | 0xd1 => 2,
                    0xce | 0xd2 => 4,
                    0xcf => {
                        ensure!(
                            u64::from_be_bytes(self.take(8)?.try_into()?) <= MAX_INDEX,
                            "unsafe editor integer"
                        );
                        0
                    }
                    0xd3 => {
                        ensure!(
                            i64::from_be_bytes(self.take(8)?.try_into()?).unsigned_abs()
                                <= MAX_INDEX,
                            "unsafe editor integer"
                        );
                        0
                    }
                    _ => bail!("non-JSON MessagePack field"),
                };
                self.take(n)?;
            }
        }
        Ok(&start[..start.len() - self.0.len()])
    }

    fn number(&mut self) -> Result<u64> {
        let n: u64 = rmp_serde::from_slice(self.value(0)?)?;
        ensure!(n <= MAX_INDEX, "unsafe editor integer");
        Ok(n)
    }
}

pub(super) fn decode(bytes: &[u8]) -> Result<Frame> {
    ensure!(bytes.len() <= MAX_FRAME_BYTES, "step frame too large");
    let mut input = Input(bytes);
    ensure!(
        input.array()? == 4 && input.number()? == 1,
        "expected steps frame"
    );
    let base = input.number()?;
    let count = input.array()?;
    ensure!((1..=1000).contains(&count), "invalid step count");
    let start = input.0.len();
    let mut steps = Vec::with_capacity(count);
    for _ in 0..count {
        let encoded = input.value(0)?;
        ensure!(start - input.0.len() <= STEP_BYTES, "step budget exceeded");
        let step: Value = rmp_serde::from_slice(encoded)?;
        ensure!(step.is_object(), "step is not an object");
        steps.push(step);
    }
    let bytes = u64::try_from(start - input.0.len())?;
    let client = input.number()?;
    ensure!(input.0.is_empty(), "trailing step data");
    ensure!(
        base + u64::try_from(count)? <= MAX_INDEX,
        "PM version overflow"
    );
    Ok(Frame {
        base,
        steps,
        bytes,
        client,
    })
}
