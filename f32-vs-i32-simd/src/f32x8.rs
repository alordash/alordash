use std::arch::x86_64::*;

#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn add(left: __m256, right: __m256) -> __m256 {
    _mm256_add_ps(left, right)
}

#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn min(left: __m256, right: __m256) -> __m256 {
    _mm256_min_ps(left, right)
}

#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn mul(left: __m256, right: __m256) -> __m256 {
    _mm256_mul_ps(left, right)
}

/// `left * right + addend` with single rounding.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn mul_add(left: __m256, right: __m256, addend: __m256) -> __m256 {
    _mm256_fmadd_ps(left, right, addend)
}

#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn div(left: __m256, right: __m256) -> __m256 {
    _mm256_div_ps(left, right)
}

#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn sqrt(value: __m256) -> __m256 {
    _mm256_sqrt_ps(value)
}
