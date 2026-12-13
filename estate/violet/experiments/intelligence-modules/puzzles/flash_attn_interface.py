"""Unpacked HRM FlashAttention calls on CPUs, using PyTorch's equivalent SDPA."""
from torch.nn.functional import scaled_dot_product_attention


def flash_attn_func(q, k, v, causal=False):
    return scaled_dot_product_attention(q.transpose(1, 2), k.transpose(1, 2),
                                        v.transpose(1, 2), is_causal=causal).transpose(1, 2)
