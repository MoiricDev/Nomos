use candle_core::{DType, Device, Tensor, Var};
use std::time::Instant;
use violet_x01_reference::{Result, require_cuda_environment};

#[cfg(feature = "backend-selection")]
use violet_x01_reference::backend_selection as selection;
#[cfg(not(feature = "backend-selection"))]
use violet_x01_reference::{Fixture, Step, Values, fixture, run_trials};

fn matrix(tensor: &Tensor, dims: [usize; 2]) -> Result<Vec<f32>> {
    if !tensor.device().is_cuda() || tensor.dtype() != DType::F32 || tensor.dims() != dims {
        return Err("Candle tensor backend, dtype or shape mismatch".into());
    }
    Ok(tensor.flatten_all()?.to_vec1::<f32>()?)
}

#[cfg(not(feature = "backend-selection"))]
fn step(f: &Fixture, device: &Device) -> Result<Step> {
    let x = Tensor::new(&f.inputs, device)?;
    let w = Var::new(&f.weights, device)?;
    let y = Tensor::new(&f.targets, device)?;
    device.synchronize()?;

    let start = Instant::now();
    let prediction = x.matmul(w.as_tensor())?;
    let loss = (&prediction - &y)?.sqr()?.mean_all()?;
    let gradients = loss.backward()?;
    let gradient = gradients
        .get(w.as_tensor())
        .ok_or("Candle weight gradient missing")?;
    let updated = (w.as_tensor() - &gradient.affine(f64::from(f.learning_rate), 0.)?)?;
    device.synchronize()?;
    let synchronized_step_ns = u64::try_from(start.elapsed().as_nanos())?;

    Ok(Step {
        synchronized_step_ns,
        values: Values {
            forward: matrix(&prediction, [f.batch, f.cols])?,
            loss: loss.to_scalar::<f32>()?,
            gradient: matrix(gradient, [f.rows, f.cols])?,
            updated_weights: matrix(&updated, [f.rows, f.cols])?,
        },
    })
}

#[cfg(feature = "backend-selection")]
fn choose(f: &selection::Minibatch, device: &Device) -> Result<selection::Trial> {
    use selection::{BATCH, CLASSES, FEATURES, RATE, UPDATES};
    let x = Tensor::from_slice(&f.inputs, (BATCH, FEATURES), device)?;
    let y = Tensor::from_slice(&f.targets, (BATCH, CLASSES), device)?;
    let mut weights = Tensor::from_slice(&f.start_weights, (FEATURES, CLASSES), device)?;
    device.synchronize()?;
    let start = Instant::now();
    let mut final_loss = None;
    for _ in 0..UPDATES {
        let trainable = Var::from_tensor(&weights)?;
        let prediction = x.matmul(trainable.as_tensor())?;
        let loss = (&prediction - &y)?.sqr()?.mean_all()?;
        let gradients = loss.backward()?;
        let gradient = gradients
            .get(trainable.as_tensor())
            .ok_or("Candle weight gradient missing")?;
        weights = (trainable.as_tensor() - &gradient.affine(f64::from(RATE), 0.)?)?.detach();
        final_loss = Some(loss);
    }
    device.synchronize()?;
    let synchronized_train_ns = u64::try_from(start.elapsed().as_nanos())?;
    Ok(selection::Trial {
        synchronized_train_ns,
        final_loss: final_loss
            .ok_or("training performed no updates")?
            .to_scalar::<f32>()?,
        final_weights: matrix(&weights, [FEATURES, CLASSES])?,
    })
}

fn main() -> Result<()> {
    let toolkit = env!("VIOLET_X01_TOOLKIT");
    require_cuda_environment(toolkit, true)?;
    candle_core::cuda::set_gemm_reduced_precision_f32(false);
    let device = Device::new_cuda(0)?;
    if !device.is_cuda() {
        return Err("Candle CUDA initialization returned another backend".into());
    }
    #[cfg(feature = "backend-selection")]
    return selection::run("candle-cuda", toolkit, |f| choose(f, &device));
    #[cfg(not(feature = "backend-selection"))]
    {
        let f = fixture();
        run_trials("candle-cuda", toolkit, || step(&f, &device))?.write()
    }
}
