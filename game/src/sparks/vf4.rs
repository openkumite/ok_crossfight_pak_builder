//! Virtua Fighter 4's dust of a fall: its 64 frames (`DOWN01_YAM`, the display groups `down_kemu01_pat` plays), seven
//! cards each that turn with the camera. The game's data has no pictures of a hit or a guard.
use super::super::*;
use ok_pak_assets::vf4::Model;

const FRAMES: usize = 64;
/// How high the hips are of who is up, and of who lies (`Scenery::touch` of the VF4 pak).
const UP: f32 = 0.45;
const DOWN: f32 = 0.3;

pub(crate) struct Dust {
    pub picture: Arc<gpu::Texture>,
    frames: Vec<Vec<gpu::StaticVertex>>,
    hips: usize,
    falls: Falls,
}

#[derive(Default)]
struct Falls {
    up: bool,
    /// where, and the frame shown
    all: Vec<(Vec3, usize)>,
}

impl Falls {
    fn step(&mut self, hips: Vec3, floor: f32) {
        self.all.iter_mut().for_each(|f| f.1 += 1);
        self.all.retain(|f| f.1 < FRAMES);
        let height = hips.y - floor;
        if height > UP {
            self.up = true;
        } else if height < DOWN && std::mem::take(&mut self.up) {
            self.all.push((hips.with_y(floor), 0));
        }
    }
}

impl Dust {
    /// None: a pack without the effect models.
    pub fn load(r: &Renderer, dir: &Path, joints: impl IntoIterator<Item = impl AsRef<str>>) -> Result<Option<Self>> {
        let file = dir.join("stages/effects/evoef_yam.glb");
        let Some(hips) = joints.into_iter().position(|j| j.as_ref() == "k_kosi").filter(|_| kumite_fs::exists(&file)) else { return Ok(None) };
        let (image, frames) = frames(&kumite_fs::read(&file)?)?;
        let picture = r.texture_smooth_clamped(image.width, image.height, &image.rgba);
        Ok(Some(Self { picture, frames, hips, falls: Falls::default() }))
    }

    pub fn clear(&mut self) {
        self.falls = Falls::default();
    }

    pub fn step(&mut self, pose: &[glam::Mat4], floor: f32) {
        if let Some(hips) = pose.get(self.hips) {
            self.falls.step(hips.w_axis.truncate(), floor);
        }
    }

    pub fn cards(&self, cam: &Camera) -> Vec<gpu::StaticVertex> {
        let right = (cam.target - cam.eye).cross(Vec3::Y).normalize_or(Vec3::X);
        let turn = glam::Mat3::from_cols(right, Vec3::Y, right.cross(Vec3::Y));
        let falls = self.falls.all.iter().filter_map(|&(at, n)| Some((at, self.frames.get(n)?)));
        falls.flat_map(|(at, cards)| cards.iter().map(move |v| gpu::StaticVertex { pos: (at + turn * Vec3::from(v.pos)).to_array(), ..*v })).collect()
    }
}

/// The picture of the fall's dust, and each frame's triangles.
fn frames(glb: &[u8]) -> Result<(Arc<ok_pak_assets::Image>, Vec<Vec<gpu::StaticVertex>>)> {
    let model = Model::from_glb(glb)?;
    let mut frames = vec![vec![]; FRAMES];
    let mut picture = None;
    for p in &model.parts {
        let Some(frame) = p.display.and_then(|g| frames.get_mut(g as usize)) else { continue };
        picture = picture.or_else(|| p.texture.clone());
        for &i in &p.indices {
            let (v, color) = p.vertices.get(i as usize).zip(p.colors.get(i as usize)).context("VF4 dust: a corner past the end")?;
            frame.push(gpu::StaticVertex { pos: v.pos, uv: v.uv, color: *color, cell: [0.; 4], normal: [0.; 4] });
        }
    }
    Ok((picture.context("VF4 dust: no picture")?, frames))
}

#[test]
fn a_fall_raises_dust_once() {
    let mut falls = Falls::default();
    let mut lie = |y: f32, ticks: usize| {
        (0..ticks).for_each(|_| falls.step(Vec3::new(1., 2. + y, 3.), 2.));
        falls.all.clone()
    };
    assert!(lie(0.1, 1).is_empty(), "who already lay has not fallen");
    assert!(lie(0.9, 5).is_empty());
    assert_eq!(lie(0.1, 1), [(Vec3::new(1., 2., 3.), 0)]);
    assert_eq!(lie(0.1, FRAMES - 1), [(Vec3::new(1., 2., 3.), FRAMES - 1)]);
    assert!(lie(0.1, 1).is_empty());
}

#[test]
#[ignore = "requires the converted VF4 assets in OK_VF4"]
fn the_disc_has_every_frame() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("OK_VF4").context("OK_VF4")?);
    let (image, frames) = frames(&std::fs::read(root.join("stages/effects/evoef_yam.glb"))?)?;
    assert_eq!((image.width, image.height), (256, 256));
    assert!(frames.iter().all(|f| f.len() == 7 * 6));
    Ok(())
}
