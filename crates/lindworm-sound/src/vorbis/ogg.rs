//! The container of OGG files. It cuts a stream into packets, and those into pages.

/// The size of the start of a page, before the list of its pieces.
const HEADER: usize = 27;
/// A shorter piece ends its packet.
const FULL_PIECE: u8 = 255;

/// The packets of the first stream in the file, and how many samples it has for each
/// channel. A file that was cut off just ends earlier.
pub fn read(file: &[u8]) -> (Vec<Vec<u8>>, u64) {
    let mut packets = Vec::new();
    let mut open = Vec::new();
    let mut stream = None;
    let mut length = 0;
    let mut rest = file;
    while let Some(page) = Page::read(rest) {
        rest = &rest[page.size..];
        if *stream.get_or_insert(page.stream) != page.stream {
            continue;
        }
        let mut data = page.data;
        for &piece in page.pieces {
            let Some((start, after)) = data.split_at_checked(usize::from(piece)) else { break };
            open.extend_from_slice(start);
            data = after;
            if piece < FULL_PIECE {
                packets.push(std::mem::take(&mut open));
            }
        }
        // A page in which no packet ends has none.
        length = page.end.unwrap_or(length);
    }
    (packets, length)
}

struct Page<'a> {
    stream: &'a [u8],
    /// The place in the stream after the last packet that ends here.
    end: Option<u64>,
    /// How long each piece is.
    pieces: &'a [u8],
    data: &'a [u8],
    size: usize,
}

impl<'a> Page<'a> {
    fn read(file: &'a [u8]) -> Option<Page<'a>> {
        let header = file.get(..HEADER)?;
        if !header.starts_with(b"OggS") {
            return None;
        }
        let end = u64::from_le_bytes(header[6..14].try_into().ok()?);
        let start = HEADER + usize::from(header[26]);
        let pieces = file.get(HEADER..start)?;
        let size = pieces.iter().map(|piece| usize::from(*piece)).sum::<usize>();
        let last = (start + size).min(file.len());
        Some(Page {
            stream: &header[14..18],
            end: (end != u64::MAX).then_some(end),
            pieces,
            data: &file[start..last],
            size: last,
        })
    }
}
