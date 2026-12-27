//! Finds the place of every letter of a text, and where its lines end.

use std::ops::Range;
use std::rc::Rc;

use lindworm_draw::Color;
use lindworm_link::{FrameInfo, KeyInfo, Words};
use lindworm_world::{Piece, pieces};
use swash::shape::ShapeContext;
use swash::text::cluster::Boundary;
use swash::text::{Codepoint, Script, analyze};

use super::face::Face;
use crate::Pictures;

/// The height of a picture between the letters.
const PICTURE_HEIGHT: f32 = 1.4;
/// What stands for a letter that no font has.
const UNKNOWN_WIDTH: f32 = 0.8;
const TAB_WIDTH: f32 = 2.0;

/// A text that is ready to be drawn. All lengths are in heights of a capital letter, and
/// the place of the object is at 0, 0.
pub struct Layout {
    pub signs: Vec<Placed>,
    /// Left, bottom, right and top of all lines.
    pub bounds: [f32; 4],
    /// How large the letters and their places are drawn, less than 1 if the text had to
    /// get smaller to fit. The `bounds` are of what is drawn.
    pub shrunk: f32,
}

/// A letter or a picture, and where it starts on its line.
pub struct Placed {
    pub sign: Sign,
    pub at: [f32; 2],
    /// Nothing if it has that of the text.
    pub color: Option<Color>,
    /// How many letters come before it.
    pub number: u32,
}

#[derive(Clone)]
pub enum Sign {
    /// The number of a letter in its font. See [`Face::draw`].
    Letter(Rc<Face>, u32),
    /// With half its width and height.
    Picture(FrameInfo, [f32; 2]),
    /// No font has the letter.
    Unknown,
}

/// A letter or picture of the text that has no place yet.
struct Part {
    letter: char,
    what: What,
    color: Option<Color>,
    number: u32,
}

enum What {
    Letter(Rc<Face>),
    Picture(FrameInfo, [f32; 2]),
    Unknown,
    /// Such as the end of a line.
    Blank(f32),
}

/// One or more parts that cannot be separated, such as a letter with its accent.
struct Cluster {
    /// The number of its first part.
    first: usize,
    width: f32,
    /// How much of the width does not count at the end of a line.
    gap: f32,
    /// How far each is from the start, to the right and up.
    signs: Vec<(Sign, [f32; 2])>,
}

/// Where the letters of a text come from.
pub struct Sources<'a> {
    /// The first one that has a letter shows it.
    pub faces: Vec<Rc<Face>>,
    pub pictures: &'a Pictures,
}

impl Layout {
    /// With a `width`, lines that would be longer go on in the next one, or all of the
    /// text gets smaller if its words say so.
    pub fn new(
        words: &Words,
        width: Option<f32>,
        sources: &Sources,
        shaping: &mut ShapeContext,
    ) -> Layout {
        let parts = parts(words, sources);
        let clusters = clusters(&parts, shaping);
        let lines = lines(&parts, &clusters, width.filter(|_| !words.shrinks));
        let lengths = lines.iter().map(|line| length(&parts, &clusters[line.clone()]));
        let lengths: Vec<f32> = lengths.collect();
        let longest = lengths.iter().copied().fold(0.0, f32::max);
        let shrunk = match width {
            Some(width) if words.shrinks && longest > width => width / longest,
            _ => 1.0,
        };
        // In capital heights of the letters as they are drawn, which are the smaller ones.
        let width = width.map_or(longest, |width| width / shrunk);
        let face = &sources.faces[0];
        let distance = face.line / face.capital;
        let height = 1.0 + distance * (lines.len() - 1) as f32;
        let [across, up] = words.anchor;
        let (left, top) = (-width * (across + 1.0) / 2.0, height * (1.0 - up) / 2.0);
        let mut signs = Vec::new();
        for (row, (line, length)) in lines.into_iter().zip(lengths).enumerate() {
            let mut x = left + (width - length) * (across + 1.0) / 2.0;
            let y = top - 1.0 - row as f32 * distance;
            for cluster in &clusters[line] {
                let Part { color, number, .. } = parts[cluster.first];
                let placed = cluster.signs.iter().map(|(sign, [right, higher])| Placed {
                    sign: sign.clone(),
                    at: [x + right, y + higher],
                    color,
                    number,
                });
                signs.extend(placed);
                x += cluster.width;
            }
        }
        let bounds = [left, top - height, left + width, top].map(|side| side * shrunk);
        Layout { signs, bounds, shrunk }
    }
}

fn parts(words: &Words, sources: &Sources) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut color = None;
    let mut number = 0;
    let mut frames = words.pictures.iter();
    for piece in pieces(&words.text) {
        let mut add = |letter, what, number| parts.push(Part { letter, what, color, number });
        match piece {
            Piece::Letters(letters) => {
                for letter in letters.chars() {
                    add(letter, sources.what(letter), number);
                    number += 1;
                }
            }
            Piece::Color(new) => color = new.map(|color| Color(color.0)),
            Piece::Picture(..) => {
                if let Some(frame) = frames.next() {
                    add(PICTURE, sources.picture(frame), number);
                }
                number += 1;
            }
            Piece::Action(name) => {
                match words.keys.iter().find(|key| key.action == name) {
                    Some(key) => match sources.key(key) {
                        Some(picture) => add(PICTURE, picture, number),
                        None => key.label.chars().for_each(|letter| {
                            add(letter, sources.what(letter), number);
                        }),
                    },
                    None => format!("{{{name}}}").chars().for_each(|letter| {
                        add(letter, sources.what(letter), number);
                    }),
                }
                number += 1;
            }
        }
    }
    parts
}

/// What stands for a picture when it is about where a line can end.
const PICTURE: char = '\u{FFFC}';

impl Sources<'_> {
    fn what(&self, letter: char) -> What {
        if letter == '\t' {
            return What::Blank(TAB_WIDTH);
        }
        if letter.is_control() {
            return What::Blank(0.0);
        }
        let face = self.faces.iter().find(|face| face.has(letter));
        face.map_or(What::Unknown, |face| What::Letter(face.clone()))
    }

    fn picture(&self, frame: &FrameInfo) -> What {
        let ratio = self.pictures.spot(frame).map(|spot| spot.width as f32 / spot.height as f32);
        let height = PICTURE_HEIGHT / 2.0;
        What::Picture(frame.clone(), [height * ratio.unwrap_or(1.0), height])
    }

    /// The picture of a key, if the game has one.
    fn key(&self, key: &KeyInfo) -> Option<What> {
        let frame = picture_of(key);
        self.pictures.size(&frame.picture).map(|_| self.picture(&frame))
    }
}

/// The picture that stands for a key, if there is one of this name.
pub fn picture_of(key: &KeyInfo) -> FrameInfo {
    let picture = format!("keys/{}.png", key.name);
    FrameInfo { picture: picture.into(), columns: 1, rows: 1, ..FrameInfo::default() }
}

fn clusters(parts: &[Part], shaping: &mut ShapeContext) -> Vec<Cluster> {
    let mut clusters = Vec::new();
    let mut first = 0;
    while first < parts.len() {
        let one = |width, signs| Cluster { first, width, gap: 0.0, signs };
        let mut count = 1;
        match &parts[first].what {
            What::Letter(face) => {
                let (length, script) = same(&parts[first..], face);
                count = length;
                clusters.extend(shaped(parts, first..first + count, (face, script), shaping));
            }
            What::Picture(frame, half) => {
                let sign = Sign::Picture(frame.clone(), *half);
                // Its middle is as high as that of a capital letter.
                clusters.push(one(half[0] * 2.0, vec![(sign, [0.0, 0.5 - half[1]])]));
            }
            What::Unknown => {
                clusters.push(one(UNKNOWN_WIDTH, vec![(Sign::Unknown, [0.0; 2])]));
            }
            What::Blank(width) => clusters.push(one(*width, Vec::new())),
        }
        first += count;
    }
    clusters
}

/// How many of the first parts have the same font and script, and what this script is.
fn same(parts: &[Part], face: &Rc<Face>) -> (usize, Script) {
    let mut script = None;
    let is_same = |part: &&Part| {
        let What::Letter(other) = &part.what else { return false };
        let new = part.letter.script();
        let is_shared = matches!(new, Script::Common | Script::Inherited | Script::Unknown);
        let fits = is_shared || script.is_none_or(|script| script == new);
        if !is_shared {
            script = Some(new);
        }
        Rc::ptr_eq(face, other) && fits
    };
    let count = parts.iter().take_while(is_same).count();
    (count, script.unwrap_or(Script::Latin))
}

/// Finds the letters of a font for a part of the text, with the distances between them.
fn shaped(
    parts: &[Part],
    range: Range<usize>,
    (face, script): (&Rc<Face>, Script),
    shaping: &mut ShapeContext,
) -> Vec<Cluster> {
    let Some(file) = face.file() else {
        let plain = |first: usize| {
            let letter = parts[first].letter;
            let width = Face::plain_width(letter) as f32 / face.capital;
            let sign = Sign::Letter(face.clone(), letter.into());
            Cluster { first, width, gap: 1.0 / face.capital, signs: vec![(sign, [0.0; 2])] }
        };
        return range.map(plain).collect();
    };
    let mut text = String::new();
    let mut starts = Vec::new();
    for part in &parts[range.clone()] {
        starts.push(text.len());
        text.push(part.letter);
    }
    let mut shaper = shaping.builder(file.font()).script(script).size(file.size).build();
    shaper.add_str(&text);
    let mut clusters = Vec::new();
    shaper.shape_with(|cluster| {
        let start = cluster.source.start as usize;
        let first = range.start + starts.partition_point(|other| *other <= start) - 1;
        let mut width = 0.0;
        let mut signs = Vec::new();
        for glyph in cluster.glyphs {
            let at = [(width + glyph.x) / face.capital, glyph.y / face.capital];
            signs.push((Sign::Letter(face.clone(), glyph.id.into()), at));
            width += glyph.advance;
        }
        clusters.push(Cluster { first, width: width / face.capital, gap: 0.0, signs });
    });
    clusters
}

/// Which clusters are on each line. There is always at least one line.
fn lines(parts: &[Part], clusters: &[Cluster], width: Option<f32>) -> Vec<Range<usize>> {
    // Whether a line has to end or can end before each part.
    let ends: Vec<Boundary> =
        analyze(parts.iter().map(|part| part.letter)).map(|(_, boundary)| boundary).collect();
    // A little more, because the width may have come from these very letters.
    let most = width.map_or(f32::MAX, |width| width + 0.001);
    let mut lines = Vec::new();
    let (mut start, mut length) = (0, 0.0);
    // The last place where this line can end, and how long it is up to there.
    let mut chance = None;
    for (index, cluster) in clusters.iter().enumerate() {
        let part = &parts[cluster.first];
        // The name of a key stays together.
        let is_inside = cluster.first > 0 && parts[cluster.first - 1].number == part.number;
        match ends[cluster.first] {
            Boundary::Mandatory if index > 0 => {
                lines.push(start..index);
                (start, length, chance) = (index, 0.0, None);
            }
            Boundary::Line if !is_inside => chance = Some((index, length)),
            _ => {}
        }
        let is_blank = part.letter.is_whitespace();
        while !is_blank && index > start && length + cluster.width - cluster.gap > most {
            let (end, before) = chance.take().unwrap_or((index, length));
            lines.push(start..end);
            (start, length) = (end, length - before);
        }
        length += cluster.width;
    }
    lines.push(start..clusters.len());
    // After the last letter there is no place that could say so.
    if parts.last().is_some_and(|part| part.letter == '\n') {
        lines.push(clusters.len()..clusters.len());
    }
    lines
}

/// How long a line is without the spaces at its end.
fn length(parts: &[Part], line: &[Cluster]) -> f32 {
    let is_seen = |cluster: &Cluster| !parts[cluster.first].letter.is_whitespace();
    let count = line.iter().rposition(is_seen).map_or(0, |last| last + 1);
    let gap = line[..count].last().map_or(0.0, |cluster| cluster.gap);
    line[..count].iter().map(|cluster| cluster.width).sum::<f32>() - gap
}
