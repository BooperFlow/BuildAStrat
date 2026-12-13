//! Звук: эффекты и фоновая музыка синтезируются при запуске (без аудиофайлов).
//! Любой код кладёт звук в очередь через `play(Sfx::…)`, оболочка проигрывает
//! его раз в кадр с учётом громкостей из настроек.

use macroquad::audio::{load_sound_from_bytes, play_sound, set_sound_volume, stop_sound, PlaySoundParams, Sound};
use std::cell::RefCell;
use std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sfx {
    Click,
    Build,
    Infra,
    Move,
    Shot,
    Explosion,
    YourTurn,
    EndTurn,
    Error,
    Victory,
    Notify,
    Save,
}

const ALL: [Sfx; 12] = [
    Sfx::Click,
    Sfx::Build,
    Sfx::Infra,
    Sfx::Move,
    Sfx::Shot,
    Sfx::Explosion,
    Sfx::YourTurn,
    Sfx::EndTurn,
    Sfx::Error,
    Sfx::Victory,
    Sfx::Notify,
    Sfx::Save,
];

thread_local! {
    static QUEUE: RefCell<Vec<Sfx>> = const { RefCell::new(Vec::new()) };
}

/// Поставить звук в очередь на этот кадр.
pub fn play(s: Sfx) {
    QUEUE.with(|q| q.borrow_mut().push(s));
}

const SR: f32 = 22050.0;

struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

fn render(secs: f32, f: impl Fn(f32, &mut Noise) -> f32) -> Vec<f32> {
    let mut n = Noise(0x1234_5678);
    (0..(secs * SR) as usize).map(|i| f(i as f32 / SR, &mut n)).collect()
}

fn lowpass(v: &mut [f32], k: f32) {
    let mut y = 0.0;
    for s in v.iter_mut() {
        y += k * (*s - y);
        *s = y;
    }
}

fn bell(t: f32, f: f32, decay: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    ((TAU * f * t).sin() + 0.35 * (TAU * 2.0 * f * t).sin() + 0.12 * (TAU * 3.01 * f * t).sin()) * (-t * decay).exp() * (t * 400.0).min(1.0)
}

fn synth(s: Sfx) -> Vec<f32> {
    match s {
        Sfx::Click => render(0.05, |t, _| (TAU * 1500.0 * t).sin() * (-t * 90.0).exp() * 0.35),
        Sfx::Build => render(0.4, |t, n| {
            let knock = |t: f32| if t < 0.0 { 0.0 } else { (TAU * (120.0 - 60.0 * t) * t).sin() * (-t * 14.0).exp() };
            (knock(t) + 0.7 * knock(t - 0.13)) * 0.6 + n.next() * (-t * 40.0).exp() * 0.2
        }),
        Sfx::Infra => {
            let mut v = render(0.09, |t, n| n.next() * (-t * 45.0).exp() * 0.5 + (TAU * 500.0 * t).sin() * (-t * 60.0).exp() * 0.2);
            lowpass(&mut v, 0.35);
            v
        }
        Sfx::Move => {
            let mut v = render(0.35, |t, n| n.next() * (std::f32::consts::PI * t / 0.35).sin() * 0.7 + (TAU * 70.0 * t).sin() * 0.2 * (std::f32::consts::PI * t / 0.35).sin());
            lowpass(&mut v, 0.06);
            v
        }
        Sfx::Shot => {
            let mut v = render(0.3, |t, n| n.next() * (-t * 22.0).exp() * 0.9 + (TAU * 85.0 * t).sin() * (-t * 18.0).exp() * 0.6);
            lowpass(&mut v, 0.45);
            v
        }
        Sfx::Explosion => {
            let mut v = render(1.1, |t, n| n.next() * (-t * 3.5).exp() + (TAU * 48.0 * t).sin() * (-t * 4.0).exp() * 0.7);
            lowpass(&mut v, 0.08);
            v.iter_mut().for_each(|s| *s *= 1.6);
            v
        }
        Sfx::YourTurn => render(1.0, |t, _| (bell(t, 784.0, 5.0) + bell(t - 0.13, 1046.5, 4.0)) * 0.22),
        Sfx::EndTurn => render(0.5, |t, _| bell(t, 523.25, 7.0) * 0.25),
        Sfx::Error => render(0.18, |t, _| (if (TAU * 160.0 * t).sin() > 0.0 { 1.0 } else { -1.0 }) * 0.12 * (1.0 - t / 0.18)),
        Sfx::Victory => render(2.2, |t, _| {
            [523.25, 659.25, 783.99, 1046.5].iter().enumerate().map(|(i, f)| bell(t - i as f32 * 0.16, *f, 2.2)).sum::<f32>() * 0.18
        }),
        Sfx::Notify => render(0.4, |t, _| (bell(t, 659.25, 9.0) + bell(t - 0.08, 880.0, 9.0)) * 0.18),
        Sfx::Save => render(0.35, |t, _| bell(t, 1174.7, 10.0) * 0.2),
    }
}

/// Спокойный эмбиент: 4 аккорда по 8 с, бесшовная петля 32 с.
fn music() -> Vec<f32> {
    const LEN: f32 = 32.0;
    let q = |f: f32| (f * LEN).round() / LEN; // частоты кратны 1/32 Гц — петля без щелчка
    let chords: [[f32; 3]; 4] = [[220.0, 261.63, 329.63], [174.61, 220.0, 261.63], [130.81, 196.0, 329.63], [196.0, 246.94, 293.66]];
    let chords: Vec<[f32; 3]> = chords.iter().map(|c| [q(c[0]), q(c[1]), q(c[2])]).collect();
    let bass: Vec<f32> = chords.iter().map(|c| q(c[0] / 2.0)).collect();
    let n = (LEN * SR) as usize;
    let mut out = vec![0.0f32; n];
    for (i, s) in out.iter_mut().enumerate() {
        let t = i as f32 / SR;
        let mut v = 0.0;
        for (ci, c) in chords.iter().enumerate() {
            let center = ci as f32 * 8.0 + 4.0;
            let mut d = (t - center).abs();
            d = d.min(LEN - d);
            if d >= 8.0 {
                continue;
            }
            let w = (std::f32::consts::PI * d / 16.0).cos().powi(2);
            let mut pad = 0.0;
            for f in c {
                pad += (TAU * f * t).sin() + 0.4 * (TAU * q(f * 1.004) * t).sin() + 0.15 * (TAU * 2.0 * f * t).sin();
            }
            v += w * (pad * 0.05 + (TAU * bass[ci] * t).sin() * 0.06);
        }
        // тихие «капли» арпеджио раз в секунду
        let beat = t.floor();
        let bt = t - beat;
        let ci = ((beat / 8.0) as usize) % 4;
        let f = chords[ci][(beat as usize * 7) % 3] * 2.0;
        v += bell(bt, f, 3.0) * 0.035;
        *s = v * (0.85 + 0.15 * (TAU * t / LEN * 4.0).sin());
    }
    out
}

fn wav(samples: &[f32]) -> Vec<u8> {
    let data_len = samples.len() as u32 * 2;
    let mut b = Vec::with_capacity(44 + data_len as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data_len).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // моно
    b.extend_from_slice(&(SR as u32).to_le_bytes());
    b.extend_from_slice(&(SR as u32 * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    b
}

pub struct Audio {
    sounds: Vec<(Sfx, Sound)>,
    music: Option<Sound>,
    music_on: bool,
    music_vol: f32,
}

impl Audio {
    pub async fn load() -> Self {
        let mut sounds = Vec::new();
        for s in ALL {
            if let Ok(snd) = load_sound_from_bytes(&wav(&synth(s))).await {
                sounds.push((s, snd));
            }
        }
        let music = load_sound_from_bytes(&wav(&music())).await.ok();
        if std::env::var_os("BUILDASTRAT_AUDIO_DEBUG").is_some() {
            eprintln!("звук: эффектов {}/{}, музыка {}", sounds.len(), ALL.len(), music.is_some());
        }
        Audio { sounds, music, music_on: false, music_vol: -1.0 }
    }

    /// Проиграть накопленные звуки и подстроить музыку.
    pub fn update(&mut self, master: f32, music: f32, sfx: f32) {
        let mut queue = QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut()));
        queue.dedup();
        let mut played: Vec<Sfx> = Vec::new();
        for s in queue {
            if played.contains(&s) {
                continue;
            }
            played.push(s);
            let vol = master * sfx;
            if vol <= 0.0 {
                continue;
            }
            if let Some((_, snd)) = self.sounds.iter().find(|(k, _)| *k == s) {
                play_sound(snd, PlaySoundParams { looped: false, volume: vol });
            }
        }
        let Some(m) = &self.music else { return };
        let target = master * music;
        if target <= 0.001 {
            if self.music_on {
                stop_sound(m);
                self.music_on = false;
            }
        } else if !self.music_on {
            play_sound(m, PlaySoundParams { looped: true, volume: target });
            self.music_on = true;
            self.music_vol = target;
        } else if (self.music_vol - target).abs() > 0.001 {
            set_sound_volume(m, target);
            self.music_vol = target;
        }
    }
}
