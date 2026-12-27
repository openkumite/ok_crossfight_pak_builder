//! Convert just the fighter, shared animation, selection and arena archives.
//! Match audio is adapted from ok_mk_deception_pak_builder v0.4.0 (MIT).
mod msl;
use crate::mkd_catalog::{FIGHTERS, STAGES};
use anyhow::{ensure, Result};
use ok_converter_common::disc::{Disc, Iso};
use ok_pak_common::builder::{Input, InputKind, Job, Vfs};

pub const DISC: Input = Input {
    id: "mkd",
    name: "Mortal Kombat: Deception",
    about: "PlayStation 2, USA (SLUS-20881).",
    choose: "Choose the disc image (.chd, .iso, .cue with its .bin files, or an archive of it).",
    required: false,
    kind: InputKind::Image,
    types: &[],
    bytes: 550_000_000,
    optional: &[],
};

pub fn convert(disc: &Disc, job: &Job, out: &dyn Vfs) -> Result<()> {
    let mut archives = vec!["pselect".to_string(), "misc_anims_list".to_string()];
    for (id, _, _) in FIGHTERS {
        archives.extend([id.to_owned(), format!("{id}_alt")]);
    }
    archives.extend(STAGES.map(|s| s.0.to_owned()));
    let only = archives.iter().map(String::as_str).collect::<Vec<_>>();
    // The converter writes concurrently. Move its completed tree to the pak in sorted order.
    let folder = job.folder("others/packs/mkd");
    ok_mk_deception_converter::pack::convert(&job.ctx(&folder), disc.data()?, &only)?;
    let mut iso = Iso::open(disc.data()?)?;
    if let Some((lba, len)) = iso.find("SNDSPS2/MSLASSET.MS2") {
        (job.log)("[mkd] Reading the arena music and combat sounds");
        msl::convert(&mut iso, lba, len, out)?;
    }
    Ok(())
}

#[derive(Default)]
struct History(i32, i32);
impl History {
    fn push(&mut self, x: i32) -> i16 {
        self.1 = self.0;
        self.0 = x.clamp(-32768, 32767);
        self.0 as i16
    }
}

fn wave(rate: u32, channels: u16, samples: &[i16]) -> Result<Vec<u8>> {
    ensure!((8000..=96000).contains(&rate) && (1..=2).contains(&channels) && !samples.is_empty() && samples.len().is_multiple_of(channels as usize), "invalid PCM");
    let bytes = u32::try_from(samples.len() * 2)?;
    let mut wav = Vec::with_capacity(bytes as usize + 44);
    wav.extend(b"RIFF");
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0");
    wav.extend(channels.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * u32::from(channels) * 2).to_le_bytes());
    wav.extend((channels * 2).to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    wav.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    Ok(wav)
}
