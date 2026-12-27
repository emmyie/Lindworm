//! An older long text, kept as what differs from the newer one, such as the cells of a large
//! map before and after a stroke of the brush.
//!
//! Both are compared line by line, and within a line that differs, only the middle is kept.

/// A stretch that is the same in both texts, and then one that differs.
#[derive(Default)]
struct Hunk {
    same: usize,
    /// How many bytes the newer text has in the part that differs, and the older one.
    skip: usize,
    put: usize,
}

#[derive(Default)]
pub struct Patch {
    hunks: Vec<Hunk>,
    /// What the older text has in the stretches that differ, all in one.
    put: String,
}

impl Patch {
    pub fn new(old: &str, new: &str) -> Patch {
        let mut patch = Patch::default();
        let mut old_lines = old.split_inclusive('\n').peekable();
        let mut new_lines = new.split_inclusive('\n').peekable();
        loop {
            match (old_lines.peek().copied(), new_lines.peek().copied()) {
                (None, None) => return patch,
                (Some(a), Some(b)) if a == b => {
                    patch.same(b.len());
                    old_lines.next();
                    new_lines.next();
                }
                // A line that only the older text has, or only the newer one.
                (Some(a), Some(b)) if old_lines.clone().nth(1) == Some(b) => {
                    patch.other(0, a);
                    old_lines.next();
                }
                (Some(a), Some(b)) if new_lines.clone().nth(1) == Some(a) => {
                    patch.other(b.len(), "");
                    new_lines.next();
                }
                (Some(a), Some(b)) => {
                    patch.line(a, b);
                    old_lines.next();
                    new_lines.next();
                }
                (Some(a), None) => {
                    patch.other(0, a);
                    old_lines.next();
                }
                (None, Some(b)) => {
                    patch.other(b.len(), "");
                    new_lines.next();
                }
            }
        }
    }

    /// The older text, from the newer one.
    pub fn apply(&self, new: &str) -> String {
        let mut old = String::new();
        let (mut at, mut from) = (0, 0);
        for hunk in &self.hunks {
            old.push_str(&new[at..at + hunk.same]);
            old.push_str(&self.put[from..from + hunk.put]);
            at += hunk.same + hunk.skip;
            from += hunk.put;
        }
        old
    }

    /// Roughly how many bytes it takes.
    pub fn size(&self) -> usize {
        self.hunks.len() * size_of::<Hunk>() + self.put.len()
    }

    /// One line that changed, of which the start and the end may be the same.
    fn line(&mut self, old: &str, new: &str) {
        let alike =
            |pairs: &mut dyn Iterator<Item = (u8, u8)>| pairs.take_while(|(a, b)| a == b).count();
        let mut head = alike(&mut old.bytes().zip(new.bytes()));
        while !old.is_char_boundary(head) {
            head -= 1;
        }
        let mut ends = old[head..].bytes().rev().zip(new[head..].bytes().rev());
        let mut tail = alike(&mut ends);
        while !old.is_char_boundary(old.len() - tail) {
            tail -= 1;
        }
        self.same(head);
        self.other(new.len() - head - tail, &old[head..old.len() - tail]);
        self.same(tail);
    }

    fn same(&mut self, bytes: usize) {
        match self.hunks.last_mut() {
            _ if bytes == 0 => {}
            Some(hunk) if hunk.skip == 0 && hunk.put == 0 => hunk.same += bytes,
            _ => self.hunks.push(Hunk { same: bytes, ..Hunk::default() }),
        }
    }

    fn other(&mut self, skip: usize, put: &str) {
        if self.hunks.is_empty() {
            self.hunks.push(Hunk::default());
        }
        if let Some(hunk) = self.hunks.last_mut() {
            hunk.skip += skip;
            hunk.put += put.len();
        }
        self.put.push_str(put);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_older_text_comes_back() {
        let rows = |from: i32| (from..from + 40).map(|y| format!("\n0 {y} 1*9 2 1*9"));
        let old: String = rows(0).collect();
        let changes = [
            old.replace("0 7 1*9 2 1*9", "0 7 1*19"),
            old.replace("\n0 7 1*9 2 1*9", ""),
            old.replace("\n0 7 1*9", "\n0 7 3\n0 7 1*9"),
            old.replace(" 2 ", " 3 "),
            old.replace("0 0 1", "é 0 1"),
            String::new(),
            format!("{old}{}", rows(40).collect::<String>()),
        ];
        for new in &changes {
            assert_eq!(Patch::new(&old, new).apply(new), old, "from {new:?}");
            assert_eq!(Patch::new(new, &old).apply(&old), *new, "to {new:?}");
        }
    }

    #[test]
    fn a_small_change_takes_little_room() {
        // Rows of mixed tiles are long.
        let row = |y| format!("\n0 {y} 2{}", " 1 3".repeat(100));
        let old: String = (0..4000).map(row).collect();
        for new in [old.replace(" 2 ", " 2*2 "), old.replace(&row(2000), "")] {
            let patch = Patch::new(&old, &new);
            assert!(patch.size() < old.len() / 10, "{} of {}", patch.size(), old.len());
        }
    }
}
