//! A tiny font that is a part of the program. Its small letters look like capitals.

/// The height of every letter in pixels.
pub const HEIGHT: usize = 5;

pub fn width(letter: char) -> usize {
    match letter.to_ascii_uppercase() {
        'M' | 'W' | '@' | '~' | '&' => 5,
        'N' => 4,
        ',' | '(' | ')' | '[' | ']' | ';' | '`' => 2,
        '.' | ':' | '!' | '\'' | '|' => 1,
        _ => 3,
    }
}

/// Whether there is a drawing of it. A space has one, which is blank.
pub fn has(letter: char) -> bool {
    letter == ' ' || rows(letter) != [0; HEIGHT]
}

/// The filled pixels of a letter as (column, row), from the top left. Letters
/// without a drawing are blank.
pub fn pixels(letter: char) -> impl Iterator<Item = (usize, usize)> {
    let (rows, width) = (rows(letter), width(letter));
    (0..HEIGHT)
        .flat_map(move |row| (0..width).map(move |column| (column, row)))
        .filter(move |(column, row)| rows[*row] >> (width - 1 - column) & 1 == 1)
}

/// Every filled pixel as a bar of its own. See [`bars`].
pub fn squares(letter: char) -> Vec<[usize; 4]> {
    pixels(letter).map(|(column, row)| [column, row, 1, 1]).collect()
}

/// The filled pixels joined into bars: the column, the row, and how many columns and
/// rows it covers. Edges are drawn softly, so that a thin line would show between
/// two pixels. Here a bar across and one down share the pixel where they meet.
pub fn bars(letter: char) -> Vec<[usize; 4]> {
    let filled: Vec<(usize, usize)> = pixels(letter).collect();
    let is_filled = |column, row| filled.contains(&(column, row));
    let mut bars = Vec::new();
    for (column, row) in filled.iter().copied() {
        let across = (column..).take_while(|column| is_filled(*column, row)).count();
        let down = (row..).take_while(|row| is_filled(column, *row)).count();
        let starts_across = column == 0 || !is_filled(column - 1, row);
        let starts_down = row == 0 || !is_filled(column, row - 1);
        if starts_across && across > 1 {
            bars.push([column, row, across, 1]);
        }
        // A pixel that stands alone is a bar down.
        if starts_down && (down > 1 || (starts_across && across == 1)) {
            bars.push([column, row, 1, down]);
        }
    }
    bars
}

/// Five rows of pixels, written as binary digits.
fn rows(letter: char) -> [u8; HEIGHT] {
    match letter.to_ascii_uppercase() {
        'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        'J' => [0b001, 0b001, 0b001, 0b101, 0b010],
        'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10001, 0b10001],
        'N' => [0b1001, 0b1101, 0b1011, 0b1001, 0b1001],
        'O' => [0b111, 0b101, 0b101, 0b101, 0b111],
        'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        'Q' => [0b010, 0b101, 0b101, 0b110, 0b011],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        'V' => [0b101, 0b101, 0b101, 0b101, 0b010],
        'W' => [0b10001, 0b10001, 0b10101, 0b11011, 0b10001],
        'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        'ß' | 'ẞ' => [0b010, 0b101, 0b110, 0b101, 0b110],
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b110, 0b001, 0b010, 0b100, 0b111],
        '3' => [0b110, 0b001, 0b010, 0b001, 0b110],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b110, 0b001, 0b110],
        '6' => [0b011, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b010, 0b010, 0b010],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b110],
        '/' => [0b001, 0b001, 0b010, 0b100, 0b100],
        '.' => [0, 0, 0, 0, 1],
        ',' => [0, 0, 0, 0b01, 0b10],
        ':' => [0, 1, 0, 1, 0],
        '!' => [1, 1, 1, 0, 1],
        '\'' => [1, 1, 0, 0, 0],
        '(' => [0b01, 0b10, 0b10, 0b10, 0b01],
        ')' => [0b10, 0b01, 0b01, 0b01, 0b10],
        '[' => [0b11, 0b10, 0b10, 0b10, 0b11],
        ']' => [0b11, 0b01, 0b01, 0b01, 0b11],
        '-' => [0, 0, 0b111, 0, 0],
        '+' => [0, 0b010, 0b111, 0b010, 0],
        '=' => [0, 0b111, 0, 0b111, 0],
        '_' => [0, 0, 0, 0, 0b111],
        '<' => [0b001, 0b010, 0b100, 0b010, 0b001],
        '>' => [0b100, 0b010, 0b001, 0b010, 0b100],
        '#' => [0b101, 0b111, 0b101, 0b111, 0b101],
        '"' => [0b101, 0b101, 0, 0, 0],
        '?' => [0b110, 0b001, 0b010, 0, 0b010],
        '%' => [0b101, 0b001, 0b010, 0b100, 0b101],
        '*' => [0b101, 0b010, 0b101, 0, 0],
        '$' => [0b011, 0b110, 0b010, 0b011, 0b110],
        '&' => [0b01100, 0b10010, 0b01101, 0b10010, 0b01101],
        '@' => [0b01110, 0b10001, 0b10111, 0b10000, 0b01110],
        '{' => [0b011, 0b010, 0b110, 0b010, 0b011],
        '}' => [0b110, 0b010, 0b011, 0b010, 0b110],
        '|' => [1, 1, 1, 1, 1],
        '\\' => [0b100, 0b100, 0b010, 0b001, 0b001],
        '^' => [0b010, 0b101, 0, 0, 0],
        '~' => [0, 0b01000, 0b10101, 0b00010, 0],
        ';' => [0, 0b01, 0, 0b01, 0b10],
        '`' => [0b10, 0b01, 0, 0, 0],
        _ => [0; HEIGHT],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sign_of_a_keyboard_is_drawn() {
        for letter in ' '..='~' {
            assert!(has(letter), "{letter}");
            let is_blank = pixels(letter).next().is_none();
            assert_eq!(is_blank, letter == ' ', "{letter}");
        }
        assert!(!has('é'));
    }

    #[test]
    fn bars_cover_what_the_pixels_do() {
        for letter in ' '..='~' {
            let mut covered: Vec<(usize, usize)> = bars(letter)
                .into_iter()
                .flat_map(|[column, row, columns, rows]| {
                    (row..row + rows)
                        .flat_map(move |row| (column..column + columns).map(move |c| (c, row)))
                })
                .collect();
            covered.sort_by_key(|(column, row)| (*row, *column));
            covered.dedup();
            assert_eq!(covered, pixels(letter).collect::<Vec<_>>(), "{letter}");
        }
        assert_eq!(bars('L'), [[0, 0, 1, 5], [0, 4, 3, 1]]);
    }
}
