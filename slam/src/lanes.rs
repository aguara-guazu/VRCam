//! Four numbers at a time, which is what the processors of the phones and of the
//! computers do without being asked whether they can.
//!
//! The compiler does it by itself in simple loops, but not always, and not in the
//! same ones for both.

use std::ops::{Add, Mul, Sub};

#[cfg(target_arch = "aarch64")]
mod four {
    use std::arch::aarch64::*;

    pub type Four = float32x4_t;

    // SAFETY of all of them: NEON is part of every aarch64 processor, and what is
    // read or written is as long as the arrays that are given.
    #[inline(always)]
    pub fn load(v: &[f32; 4]) -> Four {
        unsafe { vld1q_f32(v.as_ptr()) }
    }
    #[inline(always)]
    pub fn store(v: Four, to: &mut [f32; 4]) {
        unsafe { vst1q_f32(to.as_mut_ptr(), v) }
    }
    #[inline(always)]
    pub fn all(v: f32) -> Four {
        unsafe { vdupq_n_f32(v) }
    }
    #[inline(always)]
    pub fn add(a: Four, b: Four) -> Four {
        unsafe { vaddq_f32(a, b) }
    }
    #[inline(always)]
    pub fn sub(a: Four, b: Four) -> Four {
        unsafe { vsubq_f32(a, b) }
    }
    #[inline(always)]
    pub fn mul(a: Four, b: Four) -> Four {
        unsafe { vmulq_f32(a, b) }
    }
    #[inline(always)]
    pub fn plus(sum: Four, a: Four, b: Four) -> Four {
        unsafe { vfmaq_f32(sum, a, b) }
    }
    #[inline(always)]
    pub fn sum(v: Four) -> f32 {
        unsafe { vaddvq_f32(v) }
    }
    #[inline(always)]
    pub fn whole(v: Four) -> Four {
        unsafe { vrndq_f32(v) }
    }
    #[inline(always)]
    pub fn integers(v: Four) -> [i32; 4] {
        let mut out = [0; 4];
        unsafe { vst1q_s32(out.as_mut_ptr(), vcvtq_s32_f32(v)) };
        out
    }
    #[inline(always)]
    pub fn split(words: [u32; 4]) -> [Four; 4] {
        unsafe {
            let (w, byte) = (vld1q_u32(words.as_ptr()), vdupq_n_u32(255));
            [vandq_u32(w, byte), vandq_u32(vshrq_n_u32::<8>(w), byte), vandq_u32(vshrq_n_u32::<16>(w), byte), vshrq_n_u32::<24>(w)].map(|v| vcvtq_f32_u32(v))
        }
    }
    #[inline(always)]
    pub fn row(bytes: &[u8; 16]) -> [[Four; 3]; 2] {
        unsafe {
            let here = vld1q_u8(bytes.as_ptr());
            [here, vextq_u8::<1>(here, here)].map(|v| {
                let (low, high) = (vmovl_u8(vget_low_u8(v)), vmovl_u8(vget_high_u8(v)));
                [vmovl_u16(vget_low_u16(low)), vmovl_u16(vget_high_u16(low)), vmovl_u16(vget_low_u16(high))].map(|v| vcvtq_f32_u32(v))
            })
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod four {
    use std::arch::x86_64::*;

    pub type Four = __m128;

    // SAFETY of all of them: SSE2 is part of every x86_64 processor, and what is
    // read or written is as long as the arrays that are given.
    #[inline(always)]
    pub fn load(v: &[f32; 4]) -> Four {
        unsafe { _mm_loadu_ps(v.as_ptr()) }
    }
    #[inline(always)]
    pub fn store(v: Four, to: &mut [f32; 4]) {
        unsafe { _mm_storeu_ps(to.as_mut_ptr(), v) }
    }
    #[inline(always)]
    pub fn all(v: f32) -> Four {
        unsafe { _mm_set1_ps(v) }
    }
    #[inline(always)]
    pub fn add(a: Four, b: Four) -> Four {
        unsafe { _mm_add_ps(a, b) }
    }
    #[inline(always)]
    pub fn sub(a: Four, b: Four) -> Four {
        unsafe { _mm_sub_ps(a, b) }
    }
    #[inline(always)]
    pub fn mul(a: Four, b: Four) -> Four {
        unsafe { _mm_mul_ps(a, b) }
    }
    #[inline(always)]
    pub fn plus(sum: Four, a: Four, b: Four) -> Four {
        add(sum, mul(a, b))
    }
    #[inline(always)]
    pub fn sum(v: Four) -> f32 {
        let mut all = [0.0; 4];
        store(v, &mut all);
        (all[0] + all[2]) + (all[1] + all[3])
    }
    #[inline(always)]
    pub fn whole(v: Four) -> Four {
        unsafe { _mm_cvtepi32_ps(_mm_cvttps_epi32(v)) }
    }
    #[inline(always)]
    pub fn integers(v: Four) -> [i32; 4] {
        let mut out = [0; 4];
        unsafe { _mm_storeu_si128(out.as_mut_ptr().cast(), _mm_cvttps_epi32(v)) };
        out
    }
    #[inline(always)]
    pub fn split(words: [u32; 4]) -> [Four; 4] {
        unsafe {
            let (w, byte) = (_mm_loadu_si128(words.as_ptr().cast()), _mm_set1_epi32(255));
            [_mm_and_si128(w, byte), _mm_and_si128(_mm_srli_epi32::<8>(w), byte), _mm_and_si128(_mm_srli_epi32::<16>(w), byte), _mm_srli_epi32::<24>(w)].map(|v| _mm_cvtepi32_ps(v))
        }
    }
    #[inline(always)]
    pub fn row(bytes: &[u8; 16]) -> [[Four; 3]; 2] {
        unsafe {
            let (here, none) = (_mm_loadu_si128(bytes.as_ptr().cast()), _mm_setzero_si128());
            [here, _mm_srli_si128::<1>(here)].map(|v| {
                let (low, high) = (_mm_unpacklo_epi8(v, none), _mm_unpackhi_epi8(v, none));
                [_mm_unpacklo_epi16(low, none), _mm_unpackhi_epi16(low, none), _mm_unpacklo_epi16(high, none)].map(|v| _mm_cvtepi32_ps(v))
            })
        }
    }
}

#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
mod four {
    pub type Four = [f32; 4];

    fn each(f: impl Fn(usize) -> f32) -> Four {
        std::array::from_fn(f)
    }
    pub fn load(v: &[f32; 4]) -> Four {
        *v
    }
    pub fn store(v: Four, to: &mut [f32; 4]) {
        *to = v;
    }
    pub fn all(v: f32) -> Four {
        [v; 4]
    }
    pub fn add(a: Four, b: Four) -> Four {
        each(|i| a[i] + b[i])
    }
    pub fn sub(a: Four, b: Four) -> Four {
        each(|i| a[i] - b[i])
    }
    pub fn mul(a: Four, b: Four) -> Four {
        each(|i| a[i] * b[i])
    }
    pub fn plus(sum: Four, a: Four, b: Four) -> Four {
        each(|i| sum[i] + a[i] * b[i])
    }
    pub fn sum(v: Four) -> f32 {
        (v[0] + v[2]) + (v[1] + v[3])
    }
    pub fn whole(v: Four) -> Four {
        v.map(f32::trunc)
    }
    pub fn integers(v: Four) -> [i32; 4] {
        v.map(|v| v as i32)
    }
    pub fn split(words: [u32; 4]) -> [Four; 4] {
        std::array::from_fn(|byte| each(|i| (words[i] >> (8 * byte) & 255) as f32))
    }
    pub fn row(bytes: &[u8; 16]) -> [[Four; 3]; 2] {
        std::array::from_fn(|right| std::array::from_fn(|part| each(|i| bytes[(part * 4 + i + right) % 16] as f32)))
    }
}

#[derive(Clone, Copy)]
pub struct F4(four::Four);

impl F4 {
    #[inline(always)]
    pub fn all(v: f32) -> F4 {
        F4(four::all(v))
    }

    #[inline(always)]
    pub fn load(v: &[f32; 4]) -> F4 {
        F4(four::load(v))
    }

    #[inline(always)]
    pub fn store(self, to: &mut [f32; 4]) {
        four::store(self.0, to);
    }

    /// This and the product of the other two.
    #[inline(always)]
    pub fn plus(self, a: F4, b: F4) -> F4 {
        F4(four::plus(self.0, a.0, b.0))
    }

    /// The four of them added.
    #[inline(always)]
    pub fn sum(self) -> f32 {
        four::sum(self.0)
    }

    /// Without what comes after the point.
    #[inline(always)]
    pub fn whole(self) -> F4 {
        F4(four::whole(self.0))
    }

    #[inline(always)]
    pub fn integers(self) -> [i32; 4] {
        four::integers(self.0)
    }

    /// The first bytes of the four words, the second ones, and so on.
    #[inline(always)]
    pub fn split(words: [u32; 4]) -> [F4; 4] {
        four::split(words).map(F4)
    }

    /// The first 12 bytes, and the 12 that start at the second one.
    #[inline(always)]
    pub fn row(bytes: &[u8; 16]) -> [[F4; 3]; 2] {
        four::row(bytes).map(|v| v.map(F4))
    }
}

impl Add for F4 {
    type Output = F4;
    #[inline(always)]
    fn add(self, other: F4) -> F4 {
        F4(four::add(self.0, other.0))
    }
}

impl Sub for F4 {
    type Output = F4;
    #[inline(always)]
    fn sub(self, other: F4) -> F4 {
        F4(four::sub(self.0, other.0))
    }
}

impl Mul for F4 {
    type Output = F4;
    #[inline(always)]
    fn mul(self, other: F4) -> F4 {
        F4(four::mul(self.0, other.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(v: F4) -> [f32; 4] {
        let mut to = [0.0; 4];
        v.store(&mut to);
        to
    }

    #[test]
    fn four_at_a_time_is_the_same_as_one_by_one() {
        let (a, b) = ([1.5, -2.25, 3.0, 100.75], [0.5, 4.0, -1.0, 2.0]);
        let (x, y) = (F4::load(&a), F4::load(&b));
        assert_eq!(out(x + y), [2.0, 1.75, 2.0, 102.75]);
        assert_eq!(out(x - y), [1.0, -6.25, 4.0, 98.75]);
        assert_eq!(out(x * y), [0.75, -9.0, -3.0, 201.5]);
        assert_eq!(out(F4::all(1.0).plus(x, y)), [1.75, -8.0, -2.0, 202.5]);
        assert_eq!(x.sum(), 103.0);
        assert_eq!(out(x.whole()), [1.0, -2.0, 3.0, 100.0]);
        assert_eq!(x.integers(), [1, -2, 3, 100]);
        let words = [[1, 2, 3, 4], [5, 6, 7, 8], [250, 251, 252, 253], [0, 255, 0, 255]].map(u32::from_le_bytes);
        assert_eq!(F4::split(words).map(out), [[1.0, 5.0, 250.0, 0.0], [2.0, 6.0, 251.0, 255.0], [3.0, 7.0, 252.0, 0.0], [4.0, 8.0, 253.0, 255.0]]);
        let bytes: [u8; 16] = std::array::from_fn(|i| 200 + i as u8);
        let [here, right] = F4::row(&bytes);
        for i in 0..12 {
            assert_eq!(out(here[i / 4])[i % 4], 200.0 + i as f32);
            assert_eq!(out(right[i / 4])[i % 4], 201.0 + i as f32);
        }
    }
}
