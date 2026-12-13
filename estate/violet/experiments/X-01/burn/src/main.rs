use burn::tensor::{DType, Device, Tensor, TensorData};
use std::time::Instant;
use violet_x01_reference::{Result, require_cuda_environment};

#[cfg(feature = "backend-selection")]
use violet_x01_reference::backend_selection as selection;
#[cfg(not(feature = "backend-selection"))]
use violet_x01_reference::{Fixture, Step, Values, fixture, run_trials};

fn matrix(tensor: Tensor<2>, dims: [usize; 2]) -> Result<Vec<f32>> {
    if tensor.dtype() != DType::F32 || tensor.dims() != dims {
        return Err("Burn tensor dtype or shape mismatch".into());
    }
    tensor
        .into_data()
        .try_to_vec::<f32>()
        .map_err(|error| format!("{error:?}").into())
}

#[cfg(not(feature = "backend-selection"))]
fn step(f: &Fixture, device: &Device) -> Result<Step> {
    let x = Tensor::<2>::from_data(TensorData::from(f.inputs), device);
    let w = Tensor::<2>::from_data(TensorData::from(f.weights), device).set_require_grad(true);
    let y = Tensor::<2>::from_data(TensorData::from(f.targets), device);
    device.sync().map_err(|error| format!("{error:?}"))?;

    let start = Instant::now();
    let prediction = x.matmul(w.clone());
    let loss = (prediction.clone() - y).square().mean();
    let gradients = loss.backward();
    let gradient = w.grad(&gradients).ok_or("Burn weight gradient missing")?;
    let updated = w.detach() - gradient.clone() * f.learning_rate;
    device.sync().map_err(|error| format!("{error:?}"))?;
    let synchronized_step_ns = u64::try_from(start.elapsed().as_nanos())?;

    Ok(Step {
        synchronized_step_ns,
        values: Values {
            forward: matrix(prediction, [f.batch, f.cols])?,
            loss: loss.into_scalar(),
            gradient: matrix(gradient, [f.rows, f.cols])?,
            updated_weights: matrix(updated, [f.rows, f.cols])?,
        },
    })
}

#[cfg(feature = "backend-selection")]
fn choose(f: &selection::Minibatch, device: &Device) -> Result<selection::Trial> {
    use selection::{BATCH, CLASSES, FEATURES, RATE, UPDATES};
    let x = Tensor::<2>::from_data(TensorData::new(f.inputs.clone(), [BATCH, FEATURES]), device);
    let y = Tensor::<2>::from_data(TensorData::new(f.targets.clone(), [BATCH, CLASSES]), device);
    let mut weights = Tensor::<2>::from_data(
        TensorData::new(f.start_weights.clone(), [FEATURES, CLASSES]),
        device,
    );
    device.sync().map_err(|error| format!("{error:?}"))?;
    let start = Instant::now();
    let mut final_loss = None;
    for _ in 0..UPDATES {
        let trainable = weights.set_require_grad(true);
        let prediction = x.clone().matmul(trainable.clone());
        let loss = (prediction - y.clone()).square().mean();
        let gradients = loss.backward();
        let gradient = trainable
            .grad(&gradients)
            .ok_or("Burn weight gradient missing")?;
        weights = (trainable.set_require_grad(false) - gradient * RATE).detach();
        final_loss = Some(loss);
    }
    device.sync().map_err(|error| format!("{error:?}"))?;
    let synchronized_train_ns = u64::try_from(start.elapsed().as_nanos())?;
    Ok(selection::Trial {
        synchronized_train_ns,
        final_loss: final_loss
            .ok_or("training performed no updates")?
            .into_scalar(),
        final_weights: matrix(weights, [FEATURES, CLASSES])?,
    })
}

fn main() -> Result<()> {
    let toolkit = env!("VIOLET_X01_TOOLKIT");
    require_cuda_environment(toolkit, false)?;
    let device = Device::cuda(0).autodiff();
    #[cfg(feature = "backend-selection")]
    return selection::run("burn-cubecl-cuda", toolkit, |f| choose(f, &device));
    #[cfg(not(feature = "backend-selection"))]
    {
        let f = fixture();
        run_trials("burn-cubecl-cuda", toolkit, || step(&f, &device))?.write()
    }
}
