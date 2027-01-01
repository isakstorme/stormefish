//! Small layers between the hidden values and the score, for networks trained with `LAYERS`
//! (see training/README.md). The networks in the engine do not have them.
//!
//! The number of pieces chooses one of 8 sets of these layers:
//!
//! - The hidden values of each side are limited to 0 to 1, cut in two halves and multiplied in
//!   pairs, so that only half as many numbers, of 8 bits, enter the next layer.
//! - A layer to `FIRST` values. Inputs that are zero are skipped, four at a time, because the
//!   processor multiplies four numbers of 8 bits together.
//! - A layer to `SECOND` values, and one to the score. Each limits its inputs to 0 to 1 and
//!   squares them, like the output of the networks without these layers.
//!
//! Multiplying in pairs and several layers are described on
//! <https://www.chessprogramming.org/NNUE>. Skipping zeros in groups of four comes from the text
//! of <https://github.com/official-stockfish/nnue-pytorch/blob/master/docs/nnue.md>. The code and
//! the sizes of the numbers are our own.

use crate::network::{HIDDEN, OUTPUTS, Output, QA, QB, Values};

const SECOND: usize = 32;
/// Inputs of the first layer that are multiplied and skipped together.
const GROUPS: usize = HIDDEN / 4;
/// The products of two hidden values are divided by 2^9, so that one is 127.
const PRODUCT_SHIFT: i32 = 9;
/// One in the first layer's values: 127, times 64 for its weights.
const FIRST_ONE: i32 = 127 * 64;
/// Squares are divided by 2^12, so one is then 127 * 127.
const SQUARE_SHIFT: i32 = 12;
/// One in the weights of the second layer is 512. Its sums are divided by 2^10 to be as small
/// as those of the first, so one is then 127 * 127 / 2.
const SECOND_SHIFT: i32 = 10;
const SECOND_ONE: i32 = 127 * 127 / 2;
/// One in the score: the square of 127 * 127 / 2, divided by 2^12 and rounded, times 1024 for
/// the weights of the last layer.
const SCORE_ONE: i64 = 15_878 * 1024;

/// The part of the file after the hidden biases. `PAIRS` is half of `FIRST`, the number of values
/// in the first small layer. Everything is stored for each output in turn.
#[repr(C, align(64))]
pub struct Layers<const FIRST: usize, const PAIRS: usize> {
    /// For each group of four inputs, its weights for each value. The inputs are in the order of
    /// `place`.
    first: [[[[i8; 4]; FIRST]; GROUPS]; OUTPUTS],
    first_biases: [[i32; FIRST]; OUTPUTS],
    /// For each two inputs, their weights for each value.
    second: [[[[i16; 2]; SECOND]; PAIRS]; OUTPUTS],
    second_biases: [[i32; SECOND]; OUTPUTS],
    third: [[i16; SECOND]; OUTPUTS],
    third_biases: [i32; OUTPUTS],
}

/// Where the product of two hidden values goes: in each 32, the second and third eight change
/// places, because AVX2 packs them in this order. The trainer stores the weights the same way.
fn place(product: usize) -> usize {
    product / 32 * 32 + [0, 16, 8, 24][product % 32 / 8] + product % 8
}

/// Limits a value and squares it.
fn square(value: i32, one: i32) -> i32 {
    value.clamp(0, one).pow(2) >> SQUARE_SHIFT
}

impl<const FIRST: usize, const PAIRS: usize> Output for Layers<FIRST, PAIRS> {
    fn unscaled_score(&self, us: &Values, them: &Values, output: usize) -> i64 {
        const { assert!(FIRST == 2 * PAIRS && (FIRST == 8 || FIRST == 16)) };
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("bmi1") {
            // Safety: the processor has AVX2 and BMI1.
            return unsafe { self.score_avx2(us, them, output) };
        }
        self.score_plain(us, them, output)
    }
}

impl<const FIRST: usize, const PAIRS: usize> Layers<FIRST, PAIRS> {
    /// From the sum of the last layer.
    fn finish(&self, sum: i32, output: usize) -> i64 {
        (sum + self.third_biases[output]) as i64 * (QA * QB) as i64 / SCORE_ONE
    }

    fn score_plain(&self, us: &Values, them: &Values, output: usize) -> i64 {
        let mut inputs = [0u8; HIDDEN];
        for (values, inputs) in [us, them].into_iter().zip(inputs.chunks_exact_mut(HIDDEN / 2)) {
            let (left, right) = values.split_at(HIDDEN / 2);
            for i in 0..HIDDEN / 2 {
                let limited = |value: i16| (value as i32).clamp(0, QA);
                inputs[place(i)] = (limited(left[i]) * limited(right[i]) >> PRODUCT_SHIFT) as u8;
            }
        }
        let mut first = self.first_biases[output];
        for (inputs, weights) in inputs.as_chunks::<4>().0.iter().zip(&self.first[output]) {
            if *inputs != [0; 4] {
                for (sum, weights) in first.iter_mut().zip(weights) {
                    *sum += (0..4).map(|i| inputs[i] as i32 * weights[i] as i32).sum::<i32>();
                }
            }
        }
        let first = first.map(|sum| square(sum, FIRST_ONE));
        let mut second = self.second_biases[output];
        for (inputs, weights) in first.as_chunks::<2>().0.iter().zip(&self.second[output]) {
            for (sum, weights) in second.iter_mut().zip(weights) {
                *sum += inputs[0] * weights[0] as i32 + inputs[1] * weights[1] as i32;
            }
        }
        let second = second.map(|sum| square(sum >> SECOND_SHIFT, SECOND_ONE));
        let sum = second.iter().zip(&self.third[output]).map(|(&value, &weight)| value * weight as i32).sum();
        self.finish(sum, output)
    }

    /// The same as `score_plain`.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,bmi1")]
    fn score_avx2(&self, us: &Values, them: &Values, output: usize) -> i64 {
        use std::arch::x86_64::*;
        use std::mem::MaybeUninit;
        // Safety, for each: as many bytes as a register has, which need no alignment.
        let load = |numbers: &[i16; 16]| unsafe { _mm256_loadu_si256(numbers.as_ptr().cast()) };
        let load_bytes = |numbers: &[[i8; 4]; 8]| unsafe { _mm256_loadu_si256(numbers.as_ptr().cast()) };
        let load_pairs = |numbers: &[[i16; 2]; 8]| unsafe { _mm256_loadu_si256(numbers.as_ptr().cast()) };
        let load_biases = |numbers: &[i32; 8]| unsafe { _mm256_loadu_si256(numbers.as_ptr().cast()) };
        let zero = _mm256_setzero_si256();
        // Packs 16 sums as numbers of 2 bytes, limits and squares them.
        let squares = |low, high, one: i32| {
            let sums = _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_packs_epi32(low, high));
            let values = _mm256_min_epi16(_mm256_max_epi16(sums, zero), _mm256_set1_epi16(one as i16));
            // Keeps the upper 16 of 32 bits. Both are multiplied by 4 before, to keep more.
            let values = _mm256_slli_epi16::<{ (16 - SQUARE_SHIFT) / 2 }>(values);
            _mm256_mulhi_epi16(values, values)
        };

        // The products, and a bit for each group that is not zero.
        let one = _mm256_set1_epi16(QA as i16);
        let mut inputs = [const { MaybeUninit::<__m256i>::uninit() }; HIDDEN / 32];
        let mut active = [0u8; HIDDEN / 32];
        for (side, values) in [us, them].into_iter().enumerate() {
            let (left, right) = values.split_at(HIDDEN / 2);
            let (left, right) = (left.as_chunks::<16>().0, right.as_chunks::<16>().0);
            let multiply = |i: usize| {
                let left = _mm256_min_epi16(_mm256_max_epi16(load(&left[i]), zero), one);
                // If this one is negative, so is the product, and packing makes it zero.
                let right = _mm256_min_epi16(load(&right[i]), one);
                _mm256_mulhi_epi16(_mm256_slli_epi16::<{ 16 - PRODUCT_SHIFT }>(left), right)
            };
            for i in 0..HIDDEN / 64 {
                let products = _mm256_packus_epi16(multiply(2 * i), multiply(2 * i + 1));
                let at = side * (HIDDEN / 64) + i;
                inputs[at].write(products);
                active[at] = _mm256_movemask_ps(_mm256_castsi256_ps(_mm256_cmpgt_epi32(products, zero))) as u8;
            }
        }
        // Safety: the loops above wrote all of it, and the sizes are equal.
        let inputs: &[i32; GROUPS] = unsafe { &*inputs.as_ptr().cast() };

        let weights = &self.first[output];
        let mut sums = [zero; 2];
        let mut add = |first_group: usize, mut active: u64| {
            while active != 0 {
                let group = first_group + active.trailing_zeros() as usize;
                active &= active - 1;
                let inputs = _mm256_set1_epi32(inputs[group]);
                for (sum, weights) in sums.iter_mut().zip(weights[group].as_chunks::<8>().0) {
                    // At most 2 * 127 * 128, which fits in an i16.
                    let pairs = _mm256_maddubs_epi16(inputs, load_bytes(weights));
                    *sum = _mm256_add_epi32(*sum, _mm256_madd_epi16(pairs, _mm256_set1_epi16(1)));
                }
            }
        };
        let (words, rest) = active.as_chunks::<8>();
        for (i, word) in words.iter().enumerate() {
            add(64 * i, u64::from_le_bytes(*word));
        }
        for (i, &byte) in rest.iter().enumerate() {
            add(64 * words.len() + 8 * i, byte as u64);
        }
        for (sum, biases) in sums.iter_mut().zip(self.first_biases[output].as_chunks::<8>().0) {
            *sum = _mm256_add_epi32(*sum, load_biases(biases));
        }
        // Safety: the sizes are equal, and any bytes are valid numbers.
        let first: [i32; 8] = unsafe { std::mem::transmute(squares(sums[0], sums[1], FIRST_ONE)) };

        let mut sums = [zero; SECOND / 8];
        for (&pair, weights) in first.iter().zip(&self.second[output]) {
            for (sum, weights) in sums.iter_mut().zip(weights.as_chunks::<8>().0) {
                *sum = _mm256_add_epi32(*sum, _mm256_madd_epi16(_mm256_set1_epi32(pair), load_pairs(weights)));
            }
        }
        for (sum, biases) in sums.iter_mut().zip(self.second_biases[output].as_chunks::<8>().0) {
            *sum = _mm256_srai_epi32::<SECOND_SHIFT>(_mm256_add_epi32(*sum, load_biases(biases)));
        }

        let mut total = zero;
        for (sums, weights) in sums.as_chunks::<2>().0.iter().zip(self.third[output].as_chunks::<16>().0) {
            let products = _mm256_madd_epi16(squares(sums[0], sums[1], SECOND_ONE), load(weights));
            total = _mm256_add_epi32(total, products);
        }
        // Safety: any bytes are valid numbers.
        let total: [i32; 8] = unsafe { std::mem::transmute(total) };
        self.finish(total.iter().sum(), output)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::network::tests::Definition;

    impl<const FIRST: usize, const PAIRS: usize> Definition for Layers<FIRST, PAIRS> {
        fn slow_score(&self, values: &[Vec<i64>; 2], output: usize) -> i64 {
            let sum = |bias: i32, products: &mut dyn Iterator<Item = (i64, i64)>| {
                bias as i64 + products.map(|(value, weight)| value * weight).sum::<i64>()
            };
            let limit = |value: i64, one: i64| value.clamp(0, one);
            let first: Vec<i64> = (0..FIRST).map(|n| {
                let total = sum(self.first_biases[output][n], &mut (0..HIDDEN).map(|i| {
                    let (values, i_in_side) = (&values[i / (HIDDEN / 2)], i % (HIDDEN / 2));
                    let product = limit(values[i_in_side], 255) * limit(values[i_in_side + HIDDEN / 2], 255) / 512;
                    (product, self.first[output][place(i) / 4][n][place(i) % 4] as i64)
                }));
                limit(total, 8128).pow(2) / 4096
            }).collect();
            let second: Vec<i64> = (0..SECOND).map(|n| {
                let weights = self.second[output].iter().flat_map(|weights| weights[n]);
                let total = sum(self.second_biases[output][n], &mut first.iter().copied().zip(weights.map(i64::from)));
                limit(total.div_euclid(1024), 8064).pow(2) / 4096
            }).collect();
            let weights = self.third[output].iter().map(|&weight| weight as i64);
            sum(self.third_biases[output], &mut second.into_iter().zip(weights)) * 255 * 64 / (15_878 * 1024)
        }

        fn check_range(&self) {
            // Each sum is largest if the inputs are as large as possible where the weight is
            // positive and 0 elsewhere, and smallest the other way around.
            let check = |bias: i32, largest: i32, weights: &mut dyn Iterator<Item = i32>| {
                let total: i64 = weights.map(|weight| weight.abs() as i64).sum();
                assert!(total * largest as i64 + (bias as i64).abs() <= i32::MAX as i64);
            };
            for output in 0..OUTPUTS {
                for n in 0..FIRST {
                    let weights = self.first[output].iter().flat_map(|group| group[n]);
                    check(self.first_biases[output][n], 127, &mut weights.map(i32::from));
                }
                for n in 0..SECOND {
                    let weights = self.second[output].iter().flat_map(|pair| pair[n]);
                    check(self.second_biases[output][n], 127 * 127, &mut weights.map(i32::from));
                }
                check(self.third_biases[output], 126 * 126, &mut self.third[output].iter().map(|&w| w as i32));
            }
        }
    }

    /// Made-up weights whose outputs and inputs all differ, as the file has them. The trainer's
    /// function `made_up_layers` makes the same ones. They do not depend on `HIDDEN`: an input
    /// of the first layer is known by its side and its place among the products of that side.
    pub fn made_up_file<const FIRST: usize>() -> Vec<u8> {
        let mut file = Vec::new();
        for output in 0..OUTPUTS {
            let mut weights = vec![0u8; FIRST * HIDDEN];
            for i in 0..HIDDEN {
                let (side, product) = (i / (HIDDEN / 2), i % (HIDDEN / 2));
                for n in 0..FIRST {
                    let weight = (output * 37 + n * 53 + side * 71 + product * 29) % 127;
                    weights[place(i) / 4 * 4 * FIRST + 4 * n + place(i) % 4] = (weight as i8 - 63) as u8;
                }
            }
            file.extend(weights);
        }
        let mut add = |number: i32, bytes: usize| file.extend(&number.to_le_bytes()[..bytes]);
        for i in 0..OUTPUTS * FIRST {
            add(((i / FIRST * 1009 + i % FIRST * 701) % 4001) as i32, 4);
        }
        for output in 0..OUTPUTS {
            for pair in 0..FIRST / 2 {
                for i in 0..2 * SECOND {
                    add(((output * 211 + (2 * pair + i % 2) * 307 + i / 2 * 97) % 1801) as i32 - 900, 2);
                }
            }
        }
        for i in 0..OUTPUTS * SECOND {
            add(((i / SECOND * 500_009 + i % SECOND * 700_001) % 4_000_037) as i32, 4);
        }
        for i in 0..OUTPUTS * SECOND {
            add(((i / SECOND * 409 + i % SECOND * 811) % 3001) as i32 - 1500, 2);
        }
        for output in 0..OUTPUTS {
            add(output as i32 * 1_000_000 - 3_500_000, 4);
        }
        file
    }

    fn check<const FIRST: usize, const PAIRS: usize>() {
        // Safety: whole numbers, for which any bytes are valid.
        let mut layers: Box<Layers<FIRST, PAIRS>> = unsafe { Box::new_zeroed().assume_init() };
        let file = made_up_file::<FIRST>();
        assert_eq!(file.len().next_multiple_of(64), size_of_val(&*layers));
        // Safety: as above, and the file is not longer than the layers.
        unsafe { std::ptr::copy_nonoverlapping(file.as_ptr(), (&raw mut *layers).cast(), file.len()) };
        layers.check_range();
        let mut random = 1u64;
        let mut random = || {
            // Xorshift, by George Marsaglia
            random ^= random << 13;
            random ^= random >> 7;
            random ^= random << 17;
            random
        };
        let mut scores = Vec::new();
        for round in 0..1000 {
            // From almost no inputs to almost all.
            let active = random() % 9;
            let mut values = || -> Values {
                std::array::from_fn(|_| match random() % 64 {
                    0 => i16::MIN,
                    1 => i16::MAX,
                    2 => 255,
                    _ if random() % 8 < active => (random() % 300) as i16,
                    _ => -((random() % 300) as i16),
                })
            };
            let (us, them) = (values(), values());
            let output = round % OUTPUTS;
            let score = layers.unscaled_score(&us, &them, output);
            assert_eq!(score, layers.score_plain(&us, &them, output), "{FIRST}, {round}");
            let values = [us, them].map(|values| values.map(i64::from).to_vec());
            assert_eq!(score, layers.slow_score(&values, output), "{FIRST}, {round}");
            scores.push(score);
        }
        scores.sort();
        scores.dedup();
        assert!(scores.len() > 800, "most scores are equal: {}", scores.len());
    }

    #[test]
    fn plain_and_avx2_match_the_definition() {
        check::<8, 4>();
        check::<16, 8>();
    }
}
