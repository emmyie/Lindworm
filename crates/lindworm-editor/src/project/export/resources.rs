//! The icon and the details of a Windows program, as a file that every linker for Windows
//! can put into it.
//!
//! See "Resource File Formats" in the documentation of Windows.

use lindworm_app::Icon;
use lindworm_player::icon_file;

const ICON: u16 = 3;
const GROUP_ICON: u16 = 14;
const VERSION: u16 = 16;
const ENGLISH: u16 = 0x0409;
/// Letters of two bytes.
const UNICODE: u16 = 1200;

/// What Windows shows about a program.
pub struct Details {
    pub title: String,
    /// As the maker of the game wrote it.
    pub version: String,
    pub file_name: String,
}

/// `icons` are the same picture in several sizes, up to 256 pixels.
pub fn resources(details: &Details, icons: &[Icon]) -> Result<Vec<u8>, String> {
    // An empty entry tells that this is a file for 32 bits and more.
    let mut file = Vec::new();
    add(&mut file, (0, 0, 0), &[]);
    let mut group = Vec::new();
    group.extend(words(&[0, 1, icons.len() as u16]));
    for (icon, number) in icons.iter().zip(1..) {
        let picture = icon_file(icon)?;
        add(&mut file, (ICON, number, 0x1010), &picture);
        // 256 does not fit into a byte, and is written as 0.
        let side = icon.side as u8;
        group.extend([side, side, 0, 0]);
        group.extend(words(&[1, 32]));
        group.extend((picture.len() as u32).to_le_bytes());
        group.extend(number.to_le_bytes());
    }
    if !icons.is_empty() {
        add(&mut file, (GROUP_ICON, 1, 0x1030), &group);
    }
    add(&mut file, (VERSION, 1, 0x0030), &version(details));
    Ok(file)
}

/// Adds an entry. `about` is its type, its number and how Windows keeps it in memory.
fn add(file: &mut Vec<u8>, about: (u16, u16, u16), data: &[u8]) {
    let (kind, number, memory) = about;
    let language = if kind == 0 { 0 } else { ENGLISH };
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(32_u32.to_le_bytes());
    // Numbers in place of names have 0xFFFF in front of them.
    file.extend(words(&[0xFFFF, kind, 0xFFFF, number]));
    file.extend(0_u32.to_le_bytes());
    file.extend(words(&[memory, language]));
    file.extend([0; 8]);
    file.extend(data);
    fill_up(file);
}

fn version(details: &Details) -> Vec<u8> {
    let [first, second, third, fourth] = numbers(&details.version);
    let mut fixed = Vec::new();
    for number in [
        0xFEEF_04BD,
        0x0001_0000,
        first << 16 | second,
        third << 16 | fourth,
        first << 16 | second,
        third << 16 | fourth,
        0x3F,
        0,
        // For Windows, and a program.
        0x0004_0004,
        1,
        0,
        0,
        0,
    ] {
        fixed.extend(u32::to_le_bytes(number));
    }
    let texts = [
        ("FileDescription", &details.title),
        ("ProductName", &details.title),
        ("FileVersion", &details.version),
        ("ProductVersion", &details.version),
        ("OriginalFilename", &details.file_name),
    ];
    let texts = texts.iter().filter(|(_, value)| !value.is_empty());
    let texts: Vec<Vec<u8>> = texts.map(|(name, value)| text(name, value)).collect();
    let table = block(&format!("{ENGLISH:04x}{UNICODE:04x}"), (1, 0), &[], &texts);
    let texts = block("StringFileInfo", (1, 0), &[], &[table]);
    let language = words(&[ENGLISH, UNICODE]);
    let language = block("Translation", (0, 4), &language, &[]);
    let languages = block("VarFileInfo", (1, 0), &[], &[language]);
    block("VS_VERSION_INFO", (0, fixed.len() as u16), &fixed, &[texts, languages])
}

fn text(name: &str, value: &str) -> Vec<u8> {
    let value: Vec<u16> = value.encode_utf16().chain([0]).collect();
    block(name, (1, value.len() as u16), &words(&value), &[])
}

/// A part of the version, with other parts inside of it. `about` is 1 if the value is a
/// text, and the length of the value.
fn block(name: &str, about: (u16, u16), value: &[u8], inside: &[Vec<u8>]) -> Vec<u8> {
    let mut block = words(&[0, about.1, about.0]);
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    block.extend(words(&name));
    fill_up(&mut block);
    block.extend(value);
    for part in inside {
        fill_up(&mut block);
        block.extend(part);
    }
    let length = block.len() as u16;
    block[..2].copy_from_slice(&length.to_le_bytes());
    block
}

/// The first four numbers of a version such as `1.2 beta 3`.
fn numbers(version: &str) -> [u32; 4] {
    let parts = version.split(|letter: char| !letter.is_ascii_digit());
    let mut result = [0; 4];
    for (slot, part) in result.iter_mut().zip(parts.filter(|part| !part.is_empty())) {
        *slot = part.parse::<u16>().map_or(0, u32::from);
    }
    result
}

fn words(words: &[u16]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

/// Every part begins at a multiple of four bytes.
fn fill_up(data: &mut Vec<u8>) {
    data.resize(data.len().next_multiple_of(4), 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(file: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(file[at..at + 4].try_into().unwrap())
    }

    /// The type, the number and the data of every entry.
    fn entries(mut file: &[u8]) -> Vec<(u32, u32, &[u8])> {
        let mut entries = Vec::new();
        while !file.is_empty() {
            let (length, header) = (number(file, 0) as usize, number(file, 4) as usize);
            let data = &file[header..header + length];
            entries.push((number(file, 8) >> 16, number(file, 12) >> 16, data));
            file = &file[(header + length).next_multiple_of(4)..];
        }
        entries
    }

    fn details(version: &str) -> Details {
        let (title, version) = ("Night garden".to_owned(), version.to_owned());
        Details { title, version, file_name: "night-garden.exe".to_owned() }
    }

    #[test]
    fn every_size_of_the_icon_is_in_the_file_and_in_the_list_of_them() {
        let icon = |side: u32| Icon { side, pixels: vec![200; (side * side * 4) as usize] };
        let file = resources(&details("1.2"), &[icon(16), icon(256)]).unwrap();
        let entries = entries(&file);
        let kinds: Vec<_> = entries.iter().map(|(kind, number, _)| (*kind, *number)).collect();
        assert_eq!(kinds, [(0, 0), (3, 1), (3, 2), (14, 1), (16, 1)]);
        let group = entries[3].2;
        assert_eq!(group.len(), 6 + 2 * 14);
        assert_eq!((group[6], group[20]), (16, 0), "0 stands for 256");
        assert_eq!(number(group, 6 + 8) as usize, entries[1].2.len());
        assert!(entries[2].2.starts_with(b"\x89PNG"));
    }

    #[test]
    fn the_version_says_how_long_it_is_and_what_the_maker_wrote() {
        let file = resources(&details("1.2 beta 3"), &[]).unwrap();
        let entries = entries(&file);
        let (_, _, version) = entries.last().unwrap();
        assert_eq!(number(version, 0) as u16 as usize, version.len());
        let has = |text: &str| {
            let text: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
            version.windows(text.len()).any(|part| part == text)
        };
        assert!(has("Night garden") && has("1.2 beta 3") && has("night-garden.exe"));
        assert_eq!(numbers("1.2 beta 3"), [1, 2, 3, 0]);
        assert_eq!(numbers("v70000.4"), [0, 4, 0, 0], "too large for Windows stays in its place");
        assert_eq!(numbers(""), [0; 4]);
    }
}
