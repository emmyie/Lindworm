//! The rough outline of how loud each pitch is, made of straight lines.

use super::bits::{Bits, width};
use super::book::Book;

struct Class {
    size: usize,
    /// How many bits choose one of the books.
    choice_bits: u32,
    choice_book: usize,
    books: Vec<Option<usize>>,
}

pub struct Floor {
    /// The class of each group of points.
    groups: Vec<usize>,
    classes: Vec<Class>,
    /// How large a step in the height of a point is.
    step: i32,
    /// Where the points are, in the order of the file.
    places: Vec<i32>,
    /// The points from left to right.
    order: Vec<usize>,
    /// The closest points on both sides, among those that come before in the file.
    neighbors: Vec<[usize; 2]>,
}

/// The height of each point, and whether a line ends there.
pub type Outline = Vec<(i32, bool)>;

impl Floor {
    /// Nothing if the file is damaged.
    pub fn read(bits: &mut Bits, books: usize) -> Option<Floor> {
        let count = bits.count(5)?;
        let groups = (0..count).map(|_| bits.count(4)).collect::<Option<Vec<_>>>()?;
        let class_count = groups.iter().max().map_or(0, |last| last + 1);
        let mut classes = Vec::new();
        for _ in 0..class_count {
            classes.push(Class::read(bits, books)?);
        }
        let step = bits.number(2)? as i32 + 1;
        let place_bits = bits.number(4)?;
        let mut places = vec![0, 1 << place_bits];
        for group in &groups {
            for _ in 0..classes[*group].size {
                places.push(bits.number(place_bits)? as i32);
            }
        }
        let mut order: Vec<usize> = (0..places.len()).collect();
        order.sort_by_key(|point| places[*point]);
        if order.windows(2).any(|pair| places[pair[0]] == places[pair[1]]) {
            return None;
        }
        let neighbors = (0..places.len()).map(|point| neighbors(&places, point)).collect();
        Some(Floor { groups, classes, step, places, order, neighbors })
    }

    /// Nothing if this block is silent.
    pub fn outline(&self, bits: &mut Bits, books: &[Book]) -> Option<Outline> {
        let is_used = bits.bit()?;
        if !is_used {
            return None;
        }
        let range = [256, 128, 86, 64][self.step as usize - 1];
        let height_bits = width(range as usize - 1);
        let mut read = vec![bits.number(height_bits)? as i32, bits.number(height_bits)? as i32];
        for group in &self.groups {
            let class = &self.classes[*group];
            let mut choices = match class.choice_bits {
                0 => 0,
                _ => books[class.choice_book].entry(bits)?,
            };
            for _ in 0..class.size {
                let book = class.books[choices % class.books.len()];
                choices >>= class.choice_bits;
                read.push(match book {
                    Some(book) => books[book].entry(bits)? as i32,
                    None => 0,
                });
            }
        }
        Some(self.heights(&read, range))
    }

    /// Each point says how far it is from the line between its neighbors.
    fn heights(&self, read: &[i32], range: i32) -> Outline {
        let mut points = vec![(read[0], true), (read[1], true)];
        for (point, &value) in read.iter().enumerate().skip(2) {
            let [low, high] = self.neighbors[point];
            let end = |point: usize| (self.places[point], points[point].0);
            let expected = height_between(end(low), end(high), self.places[point]);
            if value == 0 {
                points.push((expected, false));
                continue;
            }
            let (above, below) = (range - expected, expected);
            let height = if value >= above.min(below) * 2 {
                // One side has no room left, so all other values go to the other one.
                if above > below { value } else { range - 1 - value }
            } else if value % 2 == 1 {
                expected - (value + 1) / 2
            } else {
                expected + value / 2
            };
            points[low].1 = true;
            points[high].1 = true;
            // Only a damaged file leaves the range.
            points.push((height.clamp(0, range - 1), true));
        }
        points
    }

    /// Multiplies each pitch with the outline.
    pub fn apply(&self, outline: &Outline, pitches: &mut [f32]) {
        let end = pitches.len() as i32;
        let mut last = (0, outline[0].0 * self.step);
        for &point in &self.order[1..] {
            let (height, is_used) = outline[point];
            if is_used {
                let next = (self.places[point], height * self.step);
                draw(last, next, pitches);
                last = next;
            }
        }
        if last.0 < end {
            draw(last, (end, last.1), pitches);
        }
    }
}

impl Class {
    fn read(bits: &mut Bits, books: usize) -> Option<Class> {
        let known = |book: usize| Some(book).filter(|book| *book < books);
        let size = bits.count(3)? + 1;
        let choice_bits = bits.number(2)?;
        let choice_book = if choice_bits > 0 { known(bits.count(8)?)? } else { 0 };
        let mut choices = Vec::new();
        for _ in 0..1 << choice_bits {
            // Counted from 1, because 0 stands for none.
            choices.push(match bits.count(8)? {
                0 => None,
                book => Some(known(book - 1)?),
            });
        }
        Some(Class { size, choice_bits, choice_book, books: choices })
    }
}

fn neighbors(places: &[i32], point: usize) -> [usize; 2] {
    let before = |other: &usize| places[*other] < places[point];
    let low = (0..point).filter(before).max_by_key(|other| places[*other]);
    let after = |other: &usize| places[*other] > places[point];
    let high = (0..point).filter(after).min_by_key(|other| places[*other]);
    [low.unwrap_or(0), high.unwrap_or(1)]
}

fn height_between((x0, y0): (i32, i32), (x1, y1): (i32, i32), x: i32) -> i32 {
    let rise = (y1 - y0).abs() * (x - x0) / (x1 - x0);
    if y1 < y0 { y0 - rise } else { y0 + rise }
}

/// Every program has to round this line in the same way.
fn draw((x0, y0): (i32, i32), (x1, y1): (i32, i32), pitches: &mut [f32]) {
    let width = x1 - x0;
    let base = (y1 - y0) / width;
    let extra = if y1 < y0 { base - 1 } else { base + 1 };
    let rest = (y1 - y0).abs() - base.abs() * width;
    let (mut y, mut error) = (y0, 0);
    let first = x0 as usize;
    let last = pitches.len().min(x1 as usize);
    for pitch in pitches.get_mut(first..last).unwrap_or_default() {
        *pitch *= loudness(y);
        error += rest;
        if error >= width {
            error -= width;
            y += extra;
        } else {
            y += base;
        }
    }
}

/// 256 steps cover 140 decibels.
fn loudness(height: i32) -> f32 {
    10f32.powf((height.min(255) - 255) as f32 * (140.0 / 256.0 / 20.0))
}
