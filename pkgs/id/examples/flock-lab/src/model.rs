//! Fixed-step model. The grid contains moments of the previous frame only.
//!
//! Pure native Rust fixed-step flock model and `FLOCK1` row parser; invokes no
//! Wasm guest ABI exports directly (see `../../roc-web-wasm/ABI.md` for ABI v1).
use bevy_ecs::prelude::Component;

pub const CELL: i32 = 256;
const SPEED: i32 = 40;

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position(pub i32, pub i32);

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Velocity(pub i32, pub i32);

pub type State = Vec<(Position, Velocity)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub cohesion: i32,
    pub alignment: i32,
    pub separation: i32,
    pub wind: Velocity,
}

impl Default for Rule {
    fn default() -> Self {
        Self {
            cohesion: 6,
            alignment: 8,
            separation: 10,
            wind: Velocity(0, 0),
        }
    }
}

pub fn parse_row(line: &str, tick: u32) -> Result<Rule, String> {
    let invalid = || format!("invalid FLOCK1 record at line {}", u64::from(tick) + 1);
    let mut words = line.split_ascii_whitespace();
    if words.next() != Some("FLOCK1") {
        return Err(invalid());
    }
    if words.next().and_then(|s| s.parse::<u32>().ok()) != Some(tick) {
        return Err(invalid());
    }
    let mut number = |min, max| {
        words
            .next()
            .and_then(|s| s.parse::<i32>().ok())
            .filter(|v| (min..=max).contains(v))
            .ok_or_else(invalid)
    };
    let rule = Rule {
        cohesion: number(0, 16)?,
        alignment: number(0, 16)?,
        separation: number(0, 16)?,
        wind: Velocity(number(-8, 8)?, number(-8, 8)?),
    };
    if words.next().is_some() {
        return Err(invalid());
    }

    Ok(rule)
}

pub fn parse_plan(text: &str) -> Result<Vec<Rule>, String> {
    let mut rules = Vec::new();
    for (tick, line) in text.lines().enumerate() {
        if tick >= 65536 {
            return Err("too many policy rows".into());
        }
        rules.push(parse_row(line, tick as u32)?);
    }
    if rules.is_empty() {
        return Err("empty policy".into());
    }
    Ok(rules)
}

pub fn initial(count: usize, mut seed: u64, side: i32) -> State {
    // SplitMix64. Never depend on a host RNG or allocator iteration order.
    let mut draw = |n: i32| {
        seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let x = (seed ^ (seed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let y = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((y ^ (y >> 31)) % n as u64) as i32
    };
    (0..count)
        .map(|_| {
            (
                Position(draw(side), draw(side)),
                Velocity(draw(41) - 20, draw(41) - 20),
            )
        })
        .collect()
}

// At most 10^6 birds. Positions are accumulated relative to a cell origin,
// so even at a single occupied cell the 3x3 sums fit a signed 32-bit integer.
#[derive(Default, Clone, Copy)]
struct Moment {
    n: i32,
    x: i32,
    y: i32,
    vx: i32,
    vy: i32,
}

#[derive(Default, Clone, Copy)]
struct Field {
    center: Position,
    mean: Velocity,
    repel: Option<Position>,
}

pub struct Grid {
    width: i32,
    cells: Vec<Moment>,
    fields: Vec<Field>,
}

impl Grid {
    pub fn new(birds: usize) -> Self {
        let width = (birds.saturating_sub(1) / 4).isqrt().max(3) as i32 + 1;
        let n = (width * width) as usize;
        Self {
            width,
            cells: vec![Moment::default(); n],
            fields: vec![Field::default(); n],
        }
    }

    pub fn side(&self) -> i32 {
        self.width * CELL
    }

    fn index(&self, p: Position) -> usize {
        (p.1 / CELL * self.width + p.0 / CELL) as usize
    }

    pub fn clear(&mut self) {
        self.cells.fill(Moment::default());
    }

    pub fn add(&mut self, p: Position, v: Velocity) {
        let index = self.index(p);
        let cell = &mut self.cells[index];
        cell.n += 1;
        cell.x += p.0 % CELL;
        cell.y += p.1 % CELL;
        cell.vx += v.0;
        cell.vy += v.1;
    }

    pub fn resolve(&mut self) {
        self.fields
            .iter_mut()
            .enumerate()
            .for_each(Self::resolver(&self.cells, self.width));
    }

    #[cfg(feature = "cpu")]
    pub fn resolve_parallel(&mut self) {
        use rayon::prelude::*;
        self.fields
            .par_iter_mut()
            .enumerate()
            .with_min_len(512)
            .for_each(Self::resolver(&self.cells, self.width));
    }

    fn resolver(cells: &[Moment], w: i32) -> impl Fn((usize, &mut Field)) + Sync + '_ {
        move |(i, field)| {
            let cell = cells[i];
            if cell.n == 0 {
                return; // No bird can sample this field in the current tick.
            }
            let (col, row) = (i as i32 % w, i as i32 / w);
            let mut sum = Moment::default();
            for dy in -1..=1 {
                let base = (row + dy).rem_euclid(w) * w;
                for dx in -1..=1 {
                    let c = cells[(base + (col + dx).rem_euclid(w)) as usize];
                    // Offset from the sampling cell across the periodic seam.
                    sum.n += c.n;
                    sum.x += c.x + dx * CELL * c.n;
                    sum.y += c.y + dy * CELL * c.n;
                    sum.vx += c.vx;
                    sum.vy += c.vy;
                }
            }
            *field = Field {
                center: Position(sum.x / sum.n, sum.y / sum.n),
                mean: Velocity(sum.vx / sum.n, sum.vy / sum.n),
                repel: (cell.n > 1).then(|| Position(cell.x / cell.n, cell.y / cell.n)),
            };
        }
    }

    pub fn step(&self, p: &mut Position, v: &mut Velocity, rule: Rule) {
        let f = self.fields[self.index(*p)];
        let axis =
            |pos: &mut i32, vel: &mut i32, center: i32, mean: i32, near: Option<i32>, wind: i32| {
                let local = *pos % CELL;
                // Round only after combining the three fixed-point steering terms.
                let force: i32 = (center - local) * rule.cohesion
                    + (mean - *vel) * rule.alignment * 8
                    + (local - near.unwrap_or(local)) * rule.separation * 4;
                *vel = (*vel + (force / 512).clamp(-6, 6) + wind).clamp(-SPEED, SPEED);
                *pos = (*pos + *vel).rem_euclid(self.side());
            };
        axis(
            &mut p.0,
            &mut v.0,
            f.center.0,
            f.mean.0,
            f.repel.map(|p| p.0),
            rule.wind.0,
        );
        axis(
            &mut p.1,
            &mut v.1,
            f.center.1,
            f.mean.1,
            f.repel.map(|p| p.1),
            rule.wind.1,
        );
    }
}
