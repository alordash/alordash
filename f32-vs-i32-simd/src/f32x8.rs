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

/// AVX2 has no `i64` to `f32` conversion, so it goes through `f64`. Value is rounded twice, so
/// result can differ from scalar `as f32` in last bit.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn from_i64(low: __m256i, high: __m256i) -> __m256 {
    let low = _mm256_cvtpd_ps(i64_to_f64(low));
    let high = _mm256_cvtpd_ps(i64_to_f64(high));
    _mm256_set_m128(high, low)
}

/// Places high 48 and low 16 bits into mantissas of two large `f64` numbers, then removes their
/// offsets. Works for every `i64` and rounds once.
#[inline]
#[target_feature(enable = "avx2,fma")]
fn i64_to_f64(value: __m256i) -> __m256d {
    const TWO_POW_52: f64 = (1_u64 << 52) as f64;
    const HIGH_OFFSET: f64 = 3.0 * (1_u128 << 67) as f64;
    const LOW_WORDS: i32 = 0b0011_0011;
    const TOP_WORD: i32 = 0b1000_1000;

    let high_bits =
        _mm256_blend_epi16::<LOW_WORDS>(_mm256_srai_epi32::<16>(value), _mm256_setzero_si256());
    let high = _mm256_castsi256_pd(_mm256_add_epi64(
        high_bits,
        _mm256_castpd_si256(_mm256_set1_pd(HIGH_OFFSET)),
    ));
    let low = _mm256_castsi256_pd(_mm256_blend_epi16::<TOP_WORD>(
        value,
        _mm256_castpd_si256(_mm256_set1_pd(TWO_POW_52)),
    ));
    _mm256_add_pd(
        _mm256_sub_pd(high, _mm256_set1_pd(HIGH_OFFSET + TWO_POW_52)),
        low,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_i64_matches_scalar_cast_through_f64() {
        // Arrange
        let values = [
            0,
            -1,
            (1 << 53) + 1,
            i64::MAX,
            i64::MIN,
            123_456_789_012_345_678,
            -65_537,
            -(1 << 48) - 1,
        ];
        let [low, high]: [__m256i; 2] = unsafe { std::mem::transmute(values) };
        let expected_lanes = values.map(|value| value as f64 as f32);
        assert!(is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma"));

        // Act
        let actual_lanes: [f32; 8] = unsafe { std::mem::transmute(from_i64(low, high)) };

        // Assert
        assert_eq!(actual_lanes, expected_lanes);
    }
}
