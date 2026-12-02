//! The unweighted BC7 mode-6 fit used by the language payload generator.
//!
//! Endpoint and index ties keep the first candidate. Preserve Python 3.12's
//! floating-point sum and rounding here because the payload checks exact bytes.

type Texel = [u8; 4];
type Point = [f64; 4];
const WEIGHTS: [i32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

struct Endpoint {
    codes: [u8; 4],
    pbit: u8,
}

fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut total: f64 = 0.0;
    let mut compensation = 0.0;
    for value in values {
        let next = total + value;
        compensation += if total.abs() >= value.abs() {
            (total - next) + value
        } else {
            (value - next) + total
        };
        total = next;
    }
    total + compensation
}

fn quantize(color: Point) -> Endpoint {
    let candidate = |pbit| {
        let codes = color.map(|value| {
            ((value - f64::from(pbit)) / 2.0)
                .round_ties_even()
                .clamp(0.0, 127.0) as u8
        });
        let error = sum((0..4).map(|c| {
            let delta = f64::from(codes[c] << 1 | pbit) - color[c];
            delta.abs().powf(std::hint::black_box(2.0))
        }));
        (Endpoint { codes, pbit }, error)
    };
    let (even, even_error) = candidate(0);
    let (odd, odd_error) = candidate(1);
    if odd_error < even_error { odd } else { even }
}

fn indices(pixels: &[Texel; 16], a: &Endpoint, b: &Endpoint) -> ([u8; 16], i32) {
    let palette = WEIGHTS.map(|w| {
        std::array::from_fn::<_, 4, _>(|c| {
            let x = i32::from(a.codes[c] << 1 | a.pbit);
            let y = i32::from(b.codes[c] << 1 | b.pbit);
            ((64 - w) * x + w * y + 32) >> 6
        })
    });
    let mut total = 0;
    let chosen = pixels.map(|pixel| {
        let mut best = (i32::MAX, 0);
        for (index, color) in palette.iter().enumerate() {
            let error: i32 = (0..4)
                .map(|c| (color[c] - i32::from(pixel[c])).pow(2))
                .sum();
            if error < best.0 {
                best = (error, index as u8);
            }
        }
        total += best.0;
        best.1
    });
    (chosen, total)
}

fn fit(pixels: &[Texel; 16], indices: [u8; 16]) -> Option<[Point; 2]> {
    let weights = indices.map(|index| f64::from(WEIGHTS[usize::from(index)]) / 64.0);
    // These squares are exact because each weight is a multiple of 1/64.
    let a = sum(weights.map(|t| (1.0 - t) * (1.0 - t)));
    let b = sum(weights.map(|t| (1.0 - t) * t));
    let c = sum(weights.map(|t| t * t));
    let det = a * c - b * b;
    if det.abs() < 1e-9 {
        return None;
    }
    let mut ends = [[0.0; 4]; 2];
    for ch in 0..4 {
        let r0 = sum(weights
            .iter()
            .zip(pixels)
            .map(|(&t, p)| (1.0 - t) * f64::from(p[ch])));
        let r1 = sum(weights
            .iter()
            .zip(pixels)
            .map(|(&t, p)| t * f64::from(p[ch])));
        ends[0][ch] = ((c * r0 - b * r1) / det).clamp(0.0, 255.0);
        ends[1][ch] = ((a * r1 - b * r0) / det).clamp(0.0, 255.0);
    }
    Some(ends)
}

fn principal(pixels: &[Texel; 16]) -> [Point; 2] {
    let mean: Point = std::array::from_fn(|ch| sum(pixels.iter().map(|p| f64::from(p[ch]))) / 16.0);
    let centered = pixels.map(|p| std::array::from_fn::<_, 4, _>(|ch| f64::from(p[ch]) - mean[ch]));
    let covariance: [Point; 4] =
        std::array::from_fn(|i| std::array::from_fn(|j| sum(centered.iter().map(|v| v[i] * v[j]))));
    let mut axis = [1.0; 4];
    for _ in 0..12 {
        let next = covariance.map(|row| sum((0..4).map(|j| row[j] * axis[j])));
        let norm = next.into_iter().map(f64::abs).fold(0.0, f64::max);
        if norm < 1e-9 {
            return [mean, mean];
        }
        axis = next.map(|v| v / norm);
    }
    let projection = centered.map(|p| sum((0..4).map(|ch| p[ch] * axis[ch])));
    let scale = sum(axis.map(|v| v * v));
    let lo = projection.into_iter().fold(f64::INFINITY, f64::min) / scale;
    let hi = projection.into_iter().fold(f64::NEG_INFINITY, f64::max) / scale;
    [lo, hi].map(|end| std::array::from_fn(|ch| (mean[ch] + end * axis[ch]).clamp(0.0, 255.0)))
}

pub fn encode(pixels: &[Texel; 16]) -> [u8; 16] {
    let extent = [
        std::array::from_fn(|ch| pixels.iter().map(|p| p[ch]).fold(u8::MAX, u8::min).into()),
        std::array::from_fn(|ch| pixels.iter().map(|p| p[ch]).fold(u8::MIN, u8::max).into()),
    ];
    let mut best_error = i32::MAX;
    let mut best_ends = [quantize([0.0; 4]), quantize([0.0; 4])];
    let mut best_indices = [0; 16];
    for mut ends in [principal(pixels), extent] {
        for _ in 0..4 {
            let [a, b] = ends.map(quantize);
            let (chosen, error) = indices(pixels, &a, &b);
            if error < best_error {
                best_error = error;
                best_ends = [a, b];
                best_indices = chosen;
            }
            let Some(fitted) = fit(pixels, chosen) else {
                break;
            };
            ends = fitted;
        }
    }
    // The anchor index is stored in three bits.
    if best_indices[0] >= 8 {
        best_ends.swap(0, 1);
        best_indices = best_indices.map(|index| 15 - index);
    }
    let mut bits = 0u128;
    let mut position = 0;
    let mut put = |value: u8, width: usize| {
        bits |= u128::from(value) << position;
        position += width;
    };
    put(1 << 6, 7);
    for ch in 0..4 {
        for end in &best_ends {
            put(end.codes[ch], 7);
        }
    }
    for end in &best_ends {
        put(end.pbit, 1);
    }
    put(best_indices[0], 3);
    for index in &best_indices[1..] {
        put(*index, 4);
    }
    bits.to_le_bytes()
}
