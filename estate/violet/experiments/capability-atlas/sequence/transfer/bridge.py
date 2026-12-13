"""Reuse the exact projection intervention with canonical prefix scoring only."""

import sequence_bridge as sequence


def canonical_loss(model, bos, prepared):
    calls = []
    terms = sequence.forward(model, bos, prepared["original"], "canonical", calls)
    return {"prefix_nats": terms.sum(dtype=sequence.torch.float64).item(), "calls": calls}


sequence.loss = canonical_loss
sequence.main()
