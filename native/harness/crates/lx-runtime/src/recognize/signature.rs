//! Shazam audio signature, ported from the MIT licensed st-shazam 1.1.1 by Sheikh Tamim.
//! Input is 16 kHz mono PCM. See licenses/music-recognition-third-party.txt.
use base64::{engine::general_purpose::STANDARD, Engine};

const RATE: usize = 16000;
const WINDOW: usize = 2048;
const HOP: usize = 128;
const BINS: usize = WINDOW / 2 + 1;
const HISTORY: usize = 256;

struct Peak {
    pass: u32,
    magnitude: u16,
    bin: u16,
}

pub struct Signature {
    pub samples: usize,
    bands: [Vec<Peak>; 4],
}

/// In-place radix-2 transform of `WINDOW` complex values.
struct Fft {
    twiddle: Vec<(f64, f64)>,
}
impl Fft {
    fn new() -> Self {
        let twiddle = (0..WINDOW / 2)
            .map(|i| {
                let angle = -std::f64::consts::TAU * i as f64 / WINDOW as f64;
                (angle.cos(), angle.sin())
            })
            .collect();
        Self { twiddle }
    }
    fn run(&self, data: &mut [(f64, f64)]) {
        let bits = WINDOW.trailing_zeros();
        for i in 0..WINDOW {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if i < j {
                data.swap(i, j);
            }
        }
        let mut half = 1;
        while half < WINDOW {
            let step = WINDOW / (half * 2);
            for start in (0..WINDOW).step_by(half * 2) {
                for k in 0..half {
                    let (wr, wi) = self.twiddle[k * step];
                    let (ar, ai) = data[start + k];
                    let (br, bi) = data[start + k + half];
                    let (tr, ti) = (br * wr - bi * wi, br * wi + bi * wr);
                    data[start + k] = (ar + tr, ai + ti);
                    data[start + k + half] = (ar - tr, ai - ti);
                }
            }
            half *= 2;
        }
    }
}

pub fn generate(samples: &[i16]) -> Signature {
    // Longer recordings use their middle twelve seconds.
    let limit = 12 * RATE;
    let samples = if samples.len() > limit {
        let start = samples.len() / 2 - limit / 2;
        &samples[start..start + limit]
    } else {
        samples
    };
    let fft = Fft::new();
    let hann: Vec<f64> = (1..=WINDOW)
        .map(|i| (std::f64::consts::PI * i as f64 / (WINDOW + 1) as f64).sin().powi(2))
        .collect();
    let mut ring = vec![0i16; WINDOW];
    let mut position = 0;
    let mut spectra = vec![[1e-10f32; BINS]; HISTORY];
    let mut spread = vec![[0f32; BINS]; HISTORY];
    spectra.iter_mut().for_each(|s| s.fill(0.));
    let mut work = vec![(0f64, 0f64); WINDOW];
    let mut bands: [Vec<Peak>; 4] = Default::default();

    for (pass, batch) in samples.chunks(HOP).enumerate() {
        ring[position..position + batch.len()].copy_from_slice(batch);
        position = (position + batch.len()) % WINDOW;
        for (i, slot) in work.iter_mut().enumerate() {
            *slot = (f64::from(ring[(position + i) % WINDOW]) * hann[i], 0.);
        }
        fft.run(&mut work);
        let current = &mut spectra[pass % HISTORY];
        for (out, (re, im)) in current.iter_mut().zip(&work) {
            *out = ((re * re + im * im) / f64::from(1 << 17)).max(1e-10) as f32;
        }

        // Widen peaks over neighbouring bins, then over earlier frames.
        let mut wide = *current;
        for i in 0..=1022 {
            wide[i] = wide[i].max(wide[i + 1]).max(wide[i + 2]);
        }
        spread[pass % HISTORY] = wide;
        for back in [1, 3, 6] {
            let earlier = &mut spread[(pass + HISTORY - back) % HISTORY];
            for (old, new) in earlier.iter_mut().zip(&wide) {
                *old = old.max(*new);
            }
        }
        if pass + 1 >= 46 {
            collect(pass + 1, &spectra, &spread, &mut bands);
        }
    }
    Signature {
        samples: samples.len(),
        bands,
    }
}

/// `done` counts finished frames. Offsets follow the ring positions of the original.
fn collect(done: usize, spectra: &[[f32; BINS]], spread: &[[f32; BINS]], bands: &mut [Vec<Peak>; 4]) {
    let at = |offset: isize| (done as isize + offset).rem_euclid(HISTORY as isize) as usize;
    let frame = &spectra[at(-46)];
    let near = &spread[at(-49)];
    for bin in 10..=1014usize {
        let value = frame[bin];
        if value < 1. / 64. || value < near[bin - 1] {
            continue;
        }
        let limit = [-10isize, -7, -4, -3, 1, 2, 5, 8]
            .iter()
            .map(|o| near[(bin as isize + o) as usize])
            .fold(0f32, f32::max);
        if value <= limit {
            continue;
        }
        let limit = [-53isize, -45, 165, 172, 179, 186, 193, 200, 214, 221, 228, 235, 242, 249]
            .iter()
            .map(|o| spread[at(*o)][bin - 1])
            .fold(limit, f32::max);
        if value <= limit {
            continue;
        }
        let level = |v: f32| f64::from(v).max(1. / 64.).ln() * 1477.3 + 6144.;
        let (magnitude, before, after) = (level(value), level(frame[bin - 1]), level(frame[bin + 1]));
        let curve = magnitude * 2. - before - after;
        let shift = (after - before) * 32. / curve;
        let corrected = (bin as f64 * 64. + shift) as i64 as u16;
        let hz = f64::from(corrected) * (RATE as f64 / 2. / 1024. / 64.);
        let band = match hz {
            h if h < 250. => continue,
            h if h < 520. => 0,
            h if h < 1450. => 1,
            h if h < 3500. => 2,
            h if h <= 5500. => 3,
            _ => continue,
        };
        bands[band].push(Peak {
            pass: (done - 46) as u32,
            magnitude: (magnitude + 0.5).floor() as i64 as u16,
            bin: corrected,
        });
    }
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |c, _| {
            if c & 1 == 1 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            }
        })
    })
}

impl Signature {
    pub fn millis(&self) -> u64 {
        (self.samples as f64 / RATE as f64 * 1000.).round() as u64
    }
    pub fn uri(&self) -> String {
        let mut body = Vec::new();
        for (band, peaks) in self.bands.iter().enumerate().filter(|(_, p)| !p.is_empty()) {
            let mut data = Vec::new();
            let mut last = 0;
            for peak in peaks {
                if peak.pass - last >= 0xff {
                    data.push(0xff);
                    data.extend(peak.pass.to_le_bytes());
                    last = peak.pass;
                }
                data.push((peak.pass - last) as u8);
                data.extend(peak.magnitude.wrapping_sub(1).to_le_bytes());
                data.extend(peak.bin.wrapping_sub(1).to_le_bytes());
                last = peak.pass;
            }
            body.extend((0x6003_0040u32 + band as u32).to_le_bytes());
            body.extend((data.len() as u32).to_le_bytes());
            body.extend(&data);
            body.resize(body.len().next_multiple_of(4), 0);
        }
        let size = body.len() as u32 + 8;
        let mut out = Vec::with_capacity(body.len() + 56);
        for word in [
            0xcafe_2580,
            0,
            size,
            0x9411_9c00,
            0,
            0,
            0,
            3 << 27,
            0,
            0,
            self.samples as u32 + (RATE as f64 * 0.24) as u32,
            (15 << 19) + 0x40000,
            0x4000_0000,
            size,
        ] {
            out.extend(word.to_le_bytes());
        }
        out.extend(body);
        let crc = crc32(&out[8..]);
        out[4..8].copy_from_slice(&crc.to_le_bytes());
        format!("data:audio/vnd.shazam.sig;base64,{}", STANDARD.encode(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Integer test signal, identical in the JavaScript generator used for the reference value.
    pub fn melody(seconds: usize) -> Vec<i16> {
        let mut noise = 12345u32;
        (0..seconds * RATE)
            .map(|i| {
                noise = noise.wrapping_mul(1103515245).wrapping_add(12345);
                let note = [220, 277, 330, 440, 554, 660, 880, 1318][i / 3200 % 8];
                let saw = |hz: usize| (i * hz % RATE) as i32 - RATE as i32 / 2;
                let v = saw(note) / 2 + saw(note * 3) / 5 + ((noise >> 16) as i32 % 900) - 450;
                v.clamp(-32768, 32767) as i16
            })
            .collect()
    }

    /// The original window is a table of rounded decimals, so a few magnitudes and fractional
    /// bins differ in the last digit. Every peak itself must be the same.
    /// In the third signal one peak ties with the next frame, so only its totals are compared.
    #[test]
    fn matches_the_original_generator() {
        for (seconds, places, count, bins, magnitudes) in [
            (6, "153e39b5db318a25e4d5d3fcf984f2fd", 482, 11986126, 11568489),
            (12, "6a712a719a950dd4e377c1af2c92496b", 994, 24867582, 23838222),
            (15, "", 1014, 25543359, 24265394),
        ] {
            let signature = generate(&melody(seconds));
            assert_eq!(signature.millis(), seconds.min(12) as u64 * 1000);
            let mut text = String::new();
            let (mut n, mut sum) = (0i64, 0i64);
            let mut places_sum = 0i64;
            for (band, peaks) in signature.bands.iter().enumerate() {
                for p in peaks {
                    text += &format!("{band}:{};", p.pass);
                    places_sum += i64::from(p.bin);
                    sum += i64::from(p.magnitude);
                    n += 1;
                }
            }
            assert_eq!(n, count, "{seconds} seconds");
            assert!(places.is_empty() || crate::catalog::md5_hex(text.as_bytes()) == places, "{seconds} seconds");
            println!("{seconds} s: bins {:+}, magnitudes {:+}", places_sum - bins as i64, sum - magnitudes as i64);
            assert!((places_sum - bins as i64).abs() <= n / 20, "{seconds} seconds, {places_sum}");
            assert!((sum - magnitudes as i64).abs() <= n / 20, "{seconds} seconds, {sum}");
        }
    }

    #[test]
    fn silence_has_no_peaks() {
        let signature = generate(&vec![0; RATE * 3]);
        assert!(signature.bands.iter().all(Vec::is_empty));
        assert!(signature.uri().len() > 60);
    }
}
