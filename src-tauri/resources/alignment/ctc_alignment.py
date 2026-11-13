# Backtracking adapted from WhisperX v3.8.6 whisperx/alignment.py.
# BSD 2-Clause License
# Copyright (c) 2024, Max Bain
#
# Redistribution and use in source and binary forms, with or without
# modification, are permitted provided that the following conditions are met:
# 1. Redistributions of source code must retain the above copyright notice,
#    this list of conditions and the following disclaimer.
# 2. Redistributions in binary form must reproduce the above copyright notice,
#    this list of conditions and the following disclaimer in the documentation
#    and/or other materials provided with the distribution.
#
# THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
# AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
# IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
# ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE
# LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
# CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
# SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
# INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
# CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
# ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
# POSSIBILITY OF SUCH DAMAGE.
#
"""WhisperX 3.8.6 CTC adapter: retain label-emission frames, not blank tails.

The pinned upstream trellis/backtracking decisions are unchanged. Upstream
backtrack labels blank-stay points as the preceding token; merge_repeats then
includes silence in that character. Filter those points while the decision is
still available. No VAD, interpolation, energy threshold or estimated boundary.
"""
from dataclasses import dataclass
import importlib.metadata


@dataclass
class EmissionPoint:
    token_index: int
    time_index: int
    score: float


def backtrack_emissions(trellis, emission, tokens, blank_id=0):
    import torch
    j = trellis.size(1) - 1
    t_start = torch.argmax(trellis[:, j]).item()
    path = []
    for t in range(t_start, 0, -1):
        stayed = trellis[t - 1, j] + emission[t - 1, blank_id]
        changed = trellis[t - 1, j - 1] + emission[t - 1, tokens[j - 1]]
        if changed > stayed:
            score = emission[t - 1, tokens[j - 1]].exp().item()
            path.append(EmissionPoint(j - 1, t - 1, score))
            j -= 1
            if j == 0:
                return path[::-1]
    return None


def align_emission_frames(*args, **kwargs):
    if importlib.metadata.version('whisperx') != '3.8.6':
        raise RuntimeError('Unsupported alignment library version')
    import whisperx.alignment as alignment
    # One request in a dedicated process: scoped replacement cannot race another
    # task. Keep all model inference, character indexing and protocol checks in
    # the pinned library; restore even on inference/backtracking failures.
    original = alignment.backtrack
    alignment.backtrack = backtrack_emissions
    try:
        return alignment.align(*args, **kwargs)
    finally:
        alignment.backtrack = original
