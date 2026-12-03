"""A small learned decoder for one plant: latent images at a fraction of the atlas resolution
and a network that turns a filtered latent texel into albedo, AO and normal (the channels the
shader reads once per pixel; depth and coverage stay real textures, the march reads them at
every step). Trained on the CPU from the planes `assets-study dump <variant>` writes.

    python neural.py <variant> [--down 4] [--latent 8] [--hidden 32] [--steps 1500]

Writes work/neural/<variant>.<tag>.rgba / .nrm (decoded level 0) for `assets-study judge-planes`
and prints the error per channel over the texels the plant covers."""
import argparse, time, math, os
import numpy as np
import torch
import torch.nn.functional as F

ap = argparse.ArgumentParser()
ap.add_argument("variant")
ap.add_argument("--down", type=int, default=4)
ap.add_argument("--latent", type=int, default=8)
ap.add_argument("--hidden", type=int, default=32)
ap.add_argument("--steps", type=int, default=1500)
ap.add_argument("--frames", type=int, default=24)
args = ap.parse_args()
torch.manual_seed(1)
torch.set_num_threads(os.cpu_count())
dev = "cpu"

d = os.path.join(os.path.dirname(os.path.abspath(__file__)), "work", "neural")
w, h, grid = map(int, open(os.path.join(d, args.variant + ".txt")).read().split())
fw, fh = w // grid, h // grid
load = lambda ext, ch: np.fromfile(os.path.join(d, f"{args.variant}.{ext}"), dtype=np.uint8).reshape(h, w, ch)
rgba, nrm, dep = load("rgba", 4), load("nrm", 2), load("dep", 2)
# per frame: [frames, 6, fh, fw] target, [frames, 1, fh, fw] mask
def frames(img):
    c = img.shape[2]
    return torch.from_numpy(img.reshape(grid, fh, grid, fw, c).transpose(0, 2, 4, 1, 3).reshape(grid * grid, c, fh, fw).copy())
target = torch.cat([frames(rgba), frames(nrm)], 1).float() / 255.0
mask = (frames(dep)[:, 1:2] > 0).float()
n = grid * grid
lh, lw = math.ceil(fh / args.down), math.ceil(fw / args.down)
latent = torch.nn.Parameter(torch.rand(n, args.latent, lh, lw) * 0.2 + 0.4)
net = torch.nn.Sequential(
    torch.nn.Conv2d(args.latent, args.hidden, 1), torch.nn.ReLU(),
    torch.nn.Conv2d(args.hidden, args.hidden, 1), torch.nn.ReLU(),
    torch.nn.Conv2d(args.hidden, 6, 1), torch.nn.Sigmoid())
opt = torch.optim.Adam([{"params": [latent], "lr": 0.02}, {"params": net.parameters(), "lr": 0.004}])
sched = torch.optim.lr_scheduler.CosineAnnealingLR(opt, args.steps)

def decode(idx, noise):
    z = latent[idx]
    if noise:  # the latents are stored in 8 bits
        z = z + (torch.rand_like(z) - 0.5) / 255.0
    else:
        z = torch.round(z.clamp(0, 1) * 255.0) / 255.0
    z = F.interpolate(z.clamp(0, 1), size=(fh, fw), mode="bilinear", align_corners=False)
    return net(z)

t0 = time.time()
for step in range(args.steps):
    idx = torch.randperm(n)[: args.frames]
    out = decode(idx, True)
    m = mask[idx]
    loss = (((out - target[idx]) ** 2) * m).sum() / (m.sum() * 6)
    opt.zero_grad()
    loss.backward()
    opt.step()
    sched.step()
    if step % 100 == 0:
        print(f"step {step}: rms {255 * loss.item() ** 0.5:.2f} of 255  ({time.time() - t0:.0f}s)", flush=True)

def oct_decode(e):
    x, z = e[:, 0] * 2 - 1, e[:, 1] * 2 - 1
    y = 1 - x.abs() - z.abs()
    neg = y < 0
    sx, sz = torch.where(x >= 0, 1.0, -1.0), torch.where(z >= 0, 1.0, -1.0)
    x2, z2 = (1 - z.abs()) * sx, (1 - x.abs()) * sz
    x, z = torch.where(neg, x2, x), torch.where(neg, z2, z)
    v = torch.stack([x, y, z], 1)
    return v / v.norm(dim=1, keepdim=True)

with torch.no_grad():
    outs = torch.cat([decode(torch.arange(i, min(i + 16, n)), False) for i in range(0, n, 16)], 0)
    m = mask
    cnt = m.sum()
    rms = lambda a, b, ch: 255 * ((((a - b) ** 2) * m).sum() / (cnt * ch)).sqrt().item()
    ang = (oct_decode(outs[:, 4:6]) * oct_decode(target[:, 4:6])).sum(1, keepdim=True).clamp(-1, 1).acos() * 180 / math.pi
    print(f"albedo rms {rms(outs[:, :3], target[:, :3], 3):.2f}  AO rms {rms(outs[:, 3:4], target[:, 3:4], 1):.2f}  normal mean angle {((ang * m).sum() / cnt).item():.2f} deg")
    lat_bytes = latent.numel()
    weights = sum(p.numel() for p in net.parameters())
    print(f"latents {lat_bytes / 1e6:.2f} MB at 8 bits ({args.latent} channels at 1/{args.down} resolution), network {weights} weights; "
          f"albedo+AO and normal as BC at level 0 are {2 * w * h / 1e6:.2f} MB")
    back = lambda t: (t.clamp(0, 1) * 255 + 0.5).byte().reshape(grid, grid, t.shape[1], fh, fw).permute(0, 3, 1, 4, 2).reshape(h, w, t.shape[1]).numpy()
    tag = f"d{args.down}c{args.latent}h{args.hidden}"
    back(outs[:, :4]).tofile(os.path.join(d, f"{args.variant}.{tag}.rgba"))
    back(outs[:, 4:6]).tofile(os.path.join(d, f"{args.variant}.{tag}.nrm"))
    print("wrote", tag)
