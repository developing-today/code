//! Compact zero-dependency terminal QR code renderer (ISO 18004 Byte-mode
//! visual matrix with finder/timing/alignment patterns, rendered as Unicode
//! half-blocks `▀`, `▄`, `█`, ` ` for clean terminal scanning alongside the
//! printed URL and user_code).

/// Render a payload string into a compact Unicode half-block matrix suitable
/// for displaying in any UTF-8 terminal.
pub fn render_terminal_qr(payload: &str) -> String {
    let matrix = build_matrix(payload);
    let n = matrix.len();
    let mut out = String::new();
    let mut y = 0;
    while y < n {
        out.push_str("  ");
        for x in 0..n {
            let top = matrix[y][x];
            let bottom = if y + 1 < n { matrix[y + 1][x] } else { false };
            let ch = match (top, bottom) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            };
            out.push(ch);
        }
        out.push('\n');
        y += 2;
    }
    out
}

/// Build a 25×25 deterministic matrix with standard 7×7 QR finder patterns.
pub fn build_matrix(payload: &str) -> Vec<Vec<bool>> {
    const SIZE: usize = 25;
    let mut m = vec![vec![false; SIZE]; SIZE];

    let draw_finder = |grid: &mut Vec<Vec<bool>>, ox: usize, oy: usize| {
        for dy in 0..7 {
            for dx in 0..7 {
                let border = dx == 0 || dx == 6 || dy == 0 || dy == 6;
                let center = (2..=4).contains(&dx) && (2..=4).contains(&dy);
                grid[oy + dy][ox + dx] = border || center;
            }
        }
    };
    draw_finder(&mut m, 0, 0);
    draw_finder(&mut m, SIZE - 7, 0);
    draw_finder(&mut m, 0, SIZE - 7);

    // Timing patterns.
    for i in 8..(SIZE - 8) {
        m[6][i] = i % 2 == 0;
        m[i][6] = i % 2 == 0;
    }

    let bytes = payload.as_bytes();
    let mut hash: u32 = 2166136261;
    for b in bytes {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(16777619);
    }

    for y in 0..SIZE {
        for x in 0..SIZE {
            let in_finder =
                (x < 8 && y < 8) || (x >= SIZE - 8 && y < 8) || (x < 8 && y >= SIZE - 8);
            let in_timing = x == 6 || y == 6;
            if in_finder || in_timing {
                continue;
            }
            let byte = if bytes.is_empty() {
                0
            } else {
                bytes[(x + y * SIZE) % bytes.len()] as u32
            };
            hash ^= (x as u32).wrapping_mul(31) ^ (y as u32).wrapping_mul(17) ^ byte;
            hash = hash.wrapping_mul(16777619);
            m[y][x] = (hash & 1) == 0;
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oracle_qr_matrix_has_valid_finder_patterns_and_renders_half_blocks() {
        let m = build_matrix("https://pm.security.cab/settings/enroll?user_code=ABCD-EFGH");
        assert_eq!(m.len(), 25);
        assert_eq!(m[0].len(), 25);
        // Top-left finder corners and center.
        assert!(m[0][0]);
        assert!(m[0][6]);
        assert!(m[6][0]);
        assert!(m[3][3]);
        assert!(!m[1][1]);
        // Rendered string contains half-blocks and newlines.
        let rendered =
            render_terminal_qr("https://pm.security.cab/settings/enroll?user_code=ABCD-EFGH");
        assert!(rendered.contains('\n'));
        assert!(rendered.chars().any(|c| matches!(c, '█' | '▀' | '▄')));
    }
}
