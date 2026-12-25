//! Optional Macroquad display. Simulation time advances only in complete ticks.
//!
//! Delegates optional `--features roc` steering to `crate::pilot::Pilot`
//! (see `../../roc-web-wasm/ABI.md` for `roc-web-wasm` ABI v1); `live.rs`
//! invokes no Wasm guest ABI exports directly.
#[path = "trace.rs"]
mod trace;
#[path = "transfer.rs"]
mod transfer;
use super::{Backend, Grid, Host, Options, Rule, initial};
use macroquad::prelude::*;

const SKY: Color = color_u8!(7, 21, 36, 255);
const INK: Color = color_u8!(225, 243, 245, 255);
const MINT: Color = color_u8!(84, 227, 198, 255);
const GOLD: Color = color_u8!(255, 183, 83, 255);
const MUTED: Color = color_u8!(128, 161, 185, 255);
const BUDGET: usize = 24_000;

pub fn open(opts: Options, rules: Vec<Rule>) -> crate::Result<()> {
    #[cfg(feature = "roc")]
    let pilot = opts
        .wasm
        .as_deref()
        .map(crate::pilot::Pilot::open)
        .transpose()?;
    let flight = Flight {
        rules,
        #[cfg(feature = "roc")]
        pilot,
    };

    macroquad::Window::from_config(
        Conf {
            window_title: "ID / Flock Observatory".into(),
            window_width: 1120,
            window_height: 820,
            ..Default::default()
        },
        async move {
            if let Err(e) = fly(opts, flight).await {
                eprintln!("flight stopped before the next movement: {e}");
                std::process::exit(1);
            }
        },
    );
    Ok(())
}

struct Flight {
    rules: Vec<Rule>,
    #[cfg(feature = "roc")]
    pilot: Option<crate::pilot::Pilot>,
}

impl Flight {
    fn step(&mut self, tick: usize, _host: &mut Host, _side: i32) -> crate::Result<Rule> {
        #[cfg(feature = "roc")]
        if let Some(pilot) = &mut self.pilot {
            return pilot.live(tick, _host, _side);
        }
        Ok(self.rules[tick % self.rules.len()])
    }
}

fn label(s: &str, x: f32, y: f32, size: f32, color: Color) {
    draw_text(s, x, y, size, color);
}

/// Keep the default host and its recorded baselines available without CPU tuning.
enum Engine {
    Original(Host),
    #[cfg(feature = "cpu")]
    Tuned(crate::hosts::matched::Trial),
}

impl Engine {
    fn new(backend: Backend, state: crate::model::State, _workers: Option<usize>) -> Self {
        let host = Host::new(backend, state);
        #[cfg(feature = "cpu")]
        if let Some(n) = _workers {
            return Self::Tuned(crate::hosts::matched::Trial::prepare(
                host,
                n > 1 && backend != Backend::Packed,
            ));
        }
        Self::Original(host)
    }

    fn host(&mut self) -> &mut Host {
        match self {
            Self::Original(h) => h,
            #[cfg(feature = "cpu")]
            Self::Tuned(t) => &mut t.host,
        }
    }

    fn advance(&mut self, grid: &mut Grid, rule: Rule) -> crate::Result<()> {
        match self {
            Self::Original(h) => h.tick(grid, rule),
            #[cfg(feature = "cpu")]
            Self::Tuned(t) => {
                t.tick(grid, rule)?;
            }
        }
        Ok(())
    }
}

/// One strip for mouse, touchscreen and scripted pointer events.
fn tabs(x: f32, top: f32, available: f32) -> [Rect; 4] {
    let pitch = (available / 4.0).clamp(1.0, 70.0);
    std::array::from_fn(|i| Rect::new(x + i as f32 * pitch, top, (pitch - 4.0).max(1.0), 44.0))
}

fn hit(tabs: &[Rect; 4], p: Vec2) -> Option<Backend> {
    tabs.iter()
        .position(|r| r.contains(p))
        .map(|i| Backend::ALL[i])
}

#[cfg(test)]
#[test]
fn test_pointer_targets_match_the_four_keyboard_destinations() {
    for width in [280.0, 320.0, 840.0] {
        let boxes = tabs(18.0, 300.0, width);
        for (tab, owner) in boxes.iter().zip(Backend::ALL) {
            assert_eq!(hit(&boxes, tab.center()), Some(owner));
            assert_eq!(hit(&boxes, vec2(tab.x + tab.w + 1.0, tab.y + 8.0)), None);
        }
        assert_eq!(hit(&boxes, vec2(18.0, 299.0)), None);
    }
}

async fn fly(opts: Options, mut flight: Flight) -> crate::Result<()> {
    #[cfg(feature = "cpu")]
    if let Some(n) = opts.workers {
        crate::hosts::matched::warm(n, Backend::Bevy)?;
    }
    let mut grid = Grid::new(opts.birds);
    let mut backend = opts.backend.unwrap_or(Backend::Bevy);
    let mut engine = Engine::new(
        backend,
        initial(opts.birds, opts.seed, grid.side()),
        opts.workers,
    );
    let mut tick = 0usize;
    let mut paused = false;
    let mut due = 0.0_f32;
    let mut mesh = Mesh {
        vertices: Vec::with_capacity(4095),
        indices: Vec::with_capacity(4095),
        texture: None,
    };
    let stride = opts.birds.div_ceil(BUDGET);
    let smoke = std::env::var_os("ID_FLOCK_WINDOW_CHECK").is_some();
    let prepared = match std::env::var("ID_FLOCK_HANDOFF").as_deref() {
        Ok("prepared") => true,
        Ok("sync") | Err(_) => false,
        Ok(_) => return Err("ID_FLOCK_HANDOFF expects prepared or sync".into()),
    };
    let measuring = std::env::var_os("ID_FLOCK_TRACE").is_some();
    if measuring && (smoke || backend != Backend::Packed) {
        return Err("trace requires --backend packed without window smoke".into());
    }
    let budget = std::env::var("ID_FLOCK_EXTRA_MIB")
        .ok()
        .map(|s| s.parse::<usize>())
        .transpose()?
        .unwrap_or(256);
    let mut tx = transfer::Transfer::new(budget.saturating_mul(1 << 20));
    let mut trace = trace::Trace::default();
    let mut frames = 0;
    let mut replay = Vec::new();
    let mut rule = Rule::default();
    loop {
        if is_key_pressed(KeyCode::Escape) {
            break;
        }
        #[cfg(feature = "roc")]
        let frame_start = std::time::Instant::now();
        let w = screen_width();
        let h = screen_height();
        let narrow = w < 720.0;
        let size = (if narrow {
            w.min(h - 280.0)
        } else {
            (w - 298.0).min(h)
        } - 48.0)
            .max(1.0);
        let origin = vec2(
            if narrow { (w - size) * 0.5 } else { 24.0 },
            if narrow { 18.0 } else { (h - size) * 0.5 },
        );
        let x = if narrow { 18.0 } else { origin.x + size + 30.0 };
        let y = if narrow {
            origin.y + size + 28.0
        } else {
            origin.y + 28.0
        };
        let keys = if narrow {
            y + 146.0
        } else {
            (h - 109.0).max(y + 140.0)
        };
        let buttons = tabs(x, keys, w - x - 10.0);
        let refusals = tx.refused;
        if is_key_pressed(KeyCode::Space) || (measuring && matches!(frames, 11 | 13)) {
            paused = !paused;
        }
        if is_key_pressed(KeyCode::R) {
            tx.cancel();
            engine = Engine::new(
                backend,
                initial(opts.birds, opts.seed, grid.side()),
                opts.workers,
            );
            #[cfg(feature = "roc")]
            if let Some(pilot) = &mut flight.pilot {
                pilot.reset()?;
            }
            replay.clear();
            rule = Rule::default();
            tick = 0;
            due = 0.0;
        }
        let mut selected = if measuring {
            trace.target(frames).map(|host| {
                // Exercise the hit-test route for every other switch.
                if trace.leg % 2 == 0 {
                    return host;
                }
                let i = Backend::ALL.iter().position(|b| *b == host).unwrap_or(0);
                let picked = hit(&buttons, buttons[i].center());
                assert_eq!(picked, Some(host));
                host
            })
        } else {
            touches()
                .iter()
                .find(|t| t.phase == TouchPhase::Started)
                .map(|t| t.position)
                .or_else(|| {
                    is_mouse_button_pressed(MouseButton::Left).then(|| mouse_position().into())
                })
                .and_then(|p| hit(&buttons, p))
        };
        if measuring && frames == 21 {
            request_new_screen_size(980.0, 760.0);
        }
        for (i, key) in [KeyCode::Key1, KeyCode::Key2, KeyCode::Key3, KeyCode::Key4]
            .iter()
            .enumerate()
        {
            let next = Backend::ALL[i];
            if is_key_pressed(*key) || (smoke && frames == i * 3) {
                selected = Some(next);
            }
        }
        if let Some(next) = selected {
            if prepared {
                tx.request(backend, next, tick);
            } else if next != backend {
                engine = Engine::new(next, engine.host().snapshot(), opts.workers);
                backend = next;
            }
        }
        tx.poll(&mut engine, &mut backend, tick, opts.birds, opts.workers);
        #[cfg(feature = "roc")]
        let mut input = None;
        #[cfg(not(feature = "roc"))]
        let input = None;
        #[cfg(feature = "roc")]
        if let Some(pilot) = &mut flight.pilot {
            if measuring && frames == 3 {
                pilot.toggle();
            }
            if measuring && frames >= 6 && frames % 5 == 1 && !paused {
                input = Some(frame_start);
                pilot.select(["scatter", "glide", "regroup", "migrate"][(frames / 5) % 4]);
            }
            if is_key_pressed(KeyCode::F) || (smoke && frames == 2) {
                pilot.toggle();
            }
            for (frame, key, command) in [
                (1, KeyCode::S, "scatter"),
                (4, KeyCode::G, "glide"),
                (7, KeyCode::C, "regroup"),
                (10, KeyCode::M, "migrate"),
            ] {
                if is_key_pressed(key) || (smoke && frames == frame) {
                    pilot.select(command);
                }
            }
        }
        let mut steps = 0;
        if smoke || (measuring && !paused) || (paused && is_key_pressed(KeyCode::Right)) {
            steps = 1;
        } else if !paused {
            // Bound catch-up work after window suspension. Never skip a policy row.
            due = (due + 30.0 * get_frame_time()).min(4.0);
            steps = due.floor() as usize;
            due -= steps as f32;
        }
        for _ in 0..steps {
            rule = flight.step(tick, engine.host(), grid.side())?;
            if smoke || measuring {
                replay.push(rule);
            }
            engine.advance(&mut grid, rule)?;
            tick += 1;
        }

        clear_background(SKY);
        let scale = size / grid.side() as f32;
        let faint = color_u8!(26, 53, 73, 255);
        for i in 0..=8 {
            let d = size * i as f32 / 8.0;
            draw_line(
                origin.x + d,
                origin.y,
                origin.x + d,
                origin.y + size,
                1.0,
                faint,
            );
            draw_line(
                origin.x,
                origin.y + d,
                origin.x + size,
                origin.y + d,
                1.0,
                faint,
            );
        }
        let radius = (size / (opts.birds.min(BUDGET) as f32).sqrt() * 0.45).clamp(1.7, 6.0);
        // Draw a stable subset at large sizes. GPU upload batches remain below
        // the default vertex and index capacities even on small machines.
        let mut drawn = 0usize;
        engine.host().visit(|id, p, v| {
            if !id.is_multiple_of(stride) {
                return;
            }
            let point = origin + vec2(p.0 as f32, p.1 as f32) * scale;
            let dir = vec2(v.0 as f32, v.1 as f32)
                .try_normalize()
                .unwrap_or(Vec2::X);
            let tail = point - dir * radius * 0.7;
            let wing = vec2(-dir.y, dir.x) * radius * 0.55;
            let color = if id.is_multiple_of(17) {
                GOLD
            } else if v.0 > 0 {
                MINT
            } else {
                INK
            };
            for pt in [point + dir * radius, tail + wing, tail - wing] {
                mesh.indices.push(mesh.vertices.len() as u16);
                mesh.vertices
                    .push(Vertex::new2(pt.extend(0.0), Vec2::ZERO, color));
            }
            drawn += 1;
            if mesh.vertices.len() >= 4095 {
                draw_mesh(&mesh);
                mesh.vertices.clear();
                mesh.indices.clear();
            }
        });
        if !mesh.indices.is_empty() {
            draw_mesh(&mesh);
            mesh.vertices.clear();
            mesh.indices.clear();
        }

        label("ID   /   FLOCK", x, y, 24.0, MINT);
        label(
            &format!(
                "{backend:?}   /   {}",
                if paused { "PAUSED" } else { "LIVE" }
            ),
            x,
            y + 30.0,
            22.0,
            INK,
        );
        label(
            &format!("{} birds   {} drawn", opts.birds, drawn),
            x,
            y + 56.0,
            17.0,
            MUTED,
        );
        label(
            &if tx.status.is_empty() {
                format!("Tick {tick}   /   {} fps", get_fps())
            } else {
                format!("Tick {tick}   /   {}", tx.status)
            },
            x,
            y + 79.0,
            17.0,
            MUTED,
        );
        if !narrow && keys - y > 342.0 {
            label("STEERING", x, y + 135.0, 17.0, MUTED);
            for (i, (name, gain)) in [
                ("Cohesion", rule.cohesion),
                ("Alignment", rule.alignment),
                ("Separation", rule.separation),
            ]
            .iter()
            .enumerate()
            {
                let row = y + 169.0 + i as f32 * 43.0;
                label(name, x, row, 18.0, INK);
                draw_rectangle(x, row + 7.0, 192.0, 4.0, faint);
                draw_rectangle(x, row + 7.0, 12.0 * *gain as f32, 4.0, MINT);
            }
            label(
                &format!("Wind   {:+}  /  {:+}", rule.wind.0, rule.wind.1),
                x,
                y + 305.0,
                18.0,
                GOLD,
            );
        }
        #[cfg(feature = "roc")]
        if let Some(pilot) = &flight.pilot {
            let top = if narrow { y + 103.0 } else { y + 108.0 };
            label(&format!("Roc  /  {}", pilot.display()), x, top, 17.0, MINT);
            if let Some(enabled) = pilot.feedback().filter(|_| narrow || keys - y > 342.0) {
                let text = if enabled {
                    "F feedback   ON"
                } else {
                    "F feedback   OFF"
                };
                label(
                    text,
                    x,
                    if narrow { y + 124.0 } else { y + 329.0 },
                    17.0,
                    if enabled { MINT } else { MUTED },
                );
            }
            if !narrow && keys - y > 396.0 {
                label("S scatter    G glide", x, y + 354.0, 17.0, INK);
                label("C regroup    M migrate", x, y + 376.0, 17.0, INK);
            }
        }
        for (i, (r, name)) in buttons
            .iter()
            .zip(["1 Bevy", "2 hecs", "3 Flat", "4 Par"])
            .enumerate()
        {
            let active = backend == Backend::ALL[i];
            draw_rectangle(r.x, r.y, r.w, r.h, if active { MINT } else { faint });
            label(
                name,
                r.x + 7.0,
                r.y + 27.0,
                16.0,
                if active { SKY } else { INK },
            );
        }
        label("Space pause   Right step", x, keys + 65.0, 16.0, MUTED);
        label("R reset    Esc close", x, keys + 85.0, 16.0, MUTED);
        frames += 1;
        if smoke && frames == 12 {
            let mut reference =
                Host::new(Backend::Packed, initial(opts.birds, opts.seed, grid.side()));
            for &row in &replay {
                reference.tick(&mut grid, row);
            }
            #[cfg(feature = "roc")]
            if flight.pilot.is_some() {
                if let Some(enabled) = flight.pilot.as_ref().and_then(|p| p.feedback()) {
                    assert!(enabled);
                    println!("feedback_window=pass");
                }
                assert_eq!(replay[1].separation, 16);
                assert_eq!(replay[4].separation, 0);
                assert_eq!(replay[7].cohesion, 16);
                assert_eq!(replay[10].cohesion, 2);
                println!("roc_window=pass commands=scatter,glide,regroup,migrate");
            }
            assert_eq!(engine.host().snapshot(), reference.snapshot());
            let image = get_screen_data();
            let colored = image
                .get_image_data()
                .iter()
                .filter(|p| p[1] > 165 && p[2] > 145)
                .count();
            assert!(colored > 500);
            println!(
                "window_check=pass birds={} drawn={drawn} tick={tick} colored_pixels={colored}",
                opts.birds
            );
            break;
        }
        next_frame().await;
        if measuring && trace.presented(backend, frames, input, tx.refused != refusals) {
            trace.report(
                if prepared { "prepared" } else { "sync" },
                opts.birds,
                tx.refused,
                tx.max_wait_ticks,
            );
            let mut reference =
                Host::new(Backend::Packed, initial(opts.birds, opts.seed, grid.side()));
            for row in replay {
                reference.tick(&mut grid, row);
            }
            let state = engine.host().snapshot();
            assert!(state == reference.snapshot(), "packed state mismatch");
            println!(
                "transfer_replay=pass tick={tick} fingerprint={:016x}",
                crate::fingerprint(&state)
            );
            break;
        }
    }
    Ok(())
}
