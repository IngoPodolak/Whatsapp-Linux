//! Combined progress over several parts, weighted by their size (MECHANICS.md, section 4).

pub struct ProgressAggregator {
    weights: Vec<u64>,
    percent: Vec<f64>,
    total_weight: u64,
    last_forwarded: f64,
}

impl ProgressAggregator {
    pub fn new(weights: &[i64]) -> Self {
        let mut w: Vec<u64> = weights.iter().map(|&x| if x > 0 { x as u64 } else { 0 }).collect();
        let mut total: u64 = w.iter().sum();
        if total == 0 && !w.is_empty() {
            // no sizes known: every part weighs the same
            w.iter_mut().for_each(|x| *x = 1);
            total = w.len() as u64;
        }
        Self { percent: vec![0.0; w.len()], weights: w, total_weight: total, last_forwarded: -1.0 }
    }

    /// Report one part's percentage; returns the overall percentage (0..100), never lower than before.
    pub fn report(&mut self, index: usize, part_percent: f64) -> f64 {
        if index >= self.percent.len() || self.total_weight == 0 {
            return self.last_forwarded.max(0.0);
        }
        let p = part_percent.clamp(0.0, 100.0);
        if p > self.percent[index] {
            self.percent[index] = p;
        }
        let done: f64 = self
            .percent
            .iter()
            .zip(&self.weights)
            .map(|(pct, w)| pct / 100.0 * *w as f64)
            .sum();
        let mut overall = done / self.total_weight as f64 * 100.0;
        if overall < self.last_forwarded {
            overall = self.last_forwarded;
        }
        self.last_forwarded = overall;
        overall
    }

    pub fn complete(&mut self, index: usize) -> f64 {
        self.report(index, 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weighted_and_monotonic() {
        let mut a = ProgressAggregator::new(&[300, 100]);
        assert_eq!(a.report(0, 50.0), 37.5);
        assert_eq!(a.report(0, 10.0), 37.5);
        assert_eq!(a.complete(1), 62.5);
        let mut u = ProgressAggregator::new(&[0, 0]);
        assert_eq!(u.report(1, 100.0), 50.0);
    }
}
