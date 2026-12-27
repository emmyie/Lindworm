//! Keeps where the letters of a text are for as long as it is drawn in every frame.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use lindworm_link::{FrameInfo, KeyInfo, Words};

use super::layout::{Layout, picture_of};
use crate::Pictures;

/// The layouts that this frame and the last one needed. A text that changes all the time, such as
/// a clock, therefore leaves nothing behind.
#[derive(Default)]
pub struct Layouts {
    last: RefCell<Known>,
    now: RefCell<Known>,
}

/// By what the texts say. Those that say the same can still look different.
type Known = HashMap<String, Vec<(Setting, Rc<Layout>)>>;

/// All that a layout depends on besides the text and the fonts that there are.
#[derive(Clone, PartialEq)]
struct Setting {
    font: String,
    anchor: [f32; 2],
    width: Option<f32>,
    shrinks: bool,
    pictures: Vec<FrameInfo>,
    keys: Vec<KeyInfo>,
    /// Of these pictures, and then of those for the keys.
    sizes: Vec<Option<[u32; 2]>>,
}

impl Layouts {
    pub fn begin_frame(&mut self) {
        std::mem::swap(&mut self.last, &mut self.now);
        self.now.get_mut().clear();
    }

    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.last.borrow().len() + self.now.borrow().len()
    }

    /// When there are other fonts, every letter can be somewhere else.
    pub fn clear(&mut self) {
        *self = Layouts::default();
    }

    /// The layout of a text, if this frame or the last one had it.
    pub fn find(&self, asked: &Asked) -> Option<Rc<Layout>> {
        let find = |known: &Known| {
            let mut same = known.get(&asked.words.text)?.iter();
            same.find(|(setting, _)| asked.is_for(setting)).cloned()
        };
        let known = find(&self.now.borrow());
        if let Some((_, layout)) = known {
            return Some(layout);
        }
        let (setting, layout) = find(&self.last.borrow())?;
        self.put(&asked.words.text, setting, layout.clone());
        Some(layout)
    }

    pub fn keep(&self, asked: &Asked, layout: Rc<Layout>) {
        self.put(&asked.words.text, asked.setting(), layout);
    }

    fn put(&self, text: &str, setting: Setting, layout: Rc<Layout>) {
        self.now.borrow_mut().entry(text.to_owned()).or_default().push((setting, layout));
    }
}

/// A text that has to be laid out.
pub struct Asked<'a> {
    pub words: &'a Words,
    pub width: Option<f32>,
    sizes: Vec<Option<[u32; 2]>>,
}

impl Asked<'_> {
    pub fn new<'a>(words: &'a Words, width: Option<f32>, pictures: &Pictures) -> Asked<'a> {
        Asked { words, width, sizes: sizes(words, pictures) }
    }

    fn is_for(&self, setting: &Setting) -> bool {
        let Setting { font, anchor, width, shrinks, pictures, keys, sizes } = setting;
        (font, anchor, width, shrinks)
            == (&self.words.font, &self.words.anchor, &self.width, &self.words.shrinks)
            && (pictures, keys, sizes) == (&self.words.pictures, &self.words.keys, &self.sizes)
    }

    fn setting(&self) -> Setting {
        let Words { font, anchor, shrinks, pictures, keys, .. } = self.words;
        Setting {
            font: font.clone(),
            anchor: *anchor,
            width: self.width,
            shrinks: *shrinks,
            pictures: pictures.clone(),
            keys: keys.clone(),
            sizes: self.sizes.clone(),
        }
    }
}

/// How large the pictures between the letters are. A picture can be replaced by another one.
fn sizes(words: &Words, pictures: &Pictures) -> Vec<Option<[u32; 2]>> {
    let size = |frame: &FrameInfo| pictures.spot(frame).map(|spot| [spot.width, spot.height]);
    let keys = words.keys.iter().map(|key| size(&picture_of(key)));
    words.pictures.iter().map(size).chain(keys).collect()
}
