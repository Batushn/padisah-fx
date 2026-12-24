//! The Padisah FX effects as rack units.

use super::spec::{FxKind, MAX_PARAMS};
use super::{FxTick, Unit};
use padisah_fx_dsp::delay::Delay;
use padisah_fx_dsp::effect::Effect;

struct Padisah {
    fx: Box<dyn Effect>,
    set: [f32; MAX_PARAMS],
    tempo: f32,
    dry: [Delay; 2],
}

pub fn unit(kind: FxKind, rate: f32) -> Box<dyn Unit> {
    let mut fx: Box<dyn Effect> = match kind {
        FxKind::PadisahReverb => Box::new(padisah_reverb::dsp::effect::ReverbEffect::new(rate)),
        FxKind::PadisahDelay => Box::new(padisah_delay::dsp::effect::DelayEffect::new(rate)),
        FxKind::PadisahCompressor => Box::new(padisah_compressor::dsp::effect::CompressorEffect::new(rate)),
        FxKind::PadisahEq => Box::new(padisah_eq::dsp::effect::EqEffect::new(rate)),
        FxKind::PadisahLimiter => Box::new(padisah_limiter::dsp::effect::LimiterEffect::new(rate)),
        _ => Box::new(padisah_saturator::dsp::effect::SaturatorEffect::new(rate)),
    };
    fx.reset();
    let n = fx.latency();
    let mut dry = [Delay::new(n.max(1)), Delay::new(n.max(1))];
    dry.iter_mut().for_each(|d| d.set_len(n));
    Box::new(Padisah { fx, set: [f32::NAN; MAX_PARAMS], tempo: 0.0, dry })
}

impl Unit for Padisah {
    fn process(&mut self, t: &FxTick, l: &mut [f32], r: &mut [f32]) {
        if t.tempo != self.tempo {
            self.tempo = t.tempo;
            self.fx.set_tempo(t.tempo);
        }
        for (i, v) in t.v[2..].iter().enumerate() {
            if self.set[i] != *v {
                self.set[i] = *v;
                self.fx.set_param(i, *v);
            }
        }
        for (l, r) in l.iter_mut().zip(r) {
            let y = self.fx.process([*l, *r]);
            *l = y[0];
            *r = y[1];
        }
    }

    fn align(&mut self, l: &mut [f32], r: &mut [f32]) {
        l.iter_mut().for_each(|x| *x = self.dry[0].process(*x));
        r.iter_mut().for_each(|x| *x = self.dry[1].process(*x));
    }

    fn reset(&mut self) {
        self.fx.reset();
        self.dry.iter_mut().for_each(|d| d.reset());
    }
}
