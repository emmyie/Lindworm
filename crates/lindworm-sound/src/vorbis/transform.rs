//! Turns the loudness of each pitch into a wave: the inverse of the modified discrete
//! cosine transform.

use std::f64::consts::PI;

type Complex = [f32; 2];

pub struct Transform {
    /// Turns the numbers before and after the Fourier transform.
    turns: Vec<Complex>,
    /// All directions around the circle that the Fourier transform needs.
    circle: Vec<Complex>,
}

impl Transform {
    /// `size` is how many samples a block has. It must be a power of two, and at
    /// least 8.
    pub fn new(size: usize) -> Transform {
        let pitches = (size / 2) as f64;
        let direction = |angle: f64| [angle.cos() as f32, angle.sin() as f32];
        let turn = |place: usize| direction(-PI * (place as f64 + 0.125) / pitches);
        let quarter = size / 4;
        let step = |place: usize| direction(-2.0 * PI * place as f64 / quarter as f64);
        Transform {
            turns: (0..quarter).map(turn).collect(),
            circle: (0..quarter / 2).map(step).collect(),
        }
    }

    /// Makes a block of samples from half as many pitches.
    pub fn wave(&self, pitches: &[f32]) -> Vec<f32> {
        let half = pitches.len();
        let quarter = half / 2;
        // A cosine transform of this kind is a Fourier transform of half the size,
        // with the numbers taken from both ends.
        let mut points: Vec<Complex> = (0..quarter)
            .map(|place| [pitches[2 * place], pitches[half - 1 - 2 * place]])
            .zip(&self.turns)
            .map(|(point, turn)| multiply(point, *turn))
            .collect();
        self.fourier(&mut points);
        let mut cosine = vec![0.0; half];
        for (place, (point, turn)) in points.into_iter().zip(&self.turns).enumerate() {
            let [first, last] = multiply(point, *turn);
            cosine[2 * place] = first;
            cosine[half - 1 - 2 * place] = -last;
        }
        // The block holds these numbers twice, partly in reverse.
        let start = cosine[quarter..].iter().copied();
        let middle = cosine.iter().rev().map(|number| -number);
        let end = cosine[..quarter].iter().map(|number| -number);
        start.chain(middle).chain(end).collect()
    }

    fn fourier(&self, points: &mut [Complex]) {
        let count = points.len();
        let bits = count.trailing_zeros();
        for place in 0..count {
            let other = place.reverse_bits() >> (usize::BITS - bits);
            if place < other {
                points.swap(place, other);
            }
        }
        let mut half = 1;
        while half < count {
            let step = count / (2 * half);
            for group in points.chunks_exact_mut(2 * half) {
                let (low, high) = group.split_at_mut(half);
                for (place, (a, b)) in low.iter_mut().zip(high).enumerate() {
                    let turned = multiply(*b, self.circle[place * step]);
                    *b = [a[0] - turned[0], a[1] - turned[1]];
                    *a = [a[0] + turned[0], a[1] + turned[1]];
                }
            }
            half *= 2;
        }
    }
}

fn multiply([a, b]: Complex, [c, d]: Complex) -> Complex {
    [a * c - b * d, a * d + b * c]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_matches_the_formula() {
        for size in [64, 256, 2048] {
            let half = size / 2;
            let pitches: Vec<f32> =
                (0..half).map(|place| (place * 37 % 19) as f32 / 19.0 - 0.4).collect();
            let wave = Transform::new(size).wave(&pitches);
            assert_eq!(wave.len(), size);
            for (place, sample) in wave.iter().enumerate() {
                let sum: f64 = pitches.iter().enumerate().fold(0.0, |sum, (pitch, loudness)| {
                    let time = place as f64 + 0.5 + half as f64 / 2.0;
                    let angle = PI / half as f64 * time * (pitch as f64 + 0.5);
                    sum + f64::from(*loudness) * angle.cos()
                });
                assert!((sum - f64::from(*sample)).abs() < 0.00005, "{size}: {place}");
            }
        }
    }
}
