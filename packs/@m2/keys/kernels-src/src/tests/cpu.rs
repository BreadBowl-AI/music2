//! PACK-37: what each kernel costs, measured: CPU time for a second of sound at 48 kHz, natively, a
//! voice held (the organ: four keys held, its one kernel). It judges no speed (AGENTS.md rule 3):
//! it prints, for the pack's notes; run it with `--ignored --nocapture`.

use std::time::Instant;

use m2_kernel::{Cfg, Event, Host, Kernel};

use super::*;
use crate::{Clav, Epiano, Organ, Rotary, Tremolo};

/// The median of five runs of `f`, each a second of sound, in microseconds.
fn median(mut f: impl FnMut()) -> f64 {
    let mut t: Vec<f64> = (0..5)
        .map(|_| {
            let at = Instant::now();
            f();
            at.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    t.sort_by(f64::total_cmp);
    t[2]
}

/// A second of a voice kernel `K` holding a note, its inputs its defaults with pitch, gate and velocity.
fn voice<K: Kernel>(kernel: &str, names: &[&str]) -> f64 {
    let p = patch(kernel, names, &[(0, 60.0), (1, 1.0), (2, 0.9)]);
    median(|| {
        let mut host = Host::<K>::of(Cfg::new(SR, BLOCK, 1));
        for _ in 0..s(1.0) / BLOCK {
            for (port, v) in p.iter().enumerate() {
                host.port_mut(port).fill(*v);
            }
            host.process(BLOCK as u32);
        }
    })
}

#[test]
#[ignore]
fn cpu() {
    let organ_names = [
        "notes",
        "d16",
        "d5",
        "d8",
        "d4",
        "d3",
        "d2",
        "d1_6",
        "d1_3",
        "d1",
        "percussion",
        "harmonic",
        "decay",
        "vibrato",
        "click",
        "leak",
        "drive",
        "level",
        "playing",
    ];
    let p = patch("organ", &organ_names, &[(4, 8.0), (9, 8.0)]);
    let organ = median(|| {
        let mut host = Host::<Organ>::of(Cfg::new(SR, BLOCK, 1));
        for b in 0..s(1.0) / BLOCK {
            let on: Vec<Event> = if b == 0 {
                [48.0, 55.0, 60.0, 64.0]
                    .iter()
                    .enumerate()
                    .map(|(i, &k)| Event::On { frame: 0, id: i as u32, pitch: k, velocity: 1.0, from_pitch: None })
                    .collect()
            } else {
                vec![]
            };
            host.events(0, &on);
            for (port, v) in p.iter().enumerate().skip(1) {
                host.port_mut(port).fill(*v);
            }
            host.process(BLOCK as u32);
        }
    });
    let rotary = median(|| {
        let mut host = Host::<Rotary>::of(Cfg::new(SR, BLOCK, 1));
        for b in 0..s(1.0) / BLOCK {
            host.port_mut(0).iter_mut().enumerate().for_each(|(i, x)| *x = ((b * BLOCK + i) as f32 * 0.05).sin());
            host.port_mut(1).fill(1.0);
            host.port_mut(7).fill(1.0);
            host.process(BLOCK as u32);
        }
    });
    let tremolo = median(|| {
        let mut host = Host::<Tremolo>::of(Cfg::new(SR, BLOCK, 2));
        for b in 0..s(1.0) / BLOCK {
            host.port_mut(0).iter_mut().enumerate().for_each(|(i, x)| *x = ((b * BLOCK + i) as f32 * 0.05).sin());
            host.port_mut(1).fill(4.5);
            host.port_mut(2).fill(0.6);
            host.port_mut(3).fill(1.0);
            host.port_mut(4).fill(1.0);
            host.process(BLOCK as u32);
        }
    });
    let epiano = voice::<Epiano>(
        "epiano",
        &["pitch", "gate", "velocity", "model", "bark", "bell", "decay", "tone", "damper", "thump", "vel_amount", "level"],
    );
    let clav =
        voice::<Clav>("clav", &["pitch", "gate", "velocity", "pickup", "mute", "brightness", "decay", "thunk", "vel_amount", "level"]);
    eprintln!(
        "CPU for a second at 48 kHz (µs, native): organ, a chord of 4 held, 5 drawbars out, leak 0.3 {organ:.0}; rotary {rotary:.0}; tremolo {tremolo:.0}; \
         electric piano, a voice {epiano:.0}; clavinet, a voice {clav:.0}"
    );
}
