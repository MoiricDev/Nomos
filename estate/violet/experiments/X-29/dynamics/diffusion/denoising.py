"""Build the official forward noise process or its fixed DDIM restriction."""

from improved_diffusion.gaussian_diffusion import GaussianDiffusion, LossType, ModelMeanType
from improved_diffusion.gaussian_diffusion import ModelVarType, get_named_beta_schedule
from improved_diffusion.respace import SpacedDiffusion


TIMESTEP = 256
STEPS = tuple(range(0, TIMESTEP + 1, 16))


def diffusion(spaced):
    config = {
        "betas": get_named_beta_schedule("sqrt", 2000),
        "model_mean_type": ModelMeanType.START_X,
        "model_var_type": ModelVarType.FIXED_LARGE,
        "loss_type": LossType.E2E_MSE,
        "rescale_timesteps": True,
        "model_arch": "transformer",
        "training_mode": "e2e",
    }
    if spaced:
        return SpacedDiffusion(use_timesteps=STEPS, **config)
    return GaussianDiffusion(**config)
