//! An experiment about speed only: what two small layers between the hidden values and the
//! score would cost. The weights are made up, so the results mean nothing, and the engine does
//! not use them: only `stormefish bench-layers` computes them, in place of the present output,
//! while the search gets the scores that the real network gave before.
//!
//! The layers, for the output that the number of pieces chooses:
//!
//! - The hidden values of each side are cut in two halves and multiplied in pairs, so that only
//!   half as many numbers, of 8 bits, enter the next layer.
//! - A layer to `FIRST` values. Inputs that are zero are skipped, four at a time, because the
//!   processor multiplies four numbers of 8 bits together.
//! - A layer to `SECOND` values, and one to the score, both squared like the present output.
//!
//! Multiplying in pairs and several layers are described on
//! <https://www.chessprogramming.org/NNUE>. Skipping zeros in groups of four comes from the text
//! of <https://github.com/official-stockfish/nnue-pytorch/blob/master/docs/nnue.md>, which also
//! says that at most 15% of the inputs of such a layer are usually not zero. The code is our own.

use std::hint::black_box;
use std::mem::MaybeUninit;

use crate::network::{HIDDEN, OUTPUTS, QA, Values};

/// Inputs of the first layer that are multiplied and skipped together.
const GROUPS: usize = HIDDEN / 4;
/// The products of two hidden values are divided by 2^9, so that they are at most 127.
const PRODUCT_SHIFT: i32 = 9;
/// One is 254 after the first layer with this shift, if its weights have one as 64.
const FIRST_SHIFT: i32 = 5;
const SECOND_SHIFT: i32 = 6;

/// Made-up weights. `PAIRS` is half of `FIRST`.
#[repr(C, align(64))]
struct Layers<const FIRST: usize, const PAIRS: usize, const SECOND: usize> {
    first: [[[[i8; 4]; FIRST]; GROUPS]; OUTPUTS],
    second: [[[[i16; 2]; SECOND]; PAIRS]; OUTPUTS],
    third: [[i16; SECOND]; OUTPUTS],
    first_biases: [[i32; FIRST]; OUTPUTS],
    second_biases: [[i32; SECOND]; OUTPUTS],
}

/// SplitMix64
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// From -`limit` to `limit`.
    fn weight(&mut self, limit: i32) -> i32 {
        (self.next() % (2 * limit as u64 + 1)) as i32 - limit
    }
}

/// Which inputs of the first layer are zero, and the rest are not. How many they are depends on
/// the training, so here it is chosen. The second half repeats the first: starting at different
/// places gives different positions different inputs, and always as many.
#[repr(align(64))]
struct Mask([u8; 2 * HIDDEN]);

impl Mask {
    fn new(percent_of_groups: u64) -> Mask {
        let mut random = Random(percent_of_groups);
        let mut mask = Mask([0; 2 * HIDDEN]);
        let mut groups: Vec<usize> = (0..GROUPS).collect();
        groups.sort_by_cached_key(|_| random.next());
        for group in &groups[..GROUPS * percent_of_groups as usize / 100] {
            for group in [*group, GROUPS + group] {
                mask.0.as_chunks_mut::<4>().0[group] = [255; 4];
            }
        }
        mask
    }

    fn part(&self, position: usize) -> &[u8; HIDDEN] {
        let group = (position.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32) % GROUPS;
        self.0[4 * group..].first_chunk().unwrap()
    }
}

impl<const FIRST: usize, const PAIRS: usize, const SECOND: usize> Layers<FIRST, PAIRS, SECOND> {
    fn made_up() -> Box<Self> {
        const { assert!(FIRST == 2 * PAIRS && FIRST.is_multiple_of(8) && FIRST <= 16) };
        const { assert!(SECOND.is_multiple_of(16) && SECOND <= 32) };
        // Safety: any bytes are valid numbers.
        let mut layers: Box<Self> = unsafe { Box::new_zeroed().assume_init() };
        let mut random = Random(1);
        for w in layers.first.as_flattened_mut().as_flattened_mut().as_flattened_mut() {
            *w = random.weight(127) as i8;
        }
        for w in layers.second.as_flattened_mut().as_flattened_mut().as_flattened_mut() {
            *w = random.weight(127) as i16;
        }
        for w in layers.third.as_flattened_mut() {
            *w = random.weight(127) as i16;
        }
        for bias in layers.first_biases.as_flattened_mut().iter_mut().chain(layers.second_biases.as_flattened_mut()) {
            *bias = random.weight(8000);
        }
        layers
    }

    /// With a `mask`, it decides which inputs are zero, instead of the hidden values.
    #[inline(always)]
    fn score(&self, us: &Values, them: &Values, output: usize, mask: Option<&[u8; HIDDEN]>) -> i32 {
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") {
            // Safety: the processor has AVX2.
            return unsafe {
                match mask {
                    None => self.score_avx2::<false>(us, them, output, None),
                    mask => self.score_avx2::<true>(us, them, output, mask),
                }
            };
        }
        self.score_plain(us, them, output, mask)
    }

    fn score_plain(&self, us: &Values, them: &Values, output: usize, mask: Option<&[u8; HIDDEN]>) -> i32 {
        let one = QA as i16;
        let mut inputs = [0u8; HIDDEN];
        for (values, inputs) in [us, them].into_iter().zip(inputs.chunks_exact_mut(HIDDEN / 2)) {
            let (left, right) = values.split_at(HIDDEN / 2);
            for i in 0..HIDDEN / 2 {
                let product = left[i].clamp(0, one) as i32 * right[i].clamp(0, one) as i32;
                // The order in which AVX2 packs them: the second and third eight of each 32
                // change places. In a real network, the file would have the weights in this order.
                let to = i / 32 * 32 + [0, 16, 8, 24][i % 32 / 8] + i % 8;
                inputs[to] = (product >> PRODUCT_SHIFT) as u8;
            }
        }
        if let Some(mask) = mask {
            for (input, mask) in inputs.iter_mut().zip(mask) {
                *input = (*input | 1) & mask;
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
        let first = first.map(|sum| {
            let value = (sum >> FIRST_SHIFT).clamp(0, QA);
            value * value >> 8
        });
        let mut second = self.second_biases[output];
        for (inputs, weights) in first.as_chunks::<2>().0.iter().zip(&self.second[output]) {
            for (sum, weights) in second.iter_mut().zip(weights) {
                *sum += inputs[0] * weights[0] as i32 + inputs[1] * weights[1] as i32;
            }
        }
        let third = second.iter().zip(&self.third[output]).map(|(sum, &weight)| {
            let value = (sum >> SECOND_SHIFT).clamp(0, QA);
            value * value * weight as i32
        });
        third.sum()
    }

    /// The same as `score_plain`.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,bmi1")]
    fn score_avx2<const MASKED: bool>(&self, us: &Values, them: &Values, output: usize, mask: Option<&[u8; HIDDEN]>) -> i32 {
        use std::arch::x86_64::*;
        // Safety, for both: as many numbers as fit in a register, which need no alignment.
        let load = |numbers: &[i16; 16]| unsafe { _mm256_loadu_si256(numbers.as_ptr().cast()) };
        let load_bytes = |bytes: &[u8; 32]| unsafe { _mm256_loadu_si256(bytes.as_ptr().cast()) };
        let zero = _mm256_setzero_si256();
        let one = _mm256_set1_epi16(QA as i16);
        // Sums of 4 bytes to whole numbers of 2 bytes, from 0 to QA.
        let shorten = |low, high| {
            let packed = _mm256_permute4x64_epi64::<0b11_01_10_00>(_mm256_packs_epi32(low, high));
            _mm256_min_epi16(_mm256_max_epi16(packed, zero), one)
        };

        // The products, and a bit for each group that is not zero.
        let mut inputs = [const { MaybeUninit::<__m256i>::uninit() }; HIDDEN / 32];
        let mut active = [0u64; GROUPS / 64];
        for (side, values) in [us, them].into_iter().enumerate() {
            let (left, right) = values.split_at(HIDDEN / 2);
            let (left, right) = (left.as_chunks::<16>().0, right.as_chunks::<16>().0);
            let multiply = |i: usize| {
                let left = _mm256_min_epi16(_mm256_max_epi16(load(&left[i]), zero), one);
                // If this one is negative, so is the product, and packing makes it zero.
                let right = _mm256_min_epi16(load(&right[i]), one);
                // Keeps the upper 16 of 32 bits, so it divides by 2^16.
                _mm256_mulhi_epi16(_mm256_slli_epi16::<{ 16 - PRODUCT_SHIFT }>(left), right)
            };
            for word in 0..GROUPS / 128 {
                let mut bits = 0;
                for byte in 0..8 {
                    let i = 8 * word + byte;
                    let mut products = _mm256_packus_epi16(multiply(2 * i), multiply(2 * i + 1));
                    let at = side * (HIDDEN / 64) + i;
                    if MASKED && let Some(mask) = mask {
                        let mask = load_bytes(&mask.as_chunks().0[at]);
                        products = _mm256_and_si256(_mm256_or_si256(products, _mm256_set1_epi8(1)), mask);
                    }
                    inputs[at].write(products);
                    let found = _mm256_movemask_ps(_mm256_castsi256_ps(_mm256_cmpgt_epi32(products, zero)));
                    bits |= (found as u64) << (8 * byte);
                }
                active[side * (GROUPS / 128) + word] = bits;
            }
        }
        // Safety: the loops above wrote all of it, and the sizes are equal.
        let inputs: &[i32; GROUPS] = unsafe { &*inputs.as_ptr().cast() };

        let weights = &self.first[output];
        let mut sums = [zero; 2];
        for (word, mut active) in active.into_iter().enumerate() {
            while active != 0 {
                let group = 64 * word + active.trailing_zeros() as usize;
                active &= active - 1;
                let inputs = _mm256_set1_epi32(inputs[group]);
                for (sum, weights) in sums.iter_mut().zip(weights[group].as_chunks::<8>().0) {
                    // Safety: 32 bytes, which need no alignment.
                    let weights = unsafe { _mm256_loadu_si256(weights.as_ptr().cast()) };
                    // At most 2 * 127 * 127, which fits in an i16.
                    let pairs = _mm256_maddubs_epi16(inputs, weights);
                    *sum = _mm256_add_epi32(*sum, _mm256_madd_epi16(pairs, _mm256_set1_epi16(1)));
                }
            }
        }
        for (sum, biases) in sums.iter_mut().zip(self.first_biases[output].as_chunks::<8>().0) {
            // Safety: 32 bytes, which need no alignment.
            let biases = unsafe { _mm256_loadu_si256(biases.as_ptr().cast()) };
            *sum = _mm256_srai_epi32::<FIRST_SHIFT>(_mm256_add_epi32(*sum, biases));
        }
        let first = shorten(sums[0], sums[1]);
        let first = _mm256_srli_epi16::<8>(_mm256_mullo_epi16(first, first));
        // Safety: the sizes are equal, and any bytes are valid numbers.
        let first: [i32; 8] = unsafe { std::mem::transmute(first) };

        let mut sums = [zero; 4];
        for (&pair, weights) in first.iter().zip(&self.second[output]) {
            let pair = _mm256_set1_epi32(pair);
            for (sum, weights) in sums.iter_mut().zip(weights.as_chunks::<8>().0) {
                *sum = _mm256_add_epi32(*sum, _mm256_madd_epi16(pair, load(weights.as_flattened().as_array().unwrap())));
            }
        }
        for (sum, biases) in sums.iter_mut().zip(self.second_biases[output].as_chunks::<8>().0) {
            // Safety: 32 bytes, which need no alignment.
            let biases = unsafe { _mm256_loadu_si256(biases.as_ptr().cast()) };
            *sum = _mm256_srai_epi32::<SECOND_SHIFT>(_mm256_add_epi32(*sum, biases));
        }

        let mut total = zero;
        for (sums, weights) in sums.as_chunks::<2>().0.iter().zip(self.third[output].as_chunks::<16>().0) {
            let values = shorten(sums[0], sums[1]);
            let products = _mm256_mullo_epi16(values, load(weights));
            total = _mm256_add_epi32(total, _mm256_madd_epi16(products, values));
        }
        // Safety: any bytes are valid numbers.
        let total: [i32; 8] = unsafe { std::mem::transmute(total) };
        total.iter().sum()
    }
}

/// What to compute in place of the network's output.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Shape {
    /// The real output, to remember the scores.
    Record,
    /// The real output, with the scores from memory, like all those below.
    Present,
    Nothing,
    /// The number of values in the first and second layer.
    Small16x32,
    Small8x32,
}

/// The scores of a whole bench, and what to compute instead.
pub(crate) struct Trial {
    pub shape: Shape,
    pub scores: Vec<i16>,
    /// How many of the scores were used.
    pub used: usize,
    /// The sums of `active_products`.
    pub active: [f64; 2],
    /// Without it, the zeros are those of the real hidden values.
    mask: Option<Mask>,
    small16x32: Box<Layers<16, 8, 32>>,
    small8x32: Box<Layers<8, 4, 32>>,
}

impl Trial {
    pub fn new() -> Trial {
        Trial {
            shape: Shape::Record,
            scores: Vec::new(),
            used: 0,
            active: [0.0; 2],
            mask: None,
            small16x32: Layers::made_up(),
            small8x32: Layers::made_up(),
        }
    }

    /// `percent` is how many groups of four inputs are not zero, if not decided by the hidden values.
    pub fn start(&mut self, shape: Shape, percent: Option<u64>) {
        self.shape = shape;
        self.used = 0;
        self.mask = percent.map(Mask::new);
    }

    /// Does the work, and returns the score from memory.
    pub fn score(&mut self, us: &Values, them: &Values, output: usize, present: impl FnOnce() -> i32) -> i32 {
        let position = self.used;
        self.used += 1;
        self.work(us, them, output, position, present);
        self.scores[position] as i32
    }

    #[inline(always)]
    fn work(&mut self, us: &Values, them: &Values, output: usize, position: usize, present: impl FnOnce() -> i32) {
        let mask = self.mask.as_ref().map(|mask| mask.part(position));
        match self.shape {
            Shape::Record => {
                self.scores.push(present() as i16);
                for (sum, share) in self.active.iter_mut().zip(active_products([us, them])) {
                    *sum += share;
                }
            }
            Shape::Present => {
                black_box(present());
            }
            Shape::Nothing => {}
            Shape::Small16x32 => {
                black_box(self.small16x32.score(us, them, output, mask));
            }
            Shape::Small8x32 => {
                black_box(self.small8x32.score(us, them, output, mask));
            }
        }
    }
}

/// Of the products of the real network's hidden values: how many are not zero, and how many
/// groups of four, as shares. Only a hint, since that network was not trained for products.
fn active_products(sides: [&Values; 2]) -> [f64; 2] {
    let (mut products, mut groups) = (0, 0);
    for values in sides {
        let (left, right) = values.split_at(HIDDEN / 2);
        for (left, right) in left.as_chunks::<4>().0.iter().zip(right.as_chunks::<4>().0) {
            let limited = |value: i16| value.clamp(0, QA as i16) as i32;
            let active = (0..4).filter(|&i| limited(left[i]) * limited(right[i]) >> PRODUCT_SHIFT > 0).count();
            products += active;
            groups += (active > 0) as usize;
        }
    }
    [products as f64 / HIDDEN as f64, groups as f64 / GROUPS as f64]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check<const FIRST: usize, const PAIRS: usize, const SECOND: usize>() {
        let layers = Layers::<FIRST, PAIRS, SECOND>::made_up();
        let mut random = Random(2);
        let mut scores = Vec::new();
        for percent in [None, Some(0), Some(1), Some(10), Some(50), Some(100)] {
            let mask = percent.map(Mask::new);
            for position in 0..200 {
                let mut values = || -> Values {
                    std::array::from_fn(|_| match random.next() % 8 {
                        0 => i16::MIN,
                        1 => i16::MAX,
                        2 => 255,
                        _ => random.weight(400) as i16,
                    })
                };
                let (us, them) = (values(), values());
                let (output, mask) = (position % OUTPUTS, mask.as_ref().map(|mask| mask.part(position)));
                let score = layers.score(&us, &them, output, mask);
                assert_eq!(score, layers.score_plain(&us, &them, output, mask), "{FIRST}, {percent:?}%, {position}");
                scores.push(score);
            }
        }
        scores.sort();
        scores.dedup();
        assert!(scores.len() > 500, "most scores are equal: {}", scores.len());
    }

    #[test]
    fn plain_and_avx2_give_the_same_score() {
        check::<16, 8, 32>();
        check::<8, 4, 32>();
    }

    #[test]
    fn masks_have_the_chosen_share() {
        for percent in [0, 10, 30, 50, 75, 95, 100] {
            let mask = Mask::new(percent);
            for position in 0..1000 {
                let active = mask.part(position).iter().filter(|&&byte| byte != 0).count();
                assert_eq!(active, GROUPS * percent as usize / 100 * 4, "{percent}, {position}");
            }
        }
    }
}
