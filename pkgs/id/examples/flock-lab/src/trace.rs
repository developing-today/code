//! Virtual display measurement. Time frame returns, not hardware scan-out.
//! ABI boundary: native Rust frame-timing tracer; invokes no Wasm guest
//! exports directly (./pilot.rs drives ../../roc-web-wasm/ABI.md `web_*` v1,
//! distinct from ../../roc-world/ABI.md `plaza_*` v1).
use super::Backend;
use Backend::{Bevy, Hecs, Packed, Parallel};
use std::time::{Duration, Instant};

// Every non-reflexive directed edge exactly once, starting on Packed.
const ROUTE: [Backend; 12] = [
    Bevy, Hecs, Parallel, Packed, Hecs, Bevy, Parallel, Hecs, Packed, Parallel, Bevy, Packed,
];

#[derive(Default)]
pub(super) struct Trace {
    last: Option<Instant>,
    request: Option<Instant>,
    pub(super) leg: usize,
    gaps: Vec<Duration>,
    visible: Vec<Duration>,
    switches: Vec<Duration>,
    inputs: Vec<Duration>,
}

impl Trace {
    pub(super) fn target(&mut self, frames: usize) -> Option<Backend> {
        if self.leg == ROUTE.len() || frames < 6 + self.leg * 12 || self.request.is_some() {
            return None;
        }
        self.request = Some(Instant::now());
        Some(ROUTE[self.leg])
    }

    pub(super) fn presented(
        &mut self,
        owner: Backend,
        frames: usize,
        action: Option<Instant>,
        failed: bool,
    ) -> bool {
        let now = Instant::now();
        if let Some(previous) = self.last.replace(now) {
            if frames > 5 {
                self.gaps.push(now - previous);
                if let Some(start) = action {
                    self.inputs.push(now - start);
                }
                if let Some(start) = self.request {
                    if owner == ROUTE[self.leg] || failed {
                        if !failed {
                            self.visible.push(now - start);
                            self.switches.push(now - previous);
                        }
                        self.leg += 1;
                        self.request = None;
                    }
                }
            }
        }
        self.leg == ROUTE.len() && frames >= 6 + 12 * ROUTE.len()
    }

    pub(super) fn report(&mut self, mode: &str, birds: usize, refused: usize, ticks: usize) {
        let rss = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|x| x.starts_with("VmHWM:"))
                    .and_then(|x| x.split_whitespace().nth(1))
                    .map(str::to_owned)
            })
            .unwrap_or_default();
        println!(
            "flight mode={mode} birds={birds} switches={} refused={refused} max_wait_ticks={ticks} peak_kib={rss}",
            self.switches.len()
        );
        for (name, samples) in [
            ("frame", &mut self.gaps),
            ("switch_frame", &mut self.switches),
            ("request_visible", &mut self.visible),
            ("input_visible", &mut self.inputs),
        ] {
            if samples.is_empty() {
                continue;
            }
            samples.sort_unstable();
            let ms =
                |p: usize| samples[(samples.len() * p).div_ceil(100) - 1].as_secs_f64() * 1000.0;
            println!(
                "gap name={name} samples={} p50_ms={:.3} p95_ms={:.3} max_ms={:.3}",
                samples.len(),
                ms(50),
                ms(95),
                ms(100)
            );
        }
    }
}
