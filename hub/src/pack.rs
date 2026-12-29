// Copyright (C) 2026 RayvenClaw
// SPDX-License-Identifier: GPL-3.0-only
//! Makes what goes to the browser small: pictures as PNG, texts compressed, and only the changed parts of a page.

use flate2::write::{GzEncoder, ZlibEncoder};
use flate2::{Compression, Crc};
use serde_json::{Value, json};
use std::io::Write;

/// Not the smallest, but close to it in a fraction of the time.
const EFFORT: Compression = Compression::new(4);

pub fn gzip(data: &[u8]) -> Vec<u8> {
    let mut z = GzEncoder::new(Vec::new(), EFFORT);
    z.write_all(data).and_then(|_| z.finish()).unwrap() // a Vec takes everything
}

/// Turns a picture as the displays send it, a top-down BMP with 16 bits per pixel, into a PNG with exactly these colours.
/// None if it is something else.
pub fn png(bmp: &[u8]) -> Option<Vec<u8>> {
    let number = |at: usize| Some(i32::from_le_bytes(bmp.get(at..at + 4)?.try_into().unwrap()));
    let (start, w, h) = (number(10)? as usize, number(18)? as usize, number(22)?.checked_neg()? as usize);
    let format = bmp.starts_with(b"BM") && bmp.get(28..30)? == [16, 0] && [number(54)?, number(58)?, number(62)?] == [0xF800, 0x07E0, 0x1F];
    if !format || start > 1024 || !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
        return None;
    }
    let pixels: Vec<u16> = bmp.get(start..start + w * h * 2)?.as_chunks().0.iter().map(|p| u16::from_le_bytes(*p)).collect();
    let rgb = |p: u16| [(p >> 11, 31), (p >> 5 & 63, 63), (p & 31, 31)].map(|(v, max)| ((v * 255 + max / 2) / max) as u8);

    // Most screens have few colours, so each pixel can be a number in a list of them.
    let (mut colours, mut place) = (Vec::new(), vec![u16::MAX; 1 << 16]);
    for &p in &pixels {
        if place[p as usize] == u16::MAX {
            if colours.len() == 256 {
                colours.clear();
                break;
            }
            place[p as usize] = colours.len() as u16;
            colours.push(p);
        }
    }
    let few = !colours.is_empty();
    let mut rows = Vec::with_capacity(h * (1 + w * if few { 1 } else { 3 }));
    for row in pixels.chunks_exact(w) {
        if few {
            rows.push(0); // as it is
            rows.extend(row.iter().map(|p| place[*p as usize] as u8));
        } else {
            rows.push(1); // as the difference to the pixel before
            let mut last = [0u8; 3];
            for &p in row {
                let now = rgb(p);
                rows.extend([0, 1, 2].map(|i| now[i].wrapping_sub(last[i])));
                last = now;
            }
        }
    }

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut part = |kind: &[u8; 4], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let from = out.len();
        out.extend(kind);
        out.extend(data);
        let mut crc = Crc::new();
        crc.update(&out[from..]);
        out.extend(crc.sum().to_be_bytes());
    };
    let size = [(w as u32).to_be_bytes(), (h as u32).to_be_bytes()].concat();
    part(b"IHDR", &[&size[..], &[8, if few { 3 } else { 2 }, 0, 0, 0]].concat());
    if few {
        part(b"PLTE", &colours.iter().flat_map(|p| rgb(*p)).collect::<Vec<_>>());
    }
    let mut z = ZlibEncoder::new(Vec::new(), EFFORT);
    part(b"IDAT", &z.write_all(&rows).and_then(|_| z.finish()).unwrap());
    part(b"IEND", b"");
    Some(out)
}

/// Every tag with the text after it. app.js takes pages apart in the same way.
fn tags(page: &str) -> Vec<&str> {
    let mut cuts: Vec<usize> = page.match_indices('<').map(|(at, _)| at).filter(|at| *at > 0).collect();
    cuts.push(page.len());
    cuts.iter().scan(0, |from, &to| Some(&page[std::mem::replace(from, to)..to])).collect()
}

/// What turns one page into the other, to be done in this order: at which tag, how many of them go, and what comes there.
pub fn changes(old: &str, new: &str) -> Value {
    let (a, b) = (tags(old), tags(new));
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[same..].iter().rev().zip(b[same..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (x, y) = (&a[same..a.len() - end], &b[same..b.len() - end]);
    if x.len() != y.len() {
        return json!([[same, x.len(), y.concat()]]);
    }
    // Only texts and marks changed, often in several places.
    x.iter().zip(y).enumerate().filter(|(_, (x, y))| x != y).map(|(i, (_, y))| json!([same + i, 1, y])).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(page: &str, changes: &Value) -> String {
        let mut parts: Vec<String> = tags(page).into_iter().map(str::to_owned).collect();
        for c in changes.as_array().unwrap() {
            let at = c[0].as_u64().unwrap() as usize;
            // An inserted piece may hold several tags, but then it is the only one.
            parts.splice(at..at + c[1].as_u64().unwrap() as usize, [c[2].as_str().unwrap().to_owned()]);
        }
        parts.concat()
    }

    #[test]
    fn changes_lead_to_the_new_page() {
        let old = "<!DOCTYPE html><p>1 min <b>ä</b></p><ul><li>a</li><li>b</li></ul><i>x</i>";
        for (new, count) in [
            (old, 0),
            ("<!DOCTYPE html><p>2 min <b>ä</b></p><ul><li>a</li><li>b</li></ul><i>y</i>", 2),
            ("<!DOCTYPE html><p>1 min <b>ä</b></p><ul><li>a</li><li>new</li><li>b</li></ul><i>x</i>", 1),
            ("<!DOCTYPE html><p>1 min <b>ä</b></p><ul></ul><i>x</i>", 1),
            ("<!DOCTYPE html>", 1),
            ("", 1),
        ] {
            let c = changes(old, new);
            assert_eq!((apply(old, &c).as_str(), c.as_array().unwrap().len()), (new, count));
            assert_eq!(apply(new, &changes(new, old)), old);
        }
    }

    fn bmp(w: i32, h: i32, pixels: &[u16]) -> Vec<u8> {
        let mut b = b"BM".to_vec();
        for n in [0, 7, 66, 40, w, -h, 1 | 16 << 16, 3, 0, 0, 0, 0, 0, 0xF800, 0x07E0, 0x1F] {
            b.extend(n.to_le_bytes());
        }
        b.extend(pixels.iter().flat_map(|p| p.to_le_bytes()));
        b
    }

    /// The pixel data of a PNG, unpacked.
    fn rows(png: &[u8]) -> Vec<u8> {
        let at = png.windows(4).position(|w| w == b"IDAT").unwrap();
        let size = u32::from_be_bytes(png[at - 4..at].try_into().unwrap()) as usize;
        let mut z = flate2::write::ZlibDecoder::new(Vec::new());
        z.write_all(&png[at + 4..at + 4 + size]).unwrap();
        z.finish().unwrap()
    }

    #[test]
    fn pictures_keep_their_colours() {
        let p = png(&bmp(2, 2, &[0xFFFF, 0xF800, 0x0000, 0xF800])).unwrap();
        assert!(p.starts_with(b"\x89PNG") && p[16..26] == [0, 0, 0, 2, 0, 0, 0, 2, 8, 3]);
        assert!(p.windows(13).any(|w| w == b"PLTE\xff\xff\xff\xff\0\0\0\0\0"));
        assert_eq!(rows(&p), [0, 0, 1, 0, 2, 1]);
        // More colours than fit in the list
        let many: Vec<u16> = (0..300).collect();
        let p = png(&bmp(300, 1, &many)).unwrap();
        assert_eq!(p[25], 2);
        assert_eq!(rows(&p)[..10], [1, 0, 0, 0, 0, 0, 8, 0, 0, 8]);
        // Something else, or half of it
        assert!(png(b"BM....\x07\0\0\0picture").is_none() && png(&bmp(300, 1, &many[1..])).is_none());
        assert!(png(&bmp(2, 0, &[])).is_none() && png(&bmp(-1, 1, &[])).is_none());
    }
}
