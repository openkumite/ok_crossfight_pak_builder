//! Mouths that open as loud as their fighter's voice is, for the games whose motions leave them shut.
use anyhow::{Context, Result};
use glam::Mat4;

/// A picture's length.
const RATE: usize = 60;

/// How far open, 0 to 1, in each frame of what is being said.
#[derive(Default)]
pub struct Lips {
    line: Vec<f32>,
    at: usize,
}

impl Lips {
    /// `per_second`: samples, of all channels together.
    pub fn say(&mut self, pcm: impl Iterator<Item = f32>, per_second: usize) {
        let (mut sum, mut n, mut level) = (0., 0, 0f32);
        let frame = (per_second / RATE).max(1);
        (self.line, self.at) = (vec![], 0);
        for x in pcm {
            (sum, n) = (sum + x * x, n + 1);
            if n == frame {
                let heard = (((sum / n as f32).sqrt() - 0.009) * 6.).clamp(0., 1.);
                level += (heard - level) * if heard > level { 0.7 } else { 0.33 };
                self.line.push(level);
                (sum, n) = (0., 0);
            }
        }
    }
    /// A WAV of 16 bits, or a FLAC.
    pub fn read(&mut self, file: &[u8]) -> Result<()> {
        if file.starts_with(b"fLaC") {
            let mut flac = claxon::FlacReader::new(file)?;
            let i = flac.streaminfo();
            let full = (1u32 << (i.bits_per_sample - 1)) as f32;
            let samples = flac.samples().collect::<Result<Vec<_>, _>>()?;
            self.say(samples.into_iter().map(|s| s as f32 / full), (i.sample_rate * i.channels) as usize);
        } else {
            let data = file.windows(4).position(|w| w == b"data").and_then(|at| file.get(at + 8..)).context("no sound in the WAV")?;
            let rate = file.get(28..32).context("short WAV")?.try_into()?;
            self.say(data.as_chunks().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.), u32::from_le_bytes(rate) as usize / 2);
        }
        Ok(())
    }
    /// For this frame.
    pub fn step(&mut self) -> f32 {
        self.at += 1;
        self.line.get(self.at - 1).copied().unwrap_or(0.)
    }
}

/// The joint a chin hangs on, and those that go with it.
#[derive(Default)]
pub struct Jaw {
    pub joints: Vec<usize>,
    pub open: f32,
}

impl Jaw {
    /// Lowers it, in a pose whose head has its face along +Z and its top along +Y.
    pub fn turn(&self, pose: &mut [Mat4]) {
        let Some(hinge) = self.joints.first().and_then(|j| pose.get(*j)).copied().filter(|m| self.open > 0. && m.determinant() != 0.) else { return };
        let by = hinge * Mat4::from_rotation_x(0.22 * self.open) * hinge.inverse();
        for j in &self.joints {
            if let Some(m) = pose.get_mut(*j) {
                *m = by * *m;
            }
        }
    }
}

/// Which joint of the first skin of a GLB has this name.
pub fn joint(glb: &[u8], name: &str) -> Option<usize> {
    let end = 20 + u32::from_le_bytes(glb.get(12..16)?.try_into().ok()?) as usize;
    let j: serde_json::Value = serde_json::from_slice(glb.get(20..end)?).ok()?;
    let nodes = j["nodes"].as_array()?;
    j["skins"][0]["joints"].as_array()?.iter().position(|n| n.as_u64().and_then(|n| nodes.get(n as usize)).is_some_and(|n| n["name"] == name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn a_mouth_is_open_while_its_voice_is_loud() {
        let mut lips = Lips::default();
        // (a tenth of a second of silence, as much of a loud tone, and silence again)
        let wave = |i: usize| if (4800..9600).contains(&i) { (i as f32 * 0.1).sin() * 0.5 } else { 0. };
        lips.say((0..24000).map(wave), 48000);
        let open: Vec<_> = (0..40).map(|_| lips.step()).collect();
        assert!(open[..6].iter().all(|o| *o == 0.) && open[8..12].iter().all(|o| *o > 0.8) && open[24..].iter().all(|o| *o < 0.05), "{open:?}");
        let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\0\0\0\0".to_vec();
        wav.extend((0..24000).flat_map(|i| ((wave(i) * 32767.) as i16).to_le_bytes()));
        lips.read(&wav).unwrap();
        let read: Vec<_> = (0..40).map(|_| lips.step()).collect();
        assert!(read.iter().zip(&open).all(|(a, b)| (a - b).abs() < 0.01), "{read:?}");
    }

    #[test]
    fn a_chin_goes_down_and_leaves_the_head() {
        let head = Mat4::from_translation(Vec3::new(2., 1.6, 0.));
        let mut pose = [head, head, head * Mat4::from_translation(Vec3::Z * 0.1)];
        Jaw { joints: vec![1, 2], open: 1. }.turn(&mut pose);
        assert_eq!(pose[0], head);
        assert!(pose[1].w_axis == head.w_axis && pose[2].w_axis.y < 1.59 && pose[2].w_axis.z > 0.09);
    }
}
