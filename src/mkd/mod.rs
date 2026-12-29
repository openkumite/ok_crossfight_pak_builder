//! Convert just the fighter, shared animation, selection and arena archives, and what its own builder adds to them.
use crate::mkd_catalog::{FIGHTERS, STAGES};
use anyhow::Result;
use ok_converter_common::disc::Disc;
use ok_converter_common::io::Sub;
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
    ok_mk_deception_pak_builder::add(disc.data()?, job, &Sub { inner: out, prefix: "assets".into() }, out)
}
