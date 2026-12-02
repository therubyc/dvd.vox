use dvd_vox::chainerr::{ChainErr, ErrGrid, ReadM};
fn main() {
    let sr = 48000.0f32;
    for m in 0..5u8 {
        for g in [0.5f32, 1.0, 0.0] {
            let mode = ReadM::from(m);
            let mut ce = ChainErr::new(sr);
            let n = (sr * 30.0) as usize;
            let mut out = vec![0.0f32; n];
            let mut info = vec![(0usize, 0.0f32); n];
            for i in 0..n {
                let t = i as f32 / sr;
                // a tone with syllable-like envelope
                let env = (0.5 + 0.5 * (t * 6.0 * 6.283).sin()).powf(2.0);
                let x = (t * 220.0 * 6.283).sin() * 0.5 * env + (t * 331.0 * 6.283).sin() * 0.2;
                let beat = t as f64 * 2.0;
                let y = ce.process([x, x], beat, 120.0, 1.0, ErrGrid::from_v(g), mode, 7, 0.33, 0.5);
                out[i] = y[0];
                info[i] = (if ce.active { ce.gest as usize + 1 } else { 0 }, ce.progress);
            }
            let mut worst = 0.0f32;
            let mut at = 0;
            for i in 2..n {
                let d = (out[i] - 2.0 * out[i - 1] + out[i - 2]).abs();
                if d > worst {
                    worst = d;
                    at = i;
                }
            }
            println!("{:?} grid {} worst2d {:.4} at {:.4}s gest {} prog {:.3}", mode, g, worst, at as f32 / sr, info[at].0, info[at].1);
        }
    }
}
