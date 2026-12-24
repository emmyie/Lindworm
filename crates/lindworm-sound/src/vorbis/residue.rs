//! The fine details on top of the outline.

use super::bits::Bits;
use super::book::Book;

/// The details are read this often, each time with smaller corrections.
const PASSES: usize = 8;

pub struct Residue {
    kind: u32,
    begin: usize,
    end: usize,
    part_size: usize,
    class_book: usize,
    /// The books of each class, one for every pass.
    classes: Vec<[Option<usize>; PASSES]>,
}

impl Residue {
    /// Nothing if the file is damaged.
    pub fn read(bits: &mut Bits, books: &[Book]) -> Option<Residue> {
        let kind = bits.number(16)?;
        if kind > 2 {
            return None;
        }
        let begin = bits.count(24)?;
        let end = bits.count(24)?;
        let part_size = bits.count(24)? + 1;
        let class_count = bits.count(6)? + 1;
        let class_book = bits.count(8)?;
        if end < begin || books.get(class_book)?.size == 0 {
            return None;
        }
        let mut passes = Vec::new();
        for _ in 0..class_count {
            let low = bits.number(3)?;
            let high = if bits.bit()? { bits.number(5)? } else { 0 };
            passes.push(high << 3 | low);
        }
        let mut classes = Vec::new();
        for passes in passes {
            let mut class = [None; PASSES];
            for (pass, book) in class.iter_mut().enumerate() {
                if passes >> pass & 1 == 1 {
                    let number = bits.count(8)?;
                    let size = books.get(number)?.size;
                    if size == 0 || !part_size.is_multiple_of(size) {
                        return None;
                    }
                    *book = Some(number);
                }
            }
            classes.push(class);
        }
        Some(Residue { kind, begin, end, part_size, class_book, classes })
    }

    /// Adds the details to all channels that have any.
    pub fn decode(&self, bits: &mut Bits, books: &[Book], channels: &mut [(&mut [f32], bool)]) {
        const MIXED: u32 = 2;
        if self.kind != MIXED {
            let mut wanted: Vec<&mut [f32]> = channels
                .iter_mut()
                .filter(|(_, is_wanted)| *is_wanted)
                .map(|(pitches, _)| &mut **pitches)
                .collect();
            // The end of the packet can come at any place. What was read until then counts.
            let _ = self.read_parts(bits, books, &mut wanted);
            return;
        }
        if !channels.iter().any(|(_, is_wanted)| *is_wanted) {
            return;
        }
        // The numbers of all channels take turns here.
        let count = channels.len();
        let size = channels[0].0.len();
        let mut mixed = vec![0.0; count * size];
        let _ = self.read_parts(bits, books, &mut [&mut mixed]);
        for (channel, (pitches, _)) in channels.iter_mut().enumerate() {
            let numbers = mixed.iter().skip(channel).step_by(count);
            for (pitch, number) in pitches.iter_mut().zip(numbers) {
                *pitch = *number;
            }
        }
    }

    /// Returns nothing at the end of the packet.
    fn read_parts(
        &self,
        bits: &mut Bits,
        books: &[Book],
        channels: &mut [&mut [f32]],
    ) -> Option<()> {
        let size = channels.first()?.len();
        let begin = self.begin.min(size);
        let parts = (self.end.min(size) - begin) / self.part_size;
        let class_book = &books[self.class_book];
        // One entry of the book says the classes of this many parts.
        let at_once = class_book.size;
        let mut classes = vec![Vec::new(); channels.len()];
        for pass in 0..PASSES {
            for part in 0..parts {
                if pass == 0 && part % at_once == 0 {
                    for classes in &mut classes {
                        let entry = class_book.entry(bits)?;
                        classes.extend(self.classes_of(entry, at_once));
                    }
                }
                for (channel, classes) in channels.iter_mut().zip(&classes) {
                    let Some(book) = self.classes[classes[part]][pass] else { continue };
                    let first = begin + part * self.part_size;
                    let numbers = &mut channel[first..first + self.part_size];
                    self.read_part(bits, &books[book], numbers)?;
                }
            }
        }
        Some(())
    }

    /// The entry is a number whose digits are the classes. The last digit comes last.
    fn classes_of(&self, entry: usize, at_once: usize) -> impl Iterator<Item = usize> {
        let count = self.classes.len();
        let mut classes = vec![0; at_once];
        let mut left = entry;
        for class in classes.iter_mut().rev() {
            *class = left % count;
            left /= count;
        }
        classes.into_iter()
    }

    fn read_part(&self, bits: &mut Bits, book: &Book, numbers: &mut [f32]) -> Option<()> {
        let rounds = numbers.len() / book.size;
        for round in 0..rounds {
            let read = book.numbers(bits)?;
            for (place, number) in read.iter().enumerate() {
                let place =
                    if self.kind == 0 { round + place * rounds } else { round * book.size + place };
                numbers[place] += number;
            }
        }
        Some(())
    }
}
