//! Large symmetric systems of equations.

use crate::hands::HANDS;

/// A symmetric matrix; only the part under the diagonal is used.
#[derive(Clone, Debug, Default)]
pub struct Square {
    pub size: usize,
    data: Vec<f64>,
}

/// Rows handled together, so that they stay near the processor.
const BLOCK: usize = 64;

/// Rows under which sharing them costs more than it gives.
const FEW: usize = 240;

impl Square {
    pub fn new(size: usize) -> Square {
        Square { size, data: vec![0.0; size * size] }
    }

    pub fn row(&self, i: usize) -> &[f64] {
        &self.data[i * self.size..(i + 1) * self.size]
    }

    pub fn row_mut(&mut self, i: usize) -> &mut [f64] {
        &mut self.data[i * self.size..(i + 1) * self.size]
    }

    pub fn at(&self, i: usize, j: usize) -> f64 {
        self.data[i * self.size + j]
    }

    pub fn add(&mut self, i: usize, j: usize, value: f64) {
        let (i, j) = if i >= j { (i, j) } else { (j, i) };
        self.data[i * self.size + j] += value;
    }

    /// Adds the block `m` with its corner at `i, j`. On the diagonal the whole
    /// block is given; elsewhere it goes to whichever side is used.
    pub fn add_block<const R: usize, const C: usize>(&mut self, i: usize, j: usize, m: &nalgebra::SMatrix<f64, R, C>) {
        if i >= j {
            for r in 0..R {
                let row = &mut self.data[(i + r) * self.size + j..(i + r) * self.size + j + C];
                for (c, value) in row.iter_mut().enumerate() {
                    *value += m[(r, c)];
                }
            }
        } else {
            for c in 0..C {
                let row = &mut self.data[(j + c) * self.size + i..(j + c) * self.size + i + R];
                for (r, value) in row.iter_mut().enumerate() {
                    *value += m[(r, c)];
                }
            }
        }
    }

    /// Adds another one of the same size.
    pub fn join(&mut self, other: &Square) {
        self.data.iter_mut().zip(&other.data).for_each(|(a, b)| *a += b);
    }

    /// Does something with each row from one on, several at the same time.
    pub fn each_row(&mut self, from: usize, work: impl Fn(usize, &mut [f64]) + Sync) {
        let n = self.size;
        let mut rest = &mut self.data[from * n..];
        if n - from < FEW {
            rest.chunks_exact_mut(n).enumerate().for_each(|(k, row)| work(from + k, row));
            return;
        }
        std::thread::scope(|scope| {
            let mut start = from;
            for hand in 1..=HANDS {
                // Under the diagonal, the last rows are the long ones.
                let part = hand as f64 / HANDS as f64;
                let end = if hand == HANDS { n } else { (((from * from) as f64 * (1.0 - part) + (n * n) as f64 * part).sqrt() as usize).clamp(start, n) };
                let (mine, others) = std::mem::take(&mut rest).split_at_mut((end - start) * n);
                rest = others;
                let work = &work;
                let mut run = move || mine.chunks_exact_mut(n).enumerate().for_each(|(k, row)| work(start + k, row));
                if hand == HANDS {
                    run();
                } else {
                    scope.spawn(run);
                }
                start = end;
            }
        });
    }

    /// Becomes the triangle whose square it is (Cholesky). `false` if there is none.
    pub fn factor(&mut self) -> bool {
        let n = self.size;
        let mut start = 0;
        while start < n {
            let end = (start + BLOCK).min(n);
            // What the rows and columns before this block say has been taken out
            // of it already.
            for i in start..end {
                let (before, rest) = self.data.split_at_mut(i * n);
                let row = &mut rest[..n];
                for j in start..i {
                    let other = &before[j * n..j * n + n];
                    row[j] = (row[j] - dot(&row[start..j], &other[start..j])) / other[j];
                }
                let left = row[i] - dot(&row[start..i], &row[start..i]);
                if left <= 0.0 || !left.is_finite() {
                    return false;
                }
                row[i] = left.sqrt();
            }
            let wide = end - start;
            let block: Vec<f64> = (start..end).flat_map(|i| &self.data[i * n + start..i * n + end]).copied().collect();
            self.each_row(end, |_, row| {
                let row = &mut row[start..end];
                for j in 0..wide {
                    let other = &block[j * wide..j * wide + wide];
                    row[j] = (row[j] - dot(&row[..j], &other[..j])) / other[j];
                }
            });
            let known: Vec<f64> = (end..n).flat_map(|i| &self.data[i * n + start..i * n + end]).copied().collect();
            self.each_row(end, |i, row| {
                let mine = &known[(i - end) * wide..(i - end + 1) * wide];
                for (x, theirs) in row[end..=i].iter_mut().zip(known.chunks_exact(wide)) {
                    *x -= dot(mine, theirs);
                }
            });
            start = end;
        }
        true
    }

    /// Solves the system, once [`Square::factor`] was done.
    pub fn solve(&self, b: &mut [f64]) {
        let n = self.size;
        for i in 0..n {
            let row = self.row(i);
            b[i] = (b[i] - dot(&row[..i], &b[..i])) / row[i];
        }
        for i in (0..n).rev() {
            let row = self.row(i);
            b[i] /= row[i];
            let value = b[i];
            for (x, r) in b[..i].iter_mut().zip(&row[..i]) {
                *x -= value * r;
            }
        }
    }
}

pub fn dot(a: &[f64], b: &[f64]) -> f64 {
    let mut sums = [0.0; 8];
    let (a8, b8) = (a.chunks_exact(8), b.chunks_exact(8));
    let rest: f64 = a8.remainder().iter().zip(b8.remainder()).map(|(x, y)| x * y).sum();
    for (x, y) in a8.zip(b8) {
        for i in 0..8 {
            sums[i] += x[i] * y[i];
        }
    }
    sums.iter().sum::<f64>() + rest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Dice;

    #[test]
    fn systems_are_solved() {
        let mut dice = Dice::new(1);
        for n in [1, 5, 64, 131, 700] {
            let wide: Vec<Vec<f64>> = (0..n).map(|_| (0..n).map(|_| dice.normal()).collect()).collect();
            let mut m = Square::new(n);
            for i in 0..n {
                for j in 0..=i {
                    m.add(i, j, dot(&wide[i], &wide[j]) + if i == j { 1.0 } else { 0.0 });
                }
            }
            let x: Vec<f64> = (0..n).map(|_| dice.normal()).collect();
            let mut b: Vec<f64> = (0..n).map(|i| (0..n).map(|j| m.at(i.max(j), i.min(j)) * x[j]).sum()).collect();
            assert!(m.factor());
            m.solve(&mut b);
            let worst = b.iter().zip(&x).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            assert!(worst < 1.0e-6, "{n} {worst}");
        }
        let mut m = Square::new(2);
        m.add(0, 0, 1.0);
        m.add(1, 0, 2.0);
        m.add(1, 1, 1.0);
        assert!(!m.factor());
    }
}
