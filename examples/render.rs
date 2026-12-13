//! Offline render: cargo run --release --example render -- in.wav out_dir
//! Runs every module alone and a few chains over the input, with a scripted
//! MIDI chord loop, and prints level and speed per render.
use dvd_vox::carrier::{CarMode, Wave};
use dvd_vox::modsrc::Src;
use dvd_vox::modules::Kind;
use dvd_vox::steps::Steps;
use dvd_vox::{Engine, Settings, SlotSet};
use std::io::{Read, Write};

fn read_wav(path: &str) -> (u32, Vec<[f32; 2]>) {
    let mut b = Vec::new();
    std::fs::File::open(path).unwrap().read_to_end(&mut b).unwrap();
    let mut i = 12;
    let mut ch = 2usize;
    let mut sr = 48000;
    let mut out = Vec::new();
    while i + 8 <= b.len() {
        let id = &b[i..i + 4];
        let n = u32::from_le_bytes(b[i + 4..i + 8].try_into().unwrap()) as usize;
        let d = &b[i + 8..(i + 8 + n).min(b.len())];
        if id == b"fmt " {
            ch = u16::from_le_bytes([d[2], d[3]]) as usize;
            sr = u32::from_le_bytes(d[4..8].try_into().unwrap());
        } else if id == b"data" {
            for f in d.chunks_exact(2 * ch) {
                let l = i16::from_le_bytes([f[0], f[1]]) as f32 / 32768.0;
                let r = if ch > 1 { i16::from_le_bytes([f[2], f[3]]) as f32 / 32768.0 } else { l };
                out.push([l, r]);
            }
        }
        i += 8 + n + (n & 1);
    }
    (sr, out)
}

fn write_wav(path: &str, sr: u32, data: &[[f32; 2]]) {
    let mut f = std::fs::File::create(path).unwrap();
    let n = data.len() as u32 * 4;
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + n).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&2u16.to_le_bytes()).unwrap();
    f.write_all(&sr.to_le_bytes()).unwrap();
    f.write_all(&(sr * 4).to_le_bytes()).unwrap();
    f.write_all(&4u16.to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&n.to_le_bytes()).unwrap();
    for s in data {
        for c in s {
            f.write_all(&((c.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).unwrap();
        }
    }
}

fn slot(kind: Kind, base: [f32; 4]) -> SlotSet {
    SlotSet { kind, base, ..SlotSet::default() }
}

fn talk(m: u8) -> SlotSet {
    let base = dvd_vox::talkm::TalkM::from(m).defaults();
    SlotSet { kind: Kind::Talk, base, mach: m, ..SlotSet::default() }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (sr, mut input) = read_wav(&args[1]);
    let dir = &args[2];
    // loop the voice to 12 s
    let n = sr as usize * 12;
    let src = input.clone();
    while input.len() < n {
        input.extend_from_slice(&src);
    }
    input.truncate(n);
    let tempo = 126.0;
    let spb = 60.0 / tempo * sr as f64;
    // Am - F - C - G, a bar each, in the 3rd octave
    let chords: [[i32; 3]; 4] = [[57, 60, 64], [53, 57, 60], [48, 52, 55], [55, 59, 62]];
    let only = std::env::var("ONLY").ok();

    let mut cases: Vec<(&str, Settings)> = Vec::new();
    let mut add = |name: &'static str, slots: Vec<SlotSet>, f: &dyn Fn(&mut Settings)| {
        let mut s = Settings::default();
        for (i, sl) in slots.into_iter().enumerate() {
            s.slots[i] = sl;
        }
        f(&mut s);
        cases.push((name, s));
    };
    add("vocoder", vec![slot(Kind::Vocoder, [0.5, 0.0, 0.4, 0.6])], &|_| {});
    add("vocoder_retro12", vec![slot(Kind::Vocoder, [0.5, 0.0, 0.4, 0.5])], &|s| {
        s.voc.retro = true;
        s.voc.bands = 12;
    });
    add("vocoder_track", vec![slot(Kind::Vocoder, [0.5, 0.0, 0.4, 0.6])], &|s| s.car = CarMode::Track);
    add("vocoder_noise", vec![slot(Kind::Vocoder, [0.5, 0.0, 0.4, 0.6])], &|s| s.wave = Wave::Noise);
    add("vocoder_efm_spin", vec![slot(Kind::Vocoder, [0.5, 0.0, 0.4, 0.6])], &|s| {
        s.wave = Wave::Efm;
        s.detune = 0.3;
        s.spin = 0.5;
        s.voc.bands = 16;
    });
    add("vocoder_self", vec![slot(Kind::Vocoder, [0.7, 0.0, 0.0, 0.6])], &|s| s.car = CarMode::SelfMod);
    add("vocoder_def16", vec![slot(Kind::Vocoder, [0.5, 0.0, 0.35, 0.62])], &|s| {
        s.voc.bands = 16;
        s.voc.q = 5.0;
    });
    add("vocoder_clear", vec![slot(Kind::Vocoder, [0.5, 0.0, 0.7, 0.7])], &|s| {
        s.voc.bands = 16;
        s.voc.q = 5.0;
    });
    add("vocoder_x_rel6", vec![slot(Kind::Vocoder, [0.5, 0.0, 0.35, 0.62])], &|s| {
        s.voc.bands = 16;
        s.voc.rel_ms = 6.0;
    });
    add("vocoder_x_r15b20", vec![slot(Kind::Vocoder, [0.5, 0.0, 0.35, 0.62])], &|s| {
        s.voc.bands = 20;
        s.voc.rel_ms = 15.0;
    });
    add("vocoder_x_r15b20a7", vec![slot(Kind::Vocoder, [0.5, 0.0, 0.7, 0.7])], &|s| {
        s.voc.bands = 20;
        s.voc.rel_ms = 15.0;
    });
    add("vocoder_x_b28", vec![slot(Kind::Vocoder, [0.5, 0.0, 0.35, 0.62])], &|s| {
        s.voc.bands = 28;
    });
    add("vocoder_x_wide", vec![slot(Kind::Vocoder, [0.5, 0.0, 0.35, 0.62])], &|s| {
        s.voc.bands = 16;
        s.voc.q = 3.0;
    });
    add("vocoder_x_air0", vec![slot(Kind::Vocoder, [0.5, 0.0, 0.0, 0.62])], &|s| {
        s.voc.bands = 16;
    });
    add("vocoder_x_hi", vec![slot(Kind::Vocoder, [0.5, 0.0, 0.35, 0.62])], &|s| {
        s.voc.bands = 16;
        s.voc.hi = 10000.0;
        s.voc.lo = 90.0;
    });
    add("vocoder_m_bank", vec![SlotSet { kind: Kind::Vocoder, base: [0.5, 0.0, 0.5, 0.65], mach: 0, ..SlotSet::default() }], &|s| {
        s.voc.bands = 20;
        s.voc.rel_ms = 15.0;
    });
    add("vocoder_m_fft", vec![SlotSet { kind: Kind::Vocoder, base: [0.5, 0.15, 0.5, 0.5], mach: 1, ..SlotSet::default() }], &|_| {});
    add("vocoder_m_fft_robot", vec![SlotSet { kind: Kind::Vocoder, base: [0.5, 0.0, 0.3, 0.1], mach: 1, ..SlotSet::default() }], &|_| {});
    add("vocoder_m_fft_track", vec![SlotSet { kind: Kind::Vocoder, base: [0.5, 0.15, 0.5, 0.5], mach: 1, ..SlotSet::default() }], &|s| s.car = CarMode::Track);
    add("vocoder_m_formant", vec![SlotSet { kind: Kind::Vocoder, base: [0.5, 0.4, 0.5, 0.6], mach: 2, ..SlotSet::default() }], &|_| {});
    for (name, m) in [("codec_sine", 0u8), ("codec_cvsd", 1), ("codec_gsm", 2)] {
        let base = dvd_vox::codec::CodecM::from(m).defaults();
        add(name, vec![SlotSet { kind: Kind::Codec, base, mach: m, ..SlotSet::default() }], &|_| {});
    }
    add("codec_gsm_bad", vec![SlotSet { kind: Kind::Codec, base: [0.7, 0.55, 0.0, 0.5], mach: 2, ..SlotSet::default() }], &|_| {});
    add("codec_sine_sing", vec![SlotSet { kind: Kind::Codec, base: [0.5, 0.45, 0.2, 0.9], mach: 0, ..SlotSet::default() }], &|_| {});
    add("vocoder_banderr", vec![slot(Kind::Vocoder, [0.5, 0.6, 0.4, 0.6])], &|_| {});
    add("talk", vec![slot(Kind::Talk, [0.6, 0.0, 0.3, 0.2])], &|_| {});
    add("talk_lpc10", vec![slot(Kind::Talk, [0.3, 0.8, 0.5, 0.6])], &|s| s.wave = Wave::Buzz);
    add("m_spell", vec![talk(0)], &|s| s.wave = Wave::Buzz);
    add("m_spell_crunch", vec![SlotSet { base: [0.6, 0.9, 1.0, 0.1], ..talk(0) }], &|s| s.wave = Wave::Saw);
    add("m_radio_own", vec![talk(1)], &|_| {});
    add("m_radio_carrier_err", vec![SlotSet { base: [1.0, 0.6, 0.5, 0.8], ..talk(1) }], &|_| {});
    add("m_talkbox", vec![talk(2)], &|s| s.wave = Wave::Saw);
    add("m_talkbox_drive", vec![SlotSet { base: [0.8, 0.8, 0.3, 0.9], ..talk(2) }], &|s| s.wave = Wave::Saw);
    add("m_clean", vec![talk(3)], &|_| {});
    for (mi, mname) in ["stutter", "glitch", "scratch", "skip", "mix"].iter().enumerate() {
        let rd = |v: [f32; 4]| SlotSet { kind: Kind::Read, mach: mi as u8, base: v, mix: 1.0, ..SlotSet::default() };
        let n1: &'static str = Box::leak(format!("readv_{mname}").into_boxed_str());
        add(n1, vec![rd([0.9, 0.5, 0.0, 0.5])], &|_| {});
        let n2: &'static str = Box::leak(format!("readv16_{mname}").into_boxed_str());
        add(n2, vec![rd([1.0, 1.0, 0.0, 0.5])], &|_| {});
        let n3: &'static str = Box::leak(format!("read_voc_{mname}").into_boxed_str());
        add(n3, vec![slot(Kind::Vocoder, [0.5, 0.0, 0.5, 0.65]), rd([0.7, 0.5, 0.33, 0.5])], &|_| {});
    }
    add(
        "glitch_mod",
        vec![
            SlotSet { src: [Src::Glitch, Src::Off, Src::Off, Src::Jumps], amt: [0.4, 0.0, 0.0, 0.5], ..talk(0) },
            SlotSet { kind: Kind::Shift, base: [0.55, 0.4, 0.3, 0.2], src: [Src::Glitch, Src::Off, Src::Off, Src::Off], amt: [0.2, 0.0, 0.0, 0.0], ..SlotSet::default() },
        ],
        &|s| s.gl_amt = 0.7,
    );
    let sg = |m: u8, v: [f32; 4]| SlotSet { kind: Kind::Singer, mach: m, base: v, mix: 1.0, ..SlotSet::default() };
    add("singer_clock_words", vec![sg(0, [0.9, 0.4, 0.0, 0.6])], &|_| {});
    add("singer_clock_nomidi_melody", vec![sg(0, [0.9, 0.4, 0.7, 0.6])], &|_| {});
    add("singer_clock_nomidi_vowels_human", vec![sg(0, [0.1, 0.3, 0.5, 0.0])], &|_| {});
    add("singer_clock_syll_robot", vec![sg(0, [0.5, 0.6, 0.0, 1.0])], &|_| {});
    add("singer_voice_nomidi", vec![sg(1, [0.9, 0.6, 0.0, 0.6])], &|_| {});
    add("singer_voice_midi", vec![sg(1, [0.9, 0.6, 0.0, 0.6])], &|_| {});
    add("singer_both_nomidi", vec![sg(2, [0.9, 0.6, 0.0, 0.6])], &|_| {});
    add("pitch_down", vec![slot(Kind::Pitch, [0.25, 0.4, 0.0, 0.0])], &|_| {});
    add("pitch_glitch", vec![slot(Kind::Pitch, [0.75, 0.2, 1.0, 0.3])], &|_| {});
    add("pitch_midi", vec![slot(Kind::Pitch, [0.5, 0.3, 0.1, 0.0])], &|_| {});
    add("shift", vec![slot(Kind::Shift, [0.62, 0.0, 0.0, 0.0])], &|_| {});
    add("shift_barber", vec![slot(Kind::Shift, [0.55, 0.85, 0.6, 0.5])], &|_| {});
    add("ring", vec![slot(Kind::Ring, [0.5, 0.0, 0.0, 0.0])], &|_| {});
    add("drive_fold", vec![slot(Kind::Drive, [0.5, 0.33, 0.7, 0.0])], &|_| {});
    add("drive_crush", vec![slot(Kind::Drive, [0.6, 1.0, 0.8, 0.2])], &|_| {});
    add("vowel", vec![SlotSet { kind: Kind::Vowel, base: [0.5, 0.5, 0.4, 0.3], src: [Src::Lfo1, Src::Off, Src::Off, Src::Off], amt: [0.5, 0.0, 0.0, 0.0], mix: 1.0, ..SlotSet::default() }], &|_| {});
    add("comb", vec![slot(Kind::Comb, [0.5, 0.8, 0.4, 0.3])], &|_| {});
    add("read", vec![slot(Kind::Read, [0.5, 0.5, 0.4, 0.3])], &|_| {});
    add(
        "chain_default",
        vec![
            slot(Kind::Vocoder, [0.5, 0.0, 0.4, 0.6]),
            slot(Kind::Pitch, [0.5, 0.4, 0.2, 0.15]),
            slot(Kind::Shift, [0.5, 0.3, 0.3, 0.0]),
            slot(Kind::Drive, [0.35, 0.0, 0.7, 0.0]),
            slot(Kind::Read, [0.15, 0.4, 0.0, 0.25]),
        ],
        &|_| {},
    );
    add(
        "chain_detroit",
        vec![
            slot(Kind::Talk, [0.35, 0.6, 0.4, 0.4]),
            SlotSet { kind: Kind::Shift, base: [0.5, 0.6, 0.5, 0.3], src: [Src::Lfo2, Src::Off, Src::Off, Src::Off], amt: [0.15, 0.0, 0.0, 0.0], mix: 0.7, ..SlotSet::default() },
            slot(Kind::Drive, [0.45, 0.4, 0.6, 0.1]),
            slot(Kind::Comb, [0.5, 0.6, 0.6, 0.2]),
        ],
        &|s| {
            s.car = CarMode::Track;
            s.wave = Wave::Buzz;
        },
    );
    add(
        "chain_errors",
        vec![slot(Kind::Vocoder, [0.5, 0.3, 0.4, 0.6]), slot(Kind::Pitch, [0.5, 0.3, 0.6, 0.2]), slot(Kind::Drive, [0.3, 0.6, 0.6, 0.0]), slot(Kind::Read, [0.7, 0.5, 0.0, 0.5])],
        &|_| {},
    );

    // factory preset DEEP SINGER (sung voice -> own melody, snapped, 2 octaves down)
    add("deep_singer_nomidi", vec![SlotSet { kind: Kind::Vocoder, base: [0.5, 0.0, 0.55, 0.62], mach: 0, ..SlotSet::default() }], &|s| {
        s.car = CarMode::Track;
        s.wave = Wave::Saw;
        s.octave = -2;
        s.key = 8;
        s.detune = 0.08;
        s.glide_ms = 15.0;
        s.voc.bands = 24;
        s.voc.q = 5.0;
        s.voc.att_ms = 1.0;
        s.voc.rel_ms = 20.0;
        (s.voc.lo, s.voc.hi) = dvd_vox::voc_range(0.75);
    });

    let steps = {
        let mut s = Steps::default();
        s.sanitize();
        s
    };
    for (name, set) in cases.iter() {
        if let Some(o) = &only {
            if !name.contains(o.as_str()) {
                continue;
            }
        }
        let mut e = Engine::new(sr as f32);
        let mut out = vec![[0.0f32; 2]; n];
        let mut cur: Option<usize> = None;
        let t0 = std::time::Instant::now();
        for i in 0..n {
            let beat = i as f64 / spb;
            let bar = (beat / 4.0) as usize % 4;
            if cur != Some(bar) && !name.contains("nomidi") {
                if let Some(c) = cur {
                    for nn in chords[c] {
                        e.note_off(nn, set);
                    }
                }
                for nn in chords[bar] {
                    e.note_on(nn, 0.8, set);
                }
                cur = Some(bar);
            }
            out[i] = e.process(set, &steps, input[i], 0.0, beat, tempo);
        }
        let el = t0.elapsed().as_secs_f64();
        let peak = out.iter().fold(0.0f32, |m, s| m.max(s[0].abs()).max(s[1].abs()));
        let rms = (out.iter().map(|s| (s[0] * s[0] + s[1] * s[1]) as f64).sum::<f64>() / (2 * n) as f64).sqrt();
        let inrms = (input.iter().map(|s| (s[0] * s[0]) as f64).sum::<f64>() / n as f64).sqrt();
        println!("{name:16} x{:6.1} realtime  peak {:5.2}  rms {:6.3} (in {:5.3})", 12.0 / el, peak, rms, inrms);
        write_wav(&format!("{dir}/{name}.wav"), sr, &out);
    }
}
