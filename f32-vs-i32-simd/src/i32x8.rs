use std::arch::x86_64::*;

pub const Q30_FRACTION_BITS: i32 = 30;

#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn add(left: __m256i, right: __m256i) -> __m256i {
    _mm256_add_epi32(left, right)
}

#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn min(left: __m256i, right: __m256i) -> __m256i {
    _mm256_min_epi32(left, right)
}

/// Low 32 bits of product, same as `i32::wrapping_mul`.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn mul(left: __m256i, right: __m256i) -> __m256i {
    _mm256_mullo_epi32(left, right)
}

/// `left * right / 2^30` through 64-bit product, rounded to nearest, ties toward +infinity.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn mul_q30(left: __m256i, right: __m256i) -> __m256i {
    const ODD_LANES: i32 = 0b1010_1010;
    const ODD_LANE_SHIFT: i32 = 32 - Q30_FRACTION_BITS;

    let half = _mm256_set1_epi64x(1 << (Q30_FRACTION_BITS - 1));
    let even_product = _mm256_mul_epi32(left, right);
    let odd_product = _mm256_mul_epi32(
        _mm256_srli_epi64::<32>(left),
        _mm256_srli_epi64::<32>(right),
    );
    let even_result = _mm256_srli_epi64::<Q30_FRACTION_BITS>(_mm256_add_epi64(even_product, half));
    let odd_result = _mm256_slli_epi64::<ODD_LANE_SHIFT>(_mm256_add_epi64(odd_product, half));
    _mm256_blend_epi32::<ODD_LANES>(even_result, odd_result)
}

/// Truncating division. AVX2 has no integer division, so it goes through `f64`, which is exact.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn div(left: __m256i, right: __m256i) -> __m256i {
    let low = _mm256_div_pd(low_to_f64(left), low_to_f64(right));
    let high = _mm256_div_pd(high_to_f64(left), high_to_f64(right));
    truncate_to_i32(low, high)
}

/// Floor of square root for non-negative lanes, through `f64`.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn sqrt(value: __m256i) -> __m256i {
    let low = _mm256_sqrt_pd(low_to_f64(value));
    let high = _mm256_sqrt_pd(high_to_f64(value));
    truncate_to_i32(low, high)
}

/// Low 32 bits of every `i64` lane, same as `as i32`.
#[inline]
#[target_feature(enable = "avx2,fma")]
pub fn from_i64(low: __m256i, high: __m256i) -> __m256i {
    const EVEN_LANES: i32 = 0b10_00_10_00;
    const RESTORE_ORDER: i32 = 0b11_01_10_00;

    let interleaved =
        _mm256_shuffle_ps::<EVEN_LANES>(_mm256_castsi256_ps(low), _mm256_castsi256_ps(high));
    _mm256_permute4x64_epi64::<RESTORE_ORDER>(_mm256_castps_si256(interleaved))
}

#[inline]
#[target_feature(enable = "avx2,fma")]
fn low_to_f64(value: __m256i) -> __m256d {
    _mm256_cvtepi32_pd(_mm256_castsi256_si128(value))
}

#[inline]
#[target_feature(enable = "avx2,fma")]
fn high_to_f64(value: __m256i) -> __m256d {
    _mm256_cvtepi32_pd(_mm256_extracti128_si256::<1>(value))
}

#[inline]
#[target_feature(enable = "avx2,fma")]
fn truncate_to_i32(low: __m256d, high: __m256d) -> __m256i {
    _mm256_set_m128i(_mm256_cvttpd_epi32(high), _mm256_cvttpd_epi32(low))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: [i32; 8] = [
        0,
        7,
        -7,
        i32::MAX,
        i32::MIN,
        1 << 30,
        -123_456_789,
        1_999_999_999,
    ];
    const RIGHT: [i32; 8] = [5, 2, 2, i32::MAX, 3, -(1 << 30), 987_654_321, -46_341];

    fn apply(
        operation: unsafe fn(__m256i, __m256i) -> __m256i,
        left: [i32; 8],
        right: [i32; 8],
    ) -> [i32; 8] {
        assert!(is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma"));
        unsafe {
            let result = operation(
                _mm256_loadu_si256(left.as_ptr().cast()),
                _mm256_loadu_si256(right.as_ptr().cast()),
            );
            std::mem::transmute(result)
        }
    }

    #[test]
    fn from_i64_matches_scalar() {
        // Arrange
        let values = [
            0,
            -1,
            1 << 32,
            i64::MAX,
            i64::MIN,
            123_456_789_012,
            -5,
            1 << 31,
        ];
        let [low, high]: [__m256i; 2] = unsafe { std::mem::transmute(values) };
        let expected_lanes = values.map(|value| value as i32);
        assert!(is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma"));

        // Act
        let actual_lanes: [i32; 8] = unsafe { std::mem::transmute(from_i64(low, high)) };

        // Assert
        assert_eq!(actual_lanes, expected_lanes);
    }

    #[test]
    fn mul_q30_matches_scalar() {
        // Arrange
        let expected_lanes: [i32; 8] = std::array::from_fn(|lane| {
            let product = i64::from(LEFT[lane]) * i64::from(RIGHT[lane]);
            ((product + (1 << 29)) >> 30) as i32
        });

        // Act
        let actual_lanes = apply(mul_q30, LEFT, RIGHT);

        // Assert
        assert_eq!(actual_lanes, expected_lanes);
    }

    #[test]
    fn div_matches_scalar() {
        // Arrange
        let expected_lanes: [i32; 8] = std::array::from_fn(|lane| LEFT[lane] / RIGHT[lane]);

        // Act
        let actual_lanes = apply(div, LEFT, RIGHT);

        // Assert
        assert_eq!(actual_lanes, expected_lanes);
    }

    #[test]
    fn sqrt_matches_scalar() {
        // Arrange
        let values = [
            0,
            1,
            3,
            4,
            46_340 * 46_340 - 1,
            46_340 * 46_340,
            99,
            i32::MAX,
        ];
        let expected_lanes = values.map(i32::isqrt);

        // Act
        let actual_lanes = apply(|value, _| unsafe { sqrt(value) }, values, values);

        // Assert
        assert_eq!(actual_lanes, expected_lanes);
    }
}
