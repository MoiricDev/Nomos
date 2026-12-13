"""Build eight deterministic author-native corruption inputs and separate grader targets."""
import hashlib
import io
import json
from pathlib import Path
import tarfile

import numpy as np
from PIL import Image
import torch
from diffusers import AutoencoderKL, DDIMScheduler

torch.set_num_threads(4)
root = Path("/assets")
labels = {synset: int(label) for label, (synset, _) in
          json.loads((root / "imagenet_class_index.json").read_text()).items()}
vae = AutoencoderKL.from_pretrained(str(root / "vae"), local_files_only=True).eval()
scheduler = DDIMScheduler.from_pretrained(str(root / "scheduler"), local_files_only=True)
records, latents, noises, pixels, pixel_corruptions = [], [], [], [], []
with tarfile.open(root / "imagenette2-320.tgz") as archive, torch.inference_mode():
    by_class = {}
    for member in archive.getmembers():
        parts = Path(member.name).parts
        if member.isfile() and len(parts) == 4 and parts[1] == "val" and parts[3].lower().endswith(".jpeg"):
            by_class.setdefault(parts[2], []).append(member.name)
    if len(by_class) != 10:
        raise ValueError("Imagenette validation classes missing")
    for row, synset in enumerate(sorted(by_class)[:8]):
        name = min(by_class[synset])
        data = archive.extractfile(name).read()
        image = Image.open(io.BytesIO(data)).convert("RGB")
        width, height = image.size
        factor = 256 / min(width, height)
        image = image.resize((round(width*factor), round(height*factor)), Image.Resampling.BICUBIC)
        left, top = (image.width-256)//2, (image.height-256)//2
        crop = image.crop((left, top, left+256, top+256))
        pixel = torch.from_numpy(np.array(crop)).permute(2, 0, 1).float()[None] / 127.5 - 1
        clean = vae.encode(pixel).latent_dist.mean * vae.config.scaling_factor
        latent_noise = torch.randn(clean.shape, generator=torch.Generator().manual_seed(2900 + row))
        pixel_noise = torch.randn(pixel.shape, generator=torch.Generator().manual_seed(2900 + row))
        latent = scheduler.add_noise(clean, latent_noise, torch.tensor([500]))
        latents.append(latent[0].numpy())
        noises.append(latent_noise[0].numpy())
        pixels.append(pixel[0].numpy())
        pixel_corruptions.append(((pixel + pixel_noise) / 2)[0].numpy())
        records.append({"path": name, "sha256": hashlib.sha256(data).hexdigest(), "class": labels[synset]})

for kind, inputs, targets in (("dit", latents, noises), ("jit", pixel_corruptions, pixels)):
    np.save(f"/inputs/{kind}.npy", np.stack(inputs), allow_pickle=False)
    np.save(f"/targets/{kind}.npy", np.stack(targets), allow_pickle=False)
Path("/inputs/labels.json").write_text(json.dumps([r["class"] for r in records]))
Path("/targets/records.json").write_text(json.dumps(records, indent=2))
