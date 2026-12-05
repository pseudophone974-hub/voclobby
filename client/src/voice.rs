//! Voix intégrée : capture du micro (envoyée au serveur) et lecture des voix des autres,
//! chaque voix étant réglée en volume selon la distance dans le lobby.
//!
//! Format sur le réseau : PCM 16 bits mono, 16 000 Hz, trames de 20 ms (320 échantillons).

use crate::net::NetCmd;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

pub const RATE: u32 = 16_000;
pub const FRAME: usize = 320;
const MAX_BUF: usize = RATE as usize / 2; // 500 ms max en attente
const START_BUF: usize = FRAME * 3; // 60 ms avant de commencer à lire

#[derive(Default)]
struct PeerBuf {
    q: VecDeque<i16>,
    gain: f32,
    started: bool,
    prev: f32,
    cur: f32,
    frac: f32,
}

type Peers = Arc<Mutex<HashMap<String, PeerBuf>>>;

pub struct Voice {
    peers: Peers,
    mic_level: Arc<AtomicU32>,
    mic_active: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    _input: Option<cpal::Stream>,
    _output: Option<cpal::Stream>,
    pub status: String,
}

impl Voice {
    pub fn new(tx: Sender<NetCmd>, mic_gain: f32) -> Voice {
        let peers: Peers = Arc::new(Mutex::new(HashMap::new()));
        let mic_level = Arc::new(AtomicU32::new(0));
        let mic_active = Arc::new(AtomicBool::new(false));
        let muted = Arc::new(AtomicBool::new(false));
        let host = cpal::default_host();
        let mut notes: Vec<String> = Vec::new();

        // ---- sortie (haut-parleurs / casque)
        let mut output = None;
        match host.default_output_device() {
            None => notes.push("pas de sortie audio".into()),
            Some(dev) => match dev.default_output_config() {
                Err(e) => notes.push(format!("sortie : {e}")),
                Ok(sc) => {
                    let fmt = sc.sample_format();
                    let cfg: cpal::StreamConfig = sc.into();
                    let r = match fmt {
                        SampleFormat::F32 => build_out::<f32>(&dev, &cfg, peers.clone()),
                        SampleFormat::I16 => build_out::<i16>(&dev, &cfg, peers.clone()),
                        SampleFormat::U16 => build_out::<u16>(&dev, &cfg, peers.clone()),
                        _ => Err("format audio non gere".to_string()),
                    };
                    match r {
                        Ok(s) => {
                            if let Err(e) = s.play() {
                                notes.push(format!("sortie : {e}"));
                            }
                            output = Some(s);
                        }
                        Err(e) => notes.push(format!("sortie : {e}")),
                    }
                }
            },
        }

        // ---- entrée (micro)
        let mut input = None;
        match host.default_input_device() {
            None => notes.push("pas de micro".into()),
            Some(dev) => match dev.default_input_config() {
                Err(e) => notes.push(format!("micro : {e}")),
                Ok(sc) => {
                    let fmt = sc.sample_format();
                    let cfg: cpal::StreamConfig = sc.into();
                    let g = mic_gain.clamp(0.1, 10.0);
                    let r = match fmt {
                        SampleFormat::F32 => build_in::<f32>(
                            &dev,
                            &cfg,
                            tx.clone(),
                            muted.clone(),
                            mic_level.clone(),
                            mic_active.clone(),
                            g,
                        ),
                        SampleFormat::I16 => build_in::<i16>(
                            &dev,
                            &cfg,
                            tx.clone(),
                            muted.clone(),
                            mic_level.clone(),
                            mic_active.clone(),
                            g,
                        ),
                        SampleFormat::U16 => build_in::<u16>(
                            &dev,
                            &cfg,
                            tx.clone(),
                            muted.clone(),
                            mic_level.clone(),
                            mic_active.clone(),
                            g,
                        ),
                        _ => Err("format audio non gere".to_string()),
                    };
                    match r {
                        Ok(s) => {
                            if let Err(e) = s.play() {
                                notes.push(format!("micro : {e}"));
                            }
                            input = Some(s);
                        }
                        Err(e) => notes.push(format!("micro : {e}")),
                    }
                }
            },
        }

        let status = if notes.is_empty() {
            "ok".to_string()
        } else {
            notes.join(" | ")
        };
        Voice {
            peers,
            mic_level,
            mic_active,
            muted,
            _input: input,
            _output: output,
            status,
        }
    }

    /// Ajoute des échantillons PCM 16 bits (little endian) reçus d'un joueur.
    pub fn push(&self, id: &str, pcm: &[u8]) {
        let Ok(mut g) = self.peers.lock() else { return };
        let p = g.entry(id.to_string()).or_insert_with(|| PeerBuf {
            gain: 1.0,
            ..Default::default()
        });
        for c in pcm.chunks_exact(2) {
            p.q.push_back(i16::from_le_bytes([c[0], c[1]]));
        }
        while p.q.len() > MAX_BUF {
            p.q.pop_front();
        }
    }

    /// Volume d'un joueur, 0.0 = silence, 1.0 = normal.
    pub fn set_gain(&self, id: &str, gain: f32) {
        if let Ok(mut g) = self.peers.lock() {
            if let Some(p) = g.get_mut(id) {
                p.gain = gain;
            }
        }
    }

    pub fn remove(&self, id: &str) {
        if let Ok(mut g) = self.peers.lock() {
            g.remove(id);
        }
    }

    pub fn clear(&self) {
        if let Ok(mut g) = self.peers.lock() {
            g.clear();
        }
    }

    /// Niveau du micro, 0.0 à ~1.0.
    pub fn level(&self) -> f32 {
        self.mic_level.load(Ordering::Relaxed) as f32 / 1000.0
    }

    /// Vrai si ta voix est en train d'être envoyée.
    pub fn talking(&self) -> bool {
        self.mic_active.load(Ordering::Relaxed)
    }

    pub fn muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    pub fn toggle_mute(&self) -> bool {
        let m = !self.muted.load(Ordering::Relaxed);
        self.muted.store(m, Ordering::Relaxed);
        m
    }
}

fn build_out<T>(
    dev: &cpal::Device,
    cfg: &cpal::StreamConfig,
    peers: Peers,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = (cfg.channels as usize).max(1);
    let step = RATE as f32 / cfg.sample_rate.0 as f32;
    dev.build_output_stream(
        cfg,
        move |data: &mut [T], _| {
            let Ok(mut guard) = peers.lock() else { return };
            for frame in data.chunks_mut(channels) {
                let mut mix = 0.0f32;
                for p in guard.values_mut() {
                    if !p.started {
                        if p.q.len() >= START_BUF {
                            p.started = true;
                            p.frac = 0.0;
                            p.prev = 0.0;
                            p.cur = 0.0;
                        } else {
                            continue;
                        }
                    }
                    p.frac += step;
                    while p.frac >= 1.0 {
                        p.frac -= 1.0;
                        p.prev = p.cur;
                        match p.q.pop_front() {
                            Some(s) => p.cur = s as f32 / 32768.0,
                            None => {
                                p.cur = 0.0;
                                p.started = false;
                                break;
                            }
                        }
                    }
                    mix += (p.prev + (p.cur - p.prev) * p.frac) * p.gain;
                }
                let v = T::from_sample(mix.clamp(-1.0, 1.0));
                for s in frame.iter_mut() {
                    *s = v;
                }
            }
        },
        |e| eprintln!("audio sortie : {e}"),
        None,
    )
    .map_err(|e| e.to_string())
}

fn build_in<T>(
    dev: &cpal::Device,
    cfg: &cpal::StreamConfig,
    tx: Sender<NetCmd>,
    muted: Arc<AtomicBool>,
    level: Arc<AtomicU32>,
    active: Arc<AtomicBool>,
    gain: f32,
) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = (cfg.channels as usize).max(1);
    let ratio = RATE as f32 / cfg.sample_rate.0 as f32;
    let mut phase = 0.0f32;
    let mut acc = 0.0f32;
    let mut cnt = 0u32;
    let mut frame: Vec<f32> = Vec::with_capacity(FRAME);
    let mut hang = 0u32;
    dev.build_input_stream(
        cfg,
        move |data: &[T], _| {
            for chunk in data.chunks(channels) {
                let mut m = 0.0f32;
                for s in chunk {
                    m += f32::from_sample(*s);
                }
                m /= channels as f32;
                acc += m;
                cnt += 1;
                phase += ratio;
                if phase < 1.0 {
                    continue;
                }
                phase -= 1.0;
                frame.push(acc / cnt as f32);
                acc = 0.0;
                cnt = 0;
                if frame.len() < FRAME {
                    continue;
                }
                let mut sum = 0.0f32;
                for s in &frame {
                    sum += s * s;
                }
                let rms = (sum / FRAME as f32).sqrt() * gain;
                level.store((rms * 1000.0).min(4_000_000.0) as u32, Ordering::Relaxed);
                let voiced = rms > 0.012;
                if voiced {
                    hang = 12; // ~240 ms de maintien après la dernière parole
                } else if hang > 0 {
                    hang -= 1;
                }
                let send = (voiced || hang > 0) && !muted.load(Ordering::Relaxed);
                active.store(send, Ordering::Relaxed);
                if send {
                    let mut bytes = Vec::with_capacity(FRAME * 2);
                    for s in &frame {
                        let v = (s * gain * 32767.0).clamp(-32768.0, 32767.0) as i16;
                        bytes.extend_from_slice(&v.to_le_bytes());
                    }
                    let _ = tx.send(NetCmd::Audio(bytes));
                }
                frame.clear();
            }
        },
        |e| eprintln!("audio micro : {e}"),
        None,
    )
    .map_err(|e| e.to_string())
}
