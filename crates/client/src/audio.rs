//! Звук: эффекты и музыка синтезируются в игре (без аудиофайлов).
//! Любой код кладёт звук в очередь через `play(Sfx::…)` или `play_gain` (бой на карте —
//! с громкостью по расстоянию до центра экрана; игра зовёт его только для того,
//! что игрок сейчас видит, чтобы звук не выдавал бои в тумане войны).
//! Оболочка проигрывает очередь раз в кадр с громкостями из настроек.
//! Музыка зависит от обстановки (мир, напряжённость, война) и плавно сменяется;
//! дорожки напряжённости и войны синтезируются в фоновом потоке, чтобы не задерживать запуск.

use macroquad::audio::{load_sound_from_bytes, play_sound, set_sound_volume, stop_sound, PlaySoundParams, Sound};
use std::cell::{Cell, RefCell};
use std::f32::consts::{PI, TAU};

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
    /// Винтовочный выстрел.
    Rifle,
    /// Пулемётная очередь.
    MachineGun,
    /// Танковая пушка.
    TankGun,
    /// Артиллерийский выстрел с отдалённым разрывом.
    Artillery,
    /// Корабельное орудие.
    NavalGun,
    /// Зенитный огонь.
    Flak,
    /// Поршневой самолёт.
    Plane,
    /// Реактивный самолёт.
    Jet,
    /// Сирена воздушной/ядерной тревоги.
    Siren,
    /// Тревожный сигнал (голод, нехватка энергии, требует внимания).
    Alarm,
    /// Позывные радио: объявление войны, капитуляция, мир.
    Radio,
}

const ALL: [Sfx; 23] = [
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
    Sfx::Rifle,
    Sfx::MachineGun,
    Sfx::TankGun,
    Sfx::Artillery,
    Sfx::NavalGun,
    Sfx::Flak,
    Sfx::Plane,
    Sfx::Jet,
    Sfx::Siren,
    Sfx::Alarm,
    Sfx::Radio,
];

/// Группа громкости в настройках.
#[derive(Clone, Copy, PartialEq)]
enum Channel {
    Ui,
    Effects,
    Alerts,
}

impl Sfx {
    fn channel(self) -> Channel {
        match self {
            Sfx::Click | Sfx::Save | Sfx::Error | Sfx::Notify | Sfx::EndTurn | Sfx::YourTurn => Channel::Ui,
            Sfx::Siren | Sfx::Alarm | Sfx::Radio => Channel::Alerts,
            _ => Channel::Effects,
        }
    }

    /// Сколько вариантов звука (выбираются по очереди, чтобы повторы не звучали одинаково).
    fn variants(self) -> usize {
        match self {
            Sfx::Shot | Sfx::Explosion | Sfx::Rifle | Sfx::MachineGun | Sfx::TankGun | Sfx::Artillery | Sfx::NavalGun | Sfx::Flak => 3,
            _ => 1,
        }
    }
}

/// Обстановка для музыки.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mood {
    /// Меню и мирное время.
    Peace = 0,
    /// Плохие отношения, ультиматумы, войска у границы.
    Tension = 1,
    /// Идёт война.
    War = 2,
}

thread_local! {
    static QUEUE: RefCell<Vec<(Sfx, f32)>> = const { RefCell::new(Vec::new()) };
    static MOOD: Cell<Mood> = const { Cell::new(Mood::Peace) };
}

/// Поставить звук в очередь на этот кадр.
pub fn play(s: Sfx) {
    play_gain(s, 1.0);
}

/// Звук с дополнительным множителем громкости (бой на карте — по расстоянию).
pub fn play_gain(s: Sfx, gain: f32) {
    if gain > 0.02 {
        QUEUE.with(|q| q.borrow_mut().push((s, gain.min(1.0))));
    }
}

/// Сменить музыку под обстановку (смена плавная).
pub fn set_mood(m: Mood) {
    MOOD.with(|c| c.set(m));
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

fn render_seed(secs: f32, seed: u32, f: impl Fn(f32, &mut Noise) -> f32) -> Vec<f32> {
    let mut n = Noise(0x1234_5678 ^ seed.wrapping_mul(0x9E37_79B9).max(1));
    (0..(secs * SR) as usize).map(|i| f(i as f32 / SR, &mut n)).collect()
}

fn render(secs: f32, f: impl Fn(f32, &mut Noise) -> f32) -> Vec<f32> {
    render_seed(secs, 0, f)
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

/// Хлопок выстрела: шум с резким спадом и низкий «удар»; `p` — высота (вариант).
fn bang(t: f32, n: &mut Noise, decay: f32, thump: f32, p: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    n.next() * (-t * decay).exp() + (TAU * thump * p * t).sin() * (-t * decay * 0.8).exp() * 0.7
}

fn synth(s: Sfx, var: usize) -> Vec<f32> {
    let p = [1.0, 0.91, 1.09][var % 3];
    let seed = var as u32 + 1;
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
            let mut v = render(0.35, |t, n| n.next() * (PI * t / 0.35).sin() * 0.7 + (TAU * 70.0 * t).sin() * 0.2 * (PI * t / 0.35).sin());
            lowpass(&mut v, 0.06);
            v
        }
        Sfx::Shot => {
            let mut v = render_seed(0.3, seed, |t, n| bang(t, n, 22.0, 85.0, p) * 0.9);
            lowpass(&mut v, 0.45);
            v
        }
        Sfx::Explosion => {
            let mut v = render_seed(1.1, seed, |t, n| n.next() * (-t * 3.5).exp() + (TAU * 48.0 * p * t).sin() * (-t * 4.0).exp() * 0.7);
            lowpass(&mut v, 0.08);
            v.iter_mut().for_each(|s| *s *= 1.6);
            v
        }
        Sfx::Rifle => {
            // сухой щелчок и короткое эхо
            let mut v = render_seed(0.45, seed, |t, n| bang(t, n, 45.0, 180.0, p) * 0.7 + bang(t - 0.18, n, 30.0, 150.0, p) * 0.15);
            lowpass(&mut v, 0.6);
            v
        }
        Sfx::MachineGun => {
            let mut v = render_seed(0.7, seed, |t, n| (0..7).map(|k| bang(t - k as f32 * 0.085 * p, n, 55.0, 160.0, p)).sum::<f32>() * 0.4);
            lowpass(&mut v, 0.5);
            v
        }
        Sfx::TankGun => {
            let mut v = render_seed(0.9, seed, |t, n| bang(t, n, 9.0, 60.0, p) + (TAU * 2200.0 * t).sin() * (-t * 30.0).exp() * 0.08);
            lowpass(&mut v, 0.2);
            v.iter_mut().for_each(|s| *s *= 1.3);
            v
        }
        Sfx::Artillery => {
            // выстрел, свист и далёкий разрыв
            let mut v = render_seed(1.6, seed, |t, n| {
                let whistle = if (0.25..0.9).contains(&t) { (TAU * (1400.0 - 900.0 * (t - 0.25)) * p * t).sin() * 0.05 } else { 0.0 };
                bang(t, n, 10.0, 55.0, p) * 0.9 + whistle + bang(t - 0.95, n, 5.0, 40.0, p) * 0.6
            });
            lowpass(&mut v, 0.15);
            v.iter_mut().for_each(|s| *s *= 1.3);
            v
        }
        Sfx::NavalGun => {
            let mut v = render_seed(1.4, seed, |t, n| bang(t, n, 5.0, 38.0, p) * 1.1 + bang(t - 0.12, n, 6.0, 42.0, p) * 0.5);
            lowpass(&mut v, 0.1);
            v.iter_mut().for_each(|s| *s *= 1.4);
            v
        }
        Sfx::Flak => {
            let mut v = render_seed(0.9, seed, |t, n| (0..4).map(|k| bang(t - k as f32 * 0.16 * p, n, 28.0, 110.0, p)).sum::<f32>() * 0.5);
            lowpass(&mut v, 0.35);
            v
        }
        Sfx::Plane => {
            // гул винтового мотора, пролёт: громче в середине
            let mut v = render(2.2, |t, n| {
                let env = (PI * t / 2.2).sin().powi(2);
                let f = 95.0 * (1.0 + 0.04 * (t - 1.1));
                ((TAU * f * t).sin().signum() * 0.25 + (TAU * f * 2.0 * t).sin() * 0.2 + n.next() * 0.15) * env * 0.6
            });
            lowpass(&mut v, 0.12);
            v
        }
        Sfx::Jet => {
            let mut v = render(2.4, |t, n| {
                let env = (PI * t / 2.4).sin().powi(3);
                (n.next() * 0.7 + (TAU * (600.0 - 120.0 * t) * t).sin() * 0.05) * env * 0.7
            });
            lowpass(&mut v, 0.25);
            v
        }
        Sfx::Siren => render(3.0, |t, _| {
            // нарастающий и спадающий вой
            let f = 380.0 + 320.0 * (PI * t / 1.5).sin().abs();
            let ph = 380.0 * t + 320.0 * 1.5 / PI * (1.0 - (PI * t / 1.5).cos());
            let _ = f;
            ((TAU * ph).sin() + 0.3 * (TAU * 2.0 * ph).sin()) * 0.18 * (t * 6.0).min(1.0) * ((3.0 - t) * 3.0).min(1.0)
        }),
        Sfx::Alarm => render(0.7, |t, _| {
            let on = (t * 6.0).fract() < 0.5;
            if on {
                ((TAU * 880.0 * t).sin() + 0.4 * (TAU * 1320.0 * t).sin()) * 0.13
            } else {
                0.0
            }
        }),
        Sfx::Radio => render(1.6, |t, n| {
            // позывные: три ноты сквозь «эфир»
            let notes = [(0.0, 587.33), (0.28, 783.99), (0.56, 659.25), (0.84, 880.0)];
            let tone: f32 = notes.iter().map(|(d, f)| bell(t - d, *f, 5.0)).sum::<f32>() * 0.16;
            tone + n.next() * 0.025 * (1.0 - t / 1.6)
        }),
        Sfx::YourTurn => render(1.0, |t, _| (bell(t, 784.0, 5.0) + bell(t - 0.13, 1046.5, 4.0)) * 0.22),
        Sfx::EndTurn => render(0.5, |t, _| bell(t, 523.25, 7.0) * 0.25),
        Sfx::Error => render(0.18, |t, _| (if (TAU * 160.0 * t).sin() > 0.0 { 1.0 } else { -1.0 }) * 0.12 * (1.0 - t / 0.18)),
        Sfx::Victory => render(2.2, |t, _| [523.25, 659.25, 783.99, 1046.5].iter().enumerate().map(|(i, f)| bell(t - i as f32 * 0.16, *f, 2.2)).sum::<f32>() * 0.18),
        Sfx::Notify => render(0.4, |t, _| (bell(t, 659.25, 9.0) + bell(t - 0.08, 880.0, 9.0)) * 0.18),
        Sfx::Save => render(0.35, |t, _| bell(t, 1174.7, 10.0) * 0.2),
    }
}

/// Музыкальная петля 32 с: 4 аккорда по 8 с; `pulse` — удары (напряжённость), `drums` — барабаны (война).
fn music_loop(chords: [[f32; 3]; 4], arp: f32, pulse: f32, drums: f32) -> Vec<f32> {
    const LEN: f32 = 32.0;
    let q = |f: f32| (f * LEN).round() / LEN; // частоты кратны 1/32 Гц — петля без щелчка
    let chords: Vec<[f32; 3]> = chords.iter().map(|c| [q(c[0]), q(c[1]), q(c[2])]).collect();
    let bass: Vec<f32> = chords.iter().map(|c| q(c[0] / 2.0)).collect();
    let n = (LEN * SR) as usize;
    let mut out = vec![0.0f32; n];
    let mut noise = Noise(0xBEEF);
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
            let w = (PI * d / 16.0).cos().powi(2);
            let mut pad = 0.0;
            for f in c {
                pad += (TAU * f * t).sin() + 0.4 * (TAU * q(f * 1.004) * t).sin() + 0.15 * (TAU * 2.0 * f * t).sin();
            }
            v += w * (pad * 0.05 + (TAU * bass[ci] * t).sin() * 0.06);
        }
        // тихие «капли» арпеджио
        if arp > 0.0 {
            let beat = t.floor();
            let ci = ((beat / 8.0) as usize) % 4;
            let f = chords[ci][(beat as usize * 7) % 3] * 2.0;
            v += bell(t - beat, f, 3.0) * 0.035 * arp;
        }
        // глухие удары, как сердцебиение (раз в 1,6 с — 20 ударов на петлю)
        if pulse > 0.0 {
            let ph = t % 1.6;
            let thump = |x: f32| if x < 0.0 { 0.0 } else { (TAU * 55.0 * x).sin() * (-x * 18.0).exp() };
            v += (thump(ph) + 0.6 * thump(ph - 0.22)) * 0.11 * pulse;
        }
        // военный барабан: дробь на каждую долю, литавры на сильную
        if drums > 0.0 {
            let beat = t % 0.5;
            let nz = noise.next();
            v += nz * (-beat * 35.0).exp() * 0.05 * drums;
            let bar = t % 2.0;
            v += (TAU * 65.0 * bar).sin() * (-bar * 6.0).exp() * 0.12 * drums;
        }
        *s = v * (0.85 + 0.15 * (TAU * t / LEN * 4.0).sin());
    }
    out
}

fn music(m: Mood) -> Vec<f32> {
    match m {
        Mood::Peace => music_loop([[220.0, 261.63, 329.63], [174.61, 220.0, 261.63], [130.81, 196.0, 329.63], [196.0, 246.94, 293.66]], 1.0, 0.0, 0.0),
        // минор, медленно и с глухими ударами
        Mood::Tension => music_loop([[220.0, 261.63, 329.63], [146.83, 174.61, 220.0], [164.81, 207.65, 246.94], [220.0, 261.63, 329.63]], 0.4, 1.0, 0.0),
        // ре минор, марш: барабаны и литавры
        Mood::War => music_loop([[146.83, 174.61, 220.0], [116.54, 146.83, 174.61], [130.81, 164.81, 196.0], [110.0, 138.59, 164.81]], 0.0, 0.3, 1.0),
    }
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

/// Громкости из настроек.
#[derive(Clone, Copy)]
pub struct Volumes {
    pub master: f32,
    pub music: f32,
    pub sfx: f32,
    pub alerts: f32,
    /// Окно неактивно и включено «Без звука в фоне».
    pub muted: bool,
}

/// Следит, активно ли окно (сворачивание и потеря фокуса).
struct Focus {
    sub: usize,
    focused: bool,
}

impl macroquad::miniquad::EventHandler for Focus {
    fn update(&mut self) {}
    fn draw(&mut self) {}
    fn window_minimized_event(&mut self) {
        self.focused = false;
    }
    fn window_restored_event(&mut self) {
        self.focused = true;
    }
}

struct Track {
    sound: Sound,
    playing: bool,
    vol: f32,
}

pub struct Audio {
    sounds: Vec<(Sfx, Vec<Sound>)>,
    next_var: Vec<usize>,
    music: [Option<Track>; 3],
    pending: Option<std::sync::mpsc::Receiver<(Mood, Vec<u8>)>>,
    focus: Focus,
}

impl Audio {
    pub async fn load() -> Self {
        let mut sounds = Vec::new();
        for s in ALL {
            let mut vars = Vec::new();
            for v in 0..s.variants() {
                if let Ok(snd) = load_sound_from_bytes(&wav(&synth(s, v))).await {
                    vars.push(snd);
                }
            }
            if !vars.is_empty() {
                sounds.push((s, vars));
            }
        }
        let peace = load_sound_from_bytes(&wav(&music(Mood::Peace))).await.ok();
        // остальная музыка — в фоне, чтобы не задерживать запуск
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for m in [Mood::Tension, Mood::War] {
                if tx.send((m, wav(&music(m)))).is_err() {
                    return;
                }
            }
        });
        if std::env::var_os("BUILDASTRAT_AUDIO_DEBUG").is_some() {
            eprintln!("звук: эффектов {}/{}, музыка мира {}", sounds.len(), ALL.len(), peace.is_some());
        }
        let focus = Focus { sub: macroquad::input::utils::register_input_subscriber(), focused: true };
        let n = sounds.len();
        Audio {
            sounds,
            next_var: vec![0; n],
            music: [peace.map(|sound| Track { sound, playing: false, vol: 0.0 }), None, None],
            pending: Some(rx),
            focus,
        }
    }

    /// Подгрузить музыку, синтезированную в фоне (вызывается из асинхронного цикла).
    pub async fn poll_loading(&mut self) {
        let Some(rx) = &self.pending else { return };
        let mut done = false;
        let mut got = Vec::new();
        loop {
            match rx.try_recv() {
                Ok(x) => got.push(x),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    done = true;
                    break;
                }
            }
        }
        for (m, bytes) in got {
            if let Ok(sound) = load_sound_from_bytes(&bytes).await {
                self.music[m as usize] = Some(Track { sound, playing: false, vol: 0.0 });
            }
        }
        if done {
            self.pending = None;
        }
    }

    /// Активно ли окно.
    pub fn focused(&mut self) -> bool {
        let sub = self.focus.sub;
        macroquad::input::utils::repeat_all_miniquad_input(&mut self.focus, sub);
        self.focus.focused
    }

    /// Проиграть накопленные звуки и подстроить музыку.
    pub fn update(&mut self, v: Volumes, dt: f32) {
        let queue = QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut()));
        let mute = if v.muted { 0.0 } else { 1.0 };
        // одинаковые звуки за кадр — один раз, с наибольшей громкостью
        let mut played: Vec<(Sfx, f32)> = Vec::new();
        for (s, g) in queue {
            match played.iter_mut().find(|(k, _)| *k == s) {
                Some(p) => p.1 = p.1.max(g),
                None => played.push((s, g)),
            }
        }
        for (s, g) in played {
            let ch = match s.channel() {
                Channel::Ui | Channel::Effects => v.sfx,
                Channel::Alerts => v.alerts,
            };
            let vol = v.master * ch * g * mute;
            if vol <= 0.0 {
                continue;
            }
            if let Some(i) = self.sounds.iter().position(|(k, _)| *k == s) {
                let vars = &self.sounds[i].1;
                let snd = &vars[self.next_var[i] % vars.len()];
                self.next_var[i] = self.next_var[i].wrapping_add(1);
                play_sound(snd, PlaySoundParams { looped: false, volume: vol });
            }
        }
        // музыка: нужная дорожка нарастает, остальные затихают за ~3 с
        let mood = MOOD.with(|c| c.get());
        // пока дорожка не готова, играет мирная
        let want = if self.music[mood as usize].is_some() { mood as usize } else { 0 };
        let target_all = v.master * v.music * mute;
        let step = (dt / 3.0).clamp(0.0, 1.0);
        for (k, tr) in self.music.iter_mut().enumerate() {
            let Some(tr) = tr else { continue };
            let target = if k == want { target_all } else { 0.0 };
            let new = if tr.vol < target { (tr.vol + step * target_all.max(0.05)).min(target) } else { (tr.vol - step * target_all.max(0.05)).max(target) };
            if new <= 0.001 {
                if tr.playing {
                    stop_sound(&tr.sound);
                    tr.playing = false;
                }
                tr.vol = 0.0;
                continue;
            }
            if !tr.playing {
                play_sound(&tr.sound, PlaySoundParams { looped: true, volume: new });
                tr.playing = true;
                tr.vol = new;
            } else if (tr.vol - new).abs() > 0.004 {
                set_sound_volume(&tr.sound, new);
                tr.vol = new;
            }
        }
    }
}
