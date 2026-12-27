//! Keeps where the letters of a text are for as long as it is drawn in every frame.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use foldhash::fast::FixedState;

use lindworm_link::{FrameInfo, KeyInfo, Words};

use super::layout::{Layout, picture_of};
use crate::Pictures;

/// The layouts that this frame and the last one needed. A text that changes all the time, such as
/// a clock, therefore leaves nothing behind. Those that stay on the screen are kept where they
/// are, so that they cost no more than to be found.
#[derive(Default)]
pub struct Layouts {
    known: RefCell<Known>,
    /// Counts the frames.
    frame: u64,
}

/// By what the texts say. Those that say the same can still look different. Looked up for
/// every text in every frame, so it is hashed fast, as the letters are.
type Known = HashMap<Arc<str>, Vec<Kept>, FixedState>;

struct Kept {
    setting: Setting,
    layout: Rc<Layout>,
    /// The last frame that needed it.
    needed: u64,
}

/// All that a layout depends on besides the text and the fonts that there are.
#[derive(Clone, PartialEq)]
struct Setting {
    font: Arc<str>,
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
        let last = self.frame;
        self.frame += 1;
        self.known.get_mut().retain(|_, same| {
            same.retain(|kept| kept.needed == last);
            !same.is_empty()
        });
    }

    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.known.borrow().values().map(Vec::len).sum()
    }

    /// When there are other fonts, every letter can be somewhere else.
    pub fn clear(&mut self) {
        *self = Layouts::default();
    }

    /// The layout of a text, if this frame or the last one had it.
    pub fn find(&self, asked: &Asked) -> Option<Rc<Layout>> {
        let mut known = self.known.borrow_mut();
        let mut same = known.get_mut(&*asked.words.text)?.iter_mut();
        let kept = same.find(|kept| asked.is_for(&kept.setting))?;
        kept.needed = self.frame;
        Some(kept.layout.clone())
    }

    pub fn keep(&self, asked: &Asked, layout: Rc<Layout>) {
        let kept = Kept { setting: asked.setting(), layout, needed: self.frame };
        self.known.borrow_mut().entry(asked.words.text.clone()).or_default().push(kept);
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
