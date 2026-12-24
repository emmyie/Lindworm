//! Code books. A file brings its own, and each turns bits into numbers.

use super::bits::{Bits, width};

/// What follows a bit in the tree of codes.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    Nothing,
    Branch(u32),
    Entry(u32),
}

#[derive(Clone, Copy)]
struct Branch {
    next: [Next; 2],
    /// There is no place left for another code below it.
    is_full: bool,
}

impl Branch {
    const EMPTY: Branch = Branch { next: [Next::Nothing; 2], is_full: false };
}

pub struct Book {
    /// How many numbers one entry stands for.
    pub size: usize,
    /// The first one is where every code starts.
    branches: Vec<Branch>,
    /// The numbers of all entries after each other. Empty if the entries are all that
    /// is needed.
    numbers: Vec<f32>,
}

impl Book {
    /// Nothing if the file is damaged.
    pub fn read(bits: &mut Bits) -> Option<Book> {
        const MARK: u32 = 0x56_43_42;
        if bits.number(24)? != MARK {
            return None;
        }
        let size = bits.count(16)?;
        let entries = bits.count(24)?;
        let lengths = read_lengths(bits, entries)?;
        let mut book = Book { size, branches: vec![Branch::EMPTY], numbers: Vec::new() };
        for (entry, length) in lengths.iter().enumerate().filter(|(_, length)| **length > 0) {
            if !book.place(0, *length, entry as u32) {
                return None;
            }
        }
        // A book with a single entry has one code, but both bits lead to it.
        if let [first @ Next::Entry(_), Next::Nothing] = book.branches[0].next {
            book.branches[0].next = [first; 2];
        }
        book.numbers = read_numbers(bits, size, entries)?;
        Some(book)
    }

    /// Gives an entry the first free code of this length.
    fn place(&mut self, branch: usize, length: u32, entry: u32) -> bool {
        let is_placed = (0..2).any(|bit| match self.branches[branch].next[bit] {
            Next::Nothing if length == 1 => {
                self.branches[branch].next[bit] = Next::Entry(entry);
                true
            }
            Next::Nothing => {
                let new = self.branches.len();
                self.branches.push(Branch::EMPTY);
                self.branches[branch].next[bit] = Next::Branch(new as u32);
                self.place(new, length - 1, entry)
            }
            Next::Branch(next) if length > 1 && !self.branches[next as usize].is_full => {
                self.place(next as usize, length - 1, entry)
            }
            _ => false,
        });
        self.branches[branch].is_full = self.branches[branch].next.iter().all(|next| match next {
            Next::Nothing => false,
            Next::Branch(next) => self.branches[*next as usize].is_full,
            Next::Entry(_) => true,
        });
        is_placed
    }

    /// The entry that the next code stands for.
    pub fn entry(&self, bits: &mut Bits) -> Option<usize> {
        let mut branch = self.branches[0];
        loop {
            match branch.next[usize::from(bits.bit()?)] {
                Next::Nothing => return None,
                Next::Branch(next) => branch = self.branches[next as usize],
                Next::Entry(entry) => return Some(entry as usize),
            }
        }
    }

    /// The numbers that the next code stands for.
    pub fn numbers(&self, bits: &mut Bits) -> Option<&[f32]> {
        let first = self.entry(bits)? * self.size;
        self.numbers.get(first..first + self.size)
    }
}

/// How long the code of each entry is. Zero stands for an entry that is never used.
fn read_lengths(bits: &mut Bits, entries: usize) -> Option<Vec<u32>> {
    let mut lengths = Vec::new();
    let is_ordered = bits.bit()?;
    if is_ordered {
        let mut length = bits.number(5)? + 1;
        while lengths.len() < entries {
            let left = entries - lengths.len();
            let count = bits.count(width(left))?;
            if count > left || length > 32 {
                return None;
            }
            lengths.resize(lengths.len() + count, length);
            length += 1;
        }
        return Some(lengths);
    }
    let has_gaps = bits.bit()?;
    for _ in 0..entries {
        let is_used = !has_gaps || bits.bit()?;
        lengths.push(if is_used { bits.number(5)? + 1 } else { 0 });
    }
    Some(lengths)
}

fn read_numbers(bits: &mut Bits, size: usize, entries: usize) -> Option<Vec<f32>> {
    let kind = bits.number(4)?;
    if kind == 0 {
        return Some(Vec::new());
    }
    let least = float(bits.number(32)?);
    let step = float(bits.number(32)?);
    let value_bits = bits.number(4)? + 1;
    // Each number is then added to the one before it.
    let is_sum = bits.bit()?;
    let total = entries.checked_mul(size)?;
    let count = match kind {
        1 => root(entries, size)?,
        2 => total,
        _ => return None,
    };
    let mut values = Vec::new();
    for _ in 0..count {
        values.push(bits.number(value_bits)? as f32 * step + least);
    }
    // Each entry of 16 million could stand for thousands of numbers. No encoder does
    // that, but a damaged file can say so.
    const MOST: usize = 1 << 24;
    if total > MOST {
        return None;
    }
    let mut numbers = Vec::with_capacity(total);
    for entry in 0..entries {
        let mut last = 0.0;
        let mut left = entry;
        for place in 0..size {
            // In the first kind, the entry is a number whose digits are places in the
            // list.
            let value = if kind == 1 { left % count } else { entry * size + place };
            left /= count;
            let number = values[value] + last;
            numbers.push(number);
            if is_sum {
                last = number;
            }
        }
    }
    Some(numbers)
}

/// The largest number that, multiplied with itself `size` times, is not more than
/// `entries`.
fn root(entries: usize, size: usize) -> Option<usize> {
    let fits = |root: usize| {
        let power = root.checked_pow(u32::try_from(size).ok()?)?;
        (power <= entries).then_some(root)
    };
    (1..=entries).map_while(fits).last().filter(|_| size > 0)
}

/// Vorbis has a way of its own to write a fraction.
fn float(bits: u32) -> f32 {
    let value = (bits & 0x1F_FFFF) as f32;
    let power = (bits >> 21 & 0x3FF) as i32 - 788;
    let sign = if bits >> 31 == 1 { -1.0 } else { 1.0 };
    sign * value * 2f32.powi(power)
}
