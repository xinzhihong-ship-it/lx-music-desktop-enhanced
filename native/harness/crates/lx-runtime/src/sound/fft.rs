//! Radix-2 transform of complex values kept as two arrays, which the compiler can vectorise.

pub(super) struct Fft {
    size: usize,
    /// Cosines and negative sines of every pass, one pass after the other.
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl Fft {
    /// `size` must be a power of two.
    pub fn new(size: usize) -> Self {
        let (mut cos, mut sin) = (Vec::with_capacity(size), Vec::with_capacity(size));
        let mut half = 1;
        while half < size {
            for k in 0..half {
                let (s, c) = (-std::f64::consts::PI * k as f64 / half as f64).sin_cos();
                cos.push(c as f32);
                sin.push(s as f32);
            }
            half *= 2;
        }
        Self { size, cos, sin }
    }

    pub fn forward(&self, re: &mut [f32], im: &mut [f32]) {
        let (n, bits) = (self.size, self.size.trailing_zeros());
        let (re, im) = (&mut re[..n], &mut im[..n]);
        for i in 0..n {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let (mut half, mut at) = (1, 0);
        while half < n {
            let (cos, sin) = (&self.cos[at..at + half], &self.sin[at..at + half]);
            for (re, im) in re.chunks_exact_mut(half * 2).zip(im.chunks_exact_mut(half * 2)) {
                let (ar, br) = re.split_at_mut(half);
                let (ai, bi) = im.split_at_mut(half);
                for k in 0..half {
                    let tr = br[k] * cos[k] - bi[k] * sin[k];
                    let ti = br[k] * sin[k] + bi[k] * cos[k];
                    br[k] = ar[k] - tr;
                    bi[k] = ai[k] - ti;
                    ar[k] += tr;
                    ai[k] += ti;
                }
            }
            at += half;
            half *= 2;
        }
    }

    /// Without the division by the size.
    pub fn backward(&self, re: &mut [f32], im: &mut [f32]) {
        self.forward(im, re);
    }
}

/// Spectrum of a real signal: bins 0 to size / 2.
#[derive(Clone)]
pub(super) struct Bins {
    pub re: Vec<f32>,
    pub im: Vec<f32>,
}
impl Bins {
    pub fn new(count: usize) -> Self {
        Self { re: vec![0.; count], im: vec![0.; count] }
    }
    pub fn clear(&mut self) {
        self.re.fill(0.);
        self.im.fill(0.);
    }
}

/// Two real signals were transformed as one complex signal; this takes them apart.
pub(super) fn part(re: &[f32], im: &[f32], left: &mut Bins, right: &mut Bins) {
    let n = re.len();
    for k in 0..=n / 2 {
        let m = (n - k) % n;
        left.re[k] = (re[k] + re[m]) * 0.5;
        left.im[k] = (im[k] - im[m]) * 0.5;
        right.re[k] = (im[k] + im[m]) * 0.5;
        right.im[k] = (re[m] - re[k]) * 0.5;
    }
}

/// The reverse of [`part`], ready for `backward`.
pub(super) fn join(left: &Bins, right: &Bins, re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    for k in 0..=n / 2 {
        let m = (n - k) % n;
        re[m] = left.re[k] + right.im[k];
        im[m] = right.re[k] - left.im[k];
        re[k] = left.re[k] - right.im[k];
        im[k] = left.im[k] + right.re[k];
    }
}

#[test]
fn two_signals_survive_the_round_trip() {
    let fft = Fft::new(256);
    let a: Vec<f32> = (0..256).map(|i| (i as f32 * 0.37).sin()).collect();
    let b: Vec<f32> = (0..256).map(|i| ((i * i) as f32 * 0.011).cos()).collect();
    let (mut re, mut im) = (a.clone(), b.clone());
    fft.forward(&mut re, &mut im);
    let (mut left, mut right) = (Bins::new(129), Bins::new(129));
    part(&re, &im, &mut left, &mut right);
    // One bin against the definition.
    let bin = |x: &[f32], k: usize| {
        x.iter().enumerate().fold((0f64, 0f64), |(r, i), (n, v)| {
            let (s, c) = (-std::f64::consts::TAU * (n * k) as f64 / 256.).sin_cos();
            (r + *v as f64 * c, i + *v as f64 * s)
        })
    };
    for k in [0, 1, 15, 128] {
        let ((lr, li), (rr, ri)) = (bin(&a, k), bin(&b, k));
        let off = (left.re[k] as f64 - lr).abs() + (left.im[k] as f64 - li).abs() + (right.re[k] as f64 - rr).abs() + (right.im[k] as f64 - ri).abs();
        assert!(off < 1e-3, "bin {k}: {off}");
    }
    join(&left, &right, &mut re, &mut im);
    fft.backward(&mut re, &mut im);
    for i in 0..256 {
        assert!((re[i] / 256. - a[i]).abs() < 1e-5 && (im[i] / 256. - b[i]).abs() < 1e-5);
    }
}
