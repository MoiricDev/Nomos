use crate::{CLASSES, FEATURES, Random, Record};

const WIDTH: usize = 32;
const INPUT_STRIDE: usize = FEATURES + 1;
const OUTPUT_STRIDE: usize = WIDTH + 1;
const RATE: f32 = 0.08 / 64.;

pub const PARAMETERS: usize = WIDTH * INPUT_STRIDE + CLASSES * OUTPUT_STRIDE;

pub struct Model {
    pub input: Vec<f32>,
    pub output: Vec<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_matches_finite_differences_for_both_layers() {
        let row = Record {
            label: 3,
            id: 1,
            image: [128; FEATURES],
        };
        let values = [128. / 255.; FEATURES];
        let loss = |model: &Model| {
            let (_, logits) = model.forward(&values);
            logits.iter().map(|x| x.exp()).sum::<f32>().ln() - logits[3]
        };
        let init = || Model::new(&mut Random(11));
        let (hidden, _) = init().forward(&values);
        let position = hidden.iter().position(|&value| value > 0.02).unwrap();
        let input_bias = position * INPUT_STRIDE + FEATURES;
        let class_bias = 3 * OUTPUT_STRIDE + WIDTH;
        let dx = 0.001;
        let mut updated = init();
        updated.step(&[&row; 64]);
        let mut above = init();
        let mut below = init();
        above.input[input_bias] += dx;
        below.input[input_bias] -= dx;
        let numeric = (loss(&above) - loss(&below)) / (2. * dx);
        assert!((numeric + updated.input[input_bias] / (RATE * 64.)).abs() < 0.001);
        let mut above = init();
        let mut below = init();
        above.output[class_bias] += dx;
        below.output[class_bias] -= dx;
        let numeric = (loss(&above) - loss(&below)) / (2. * dx);
        assert!((numeric + updated.output[class_bias] / (RATE * 64.)).abs() < 0.001);
        assert!(loss(&updated) < loss(&init()));
    }
}

fn initialize(random: &mut Random, inputs: usize, outputs: usize) -> Vec<f32> {
    let bound = (6.0 / (inputs + outputs) as f32).sqrt();
    (0..outputs)
        .flat_map(|_| {
            (0..inputs)
                .map(|_| {
                    let u = (random.next() >> 40) as f32 / 16_777_216.;
                    (2. * u - 1.) * bound
                })
                .chain(std::iter::once(0.))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn linear(weights: &[f32], values: &[f32]) -> f32 {
    let (bias, coefficients) = weights.split_last().unwrap();
    coefficients
        .iter()
        .zip(values)
        .fold(*bias, |score, (&weight, &value)| score + weight * value)
}

impl Model {
    pub fn new(random: &mut Random) -> Self {
        Self {
            input: initialize(random, FEATURES, WIDTH),
            output: initialize(random, WIDTH, CLASSES),
        }
    }

    pub fn from_flat(mut weights: Vec<f32>) -> Self {
        let output = weights.split_off(WIDTH * INPUT_STRIDE);
        Self {
            input: weights,
            output,
        }
    }

    fn forward(&self, values: &[f32]) -> ([f32; WIDTH], [f32; CLASSES]) {
        let hidden = std::array::from_fn(|i| {
            linear(&self.input[i * INPUT_STRIDE..][..INPUT_STRIDE], values).max(0.)
        });
        let logits = std::array::from_fn(|i| {
            linear(&self.output[i * OUTPUT_STRIDE..][..OUTPUT_STRIDE], &hidden)
        });
        (hidden, logits)
    }

    pub fn predict(&self, pixels: &[u8]) -> u8 {
        let values: [f32; FEATURES] = std::array::from_fn(|i| f32::from(pixels[i]) / 255.);
        let (_, logits) = self.forward(&values);
        let mut best = 0;
        for i in 1..CLASSES {
            if logits[i] > logits[best] {
                best = i;
            }
        }
        best as u8
    }

    pub fn step(&mut self, batch: &[&Record]) {
        assert_eq!(batch.len(), 64);
        let mut input_gradient = [0.; WIDTH * INPUT_STRIDE];
        let mut output_gradient = [0.; CLASSES * OUTPUT_STRIDE];
        for sample in batch {
            let values: [f32; FEATURES] =
                std::array::from_fn(|i| f32::from(sample.image[i]) / 255.);
            let (hidden, logits) = self.forward(&values);
            let max = logits.into_iter().fold(f32::NEG_INFINITY, f32::max);
            let mut delta = logits.map(|x| (x - max).exp());
            let sum = delta.iter().sum::<f32>();
            for (class, d) in delta.iter_mut().enumerate() {
                *d = *d / sum - f32::from(class == usize::from(sample.label));
                let row = &mut output_gradient[class * OUTPUT_STRIDE..][..OUTPUT_STRIDE];
                for (cell, feature) in row.iter_mut().zip(hidden) {
                    *cell += *d * feature;
                }
                row[WIDTH] += *d;
            }
            for (position, h) in hidden.into_iter().enumerate() {
                if h <= 0. {
                    continue;
                }
                let signal = delta
                    .iter()
                    .enumerate()
                    .map(|(class, d)| d * self.output[class * OUTPUT_STRIDE + position])
                    .sum::<f32>();
                let row = &mut input_gradient[position * INPUT_STRIDE..][..INPUT_STRIDE];
                for (cell, feature) in row.iter_mut().zip(values) {
                    *cell += signal * feature;
                }
                row[FEATURES] += signal;
            }
        }
        for (weight, gradient) in self.input.iter_mut().zip(input_gradient) {
            *weight -= RATE * gradient;
        }
        for (weight, gradient) in self.output.iter_mut().zip(output_gradient) {
            *weight -= RATE * gradient;
        }
    }
}
