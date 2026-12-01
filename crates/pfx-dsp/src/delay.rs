//! Integer delay lines.

/// A fixed-capacity delay with an adjustable whole-sample length. Used to
/// keep a dry signal in time with a processed one that has latency.
#[derive(Clone, Debug)]
pub struct Delay {
    buf: Vec<f32>,
    pos: usize,
    len: usize,
}

impl Delay {
    pub fn new(capacity: usize) -> Self {
        Self {
            buf: vec![0.0; capacity.max(1) + 1],
            pos: 0,
            len: 0,
        }
    }

    /// Set the delay in samples (clamped to the capacity).
    pub fn set_len(&mut self, len: usize) {
        self.len = len.min(self.buf.len() - 1);
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        if self.len == 0 {
            return x;
        }
        let n = self.buf.len();
        self.buf[self.pos] = x;
        let out = self.buf[(self.pos + n - self.len) % n];
        self.pos = (self.pos + 1) % n;
        out
    }

    pub fn reset(&mut self) {
        self.buf.fill(0.0);
    }
}
