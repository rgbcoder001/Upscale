//! Dolby Vision and HDR10+ through an upscale. Both describe the picture scene by scene or frame
//! by frame, and none of that survives the pipe through the upscaler. It is read from the source
//! first and put back while encoding:
//!
//! * Dolby Vision goes onto a tiny stand-in video with one frame per film frame, which ffmpeg
//!   reads next to the upscaled picture ([`crate::cmd::ffmpeg_svt_args`]).
//! * HDR10+ is written into the finished AV1 stream here: the block HEVC carries (ITU-T T.35) is
//!   the same one AV1 does.

use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::analyze::Crop;

/// The stand-in's frame rate and size. Only its frame numbers matter.
pub const STAND_IN_FPS: f64 = 24.0;

/// A film's scene-by-scene HDR information, ready for its encode.
#[derive(Debug, Clone, Default)]
pub struct Dynamic {
    /// The stand-in video with Dolby Vision.
    pub dolby: Option<PathBuf>,
    /// The HDR10+ block of each frame.
    pub plus: Option<Vec<Vec<u8>>>,
    /// The encode's frame rate as a fraction, e.g. `24000/1001`.
    pub rate: String,
}

/// The stand-in for a piece that starts at frame `from`, as ffmpeg takes it.
#[derive(Debug, Clone, Copy)]
pub struct StandIn<'a> {
    pub file: &'a Path,
    pub from: u64,
    pub rate: &'a str,
    pub size: (u32, u32),
}

impl Dynamic {
    pub fn stand_in(&self, from: u64, size: (u32, u32)) -> Option<StandIn<'_>> {
        self.dolby.as_deref().map(|file| StandIn {
            file,
            from,
            rate: &self.rate,
            size,
        })
    }
}

/// The black bars Dolby Vision knows about (`dovi_tool export -d level5=…`), for a picture that
/// had `crop` cut off and then grew by `scale` (width, height).
pub fn fit_active_area(mut edits: Value, crop: Crop, scale: (f64, f64)) -> Value {
    let presets = edits
        .pointer_mut("/active_area/presets")
        .and_then(Value::as_array_mut);
    for p in presets.into_iter().flatten() {
        for (side, cut, by) in [
            ("left", crop.l, scale.0),
            ("right", crop.r, scale.0),
            ("top", crop.t, scale.1),
            ("bottom", crop.b, scale.1),
        ] {
            let was = p.get(side).and_then(Value::as_u64).unwrap_or(0);
            let now = (was.saturating_sub(cut as u64) as f64 * by).round() as u64;
            p[side] = json!(now);
        }
    }
    edits
}

/// `Frames: N` from `dovi_tool info -s`.
pub fn rpu_frames(info: &str) -> Option<u64> {
    info.lines()
        .find_map(|l| l.trim().strip_prefix("Frames:"))
        .and_then(|n| n.trim().parse().ok())
}

/// Country, provider, provider code and application of an HDR10+ block.
const HDR10_PLUS: [u8; 6] = [0xB5, 0x00, 0x3C, 0x00, 0x01, 0x04];

/// The HDR10+ blocks of an HEVC stream (Annex B) whose frames are in the order they are shown.
pub fn hdr10_plus_blocks(hevc: &[u8]) -> Vec<Vec<u8>> {
    let starts: Vec<usize> = hevc
        .windows(3)
        .enumerate()
        .filter(|(_, w)| *w == [0, 0, 1])
        .map(|(i, _)| i + 3)
        .collect();
    let mut found = Vec::new();
    for (k, &from) in starts.iter().enumerate() {
        const PREFIX_SEI: u8 = 39;
        if hevc.get(from).is_none_or(|b| (b >> 1) & 0x3F != PREFIX_SEI) {
            continue;
        }
        let to = starts.get(k + 1).map_or(hevc.len(), |n| n - 3);
        // Two header bytes; then a 3 after two zeros is only there to break up start codes
        let mut sei = Vec::with_capacity(to - from);
        let mut zeros = 0;
        for &b in hevc.get(from + 2..to).unwrap_or_default() {
            if zeros >= 2 && b == 3 {
                zeros = 0;
                continue;
            }
            zeros = if b == 0 { zeros + 1 } else { 0 };
            sei.push(b);
        }
        let mut at = 0;
        // The last byte is the stop bit
        while at + 2 < sei.len() {
            let mut number = || {
                let mut n = 0usize;
                while let Some(&b) = sei.get(at) {
                    at += 1;
                    n += b as usize;
                    if b != 0xFF {
                        break;
                    }
                }
                n
            };
            let (kind, size) = (number(), number());
            let Some(body) = sei.get(at..at + size) else {
                break;
            };
            const T35: usize = 4;
            if kind == T35 && body.starts_with(&HDR10_PLUS) {
                found.push(body.to_vec());
            }
            at += size;
        }
    }
    found
}

fn leb128(mut n: usize) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let low = (n & 0x7F) as u8;
        n >>= 7;
        out.push(if n > 0 { low | 0x80 } else { low });
        if n == 0 {
            return out;
        }
    }
}

fn read_leb128(b: &[u8]) -> Option<(usize, usize)> {
    let mut n = 0;
    for (i, &x) in b.iter().take(8).enumerate() {
        n |= ((x & 0x7F) as usize) << (7 * i);
        if x & 0x80 == 0 {
            return Some((n, i + 1));
        }
    }
    None
}

/// An AV1 metadata OBU with this T.35 block.
fn metadata_obu(t35: &[u8]) -> Vec<u8> {
    const METADATA_WITH_SIZE: u8 = 5 << 3 | 2;
    const ITUT_T35: u8 = 4;
    const STOP_BIT: u8 = 0x80;
    let mut obu = vec![METADATA_WITH_SIZE];
    obu.extend(leb128(t35.len() + 2));
    obu.push(ITUT_T35);
    obu.extend(t35);
    obu.push(STOP_BIT);
    obu
}

/// Where metadata goes in one shown frame's data: after its delimiter and sequence header.
fn metadata_place(unit: &[u8]) -> Option<usize> {
    let mut at = 0;
    while let Some(&head) = unit.get(at) {
        let kind = (head >> 3) & 0xF;
        // 1: sequence header, 2: temporal delimiter
        if !matches!(kind, 1 | 2) {
            return Some(at);
        }
        if head & 2 == 0 {
            return None;
        }
        let body = at + 1 + ((head >> 2) & 1) as usize;
        let (size, len) = read_leb128(unit.get(body..)?)?;
        at = body + len + size;
    }
    None
}

fn bad(what: &str) -> std::io::Error {
    std::io::Error::other(format!("HDR10+ can't be added: {what}"))
}

/// Puts the HDR10+ blocks, one per shown frame, into the AV1 of an IVF file.
pub fn add_hdr10_plus(ivf: &Path, blocks: &[Vec<u8>]) -> std::io::Result<()> {
    let new = ivf.with_extension("plus");
    let mut from = BufReader::new(std::fs::File::open(ivf)?);
    let mut to = BufWriter::new(std::fs::File::create(&new)?);
    let mut head = [0; 32];
    from.read_exact(&mut head)?;
    if &head[..4] != b"DKIF" {
        return Err(bad("not an IVF file"));
    }
    to.write_all(&head)?;
    let mut frame = [0; 12];
    let mut n = 0;
    loop {
        match from.read_exact(&mut frame) {
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            r => r?,
        }
        let size = u32::from_le_bytes(frame[..4].try_into().expect("4 bytes"));
        let mut unit = vec![0; size as usize];
        from.read_exact(&mut unit)?;
        let block = blocks
            .get(n)
            .ok_or_else(|| bad("more frames than blocks"))?;
        let place = metadata_place(&unit).ok_or_else(|| bad("a frame without a picture"))?;
        let obu = metadata_obu(block);
        frame[..4].copy_from_slice(&(size + obu.len() as u32).to_le_bytes());
        to.write_all(&frame)?;
        to.write_all(&unit[..place])?;
        to.write_all(&obu)?;
        to.write_all(&unit[place..])?;
        n += 1;
    }
    to.flush()?;
    drop((from, to));
    std::fs::rename(&new, ivf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_bars_follow_the_crop_and_the_size() {
        let edits = json!({ "active_area": { "crop": true, "presets": [
            { "id": 0, "left": 0, "right": 0, "top": 140, "bottom": 140 },
            { "id": 1, "left": 240, "right": 240, "top": 0, "bottom": 0 }], "edits": { "0-95": 0 } } });
        let areas = |v: &Value| -> Vec<[u64; 4]> {
            v["active_area"]["presets"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| ["left", "right", "top", "bottom"].map(|s| p[s].as_u64().unwrap()))
                .collect()
        };
        let same = fit_active_area(edits.clone(), Crop::default(), (2.0, 2.0));
        assert_eq!(areas(&same), [[0, 0, 280, 280], [480, 480, 0, 0]]);
        assert_eq!(same["active_area"]["edits"], json!({ "0-95": 0 }));
        let bars = Crop {
            l: 0,
            r: 0,
            t: 140,
            b: 138,
        };
        let cut = fit_active_area(edits, bars, (2.0, 2.0));
        assert_eq!(areas(&cut), [[0, 0, 0, 4], [480, 480, 0, 0]]);
        assert_eq!(fit_active_area(json!({}), bars, (2.0, 2.0)), json!({}));
    }

    #[test]
    fn counts_the_frames_of_an_rpu() {
        assert_eq!(rpu_frames("Summary:\n  Frames: 96\n  Profile: 8"), Some(96));
        assert_eq!(rpu_frames("Invalid RPU"), None);
    }

    #[test]
    fn finds_hdr10_plus_in_hevc() {
        // A T.35 block with a zero run, which the stream breaks up with a 3
        let mut nal = vec![39 << 1, 1, 4, 9];
        nal.extend([0xB5, 0, 0x3C, 0, 1, 4, 0, 0, 3, 1]);
        let mut hevc = vec![0, 0, 0, 1, 1 << 1, 1, 77, 0, 0, 1];
        hevc.extend(&nal);
        hevc.extend([0x80, 0, 0, 1, 39 << 1, 1, 5, 2, 9, 9, 0x80]);
        assert_eq!(
            hdr10_plus_blocks(&hevc),
            [[0xB5, 0, 0x3C, 0, 1, 4, 0, 0, 1]]
        );
        assert!(hdr10_plus_blocks(&[]).is_empty());
    }

    #[test]
    fn long_sizes() {
        for n in [0, 5, 127, 128, 300, 70000] {
            let b = leb128(n);
            assert_eq!(read_leb128(&b), Some((n, b.len())));
        }
    }

    #[test]
    fn metadata_goes_before_the_picture() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.ivf");
        // Delimiter, sequence header of 2 bytes, picture; then a delimiter and a picture
        let units: [&[u8]; 2] = [
            &[0x12, 0, 0x0A, 2, 7, 7, 0x32, 1, 9],
            &[0x12, 0, 0x32, 1, 8],
        ];
        let write = |units: &[Vec<u8>]| {
            let mut f = b"DKIF".to_vec();
            f.resize(32, 0);
            for (i, u) in units.iter().enumerate() {
                f.extend((u.len() as u32).to_le_bytes());
                f.extend((i as u64).to_le_bytes());
                f.extend(u);
            }
            f
        };
        std::fs::write(&file, write(&units.map(<[u8]>::to_vec))).unwrap();
        add_hdr10_plus(&file, &[vec![1, 2], vec![3]]).unwrap();
        let want = write(&[
            vec![0x12, 0, 0x0A, 2, 7, 7, 0x2A, 4, 4, 1, 2, 0x80, 0x32, 1, 9],
            vec![0x12, 0, 0x2A, 3, 4, 3, 0x80, 0x32, 1, 8],
        ]);
        assert_eq!(std::fs::read(&file).unwrap(), want);
        assert!(
            add_hdr10_plus(&file, &[vec![1]]).is_err(),
            "a block is missing"
        );
        assert_eq!(std::fs::read(&file).unwrap(), want, "left as it was");
    }
}
