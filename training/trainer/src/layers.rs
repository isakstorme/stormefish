//! The small layers between the hidden values and the score, for networks trained with
//! `LAYERS`: how they are trained, written and computed. The engine's src/small_layers.rs
//! explains them, and has the same numbers.

use bullet::nn::{ModelBuilder, ModelNode};
use bullet::trainer::save::SavedFormat;

use crate::{OUTPUTS, QA, QB};

/// The numbers of values that the first small layer can have.
pub const SIZES: [usize; 2] = [8, 16];
/// The values of the second.
const SECOND: usize = 32;

/// One in the weights of each layer. The weights of the first must fit in an i8 and the sums of
/// the others in an i32, which bullet's limit of 1.98 for all weights makes sure of.
const FIRST_WEIGHT: i16 = 64;
const SECOND_WEIGHT: i16 = 512;
const THIRD_WEIGHT: i16 = 1024;
/// One in the sums of each layer, and so in its biases: one in the weights, times one in the
/// inputs. That is 255 * 255 / 512 = 127 for the products of hidden values, 8128 * 8128 / 4096 for
/// the first squares, and 8064.5 * 8064.5 / 4096 = 15878 for the second.
const FIRST_ONE: i32 = 127 * FIRST_WEIGHT as i32;
const SECOND_ONE: i32 = 127 * 127 * SECOND_WEIGHT as i32;
const SCORE_ONE: i32 = 15_878 * THIRD_WEIGHT as i32;

/// The name of each choice as an argument, as in train.sh.
pub fn parse(name: &str) -> Option<Option<usize>> {
    if name == "none" {
        return Some(None);
    }
    name.parse().ok().filter(|first| SIZES.contains(first)).map(Some)
}

/// The score in training, from the sums of the hidden layer as seen by each side.
pub fn forward<'a>(
    builder: &'a ModelBuilder,
    hidden: usize,
    first: usize,
    sides: [ModelNode<'a>; 2],
    chosen: ModelNode<'a>,
) -> ModelNode<'a> {
    let l1 = builder.new_affine("l1", hidden, OUTPUTS * first);
    let l2 = builder.new_affine("l2", first, OUTPUTS * SECOND);
    let l3 = builder.new_affine("l3", SECOND, OUTPUTS);
    // Before the sides are joined, or one would be multiplied by the other. The engine rounds the
    // products down to whole numbers, so the training does too: otherwise the scores differ by
    // 27 centipawns on average with the made-up weights of the tests. The gradients ignore it.
    let [own, theirs] = sides.map(|sums| {
        let values = sums.crelu();
        let products = values.slice_rows(0, hidden / 2) * values.slice_rows(hidden / 2, hidden);
        products.faux_quantise((QA as f32).powi(2) / 512.0, false)
    });
    let first = l1.forward(own.concat(theirs)).select(chosen).screlu();
    let second = l2.forward(first).select(chosen).screlu();
    l3.forward(second).select(chosen)
}

/// Where the engine has the product of two hidden values: in each 32, the second and third
/// eight change places.
fn place(product: usize) -> usize {
    product / 32 * 32 + [0, 16, 8, 24][product % 32 / 8] + product % 8
}

/// Where the file has a weight of the first layer, for the `input`-th product: in groups of
/// four inputs, with the weights for each value next to each other.
fn first_place(hidden: usize, first: usize, output: usize, value: usize, input: usize) -> usize {
    let input = place(input);
    ((output * hidden / 4 + input / 4) * first + value) * 4 + input % 4
}

/// The same for the second layer, in groups of two.
fn second_place(first: usize, output: usize, value: usize, input: usize) -> usize {
    ((output * first / 2 + input / 2) * SECOND + value) * 2 + input % 2
}

/// How the layers are written to quantised.bin. bullet has the weights of all values of all
/// outputs for the first input, then for the second, and so on.
pub fn save_format(hidden: usize, first: usize) -> [SavedFormat; 6] {
    let ordered = |id, values: usize, place: Box<dyn Fn(usize, usize, usize) -> usize>| {
        SavedFormat::id(id).transform(move |_, weights| {
            let mut file = vec![0.0; weights.len()];
            for (i, weight) in weights.into_iter().enumerate() {
                let (row, input) = (i % (OUTPUTS * values), i / (OUTPUTS * values));
                file[place(row / values, row % values, input)] = weight;
            }
            file
        })
    };
    [
        ordered("l1w", first, Box::new(move |output, value, input| first_place(hidden, first, output, value, input)))
            .round()
            .quantise::<i8>(FIRST_WEIGHT),
        SavedFormat::id("l1b").round().quantise::<i32>(FIRST_ONE),
        ordered("l2w", SECOND, Box::new(move |output, value, input| second_place(first, output, value, input)))
            .round()
            .quantise::<i16>(SECOND_WEIGHT),
        SavedFormat::id("l2b").round().quantise::<i32>(SECOND_ONE),
        ordered("l3w", 1, Box::new(|output, _, input| output * SECOND + input))
            .round()
            .quantise::<i16>(THIRD_WEIGHT),
        SavedFormat::id("l3b").round().quantise::<i32>(SCORE_ONE),
    ]
}

/// How many bytes the layers take in the file.
pub fn file_size(hidden: usize, first: usize) -> usize {
    OUTPUTS * (first * hidden + 4 * first + 2 * first * SECOND + 4 * SECOND + 2 * SECOND + 4)
}

/// How many inputs of the first layer were not zero, and how many groups of four, of all.
/// The engine skips the other groups, so its speed depends on the second.
#[derive(Clone, Copy, Default)]
pub struct Active {
    pub inputs: usize,
    pub groups: usize,
    pub all_inputs: usize,
}

impl Active {
    pub fn add(&mut self, other: Active) {
        self.inputs += other.inputs;
        self.groups += other.groups;
        self.all_inputs += other.all_inputs;
    }

    pub fn describe(&self) -> String {
        let share = |part: usize, all: usize| 100.0 * part as f64 / all.max(1) as f64;
        format!(
            "{:.1}% of the inputs of the first small layer are not zero, and {:.1}% of the groups of four",
            share(self.inputs, self.all_inputs),
            share(self.groups, self.all_inputs / 4),
        )
    }
}

/// The layers as in the file.
pub struct Layers {
    pub first: usize,
    first_weights: Vec<i8>,
    first_biases: Vec<i32>,
    second_weights: Vec<i16>,
    second_biases: Vec<i32>,
    third_weights: Vec<i16>,
    third_biases: Vec<i32>,
}

impl Layers {
    /// From `file_size` bytes.
    pub fn parse(mut bytes: &[u8], hidden: usize, first: usize) -> Layers {
        assert_eq!(bytes.len(), file_size(hidden, first));
        let mut next = |len: usize| bytes.split_off(..len).unwrap();
        let short = |bytes: &[u8]| bytes.as_chunks().0.iter().map(|b| i16::from_le_bytes(*b)).collect();
        let long = |bytes: &[u8]| bytes.as_chunks().0.iter().map(|b| i32::from_le_bytes(*b)).collect();
        Layers {
            first,
            first_weights: next(OUTPUTS * first * hidden).iter().map(|&b| b as i8).collect(),
            first_biases: long(next(4 * OUTPUTS * first)),
            second_weights: short(next(2 * OUTPUTS * first * SECOND)),
            second_biases: long(next(4 * OUTPUTS * SECOND)),
            third_weights: short(next(2 * OUTPUTS * SECOND)),
            third_biases: long(next(4 * OUTPUTS)),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let short = |numbers: &[i16]| -> Vec<u8> { numbers.iter().flat_map(|n| n.to_le_bytes()).collect() };
        let long = |numbers: &[i32]| -> Vec<u8> { numbers.iter().flat_map(|n| n.to_le_bytes()).collect() };
        [
            self.first_weights.iter().map(|&weight| weight as u8).collect(),
            long(&self.first_biases),
            short(&self.second_weights),
            long(&self.second_biases),
            short(&self.third_weights),
            long(&self.third_biases),
        ]
        .concat()
    }

    /// The score before it is scaled, as the engine computes it, from the sums of the hidden
    /// layer as seen by each side.
    pub fn unscaled_score(&self, sides: [&[i16]; 2], output: usize) -> (i32, Active) {
        let hidden = sides[0].len();
        let mut inputs = vec![0; hidden];
        for (side, values) in sides.into_iter().enumerate() {
            let (left, right) = values.split_at(hidden / 2);
            for (i, (left, right)) in left.iter().zip(right).enumerate() {
                let product = *left.clamp(&0, &QA) as i32 * *right.clamp(&0, &QA) as i32;
                inputs[place(side * hidden / 2 + i)] = product / 512;
            }
        }
        let mut active = Active { all_inputs: hidden, ..Default::default() };
        let square = |value: i32, one: i32| value.clamp(0, one).pow(2) / 4096;
        let weights = &self.first_weights[output * self.first * hidden..][..self.first * hidden];
        let mut first = self.first_biases[output * self.first..][..self.first].to_vec();
        for (inputs, weights) in inputs.as_chunks::<4>().0.iter().zip(weights.chunks_exact(4 * self.first)) {
            if *inputs == [0; 4] {
                continue;
            }
            active.inputs += inputs.iter().filter(|&&input| input > 0).count();
            active.groups += 1;
            for (sum, weights) in first.iter_mut().zip(weights.as_chunks::<4>().0) {
                *sum += (0..4).map(|i| inputs[i] * weights[i] as i32).sum::<i32>();
            }
        }
        let first: Vec<i32> = first.into_iter().map(|sum| square(sum, 8128)).collect();
        let second = (0..SECOND).map(|n| {
            let weight = |input| self.second_weights[second_place(self.first, output, n, input)] as i32;
            let sum: i32 = first.iter().enumerate().map(|(input, value)| value * weight(input)).sum();
            square((sum + self.second_biases[output * SECOND + n]) >> 10, 8064)
        });
        let sum: i32 = second.zip(&self.third_weights[output * SECOND..]).map(|(value, &w)| value * w as i32).sum();
        let score = (sum + self.third_biases[output]) as i64 * QA as i64 * QB as i64 / SCORE_ONE as i64;
        (score as i32, active)
    }
}

/// The numbers of made-up layers, whose weights, outputs and inputs all differ, by output, value
/// and input. They do not depend on `hidden`. The engine's `made_up_file` makes the same ones.
#[cfg(test)]
pub mod made_up {
    use super::*;

    fn first_weight(hidden: usize, output: usize, value: usize, input: usize) -> i8 {
        let (side, product) = (input / (hidden / 2), input % (hidden / 2));
        ((output * 37 + value * 53 + side * 71 + product * 29) % 127) as i8 - 63
    }

    fn second_weight(output: usize, value: usize, input: usize) -> i16 {
        ((output * 211 + input * 307 + value * 97) % 1801) as i16 - 900
    }

    fn third_weight(output: usize, input: usize) -> i16 {
        ((output * 409 + input * 811) % 3001) as i16 - 1500
    }

    pub fn layers(hidden: usize, first: usize) -> Layers {
        let mut layers = Layers::parse(&vec![0; file_size(hidden, first)], hidden, first);
        layers.first_biases = (0..OUTPUTS * first).map(|i| ((i / first * 1009 + i % first * 701) % 4001) as i32).collect();
        layers.second_biases =
            (0..OUTPUTS * SECOND).map(|i| ((i / SECOND * 500_009 + i % SECOND * 700_001) % 4_000_037) as i32).collect();
        layers.third_biases = (0..OUTPUTS as i32).map(|output| output * 1_000_000 - 3_500_000).collect();
        for output in 0..OUTPUTS {
            for value in 0..first {
                for input in 0..hidden {
                    layers.first_weights[first_place(hidden, first, output, value, input)] =
                        first_weight(hidden, output, value, input);
                }
            }
            for value in 0..SECOND {
                for input in 0..first {
                    layers.second_weights[second_place(first, output, value, input)] = second_weight(output, value, input);
                }
                layers.third_weights[output * SECOND + value] = third_weight(output, value);
            }
        }
        layers
    }

    /// The same weights as bullet has them, by name.
    pub fn trained(hidden: usize, first: usize) -> [(&'static str, Vec<f32>); 6] {
        let layers = layers(hidden, first);
        let biases = |biases: &[i32], one: i32| biases.iter().map(|&bias| (bias as f64 / one as f64) as f32).collect();
        // For each input, all values of all outputs.
        let weights = |values: usize, inputs: usize, weight: &dyn Fn(usize, usize, usize) -> f32| {
            let rows = OUTPUTS * values;
            (0..rows * inputs).map(|i| weight(i % rows / values, i % rows % values, i / rows)).collect()
        };
        [
            ("l1w", weights(first, hidden, &|o, v, i| first_weight(hidden, o, v, i) as f32 / 64.0)),
            ("l1b", biases(&layers.first_biases, FIRST_ONE)),
            ("l2w", weights(SECOND, first, &|o, v, i| second_weight(o, v, i) as f32 / 512.0)),
            ("l2b", biases(&layers.second_biases, SECOND_ONE)),
            ("l3w", weights(1, SECOND, &|o, _, i| third_weight(o, i) as f32 / 1024.0)),
            ("l3b", biases(&layers.third_biases, SCORE_ONE)),
        ]
    }
}
