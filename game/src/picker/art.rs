//! Optional selector art from installed packs. Only pages that have been
//! displayed own GPU textures. The small ones outlive the matches: hundreds take seconds.
use egui::{ColorImage, TextureHandle, TextureOptions};
use image::RgbaImage;
use kumite_sdk::gpu::{Renderer, Texture};
use std::{collections::HashMap, path::Path, sync::Arc};
#[derive(Default)]
pub(super) struct Art {
    pub preview: Option<Box<crate::preview::Preview>>,
    pub figures: crate::figure::Stands,
    cache: HashMap<String, Option<TextureHandle>>,
    versus: Option<Vec<u8>>,
    /// The large ones behind the fighters while a match loads, and how wide they are for their height.
    wide: HashMap<String, Option<(Arc<Texture>, f32)>>,
}
fn png(dir: &Path, name: &str) -> Option<RgbaImage> {
    let bytes = kumite_fs::read(&dir.join(name)).ok()?;
    image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).ok().map(|image| image.into_rgba8())
}
/// Soulcalibur II's tile of a fighter in the first costume: interface record 5, bank 2, by the fighter's place.
fn soulcalibur(base: &Path, fighter: usize) -> Option<RgbaImage> {
    const FIRST: [usize; 24] = [0, 3, 6, 9, 11, 14, 17, 20, 22, 25, 27, 30, 34, 36, 39, 42, 47, 49, 45, 33, 53, 59, 65, 51];
    let bytes = kumite_fs::read(&base.join("olk/2-5.bin")).ok()?;
    let bank = ok_soulcalibur2_converter::texture::textures(ok_soulcalibur2_converter::archive::sections(&bytes).get(2)?).ok()?;
    let t = bank.iter().find(|t| Some(&t.index) == FIRST.get(fighter))?;
    RgbaImage::from_raw(t.w, t.h, t.decode())
}
fn tim(bytes: &[u8]) -> Option<RgbaImage> {
    let word = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    if word(0)? != 16 {
        return None;
    }
    let indexed = match word(4)? {
        9 => true,
        2 => false,
        _ => return None,
    };
    let pos = if indexed { 8 + usize::from(word(8)?) } else { 8 };
    let w = u32::from(word(pos + 8)?) * if indexed { 2 } else { 1 };
    let h = u32::from(word(pos + 10)?);
    let pixels = w.checked_mul(h)? as usize;
    let data = bytes.get(pos + 12..)?;
    if w == 0 || h == 0 || w > 1024 || h > 1024 || data.len() < pixels * if indexed { 1 } else { 2 } {
        return None;
    }
    let mut rgba = Vec::with_capacity(pixels * 4);
    for (i, &b) in data.iter().take(pixels).enumerate() {
        let c = word(if indexed { 20 + usize::from(b) * 2 } else { pos + 12 + i * 2 })?;
        rgba.extend([0, 5, 10].map(|shift| (((c >> shift) & 31) * 255 / 31) as u8));
        rgba.push(if c == 0 { 0 } else { 255 })
    }
    RgbaImage::from_raw(w, h, rgba)
}
#[derive(serde::Deserialize)]
struct Sprite {
    src: [f32; 4],
    dst: [i32; 4],
    hflip: bool,
    vflip: bool,
}
fn virtua(dir: &Path, code: &str, alt: bool) -> Option<RgbaImage> {
    let code = match code {
        "JAK" => "jac".into(),
        "SHN" => "shu".into(),
        "BOZ" => "lei".into(),
        "BLK" => "van".into(),
        "JDK" => "goh".into(),
        "MUE" => "bra".into(),
        _ => code.to_lowercase(),
    };
    let key = format!("ui/sel_cha/sel_cha_{code}_{}p", if alt { 2 } else { 1 });
    let raw = png(dir, &format!("{key}.png"))?;
    let info: serde_json::Value = serde_json::from_slice(&kumite_fs::read(&dir.join(format!("{key}.json"))).ok()?).ok()?;
    let parts: Vec<Sprite> = serde_json::from_value(info["frames"][0]["sprites"].clone()).ok()?;
    let bounds = |k: usize| {
        let min = parts.iter().map(|p| p.dst[k]).min()?;
        let size = parts.iter().map(|p| p.dst[k + 2]).max()?.checked_sub(min)?;
        (1..=1024).contains(&size).then_some((min, size as u32))
    };
    let (left, w) = bounds(0)?;
    let (top, h) = bounds(1)?;
    let mut canvas = RgbaImage::new(w, h);
    for Sprite { src, dst: [dx, dy, _, _], hflip, vflip } in parts {
        let [x, y, r, b] = src.map(|n| n as i32);
        if x < 0 || y < 0 || r <= x || b <= y || r as u32 > raw.width() || b as u32 > raw.height() {
            return None;
        }
        for j in 0..b - y {
            for i in 0..r - x {
                let pixel = *raw.get_pixel((if hflip { r - 1 - i } else { x + i }) as u32, (if vflip { b - 1 - j } else { y + j }) as u32);
                if pixel[3] > 0 {
                    *canvas.get_pixel_mut_checked(dx.checked_sub(left)?.checked_add(i)? as u32, dy.checked_sub(top)?.checked_add(j)? as u32)? = pixel;
                }
            }
        }
    }
    Some(canvas)
}
// VERSUS.TI packs faces in the game's character order. The converted
// manifest can be sorted differently, so match the selected fighter code.
fn br3_face(code: &str) -> Option<usize> {
    const FACES: [&str; 14] = ["YUG", "ALI", "LON", "MAR", "SHU", "BUS", "JEN", "BAK", "ULI", "GAD", "STU", "RON", "MBA", "URA"];
    FACES.iter().position(|&c| c == code).map(|i| i + 7)
}
/// An arena's picture on its game's own page.
fn arena(root: &Path, key: &str) -> Option<RgbaImage> {
    if let Some(id) = key.strip_prefix("mkd:") {
        let (_, card, _, _) = crate::mkd_catalog::STAGES.iter().find(|s| s.0 == id)?;
        png(&root.join("packs/mkd/assets"), &format!("pselect/bgs_{card}.png"))
    } else if let Some(id) = key.strip_prefix("lastbronx:") {
        crate::lastbronx::arena_card(&root.join("packs/lastbronx"), id)
    } else if let Some((kind, id)) = key.split_once(':')
        && let Some(pack) = crate::Title::from_kind(kind).and_then(crate::native::of)
    {
        pack.arena_card(&root.join("packs").join(kind), id)
    } else if let Some(id) = key.strip_prefix("tobal2:") {
        crate::tobal2::arena_card(&root.join("packs/tobal2"), id.parse().ok()?).ok()
    } else if let Some(code) = key.strip_prefix("vf4:") {
        let file = if let Some(old) = code.strip_suffix("_OLD") {
            format!("old_{}", if old == "GDN" { "han".into() } else { old.to_lowercase() })
        } else if code.starts_with("TRA") {
            "tra".into()
        } else if code.starts_with("VF1_") {
            "vf1".into()
        } else {
            code.to_lowercase()
        };
        png(root, &format!("packs/vf4/assets/ui/scroll/_sel_st_bak_{file}.png"))
    } else if let Some(num) = key.strip_prefix("t4:").and_then(|n| n.parse::<usize>().ok()).and_then(|n| n.checked_sub(200)) {
        png(root, &format!("packs/t4/assets/pictures/t4/select_{num:02}_0.png"))
    } else {
        None
    }
}
impl Art {
    /// A match begins: only the small pictures stay.
    pub fn rest(&mut self) {
        let mut cache = std::mem::take(&mut self.cache);
        cache.retain(|k, _| k.contains('#'));
        *self = Self { cache, ..Default::default() };
    }
    fn fighter(&mut self, root: &Path, key: &str, index: usize, alt: bool) -> Option<RgbaImage> {
        let mut fields = key.split(':');
        let id = fields.next()?;
        let code = fields.next()?;
        let base = root.join("packs").join(id);
        let dir = base.join("assets");
        match id {
            "mkd" => {
                let (slot, (_, portrait, _)) = crate::mkd_catalog::FIGHTERS.iter().enumerate().find(|(_, f)| f.0 == code)?;
                if alt {
                    let suffix = if slot == 0 { String::new() } else { format!("_{}", slot + 1) };
                    return png(&dir, &format!("pselect/body_alt{suffix}.png"));
                }
                png(&dir, &format!("pselect/head_{portrait}.png"))
            }
            "lastbronx" => crate::lastbronx::portrait(&base, code),
            "tobal2" => crate::tobal2::portrait(&base, code.parse().ok()?, fields.next() == Some("2")).ok(),
            "t3" => {
                let f = format!("pictures/portraits/{:02}.png", code.parse::<usize>().ok()?);
                png(&dir, &f).or_else(|| png(root, &f))
            }
            "ttt" => {
                let n = [174, 164, 166, 161, 181, 170, 154, 167, 151, 157, 158, 162, 149, 153, 172, 169, 156, 176, 146, 160, 171, 155, 175, 168, 180, 165, 143, 152, 163, 150, 159, 148, 147, 179]
                    .get(code.parse::<usize>().ok()?)?;
                png(&dir, &format!("pictures/{n}_000.png"))
            }
            "t4" => png(&dir, &format!("t4/front/portraits_{index:02}.png")),
            "vf4" => virtua(&dir, code, alt).or_else(|| virtua(&dir, code, false)),
            "doa2" => {
                let n = [5, 13, 0, 1, 2, 3, 4, 6, 7, 8, 9, 12, 17, 24].get(index)?;
                png(&dir, &format!("hud/chr{n}_8_9.png"))
            }
            "br1" => {
                let n = match code {
                    "MIT" => 4,
                    "FOX" => 3,
                    "GRE" => 7,
                    "URI" => 10,
                    _ => return None,
                };
                tim(&kumite_fs::read(&base.join(format!("pictures/ART0/ART0{n:02}.TIM"))).ok()?)
            }
            "br2" => tim(&kumite_fs::read(&base.join(format!("engine/cmn/SB{index:02X}.DAT"))).ok()?),
            "br3" => {
                let n = br3_face(code)?;
                if self.versus.is_none() {
                    self.versus = Some(kumite_fs::read(&base.join("game/image00/ISSHIKI/VERSUS.TI")).ok()?)
                }
                let im = ok_pak_assets::console::formats::br3_ti::decode(self.versus.as_ref()?, n)?;
                RgbaImage::from_raw(im.width, im.height, im.rgba)
            }
            "sc2" => soulcalibur(&base, code.parse().ok()?),
            _ => crate::native::of(crate::Title::from_kind(id)?)?.portrait(&base, code, fields.next().and_then(|n| n.parse().ok()).unwrap_or(1)),
        }
    }
    /// A picture as the renderer has it: a fighter's, by his `index`, or an arena's.
    pub fn wide(&mut self, r: &Renderer, root: &Path, key: &str, index: Option<usize>) -> Option<(Arc<Texture>, f32)> {
        if let Some(t) = self.wide.get(key) {
            return t.clone();
        }
        let image = match index {
            Some(i) => self.fighter(root, key, i, false),
            None => arena(root, key),
        };
        let texture = image.map(|m| (r.texture_smooth_clamped(m.width(), m.height(), m.as_raw()), m.width() as f32 / m.height() as f32));
        self.wide.insert(key.into(), texture.clone());
        texture
    }
    /// A fighter's picture for a cell `side` pixels wide. `new`: so many more may be read for this picture (hundreds take seconds).
    /// `index`: the fighter's. None: an arena's picture.
    pub fn thumb(&mut self, ctx: &egui::Context, root: &Path, key: &str, index: Option<usize>, side: u32, new: &mut usize) -> Option<TextureHandle> {
        let id = format!("{key}#{side}");
        if let Some(img) = self.cache.get(&id) {
            return img.clone();
        }
        *new = new.checked_sub(1)?;
        let texture = index.map_or_else(|| arena(root, key), |i| self.fighter(root, key, i, false)).map(|img| {
            let k = (side as f32 / img.width().min(img.height()).max(1) as f32).min(1.);
            let [w, h] = [img.width(), img.height()].map(|n| ((n as f32 * k).round() as u32).max(1));
            let img = image::imageops::thumbnail(&img, w, h);
            ctx.load_texture(&id, ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw()), TextureOptions::LINEAR)
        });
        self.cache.insert(id, texture.clone());
        texture
    }
    pub fn load(&mut self, ctx: &egui::Context, root: &Path, key: &str, slot: Option<(usize, bool)>) -> Option<TextureHandle> {
        let alt = slot.is_some_and(|(_, v)| v) && (key.starts_with("vf4:") || key.starts_with("mkd:"));
        let id = if alt { format!("{key}+") } else { key.into() };
        if let Some(img) = self.cache.get(&id) {
            return img.clone();
        }
        let image = if let Some((i, _)) = slot { self.fighter(root, key, i, alt) } else { arena(root, key) };
        let texture = image.map(|img| ctx.load_texture(&id, ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw()), TextureOptions::LINEAR));
        self.cache.insert(id, texture.clone());
        texture
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn br3_faces_follow_fighter_codes() {
        for (code, slot) in [("URA", 20), ("SHU", 11), ("STU", 17), ("RON", 18), ("MBA", 19)] {
            assert_eq!(super::br3_face(code), Some(slot));
        }
        assert_eq!(super::br3_face("???"), None);
    }
}
