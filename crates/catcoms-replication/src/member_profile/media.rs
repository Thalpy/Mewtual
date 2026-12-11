//! The decoder must not be asked to allocate an unbounded animation even when
//! the compressed image and its first canvas declaration are both small.
const MAX_FRAMES: usize = 256;
const MAX_FRAME_PIXELS: usize = 16 * 1024 * 1024;

pub(super) fn bounded(bytes: &[u8]) -> bool {
    let Ok(size) = imagesize::blob_size(bytes) else {
        return false;
    };
    let (w, h) = (size.width, size.height);
    if w == 0 || h == 0 || w > 4096 || h > 4096 || w * h > 2 * 1024 * 1024 {
        return false;
    }
    let max = MAX_FRAMES.min(MAX_FRAME_PIXELS / (w * h));
    if bytes.starts_with(b"GIF") {
        return gif(bytes, w, h, max).is_some();
    }
    if bytes.starts_with(b"RIFF") {
        return webp(bytes, w, h, max).is_some();
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return png(bytes, w, h, max).is_some();
    }
    bytes.starts_with(&[0xff, 0xd8, 0xff]) && bytes.ends_with(&[0xff, 0xd9])
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (head, rest) = input.split_at_checked(n)?;
    *input = rest;
    Some(head)
}
fn le16(b: &[u8]) -> usize {
    usize::from(u16::from_le_bytes([b[0], b[1]]))
}
fn le24(b: &[u8]) -> usize {
    le16(b) | (usize::from(b[2]) << 16)
}
fn be32(b: &[u8]) -> usize {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize
}
fn fits(offset: usize, width: usize, limit: usize) -> bool {
    width != 0 && offset <= limit && width <= limit - offset
}
fn table(flag: u8) -> usize {
    if flag & 128 == 0 {
        0
    } else {
        3 << (1 + (flag & 7))
    }
}
fn blocks(input: &mut &[u8]) -> Option<()> {
    loop {
        let len = usize::from(take(input, 1)?[0]);
        if len == 0 {
            return Some(());
        }
        take(input, len)?;
    }
}

// Chromium can enlarge a GIF's canvas to fit later descriptors. Require every
// descriptor to fit the bounded logical screen and skip compressed sub-blocks.
fn gif(mut input: &[u8], w: usize, h: usize, max: usize) -> Option<()> {
    let header = take(&mut input, 13)?;
    take(&mut input, table(header[10]))?;
    let mut frames = 0;
    loop {
        match take(&mut input, 1)?[0] {
            0x3b => return (frames > 0).then_some(()),
            0x21 => {
                take(&mut input, 1)?;
                blocks(&mut input)?;
            }
            0x2c => {
                let d = take(&mut input, 9)?;
                frames += 1;
                if frames > max
                    || !fits(le16(d), le16(&d[4..]), w)
                    || !fits(le16(&d[2..]), le16(&d[6..]), h)
                {
                    return None;
                }
                take(&mut input, table(d[8]) + 1)?;
                blocks(&mut input)?;
            }
            _ => return None,
        }
    }
}

fn chunk<'a>(input: &mut &'a [u8]) -> Option<(&'a [u8], &'a [u8])> {
    let head = take(input, 8)?;
    let len = u32::from_le_bytes(head[4..8].try_into().ok()?) as usize;
    let data = take(input, len)?;
    take(input, len % 2)?;
    Some((&head[..4], data))
}

// The actual encoded image must fit the declared WebP canvas/frame as well.
fn webp_pixels(tag: &[u8], data: &[u8], w: usize, h: usize) -> bool {
    let (x, y) = match tag {
        b"VP8 " if data.len() >= 10 && data[0] & 1 == 0 && data[3..6] == [0x9d, 1, 0x2a] => {
            (le16(&data[6..]) & 0x3fff, le16(&data[8..]) & 0x3fff)
        }
        b"VP8L" if data.len() >= 5 && data[0] == 0x2f => {
            let bits = u32::from_le_bytes([data[1], data[2], data[3], data[4]]);
            (
                1 + (bits as usize & 0x3fff),
                1 + ((bits >> 14) as usize & 0x3fff),
            )
        }
        _ => return false,
    };
    (x, y) == (w, h)
}

fn webp(bytes: &[u8], w: usize, h: usize, max: usize) -> Option<()> {
    let n = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
    let mut input = bytes.get(12..8usize.checked_add(n)?)?;
    let mut frames = 0;
    let mut pixels = false;
    while !input.is_empty() {
        let (tag, data) = chunk(&mut input)?;
        match tag {
            b"ANMF" => {
                let d = data.get(..16)?;
                let (fw, fh) = (le24(&d[6..]) + 1, le24(&d[9..]) + 1);
                frames += 1;
                if frames > max || !fits(le24(d) * 2, fw, w) || !fits(le24(&d[3..]) * 2, fh, h) {
                    return None;
                }
                let mut frame = data.get(16..)?;
                let mut found = false;
                while !frame.is_empty() {
                    let (kind, body) = chunk(&mut frame)?;
                    if matches!(kind, b"VP8 " | b"VP8L") {
                        if found || !webp_pixels(kind, body, fw, fh) {
                            return None;
                        }
                        found = true;
                    }
                }
                if !found {
                    return None;
                }
            }
            b"VP8 " | b"VP8L" => {
                if pixels || !webp_pixels(tag, data, w, h) {
                    return None;
                }
                pixels = true;
            }
            _ => {}
        }
    }
    (pixels != (frames > 0)).then_some(())
}

fn png(bytes: &[u8], w: usize, h: usize, max: usize) -> Option<()> {
    let mut input = bytes.get(8..)?;
    let mut frames = 0;
    let mut declared = None;
    let mut pixels = false;
    loop {
        let head = take(&mut input, 8)?;
        let data = take(&mut input, be32(head))?;
        take(&mut input, 4)?; // CRC is checked by the image decoder
        match &head[4..] {
            b"acTL" => {
                let n = be32(data.get(..8)?);
                if declared.is_some() || n == 0 || n > max {
                    return None;
                }
                declared = Some(n);
            }
            b"fcTL" => {
                let d = data.get(..26)?;
                frames += 1;
                if frames > max
                    || !fits(be32(&d[12..]), be32(&d[4..]), w)
                    || !fits(be32(&d[16..]), be32(&d[8..]), h)
                {
                    return None;
                }
            }
            b"IDAT" => pixels = true,
            b"IEND" => return (pixels && frames == declared.unwrap_or(0)).then_some(()),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    #[test]
    fn bounded_still_and_animated_raster_containers() {
        // Encoded one-pixel PNG, JPEG and WebP, followed by two-frame WebP and APNG.
        for file in [
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR42mNgZmEFAAAaAA3nMbooAAAAAElFTkSuQmCC",
            "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwgJC4nICIsIxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDL/2wBDAQkJCQwLDBgNDRgyIRwhMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjL/wAARCAABAAEDASIAAhEBAxEB/8QAFQABAQAAAAAAAAAAAAAAAAAAAAf/xAAUEAEAAAAAAAAAAAAAAAAAAAAA/8QAFAEBAAAAAAAAAAAAAAAAAAAAAf/EABQRAQAAAAAAAAAAAAAAAAAAAAD/2gAMAwEAAhEDEQA/AIGAQ//Z",
            "UklGRigAAABXRUJQVlA4IBwAAABQAQCdASoBAAEAAUAmJaQABDOAAP79Ebi8XAAA",
            "UklGRrIAAABXRUJQVlA4WAoAAAACAAAAAAAAAAAAQU5JTQYAAAAAAAAAAABBTk1GNAAAAAAAAAAAAAAAAAAAADIAAAJWUDggHAAAADABAJ0BKgEAAQABQCYlpAADcAD+/RHB3vTOBABBTk1GSgAAAAAAAAAAAAAAAAAAADIAAABWUDggMgAAADQBAJ0BKgEAAQAAACYloAADcAD+8ut///mwP/bz/wR6Af//0uD//pcH//S4P/SkAAAA",
            "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAACGFjVEwAAAACAAAAAPONk3AAAAAaZmNUTAAAAAAAAAABAAAAAQAAAAAAAAAAAAEAFAAATMe+qgAAAAxJREFUeNpjYGZhBQAAGgAN5zG6KAAAABpmY1RMAAAAAQAAAAEAAAABAAAAAAAAAAAAAQAUAADXtFR+AAAAEGZkQVQAAAACeNpj+M/AAAADAQEAlzVuWwAAAABJRU5ErkJggg==",
        ] {
            let image=STANDARD.decode(file).unwrap();
            assert!(super::bounded(&image));
            assert!(!super::bounded(&image[..image.len()/2]));
        }
    }
}
