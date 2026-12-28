use lindworm_link::{FrameInfo, KeyInfo, Words};

use super::layout::{Layout, Sign, Sources};
use super::*;

fn words(font: &str, text: &str) -> Words {
    Words { text: text.into(), font: font.into(), ..Words::default() }
}

fn item(words: &Words) -> Drawn {
    Drawn {
        object: 1,
        center: [0.0; 2],
        angle: 0.0,
        half: [0.0, 0.5],
        color: [255; 4],
        glow: 0.0,
        look: DrawnLook::Text(words.clone()),
        area: None,
        repeat: [0.0; 2],
        stays: false,
    }
}

fn layout(fonts: &Fonts, words: &Words, width: Option<f32>) -> Layout {
    let pictures = Pictures::default();
    let sources = Sources { faces: fonts.faces(&words.font), pictures: &pictures };
    Layout::new(words, width, &sources, &mut fonts.letters.borrow_mut().shaping)
}

/// The numbers of the letters on every line, and where these lines start.
fn lines(layout: &Layout) -> Vec<(f32, Vec<u32>)> {
    let mut lines: Vec<(f32, f32, Vec<u32>)> = Vec::new();
    for sign in &layout.signs {
        match lines.last_mut() {
            Some((y, _, numbers)) if *y == sign.at[1] => numbers.push(sign.number),
            _ => lines.push((sign.at[1], sign.at[0], vec![sign.number])),
        }
    }
    lines.into_iter().map(|(_, x, numbers)| (x, numbers)).collect()
}

#[test]
fn the_font_without_a_name_is_as_wide_as_ever() {
    let fonts = Fonts::default();
    let text = "Score: 12!";
    let [left, bottom, right, top] = layout(&fonts, &words("", text), None).bounds;
    let width = Canvas::text_width(1.0, text);
    assert!((right - left - width).abs() < 0.001);
    assert_eq!((left + right, bottom, top), (0.0, -0.5, 0.5));
}

#[test]
fn long_lines_go_on_in_the_next_one() {
    let fonts = Fonts::default();
    // Letters are 0.8 wide in this font, and spaces as well.
    let words = Words { anchor: [-1.0, 1.0], ..words("", "to be or notabene\nyes") };
    let layout = layout(&fonts, &words, Some(4.0));
    let lines = lines(&layout);
    assert!(lines.iter().all(|(start, _)| *start == 0.0));
    let numbers: Vec<Vec<u32>> = lines.into_iter().map(|(_, numbers)| numbers).collect();
    let expected: [Vec<u32>; 5] = [
        (0..6).collect(),
        (6..9).collect(),
        (9..14).collect(),
        (14..17).collect(),
        (18..21).collect(),
    ];
    assert_eq!(numbers, expected, "a word is only cut if it does not fit on a line");
    assert_eq!(layout.bounds[0], 0.0);
    assert_eq!(layout.bounds[2..], [4.0, 0.0]);
    assert!((layout.bounds[1] - (-1.0 - 4.0 * 1.6)).abs() < 0.001);
}

#[test]
fn a_label_that_shrinks_fits_in_one_line() {
    let fonts = Fonts::default();
    // Letters are 0.8 wide in this font, and spaces as well.
    let words = Words { shrinks: true, ..words("", "opnieuw beginnen") };
    let long = layout(&fonts, &words, Some(8.0));
    assert_eq!(lines(&long).len(), 1);
    let [left, bottom, right, top] = long.bounds;
    assert!((right - left - 8.0).abs() < 0.001 && (left + right).abs() < 0.001);
    assert!(long.shrunk < 0.7 && (top - bottom - long.shrunk).abs() < 0.001);
    let short = layout(&fonts, &words, Some(20.0));
    assert_eq!((short.shrunk, short.bounds[2]), (1.0, 10.0), "and it never grows");
}

#[test]
fn a_text_fits_into_its_own_width() {
    let fonts = Fonts::default();
    for font in ["", "pixel", "smooth"] {
        let words = words(font, "Not too long, and not too short");
        let [left, _, right, _] = layout(&fonts, &words, None).bounds;
        let layout = layout(&fonts, &words, Some(right - left));
        assert_eq!(lines(&layout).len(), 1, "{font}");
    }
}

#[test]
fn missing_letters_come_from_another_font() {
    let fonts = Fonts::default();
    let faces = |font, text| -> Vec<Option<u32>> {
        let layout = layout(&fonts, &words(font, text), None);
        let face = |sign: &Placed| match &sign.sign {
            Sign::Letter(face, _) => Some(face.id),
            _ => None,
        };
        layout.signs.iter().map(face).collect()
    };
    assert_eq!(faces("", "Aé€漢"), [Some(0), Some(0), Some(1), None]);
    assert_eq!(faces("smooth", "a€☢"), [Some(2); 3]);
    assert_eq!(faces("pixel", "a€☢"), [Some(1), Some(1), Some(2)]);
    assert_eq!(faces("gone.ttf", "a"), [Some(1)]);
}

#[test]
fn a_font_made_of_squares_is_noticed() {
    let fonts = Fonts::default();
    assert!(!fonts.pixel.is_smooth());
    assert_eq!((fonts.pixel.capital, fonts.pixel.line), (9.0, 16.0));
    assert!(fonts.smooth.is_smooth());
}

fn key(action: &str, label: &str) -> KeyInfo {
    KeyInfo { action: action.to_owned(), name: "PadA".to_owned(), label: label.to_owned() }
}

#[test]
fn the_name_of_a_key_stays_together() {
    let fonts = Fonts::default();
    let keys = vec![key("jump", "Left click")];
    let layout =
        |text, width| layout(&fonts, &Words { keys: keys.clone(), ..words("pixel", text) }, width);
    let [left, _, right, _] = layout("{jump}", None).bounds;
    let numbers: Vec<Vec<u32>> = lines(&layout("go {jump}!", Some(right - left)))
        .into_iter()
        .map(|(_, numbers)| numbers)
        .collect();
    // The space before it is at the end of the first line.
    assert_eq!(numbers, [vec![0, 1, 2], vec![3; 10], vec![4]]);
}

#[test]
fn letters_and_pictures_appear_one_after_the_other() {
    let mut fonts = Fonts::default();
    let frame =
        FrameInfo { picture: "coin.png".into(), columns: 1, rows: 1, ..FrameInfo::default() };
    let text = "{jump}{#ff0000}a{coin.png}{#}b{other}";
    let words = Words {
        keys: vec![key("jump", "Left click")],
        pictures: vec![frame],
        ..words("pixel", text)
    };
    let red = layout(&fonts, &words, None).signs;
    let red: Vec<u32> =
        red.iter().filter(|sign| sign.color.is_some()).map(|sign| sign.number).collect();
    assert_eq!(red, [1, 2]);

    let item = item(&words);
    let count = |shown| {
        let mut canvas = Canvas::new([10.0; 2]);
        let words = Words { shown, ..words.clone() };
        fonts.paint(&mut canvas, &item, &words, &Pictures::default());
        canvas.shapes.len()
    };
    // Nothing is drawn for the space in the name of the key. There is no action `other`.
    assert_eq!([Some(0), Some(1), Some(3), None].map(count), [0, 9, 11, 19]);
    assert!(fonts.atlas().take_changes().is_some());
}

#[test]
fn a_full_atlas_does_not_take_letters_from_the_frame_that_is_made() {
    let mut fonts = Fonts::default();
    let count = |fonts: &Fonts, text: &str| {
        let item = item(&words("pixel", text));
        let mut canvas = Canvas::new([10.0; 2]);
        fonts.paint(&mut canvas, &item, &words("pixel", text), &Pictures::default());
        canvas.shapes.len()
    };
    assert_eq!(count(&fonts, "ab"), 2);
    // Takes all the space that is left, also next to the letters that are there.
    for height in (1..=64).rev() {
        for width in [1000, 1] {
            let block = vec![0; (width * height) as usize];
            while fonts.letters.borrow_mut().place(width, height, &block).is_some() {}
        }
    }
    assert_eq!(count(&fonts, "abc"), 2, "only the new letter is left out");
    fonts.atlas();
    assert_eq!(count(&fonts, "abc"), 2, "handing over the picture changes nothing");
    fonts.begin_frame();
    assert_eq!(count(&fonts, "abc"), 3);
}

#[test]
fn only_font_files_can_be_added() {
    let mut fonts = Fonts::default();
    assert!(fonts.add("a.ttf", b"no font").is_err());
    assert!(fonts.add("a.ttf", &SMOOTH[..100]).is_err());
    // As much of it as a copy that stopped can leave. The list of its parts is whole.
    for length in [3000, SMOOTH.len() - 100] {
        let problem = fonts.add("a.ttf", &SMOOTH[..length]).unwrap_err();
        assert_eq!(problem, "a part of it is missing", "{length}");
    }
    fonts.add("a.ttf", PIXEL).unwrap();
    assert_eq!(fonts.faces("a.ttf")[0].id, 3);
    // It may be the only one with the letters of a translation.
    let ids: Vec<u32> = fonts.faces("smooth").iter().map(|face| face.id).collect();
    assert_eq!(ids, [2, 1, 3]);
    fonts.remove("a.ttf");
    assert_eq!(fonts.faces("a.ttf")[0].id, 1);
}

#[test]
fn a_text_is_only_laid_out_again_if_it_would_look_different() {
    let mut fonts = Fonts::default();
    let frame = |number| FrameInfo {
        picture: "a.png".into(),
        columns: 2,
        rows: 1,
        number,
        ..FrameInfo::default()
    };
    let old = Words {
        pictures: vec![frame(1)],
        keys: vec![key("jump", "Space")],
        ..words("pixel", "Press {jump} for {a.png}")
    };
    let picture = |width: u32| {
        let mut file = Vec::new();
        let mut writer = png::Encoder::new(&mut file, width, 8).write_header().unwrap();
        writer.write_image_data(&vec![9; (width * 8) as usize]).unwrap();
        writer.finish().unwrap();
        file
    };
    let mut pictures = Pictures::default();
    pictures.add("a.png", &picture(8)).unwrap();
    pictures.arrange();
    let signs = |fonts: &Fonts, words: &Words, half: [f32; 2], pictures: &Pictures| {
        let item = Drawn { half, ..item(words) };
        let layout = fonts.layout(&item, words, pictures, true);
        let written = layout.signs.iter().map(|sign| match &sign.sign {
            Sign::Letter(face, letter) => format!("{} {letter} {:?}", face.id, sign.at),
            Sign::Picture(frame, half) => format!("{frame:?} {half:?} {:?}", sign.at),
            Sign::Unknown => format!("{:?}", sign.at),
        });
        (Rc::as_ptr(&layout), written.collect::<Vec<_>>())
    };
    let first = signs(&fonts, &old, [0.0, 0.5], &pictures);
    let size = signs(&fonts, &old, [0.0, 3.0], &pictures);
    let color = Words { outline: 1.0, shown: Some(2), ..old.clone() };
    let color = signs(&fonts, &color, [0.0, 0.5], &pictures);
    assert!(first == size && first == color, "all of these have the same letters");

    let mut other_pictures = Pictures::default();
    other_pictures.add("a.png", &picture(16)).unwrap();
    other_pictures.arrange();
    let wide = [0.0, 0.5];
    for (what, words, half, pictures) in [
        ("text", Words { text: "Press {a.png}".into(), ..old.clone() }, wide, &pictures),
        ("font", Words { font: "smooth".into(), ..old.clone() }, wide, &pictures),
        ("anchor", Words { anchor: [1.0, 0.0], ..old.clone() }, wide, &pictures),
        ("width", old.clone(), [2.0, 0.5], &pictures),
        ("frame", Words { pictures: vec![frame(2)], ..old.clone() }, wide, &pictures),
        ("key", Words { keys: vec![key("jump", "A")], ..old.clone() }, wide, &pictures),
        ("size of a picture", old.clone(), wide, &other_pictures),
    ] {
        let new = signs(&fonts, &words, half, pictures);
        assert_ne!(new.1, first.1, "{what}");
        assert_eq!(signs(&Fonts::default(), &words, half, pictures).1, new.1, "{what}");
    }

    // The next frame still has it, and the one after that only if this one drew it.
    fonts.begin_frame();
    assert_eq!(signs(&fonts, &old, wide, &pictures), first);
    fonts.begin_frame();
    fonts.begin_frame();
    assert_eq!(fonts.layouts.count(), 0);
    signs(&fonts, &old, wide, &pictures);
    fonts.add("b.ttf", SMOOTH).unwrap();
    assert_eq!(fonts.layouts.count(), 0, "a letter may come from the new font");
}

#[test]
fn a_text_that_is_gone_is_forgotten_while_others_stay() {
    let mut fonts = Fonts::default();
    let pictures = Pictures::default();
    let [stays, goes] = ["stays", "goes"].map(|text| words("pixel", text));
    let layout = |fonts: &Fonts, words: &Words| {
        Rc::as_ptr(&fonts.layout(&item(words), words, &pictures, true))
    };
    let first = layout(&fonts, &stays);
    layout(&fonts, &goes);
    for _ in 0..3 {
        fonts.begin_frame();
        assert_eq!(layout(&fonts, &stays), first, "it is not laid out again");
    }
    assert_eq!(fonts.layouts.count(), 1);
}

#[test]
fn letters_take_as_much_as_the_graphics_card_holds() {
    let mut fonts = Fonts::default();
    let pixels = vec![255; 600 * 600];
    let two = |fonts: &Fonts| {
        let mut letters = fonts.letters.borrow_mut();
        [(), ()].map(|()| letters.place(600, 600, &pixels).is_some())
    };
    fonts.allow(1024);
    fonts.begin_frame();
    assert_eq!(two(&fonts), [true, false]);
    fonts.allow(2048);
    fonts.begin_frame();
    assert_eq!(two(&fonts), [true, true]);
    // Nobody knows the card, so it stays as it is.
    fonts.allow(0);
    assert_eq!(fonts.letters.borrow().largest, 2048);
}
