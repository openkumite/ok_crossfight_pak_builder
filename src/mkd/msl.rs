//! Midway Sound Library. An MS2 directory entry names a sound bank or
//! points to resident PS2 ADPCM. Bank sample descriptors reference MS4
//! streams by byte extent and carry their own stereo interleave sizes.
use super::{wave, History};
use anyhow::{ensure, Context, Result};
use ok_converter_common::disc::Iso;
use ok_pak_common::builder::Vfs;
use std::collections::BTreeMap;

fn word(bytes: &[u8], offset: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(bytes.get(offset..offset + 4).context("short MSL record")?.try_into()?))
}

fn read(iso: &mut Iso, source: (u32, u32), start: u32, len: u32) -> Result<Vec<u8>> {
    ensure!(len <= 8 * 1024 * 1024 && start.checked_add(len).is_some_and(|v| v <= source.1), "invalid MSL extent");
    let skip = start % 2048;
    let mut data = iso.read_file(source.0.checked_add(start / 2048).context("MSL sector")?, len + skip)?;
    ensure!(data.len() == (len + skip) as usize, "short MSL read");
    data.drain(..skip as usize);
    Ok(data)
}

// SPU2 uses low nibble first, signed residuals, and two prior decoded samples.
fn channel(data: &[u8], h: &mut History, dst: &mut Vec<i16>) -> Result<()> {
    const PREDICTORS: [(i32, i32); 5] = [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)];
    ensure!(data.len().is_multiple_of(16), "partial SPU block");
    for b in data.as_chunks::<16>().0.iter() {
        let &(a, c) = PREDICTORS.get(usize::from(b[0] >> 4)).context("invalid SPU predictor")?;
        let shift = b[0] & 15;
        ensure!(shift <= 12, "invalid SPU shift");
        for &v in &b[2..] {
            for n in [v << 4, v & 0xf0] {
                let d = (i32::from(n as i8) << 8) >> shift;
                dst.push(h.push(d + ((a * h.0 + c * h.1 + 32) >> 6)));
            }
        }
        if b[1] & 1 != 0 {
            break;
        }
    }
    Ok(())
}

fn resident(b: &[u8]) -> Result<Vec<u8>> {
    let rate = word(b, 12)?;
    ensure!(word(b, 8)? == 1 && word(b, 16)? as usize + 20 == b.len(), "expected mono MSL sample");
    let mut pcm = vec![];
    channel(&b[20..], &mut History::default(), &mut pcm)?;
    wave(rate, 1, &pcm)
}

fn stereo(data: &[u8], stride: usize, last: usize, dst: &mut Vec<i16>) -> Result<()> {
    // Each 32KiB page contains one left block, one right block and padding.
    // Prediction continues across pages. The final page can use a shorter pair.
    ensure!(data.len().is_multiple_of(32768) && stride > 0 && stride <= 16384 && last <= stride, "bad MS4 layout");
    let mut history = [History::default(), History::default()];
    let mut pair = [vec![], vec![]];
    for (i, page) in data.as_chunks::<32768>().0.iter().enumerate() {
        let n = if i + 1 == data.len() / 32768 && last > 0 { last } else { stride };
        for ch in 0..2 {
            pair[ch].clear();
            channel(&page[ch * n..(ch + 1) * n], &mut history[ch], &mut pair[ch])?;
        }
        ensure!(pair[0].len() == pair[1].len(), "unequal MS4 channels");
        dst.extend(pair[0].iter().zip(&pair[1]).flat_map(|(&l, &r)| [l, r]));
    }
    Ok(())
}

// Select existing events by their order in the bank's command list.
// Each command's delay is relative to the preceding stream in milliseconds.
fn event(b: &[u8], index: usize) -> Result<Vec<(usize, u32)>> {
    let count = word(b, 8)? >> 16;
    ensure!(index < count as usize && count < 1024, "bad MSL event number");
    let events = word(b, 24)? as usize;
    let mut p = word(b, 28)? as usize;
    let mut parts = vec![];
    for i in 0..=index {
        let count = word(b, events + 16 * i + 8)? as usize;
        ensure!(count <= 256, "bad MSL command count");
        if i == index {
            for j in 0..count {
                let at = p + j * 40;
                let id = word(b, at)?;
                if id >> 28 != 2 {
                    continue;
                }
                let n = (word(b, 8)? & 65535) as usize;
                let samples = word(b, 16)? as usize;
                let pos = (0..n).map(|k| samples + 36 * k).find(|&k| word(b, k + 8).ok() == Some(id)).context("missing MS4 sample")?;
                parts.push((pos, word(b, at + 24)?));
            }
        }
        p += count * 40;
    }
    ensure!((1..=4).contains(&parts.len()), "invalid MSL sequence");
    Ok(parts)
}

fn track(iso: &mut Iso, source: (u32, u32), bank: &[u8], index: usize) -> Result<(Vec<u8>, u32)> {
    let parts = event(bank, index)?;
    let rate = word(bank, parts[0].0 + 12)?;
    let mut samples = vec![];
    let mut loop_frame = 0;
    for (p, delay) in parts {
        ensure!(rate == 32000 && word(bank, p + 32)? == 1 && word(bank, p + 12)? == rate, "expected MS4 stream");
        loop_frame += u64::from(delay) * u64::from(rate) / 1000;
        ensure!(loop_frame <= samples.len() as u64 / 2, "MS4 event exceeds its recording");
        samples.truncate(loop_frame as usize * 2);
        let src = read(iso, source, word(bank, p + 16)?, word(bank, p + 20)?)?;
        stereo(&src, word(bank, p + 24)? as usize, word(bank, p + 28)? as usize, &mut samples)?;
    }
    Ok((wave(rate, 2, &samples)?, u32::try_from(loop_frame)?))
}

pub(super) fn convert(iso: &mut Iso, lba: u32, len: u32, out: &dyn Vfs) -> Result<()> {
    let src = (lba, len);
    let header = read(iso, src, 0, 24)?;
    let count = word(&header, 4)? as usize;
    ensure!(word(&header, 0)? == 1 && word(&header, 16)? == len && (2..=65536).contains(&count), "unknown MS2 directory");
    let dir = read(iso, src, 12, word(&header, 8)?)?;
    let mut names = dir.get(count * 12 + 1..).context("MS2 bank names")?.split(|b| *b == 0);
    let mut banks = BTreeMap::new();
    for i in 1..count {
        let tag = word(&dir, 12 * i)?;
        let (offset, size) = (word(&dir, 12 * i + 4)?, word(&dir, 12 * i + 8)?);
        if tag >> 28 == 0 {
            let name = std::str::from_utf8(names.next().context("missing MS2 bank name")?)?;
            banks.insert(name, (offset, size));
        } else if tag == 0x2000_0000 + i as u32 && matches!(i, 3280..=3291 | 3308 | 3310 | 3320) {
            let clip = read(iso, src, offset, size)?;
            out.write(&format!("sfx/{i}.wav"), &resident(&clip).with_context(|| format!("MS2 sample {i}"))?)?;
        }
    }
    let Some(ms4) = iso.find("SNDSPS2/MSLASSET.MS4") else { return Ok(()) };
    let mut loops = BTreeMap::new();
    for (name, index) in [
        ("music_boss_fight", 0),
        ("music_tune_1", 0),
        ("music_tune_2", 1),
        ("music_tune_3", 0),
        ("music_tune_4", 1),
        ("music_tune_5", 3),
        ("music_tune_6", 3),
        ("music_tune_7", 0),
        ("music_tune_8", 0),
        ("music_tune_9", 0),
        ("music_tune_10", 0),
        ("music_tune_11", 1),
        ("music_tune_12", 2),
        ("music_tune_courtyard", 2),
        ("music_tune_deadpool", 1),
        ("music_tune_forest", 1),
        ("music_tune_portal", 1),
        ("music_tune_yin_yang", 0),
    ] {
        let Some(&(offset, size)) = banks.get(format!("{name}.mst").as_str()) else { continue };
        let bank = read(iso, src, offset, size)?;
        let (pcm, at) = track(iso, ms4, &bank, index).with_context(|| format!("{name} event {index}"))?;
        loops.insert(name, at);
        out.write(&format!("music/{name}.wav"), &pcm)?;
    }
    out.write("music/loops.json", &serde_json::to_vec(&loops)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spu_nibbles_prediction_and_end_flags() -> Result<()> {
        let mut blocks = [0u8; 48];
        blocks[0] = 12;
        blocks[2] = 0xf8;
        blocks[15] = 0x70;
        blocks[16] = 0x1c;
        blocks[17] = 1;
        blocks[32] = 0x80; // Would be an invalid predictor after the stop flag.
        let mut pcm = vec![];
        channel(&blocks, &mut History::default(), &mut pcm)?;
        assert_eq!(pcm.len(), 56);
        assert_eq!(&pcm[..2], &[-8, -1]);
        assert_eq!(&pcm[27..29], &[7, 7]);
        assert!(channel(&blocks[32..], &mut History::default(), &mut pcm).is_err());
        assert!(channel(&blocks[..15], &mut History::default(), &mut pcm).is_err());
        Ok(())
    }

    #[test]
    fn stereo_short_tail_skips_padding() -> Result<()> {
        let mut pages = vec![0; 65536];
        for (offset, value) in [(0, 1), (32, 2), (32768, 3), (32784, 4)] {
            pages[offset] = 12;
            pages[offset + 2] = value;
        }
        let mut pcm = vec![];
        stereo(&pages, 32, 16, &mut pcm)?;
        assert_eq!(pcm.len(), 3 * 28 * 2);
        assert_eq!(&pcm[..2], &[1, 2]);
        assert_eq!(&pcm[112..114], &[3, 4]);
        assert!(stereo(&pages, 32, 48, &mut pcm).is_err());
        Ok(())
    }
}
