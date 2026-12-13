use candle_core::{Device, Result, Var};
use candle_nn::Linear;

pub struct Weights {
    seed: u64,
    vars: Vec<Var>,
    count: usize,
}

impl Weights {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            vars: vec![],
            count: 0,
        }
    }

    pub fn next(&mut self) -> u64 {
        self.seed = self.seed.wrapping_add(0x9e3779b97f4a7c15);
        let mut value = self.seed;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
        value ^ (value >> 31)
    }

    pub fn linear(&mut self, input: usize, output: usize, device: &Device) -> Result<Linear> {
        let scale = (6. / (input + output) as f32).sqrt();
        let values: Vec<f32> = (0..input * output)
            .map(|_| (((self.next() >> 40) as f32 / (1 << 24) as f32) * 2. - 1.) * scale)
            .collect();
        let weight = Var::from_vec(values, (output, input), device)?;
        let bias = Var::from_vec(vec![0f32; output], output, device)?;
        self.count += input * output + output;
        self.vars.extend([weight.clone(), bias.clone()]);
        Ok(Linear::new(weight.into_inner(), Some(bias.into_inner())))
    }

    pub fn into_vars(self) -> (Vec<Var>, usize) {
        (self.vars, self.count)
    }
}

pub fn one_hot<const N: usize>(index: usize) -> [f32; N] {
    let mut values = [0.; N];
    values[index] = 1.;
    values
}
