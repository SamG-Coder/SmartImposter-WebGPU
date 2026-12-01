//! Block formats on the CPU: decoders (to 16-bit, as a GPU's filter sees them) for BC1/BC3/BC4/BC5,
//! the engine's own encoders (shaders/bcenc.comp, ported line for line) and an EAC (ETC2 R11 /
//! RG11) encoder and decoder for the phone formats.

/// The 8 values of a BC4 block, 0..65535.
pub fn bc4_palette(e0: u8, e1: u8) -> [u16; 8] {
    let (a, b) = (e0 as f32 / 255.0, e1 as f32 / 255.0);
    let mut p = [0f32; 8];
    p[0] = a;
    p[1] = b;
    if e0 > e1 {
        for k in 1..7 {
            p[k + 1] = ((7 - k) as f32 * a + k as f32 * b) / 7.0;
        }
    } else {
        for k in 1..5 {
            p[k + 1] = ((5 - k) as f32 * a + k as f32 * b) / 5.0;
        }
        p[6] = 0.0;
        p[7] = 1.0;
    }
    p.map(|v| (v * 65535.0 + 0.5) as u16)
}

pub fn bc4_decode(b: &[u8]) -> [u16; 16] {
    let pal = bc4_palette(b[0], b[1]);
    let bits = u64::from_le_bytes(b[0..8].try_into().unwrap()) >> 16;
    std::array::from_fn(|i| pal[((bits >> (3 * i)) & 7) as usize])
}

/// The colour block of BC3 (always four colours), 0..65535 per channel.
pub fn bc1_decode(b: &[u8]) -> [[u16; 3]; 16] {
    let c0 = u16::from_le_bytes([b[0], b[1]]);
    let c1 = u16::from_le_bytes([b[2], b[3]]);
    let un = |p: u16| [((p >> 11) & 31) as f32 / 31.0, ((p >> 5) & 63) as f32 / 63.0, (p & 31) as f32 / 31.0];
    let (p0, p1) = (un(c0), un(c1));
    let pal: [[f32; 3]; 4] = [p0, p1, std::array::from_fn(|c| (2.0 * p0[c] + p1[c]) / 3.0), std::array::from_fn(|c| (p0[c] + 2.0 * p1[c]) / 3.0)];
    let idx = u32::from_le_bytes(b[4..8].try_into().unwrap());
    std::array::from_fn(|i| pal[((idx >> (2 * i)) & 3) as usize].map(|v| (v * 65535.0 + 0.5) as u16))
}

/// bcenc.comp `bc4`: v in 0..1; texels that are not `valid` are left out of the endpoint fit.
pub fn bc4_encode(v: &[f32; 16], valid: &[bool; 16]) -> [u8; 8] {
    let (mut mn, mut mx, mut any) = (1.0f32, 0.0f32, false);
    for i in 0..16 {
        if valid[i] {
            mn = mn.min(v[i]);
            mx = mx.max(v[i]);
            any = true;
        }
    }
    if !any {
        mn = 0.0;
        mx = 0.0;
    }
    let mut e0 = (mx.clamp(0.0, 1.0) * 255.0).round() as u32;
    let mut e1 = (mn.clamp(0.0, 1.0) * 255.0).round() as u32;
    if e0 == e1 {
        if e0 < 255 {
            e0 += 1;
        } else {
            e1 -= 1;
        }
    }
    let (f0, f1) = (e0 as f32 / 255.0, e1 as f32 / 255.0);
    let mut bits = e0 as u64 | (e1 as u64) << 8;
    for i in 0..16 {
        let t = ((v[i] - f1) / (f0 - f1)).clamp(0.0, 1.0) * 7.0;
        let p = t.round() as u64;
        let idx = if p == 7 { 0 } else if p == 0 { 1 } else { 8 - p };
        bits |= idx << (16 + 3 * i);
    }
    bits.to_le_bytes()
}

fn pack565(c: [f32; 3]) -> u32 {
    let q = [(c[0].clamp(0.0, 1.0) * 31.0).round() as u32, (c[1].clamp(0.0, 1.0) * 63.0).round() as u32, (c[2].clamp(0.0, 1.0) * 31.0).round() as u32];
    q[0] << 11 | q[1] << 5 | q[2]
}
fn unpack565(p: u32) -> [f32; 3] {
    [((p >> 11) & 31) as f32 / 31.0, ((p >> 5) & 63) as f32 / 63.0, (p & 31) as f32 / 31.0]
}

/// bcenc.comp `bc1`.
pub fn bc1_encode(c: &[[f32; 3]; 16], valid: &[bool; 16]) -> [u8; 8] {
    let (mut mn, mut mx, mut any) = ([1.0f32; 3], [0.0f32; 3], false);
    for i in 0..16 {
        if valid[i] {
            for k in 0..3 {
                mn[k] = mn[k].min(c[i][k]);
                mx[k] = mx[k].max(c[i][k]);
            }
            any = true;
        }
    }
    if !any {
        mn = [0.0; 3];
        mx = [0.0; 3];
    }
    let inset: [f32; 3] = std::array::from_fn(|k| (mx[k] - mn[k]) / 16.0);
    let a = pack565(std::array::from_fn(|k| mx[k] - inset[k]));
    let b = pack565(std::array::from_fn(|k| mn[k] + inset[k]));
    let (p0, p1) = (unpack565(a), unpack565(b));
    let pal: [[f32; 3]; 4] = [p0, p1, std::array::from_fn(|k| (2.0 * p0[k] + p1[k]) / 3.0), std::array::from_fn(|k| (p0[k] + 2.0 * p1[k]) / 3.0)];
    let mut idx = 0u32;
    for i in 0..16 {
        let (mut best, mut bd) = (0u32, 1e9f32);
        for (k, p) in pal.iter().enumerate() {
            let dd: f32 = (0..3).map(|j| (c[i][j] - p[j]).powi(2)).sum();
            if dd < bd {
                bd = dd;
                best = k as u32;
            }
        }
        idx |= best << (2 * i);
    }
    let mut out = [0u8; 8];
    out[0..4].copy_from_slice(&(a | b << 16).to_le_bytes());
    out[4..8].copy_from_slice(&idx.to_le_bytes());
    out
}

// ---- EAC (ETC2 R11 / RG11, unsigned) ----

const EAC_TABLE: [[i32; 8]; 16] = [
    [-3, -6, -9, -15, 2, 5, 8, 14],
    [-3, -7, -10, -13, 2, 6, 9, 12],
    [-2, -5, -8, -13, 1, 4, 7, 12],
    [-2, -4, -6, -13, 1, 3, 5, 12],
    [-3, -6, -8, -12, 2, 5, 7, 11],
    [-3, -7, -9, -11, 2, 6, 8, 10],
    [-4, -7, -8, -11, 3, 6, 7, 10],
    [-3, -5, -8, -11, 2, 4, 7, 10],
    [-2, -6, -8, -10, 1, 5, 7, 9],
    [-2, -5, -8, -10, 1, 4, 7, 9],
    [-2, -4, -8, -10, 1, 3, 7, 9],
    [-2, -5, -7, -10, 1, 4, 6, 9],
    [-3, -4, -7, -10, 2, 3, 6, 9],
    [-1, -2, -3, -10, 0, 1, 2, 9],
    [-4, -6, -8, -9, 3, 5, 7, 8],
    [-3, -5, -7, -9, 2, 4, 6, 8],
];

fn eac_value(base: i32, mul: i32, modifier: i32) -> i32 {
    let m = if mul == 0 { modifier } else { modifier * mul * 8 };
    (base * 8 + 4 + m).clamp(0, 2047)
}

/// EAC R11 block of 16 values in 0..1 (row-major texels). Searches every table, the multipliers
/// near the block's range and the bases near its middle.
pub fn eac_encode(v: &[f32; 16]) -> [u8; 8] {
    let t: [i32; 16] = std::array::from_fn(|i| (v[i].clamp(0.0, 1.0) * 2047.0).round() as i32);
    let (mn, mx) = (*t.iter().min().unwrap(), *t.iter().max().unwrap());
    let mid = (mn + mx) / 2;
    let mut best = (i64::MAX, 0i32, 0i32, 0usize, [0u8; 16]);
    for (ti, tab) in EAC_TABLE.iter().enumerate() {
        let span = (tab[7] - tab[3]) as f32; // widest modifier range of the table
        let want = ((mx - mn) as f32 / (span * 8.0)).round() as i32;
        for mul in (want - 1).max(0)..=(want + 1).min(15) {
            // the table is not symmetric: the base that centres the range
            let m = if mul == 0 { 1 } else { mul * 8 };
            let centre = mid - (tab[7] + tab[3]) * m / 2;
            let b0 = ((centre - 4) as f32 / 8.0).round() as i32;
            for base in (b0 - 1).max(0)..=(b0 + 1).min(255) {
                let mut err = 0i64;
                let mut idx = [0u8; 16];
                for i in 0..16 {
                    let (mut bi, mut be) = (0u8, i64::MAX);
                    for (k, modi) in tab.iter().enumerate() {
                        let e = (eac_value(base, mul, *modi) - t[i]) as i64;
                        if e * e < be {
                            be = e * e;
                            bi = k as u8;
                        }
                    }
                    idx[i] = bi;
                    err += be;
                }
                if err < best.0 {
                    best = (err, base, mul, ti, idx);
                }
            }
        }
    }
    let (_, base, mul, ti, idx) = best;
    // 48 bits of indices, texels in column-major order, first texel in the top bits
    let mut bits: u64 = 0;
    for x in 0..4 {
        for y in 0..4 {
            bits = bits << 3 | idx[y * 4 + x] as u64;
        }
    }
    let mut out = [0u8; 8];
    out[0] = base as u8;
    out[1] = (mul as u8) << 4 | ti as u8;
    out[2..8].copy_from_slice(&bits.to_be_bytes()[2..8]);
    out
}

pub fn eac_decode(b: &[u8]) -> [u16; 16] {
    let (base, mul, tab) = (b[0] as i32, (b[1] >> 4) as i32, &EAC_TABLE[(b[1] & 15) as usize]);
    let mut be = [0u8; 8];
    be[2..8].copy_from_slice(&b[2..8]);
    let bits = u64::from_be_bytes(be);
    let mut out = [0u16; 16];
    for x in 0..4 {
        for y in 0..4 {
            let k = x * 4 + y;
            let idx = (bits >> (45 - 3 * k)) & 7;
            let v = eac_value(base, mul, tab[idx as usize]);
            out[y * 4 + x] = (v as f32 / 2047.0 * 65535.0 + 0.5) as u16;
        }
    }
    out
}

// ---- ETC1 (the part of ETC2 RGB8 that intel_tex_2 encodes) ----

const ETC1_MOD: [[i32; 4]; 8] = [[2, 8, -2, -8], [5, 17, -5, -17], [9, 29, -9, -29], [13, 42, -13, -42], [18, 60, -18, -60], [24, 80, -24, -80], [33, 106, -33, -106], [47, 183, -47, -183]];

pub fn etc1_decode(b: &[u8]) -> [[u8; 3]; 16] {
    let diff = b[3] & 2 != 0;
    let flip = b[3] & 1 != 0;
    let mut base = [[0i32; 3]; 2];
    for c in 0..3 {
        if diff {
            let r = (b[c] >> 3) as i32;
            let d = ((b[c] & 7) as i32) << 29 >> 29;
            let r2 = r + d;
            base[0][c] = r << 3 | r >> 2;
            base[1][c] = r2 << 3 | r2 >> 2;
        } else {
            let (r, r2) = ((b[c] >> 4) as i32, (b[c] & 15) as i32);
            base[0][c] = r << 4 | r;
            base[1][c] = r2 << 4 | r2;
        }
    }
    let tab = [(b[3] >> 5) as usize, ((b[3] >> 2) & 7) as usize];
    let bits = u32::from_be_bytes(b[4..8].try_into().unwrap());
    let mut out = [[0u8; 3]; 16];
    for x in 0..4 {
        for y in 0..4 {
            let k = x * 4 + y;
            let idx = ((bits >> k) & 1) | ((bits >> (16 + k)) & 1) << 1;
            let sub = if flip { (y >= 2) as usize } else { (x >= 2) as usize };
            let m = ETC1_MOD[tab[sub]][idx as usize];
            out[y * 4 + x] = std::array::from_fn(|c| (base[sub][c] + m).clamp(0, 255) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bc4_round_trip_is_stable() {
        // what bc4_encode writes, decoded and encoded again, is the same block
        let v: [f32; 16] = std::array::from_fn(|i| 0.2 + 0.03 * i as f32);
        let b = bc4_encode(&v, &[true; 16]);
        let d = bc4_decode(&b).map(|x| x as f32 / 65535.0);
        assert_eq!(b, bc4_encode(&d, &[true; 16]));
        for i in 0..16 {
            assert!((d[i] - v[i]).abs() < 0.04);
        }
    }

    #[test]
    fn eac_round_trip() {
        let v: [f32; 16] = std::array::from_fn(|i| 0.4 + 0.02 * (i as f32 * 1.7).sin());
        let d = eac_decode(&eac_encode(&v)).map(|x| x as f32 / 65535.0);
        for i in 0..16 {
            assert!((d[i] - v[i]).abs() < 0.01, "{} vs {}", d[i], v[i]);
        }
        let flat = [0.731f32; 16];
        let d = eac_decode(&eac_encode(&flat));
        assert!((d[0] as f32 / 65535.0 - 0.731).abs() < 0.003);
    }
}
