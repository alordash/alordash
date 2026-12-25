use std::arch::asm;
use std::arch::x86_64::*;
use std::hint::black_box;
use std::time::Duration;

use criterion::*;
use f32_vs_i32_simd::*;

const LANES: usize = 8;
const VECTORS: usize = 120;
const CHAIN_STEPS: usize = 1024;
/// Core 0 is usually busier with system work. On hybrid Intel CPUs first cores are P-cores.
const CORE_INDEX: usize = 2;

/// Fixed layout in one allocation, so 4K aliasing between buffers is same for every benchmark.
#[repr(C)]
struct Buffers<V, O = V> {
    left: [V; VECTORS],
    right: [V; VECTORS],
    output: [O; VECTORS],
}

#[target_feature(enable = "avx2")]
fn f32_buffers() -> Box<Buffers<__m256>> {
    Box::new(Buffers {
        left: std::array::from_fn(|index| _mm256_set1_ps(1.0 + index as f32 * 0.37)),
        right: std::array::from_fn(|index| _mm256_set1_ps(3.0 + index as f32 * 0.11)),
        output: [_mm256_setzero_ps(); VECTORS],
    })
}

#[target_feature(enable = "avx2")]
fn i32_buffers() -> Box<Buffers<__m256i>> {
    Box::new(Buffers {
        left: std::array::from_fn(|index| _mm256_set1_epi32(1_000_003 + index as i32 * 7_919)),
        right: std::array::from_fn(|index| _mm256_set1_epi32(3 + index as i32 * 11)),
        output: [_mm256_setzero_si256(); VECTORS],
    })
}

#[target_feature(enable = "avx2")]
fn i64_buffers() -> Box<Buffers<__m256i>> {
    Box::new(Buffers {
        left: std::array::from_fn(|index| _mm256_set1_epi64x((1 << 40) + index as i64 * 7_919)),
        right: std::array::from_fn(|index| _mm256_set1_epi64x(-(1 << 40) - index as i64 * 11)),
        output: [_mm256_setzero_si256(); VECTORS],
    })
}

#[target_feature(enable = "avx2")]
fn i64_pair_buffers() -> Box<Buffers<[__m256i; 2], __m256>> {
    Box::new(Buffers {
        left: std::array::from_fn(|index| {
            [_mm256_set1_epi64x((1 << 40) + index as i64 * 7_919); 2]
        }),
        right: std::array::from_fn(|index| [_mm256_set1_epi64x((1 << 40) - index as i64 * 11); 2]),
        output: [_mm256_setzero_ps(); VECTORS],
    })
}

macro_rules! bench_throughput {
    ($criterion:expr, $operation:literal, {
        $($variant:literal: $buffers:ident, |$left:ident, $right:ident| $body:expr;)+
    }) => {
        let mut group = $criterion.benchmark_group(concat!("throughput/", $operation));
        group.throughput(Throughput::Elements((VECTORS * LANES) as u64));
        $(
            let mut buffers = $buffers();
            group.bench_function($variant, |bencher| {
                bencher.iter(|| {
                    let Buffers { left, right, output } = black_box(&mut *buffers);
                    for ((output, &$left), &$right) in output.iter_mut().zip(&*left).zip(&*right) {
                        *output = $body;
                    }
                    black_box(output);
                });
            });
        )+
        group.finish();
    };
}

/// Every step needs result of previous step. Empty `asm!` keeps values in registers and stops
/// compiler from merging steps or moving work out of loop.
macro_rules! bench_latency {
    ($criterion:expr, $operation:literal, {
        $($variant:literal: $start:expr, $operand:expr, |$left:ident, $right:ident| $body:expr;)+
    }) => {
        let mut group = $criterion.benchmark_group(concat!("latency/", $operation));
        group.throughput(Throughput::Elements(CHAIN_STEPS as u64));
        $(
            group.bench_function($variant, |bencher| {
                bencher.iter(|| {
                    let mut $right = black_box($start);
                    let mut $left = black_box($operand);
                    for _ in 0..CHAIN_STEPS {
                        $right = $body;
                        unsafe {
                            asm!(
                                "/* {0} {1} */",
                                inout(ymm_reg) $left,
                                inout(ymm_reg) $right,
                                options(pure, nomem, nostack, preserves_flags)
                            );
                        }
                    }
                    $right
                });
            });
        )+
        group.finish();
    };
}

#[target_feature(enable = "avx2,fma")]
fn bench_all_throughput(criterion: &mut Criterion) {
    let f32_addend = _mm256_set1_ps(1.0);
    let i32_addend = _mm256_set1_epi32(1_000_000);

    bench_throughput!(criterion, "add", {
        "f32": f32_buffers, |left, right| f32x8::add(left, right);
        "i32": i32_buffers, |left, right| i32x8::add(left, right);
    });
    bench_throughput!(criterion, "min", {
        "f32": f32_buffers, |left, right| f32x8::min(left, right);
        "i32": i32_buffers, |left, right| i32x8::min(left, right);
    });
    bench_throughput!(criterion, "mul", {
        "f32": f32_buffers, |left, right| f32x8::mul(left, right);
        "i32": i32_buffers, |left, right| i32x8::mul(left, right);
        "i32_q30": i32_buffers, |left, right| i32x8::mul_q30(left, right);
    });
    bench_throughput!(criterion, "mul_add", {
        "f32": f32_buffers, |left, right| f32x8::mul_add(left, right, f32_addend);
        "i32": i32_buffers, |left, right| i32x8::add(i32x8::mul(left, right), i32_addend);
        "i32_q30": i32_buffers, |left, right| i32x8::add(i32x8::mul_q30(left, right), i32_addend);
    });
    bench_throughput!(criterion, "div", {
        "f32": f32_buffers, |left, right| f32x8::div(left, right);
        "i32": i32_buffers, |left, right| i32x8::div(left, right);
    });
    bench_throughput!(criterion, "sqrt", {
        "f32": f32_buffers, |left, _right| f32x8::sqrt(left);
        "i32": i32_buffers, |left, _right| i32x8::sqrt(left);
    });
    bench_throughput!(criterion, "cast_from_i64", {
        "f32": i64_buffers, |left, right| _mm256_castps_si256(f32x8::from_i64(left, right));
        "i32": i64_buffers, |left, right| i32x8::from_i64(left, right);
        "f32_via_i32": i64_buffers, |left, right| _mm256_castps_si256(_mm256_cvtepi32_ps(i32x8::from_i64(left, right)));
    });
    bench_throughput!(criterion, "sub_i64_to_f32", {
        "direct": i64_pair_buffers, |left, right| f32x8::from_i64(
            _mm256_sub_epi64(left[0], right[0]),
            _mm256_sub_epi64(left[1], right[1])
        );
        "via_i32": i64_pair_buffers, |left, right| f32x8::sub_i64_via_i32(left, right);
    });
}

#[target_feature(enable = "avx2,fma")]
fn bench_all_latency(criterion: &mut Criterion) {
    let f32_start = _mm256_set1_ps(1.5);
    let f32_operand = _mm256_set1_ps(1.0);
    let i32_start = _mm256_set1_epi32(997);
    let i32_operand = _mm256_set1_epi32(1_000_000);

    bench_latency!(criterion, "add", {
        "f32": f32_start, f32_operand, |left, right| f32x8::add(left, right);
        "i32": i32_start, i32_operand, |left, right| i32x8::add(left, right);
    });
    bench_latency!(criterion, "min", {
        "f32": f32_start, f32_operand, |left, right| f32x8::min(left, right);
        "i32": i32_start, i32_operand, |left, right| i32x8::min(left, right);
    });
    bench_latency!(criterion, "mul", {
        "f32": f32_start, f32_operand, |left, right| f32x8::mul(left, right);
        "i32": i32_start, i32_operand, |left, right| i32x8::mul(left, right);
        "i32_q30": i32_start, i32_operand, |left, right| i32x8::mul_q30(left, right);
    });
    bench_latency!(criterion, "mul_add", {
        "f32": f32_start, f32_operand, |left, right| f32x8::mul_add(left, right, f32_operand);
        "i32": i32_start, i32_operand, |left, right| i32x8::add(i32x8::mul(left, right), i32_operand);
        "i32_q30": i32_start, i32_operand, |left, right| i32x8::add(i32x8::mul_q30(left, right), i32_operand);
    });
    bench_latency!(criterion, "div", {
        "f32": f32_start, f32_operand, |left, right| f32x8::div(left, right);
        "i32": i32_start, i32_operand, |left, right| i32x8::div(left, right);
    });
    bench_latency!(criterion, "cast_from_i64", {
        "f32": i32_start, i32_operand, |left, right| _mm256_castps_si256(f32x8::from_i64(left, right));
        "i32": i32_start, i32_operand, |left, right| i32x8::from_i64(left, right);
        "f32_via_i32": i32_start, i32_operand, |left, right| _mm256_castps_si256(_mm256_cvtepi32_ps(i32x8::from_i64(left, right)));
    });
    bench_latency!(criterion, "sub_i64_to_f32", {
        "direct": i32_start, i32_operand, |left, right| _mm256_castps_si256(f32x8::from_i64(
            _mm256_sub_epi64(left, right),
            _mm256_sub_epi64(right, left)
        ));
        "via_i32": i32_start, i32_operand, |left, right| _mm256_castps_si256(
            f32x8::sub_i64_via_i32([left, right], [right, left])
        );
    });
}

fn pin_to_core() {
    let core_ids = core_affinity::get_core_ids().expect("core list should be available");
    let core_id = *core_ids
        .get(CORE_INDEX)
        .expect("CPU should have core with index `CORE_INDEX`");
    let is_pinned = core_affinity::set_for_current(core_id);
    assert!(is_pinned, "benchmark thread should be pinned to one core");
}

fn bench_all(criterion: &mut Criterion) {
    assert!(
        is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma"),
        "CPU should support AVX2 and FMA"
    );
    pin_to_core();
    unsafe {
        bench_all_throughput(criterion);
        bench_all_latency(criterion);
    }
}

criterion_group! {
    name = benches;
    config = Criterion::default()
        .warm_up_time(Duration::from_millis(400))
        .measurement_time(Duration::from_millis(1500));
    targets = bench_all
}
criterion_main!(benches);
