//! Filter maths, Auto-Preamp, and the sweep preview engine.
//!
//! COMPAT: `coeffs` ports PipeWire's `biquad.c` (the code behind `param_eq`), so the curve Otis
//! draws and previews is the curve PipeWire runs. It is the RBJ cookbook with
//! `alpha = sin(w0) / (2Q)` for every type, which also matches Equalizer APO's filters.

use crate::model::{Band, Crossfeed, FilterType, MAX_BANDS};
use std::f64::consts::PI;

/// The preview stream runs at a fixed rate, so the UI thread can compute coefficients
/// without knowing the device rate.
pub const PREVIEW_RATE: f64 = 48_000.0;

/// Corner of the 1st-order crossfeed (Chu Moy / BS2B).
pub const CROSSFEED_HZ: f64 = 700.0;
/// `bq_raw` takes fixed coefficients, so the config carries one set per rate listed here.
pub const CROSSFEED_RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000];

pub const PREAMP_MARGIN_DB: f64 = 0.2;

pub const LEVEL_DEFAULT_DB: f32 = -24.0;
pub const LEVEL_MIN_DB: f32 = -60.0;
/// Hard ceiling on sweep output. The engine clamps to it again on the audio thread.
pub const LEVEL_CAP_DB: f32 = -6.0;

/// A biquad normalised so that a0 == 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Coeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Coeffs {
    pub const IDENTITY: Coeffs = Coeffs { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

    fn new(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        Coeffs { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }

    fn gain(g: f64) -> Self {
        Coeffs { b0: g, ..Coeffs::IDENTITY }
    }

    pub fn eval_at(&self, freq: f64, rate: f64) -> (f64, f64) {
        let w = 2.0 * PI * freq / rate;
        let (c1, s1) = (w.cos(), w.sin());
        let (c2, s2) = ((2.0 * w).cos(), (2.0 * w).sin());
        let num_re = self.b0 + self.b1 * c1 + self.b2 * c2;
        let num_im = -(self.b1 * s1 + self.b2 * s2);
        let den_re = 1.0 + self.a1 * c1 + self.a2 * c2;
        let den_im = -(self.a1 * s1 + self.a2 * s2);
        let den_sq = (den_re * den_re + den_im * den_im).max(1e-20);
        ((num_re * den_re + num_im * den_im) / den_sq, (num_im * den_re - num_re * den_im) / den_sq)
    }

    pub fn db_at(&self, freq: f64, rate: f64) -> f64 {
        self.db_at_point(&Point::new(freq, rate))
    }

    /// Squared-magnitude form: cheaper than `eval_at` for the dense graph and preamp scans.
    fn db_at_point(&self, &Point { c1, c2 }: &Point) -> f64 {
        let num = self.b0 * self.b0
            + self.b1 * self.b1
            + self.b2 * self.b2
            + 2.0 * (self.b0 * self.b1 + self.b1 * self.b2) * c1
            + 2.0 * self.b0 * self.b2 * c2;
        let den = 1.0 + self.a1 * self.a1 + self.a2 * self.a2 + 2.0 * (self.a1 + self.a1 * self.a2) * c1 + 2.0 * self.a2 * c2;
        10.0 * (num / den).max(1e-20).log10()
    }
}

struct Point {
    c1: f64,
    c2: f64,
}

impl Point {
    fn new(freq: f64, rate: f64) -> Self {
        let w = 2.0 * PI * freq / rate;
        Point { c1: w.cos(), c2: (2.0 * w).cos() }
    }
}

/// COMPAT: line-for-line port of `biquad_set`, edge cases included: the frequency is
/// normalised to Nyquist and clipped to 0..1 before anything else.
pub fn coeffs(kind: FilterType, freq: f64, q: f64, gain_db: f64, rate: f64) -> Coeffs {
    let f = (freq * 2.0 / rate).clamp(0.0, 1.0);
    let a = 10f64.powf(gain_db / 40.0);
    let edge = f <= 0.0 || f >= 1.0;
    let w0 = PI * f;
    let k = w0.cos();
    let q = if q <= 0.0 { std::f64::consts::FRAC_1_SQRT_2 } else { q };
    let alpha = w0.sin() / (2.0 * q);

    match kind {
        FilterType::Peak => {
            if edge {
                return Coeffs::IDENTITY;
            }
            Coeffs::new(1.0 + alpha * a, -2.0 * k, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * k, 1.0 - alpha / a)
        }
        FilterType::LowShelf => {
            if f >= 1.0 {
                return Coeffs::gain(a * a);
            }
            if f <= 0.0 {
                return Coeffs::IDENTITY;
            }
            let k2 = 2.0 * a.sqrt() * alpha;
            let (ap, am) = (a + 1.0, a - 1.0);
            Coeffs::new(
                a * (ap - am * k + k2),
                2.0 * a * (am - ap * k),
                a * (ap - am * k - k2),
                ap + am * k + k2,
                -2.0 * (am + ap * k),
                ap + am * k - k2,
            )
        }
        FilterType::HighShelf => {
            if f >= 1.0 {
                return Coeffs::IDENTITY;
            }
            if f <= 0.0 {
                return Coeffs::gain(a * a);
            }
            let k2 = 2.0 * a.sqrt() * alpha;
            let (ap, am) = (a + 1.0, a - 1.0);
            Coeffs::new(
                a * (ap + am * k + k2),
                -2.0 * a * (am + ap * k),
                a * (ap + am * k - k2),
                ap - am * k + k2,
                2.0 * (am - ap * k),
                ap - am * k - k2,
            )
        }
        FilterType::LowPass => {
            if edge {
                return Coeffs::gain(f);
            }
            Coeffs::new((1.0 - k) / 2.0, 1.0 - k, (1.0 - k) / 2.0, 1.0 + alpha, -2.0 * k, 1.0 - alpha)
        }
        FilterType::HighPass => {
            if edge {
                return Coeffs::gain(1.0 - f);
            }
            Coeffs::new((1.0 + k) / 2.0, -(1.0 + k), (1.0 + k) / 2.0, 1.0 + alpha, -2.0 * k, 1.0 - alpha)
        }
    }
}

pub fn band_coeffs(band: &Band) -> Coeffs {
    coeffs(band.kind, band.freq, band.q, band.gain, PREVIEW_RATE)
}

/// Summed dB response of the enabled bands, preamp excluded. Build once, query many times.
pub struct Response(Vec<Coeffs>);

impl Response {
    pub fn new(bands: &[Band]) -> Self {
        Response(bands.iter().filter(|b| b.enabled).map(band_coeffs).collect())
    }

    pub fn db_at(&self, freq: f64) -> f64 {
        let point = Point::new(freq, PREVIEW_RATE);
        self.0.iter().map(|c| c.db_at_point(&point)).sum()
    }
}

/// Crossfeed paths `(direct, cross)` at `rate`.
///
/// Cross is a 1st-order low-pass scaled to `g / (1 + g)`; direct is its exact complement,
/// sharing the pole. INVARIANT: `H_direct + H_cross == 1` at every frequency (tested), so mono
/// content passes untouched and only the difference between the ears narrows below the corner.
pub fn crossfeed_coeffs(feed_db: f64, rate: f64) -> (Coeffs, Coeffs) {
    let g = db_to_lin(feed_db);
    let k = (PI * CROSSFEED_HZ / rate).tan();
    let denom = (1.0 + g) * (1.0 + k);
    let a1 = (k - 1.0) / (1.0 + k);
    let direct = Coeffs { b0: (k + 1.0 + g) / denom, b1: (k - 1.0 - g) / denom, b2: 0.0, a1, a2: 0.0 };
    let cross = Coeffs { b0: g * k / denom, b1: g * k / denom, b2: 0.0, a1, a2: 0.0 };
    (direct, cross)
}

/// Low-frequency interaural delay in µs, as shown in the crossfeed popover.
pub fn crossfeed_itd_us(feed_db: f64) -> f64 {
    (1.0 + db_to_lin(feed_db)) / (2.0 * PI * CROSSFEED_HZ) * 1e6
}

struct CrossfeedResponse {
    direct: Coeffs,
    cross: Coeffs,
}

impl CrossfeedResponse {
    fn new(cf: &Crossfeed) -> Option<Self> {
        let (direct, cross) = crossfeed_coeffs(cf.feed_db, PREVIEW_RATE);
        cf.enabled.then_some(CrossfeedResponse { direct, cross })
    }

    /// Worst case for arbitrary stereo: the paths differ in phase, so their magnitudes add
    /// (about +1 dB near 1 kHz at the strongest feed).
    fn db_at(&self, freq: f64) -> f64 {
        let (dr, di) = self.direct.eval_at(freq, PREVIEW_RATE);
        let (cr, ci) = self.cross.eval_at(freq, PREVIEW_RATE);
        20.0 * (dr.hypot(di) + cr.hypot(ci)).max(1e-10).log10()
    }
}

/// The preamp that keeps the true peak (crossfeed's worst-case stereo sum plus the EQ) just under
/// 0 dBFS, in 0.1 dB steps.
pub fn auto_preamp(bands: &[Band], cf: &Crossfeed) -> f64 {
    const POINTS: usize = 720;
    let (lo, hi) = (5f64.ln(), 23_000f64.ln());
    let grid = (0..=POINTS).map(|i| (lo + (hi - lo) * i as f64 / POINTS as f64).exp());
    // A log grid can step over a narrow peak; probe every band centre as well.
    let centres = bands.iter().filter(|b| b.enabled).map(|b| b.freq);
    let response = Response::new(bands);
    let crossfeed = CrossfeedResponse::new(cf);
    let peak =
        grid.chain(centres).map(|f| response.db_at(f) + crossfeed.as_ref().map_or(0.0, |x| x.db_at(f))).fold(f64::MIN, f64::max);
    // Round up to the next 0.1 dB, but forgive 0.001 dB past a step: float noise, or the hair-width
    // overshoot of a shelf with Q just above 1/sqrt(2), must not cost a whole step.
    const ROUNDING_SLACK_DB: f64 = 0.001;
    let needed = peak + PREAMP_MARGIN_DB - ROUNDING_SLACK_DB;
    if peak <= 0.0 { 0.0 } else { -(needed * 10.0).ceil() / 10.0 }
}

pub fn db_to_lin(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// Everything the audio thread needs, published by the UI thread. Gains are linear, not dB.
#[derive(Clone, Copy, PartialEq)]
pub struct PreviewParams {
    pub playing: bool,
    pub bypass: bool,
    pub freq: f64,
    pub level: f64,
    pub preamp: f64,
    /// Slots of `coeffs` in use; a disabled band occupies an identity slot.
    pub bands: usize,
    pub coeffs: [Coeffs; MAX_BANDS],
}

impl Default for PreviewParams {
    fn default() -> Self {
        PreviewParams {
            playing: false,
            bypass: false,
            freq: 1000.0,
            level: db_to_lin(LEVEL_DEFAULT_DB as f64),
            preamp: 1.0,
            bands: 0,
            coeffs: [Coeffs::IDENTITY; MAX_BANDS],
        }
    }
}

/// Length of the play/stop and bypass ramps: short, but long enough to be click-free.
const FADE_SECONDS: f64 = 0.015;

/// RT: a sine oscillator through the band cascade, run inside the audio callback.
pub struct Engine {
    phase: f64,
    freq: f64,
    /// Play/stop envelope, 0..1.
    gate: f64,
    /// Bypass crossfade; 1 is fully through the EQ.
    wet: f64,
    level: f64,
    cap: f64,
    state: [[f64; 2]; MAX_BANDS],
}

impl Default for Engine {
    fn default() -> Self {
        Engine {
            phase: 0.0,
            freq: 1000.0,
            gate: 0.0,
            wet: 1.0,
            level: 0.0,
            cap: db_to_lin(LEVEL_CAP_DB as f64),
            state: [[0.0; 2]; MAX_BANDS],
        }
    }
}

impl Engine {
    pub fn silent(&self, p: &PreviewParams) -> bool {
        !p.playing && self.gate <= 0.0
    }

    #[inline]
    pub fn next(&mut self, p: &PreviewParams) -> f32 {
        let fade = 1.0 / (FADE_SECONDS * PREVIEW_RATE);
        let ramp = |value: f64, on: bool| if on { (value + fade).min(1.0) } else { (value - fade).max(0.0) };
        self.gate = ramp(self.gate, p.playing);
        self.wet = ramp(self.wet, !p.bypass);
        // One-pole glides keep cursor drags and level moves click-free.
        self.freq += (p.freq - self.freq) * 0.004;
        self.level += (p.level - self.level) * 0.004;

        self.phase += 2.0 * PI * self.freq / PREVIEW_RATE;
        if self.phase >= 2.0 * PI {
            self.phase -= 2.0 * PI;
        }
        let dry = self.phase.sin();

        // Transposed direct form II. The cascade keeps running under bypass so its state is warm
        // when bypass ends.
        let mut x = dry;
        for (c, z) in p.coeffs[..p.bands.min(MAX_BANDS)].iter().zip(self.state.iter_mut()) {
            let y = c.b0 * x + z[0];
            z[0] = c.b1 * x - c.a1 * y + z[1];
            z[1] = c.b2 * x - c.a2 * y;
            x = y;
        }
        let wet = x * p.preamp;

        let out = (dry * (1.0 - self.wet) + wet * self.wet) * self.level * self.gate;
        out.clamp(-self.cap, self.cap) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band_db(band: &Band, freq: f64) -> f64 {
        band_coeffs(band).db_at(freq, PREVIEW_RATE)
    }

    fn band(kind: FilterType, freq: f64, gain: f64, q: f64) -> Band {
        Band { kind, freq, gain, q, ..Band::peak(freq) }
    }

    #[test]
    fn peaking_hits_its_gain_at_centre() {
        let b = band(FilterType::Peak, 1000.0, 6.0, 2.0);
        assert!((band_db(&b, 1000.0) - 6.0).abs() < 1e-9);
        assert!(band_db(&b, 20.0).abs() < 0.05);
    }

    #[test]
    fn shelves_reach_gain_and_half_gain_at_corner() {
        let ls = band(FilterType::LowShelf, 105.0, 3.5, 0.71);
        assert!((band_db(&ls, 5.0) - 3.5).abs() < 0.05);
        assert!((band_db(&ls, 105.0) - 1.75).abs() < 0.01);
        let hs = band(FilterType::HighShelf, 8000.0, -4.0, 0.71);
        assert!((band_db(&hs, 8000.0) + 2.0).abs() < 0.01);
        assert!(band_db(&hs, 50.0).abs() < 0.01);
    }

    #[test]
    fn pass_filters_follow_q_at_cutoff() {
        let lp = band(FilterType::LowPass, 700.0, 0.0, 0.5);
        assert!((band_db(&lp, 700.0) - 20.0 * 0.5f64.log10()).abs() < 1e-6);
        let hp = band(FilterType::HighPass, 80.0, 0.0, 0.707);
        assert!((band_db(&hp, 80.0) - 20.0 * 0.707f64.log10()).abs() < 1e-6);
    }

    #[test]
    fn preamp_is_a_pure_gain_like_pipewire() {
        let c = coeffs(FilterType::HighShelf, 0.0, 1.0, -4.2, PREVIEW_RATE);
        assert!((c.db_at(1000.0, PREVIEW_RATE) + 4.2).abs() < 1e-9);
    }

    #[test]
    fn auto_preamp_finds_the_constructive_peak() {
        let bands = [band(FilterType::Peak, 1000.0, 4.0, 1.0), band(FilterType::Peak, 1200.0, 4.0, 1.0)];
        let p = auto_preamp(&bands, &Crossfeed::default());
        assert!(p < -4.2 - 2.0, "overlapping boosts must sum: {p}");
        let response = Response::new(&bands);
        let peak = (0..2000).map(|i| response.db_at(20.0 * 1.0035f64.powi(i))).fold(f64::MIN, f64::max);
        assert!(peak + p <= -PREAMP_MARGIN_DB + 1e-9 && peak + p > -0.5);
        assert_eq!(auto_preamp(&[band(FilterType::Peak, 500.0, -5.0, 1.0)], &Crossfeed::default()), 0.0);
    }

    #[test]
    fn auto_preamp_forgives_hair_width_overshoot_when_rounding() {
        let shelf = [band(FilterType::LowShelf, 63.0, 3.2, 0.71)];
        assert_eq!(auto_preamp(&shelf, &Crossfeed::default()), -3.4);
        let shelf = [band(FilterType::LowShelf, 63.0, 3.21, 0.71)];
        assert_eq!(auto_preamp(&shelf, &Crossfeed::default()), -3.5);
    }

    #[test]
    fn crossfeed_is_mono_flat() {
        use crate::model::{FEED_MAX, FEED_MIN};
        for rate in CROSSFEED_RATES.map(f64::from) {
            for step in 0..=24 {
                let (d, c) = crossfeed_coeffs(FEED_MIN + (FEED_MAX - FEED_MIN) * step as f64 / 24.0, rate);
                for i in 0..=200 {
                    let f = 10.0 * 2000f64.powf(i as f64 / 200.0);
                    let ((dr, di), (cr, ci)) = (d.eval_at(f, rate), c.eval_at(f, rate));
                    assert!((dr + cr - 1.0).abs() < 1e-9 && (di + ci).abs() < 1e-9, "{rate} Hz, {f} Hz");
                }
            }
        }
    }

    #[test]
    fn crossfeed_endpoints() {
        let mag = |c: &Coeffs, f, rate| {
            let (re, im) = c.eval_at(f, rate);
            re.hypot(im)
        };
        for rate in CROSSFEED_RATES.map(f64::from) {
            for feed_db in [-15.0, -6.0, -3.0] {
                let (d, c) = crossfeed_coeffs(feed_db, rate);
                let (d0, c0) = (mag(&d, 0.0, rate), mag(&c, 0.0, rate));
                assert!((c0 / d0 - db_to_lin(feed_db)).abs() < 1e-9);
                assert!((d0 + c0 - 1.0).abs() < 1e-9);
                assert!(mag(&c, rate / 2.0, rate) < 1e-9);
                assert!((mag(&d, rate / 2.0, rate) - 1.0).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn crossfeed_preamp_covers_the_stereo_peak() {
        assert!(CrossfeedResponse::new(&Crossfeed::default()).is_none());
        let strong = Crossfeed { enabled: true, feed_db: -3.0 };
        assert_eq!(auto_preamp(&[], &strong), -1.3);
        for b in [band(FilterType::Peak, 8000.0, 6.0, 1.0), band(FilterType::LowShelf, 80.0, 6.0, 0.71)] {
            let (with, without) = (auto_preamp(&[b], &strong), auto_preamp(&[b], &Crossfeed::default()));
            assert!(with <= without && without - with <= 0.3, "{with} vs {without}");
        }
    }

    #[test]
    fn crossfeed_itd_follows_the_feed() {
        assert!((crossfeed_itd_us(-3.0) - 388.0).abs() < 1.0);
        assert!((crossfeed_itd_us(-15.0) - 268.0).abs() < 1.0);
    }

    #[test]
    fn engine_matches_the_analytic_response_and_respects_the_cap() {
        let b = band(FilterType::Peak, 2001.7, -9.0, 1.5);
        let mut p = PreviewParams { playing: true, freq: 2001.7, level: 0.25, bands: 1, ..Default::default() };
        p.coeffs[0] = band_coeffs(&b);
        let mut e = Engine::default();
        let peak = (0..48_000).map(|_| e.next(&p)).skip(24_000).fold(0f32, |m, s| m.max(s.abs()));
        assert!((20.0 * (peak as f64 / 0.25).log10() + 9.0).abs() < 0.05);

        p.level = 4.0;
        p.bypass = true;
        let peak = (0..48_000).map(|_| e.next(&p)).fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak <= db_to_lin(LEVEL_CAP_DB as f64) as f32 + 1e-6);

        p.playing = false;
        for _ in 0..2000 {
            e.next(&p);
        }
        assert!(e.silent(&p) && e.next(&p) == 0.0);
    }
}
