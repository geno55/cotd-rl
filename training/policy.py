"""Policy network for cotd: LayerNorm + residual MLP (fast, stable on structured + terrain obs)."""

from __future__ import annotations

import torch
import torch.nn as nn

from fast_rl_primitives import layer_init


class ResBlock(nn.Module):
    def __init__(self, hidden: int):
        super().__init__()
        self.norm = nn.LayerNorm(hidden)
        self.fc1 = layer_init(nn.Linear(hidden, hidden))
        self.fc2 = layer_init(nn.Linear(hidden, hidden), std=0.5)
        self.act = nn.SiLU()

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        h = self.act(self.fc1(self.norm(x)))
        return x + self.fc2(h)


class Policy(nn.Module):
    def __init__(self, obs_dim: int, n_actions: int, hidden: int = 512, arch: str = "resln"):
        super().__init__()
        self.arch = arch
        if arch == "mlp":
            def trunk():
                return nn.Sequential(
                    layer_init(nn.Linear(obs_dim, hidden)), nn.ReLU(),
                    layer_init(nn.Linear(hidden, hidden)), nn.ReLU(),
                    layer_init(nn.Linear(hidden, hidden)), nn.ReLU(),
                )
            self.pi_body = trunk()
            self.v_body = trunk()
            self.pi = layer_init(nn.Linear(hidden, n_actions), std=0.01)
            self.v = layer_init(nn.Linear(hidden, 1), std=1.0)
        else:
            self.in_norm = nn.LayerNorm(obs_dim)
            self.pi_in = nn.Sequential(layer_init(nn.Linear(obs_dim, hidden)), nn.SiLU())
            self.pi_b1 = ResBlock(hidden)
            self.pi_b2 = ResBlock(hidden)
            self.pi_out_norm = nn.LayerNorm(hidden)
            self.pi = layer_init(nn.Linear(hidden, n_actions), std=0.01)

            self.v_in = nn.Sequential(layer_init(nn.Linear(obs_dim, hidden)), nn.SiLU())
            self.v_b1 = ResBlock(hidden)
            self.v_b2 = ResBlock(hidden)
            self.v_out_norm = nn.LayerNorm(hidden)
            self.v = layer_init(nn.Linear(hidden, 1), std=1.0)

    def forward(self, obs: torch.Tensor):
        x = obs.clamp(-5.0, 5.0)
        if self.arch == "mlp":
            return self.pi(self.pi_body(x)), self.v(self.v_body(x)).squeeze(-1)
        x = self.in_norm(x)
        hp = self.pi_b2(self.pi_b1(self.pi_in(x)))
        hv = self.v_b2(self.v_b1(self.v_in(x)))
        return self.pi(self.pi_out_norm(hp)), self.v(self.v_out_norm(hv)).squeeze(-1)


def load_weights_compat(net: Policy, sd: dict) -> None:
    """Load state_dict, zero-padding input projection columns if obs_dim expanded."""
    cur = net.state_dict()
    new_sd = {}
    for k, v in sd.items():
        if k not in cur:
            continue
        tgt = cur[k]
        if v.shape == tgt.shape:
            new_sd[k] = v
        elif k == "in_norm.weight" and v.ndim == 1 and v.shape[0] < tgt.shape[0]:
            out = torch.ones_like(tgt)
            out[:v.shape[0]] = v
            new_sd[k] = out
        elif k == "in_norm.bias" and v.ndim == 1 and v.shape[0] < tgt.shape[0]:
            out = torch.zeros_like(tgt)
            out[:v.shape[0]] = v
            new_sd[k] = out
        elif v.ndim == 2 and v.shape[0] == tgt.shape[0] and v.shape[1] < tgt.shape[1]:
            out = torch.zeros_like(tgt)
            out[:, :v.shape[1]] = v
            new_sd[k] = out
        else:
            raise RuntimeError(f"Incompatible shape for {k}: {tuple(v.shape)} vs {tuple(tgt.shape)}")
    net.load_state_dict(new_sd, strict=True)


def load_policy(ck: dict, device: torch.device) -> Policy:
    arch = ck.get("arch", ck.get("args", {}).get("arch", "mlp"))
    net = Policy(ck["obs_dim"], ck["n_actions"], ck["args"]["hidden"], arch=arch).to(device)
    net.load_state_dict(ck["net"])
    return net
