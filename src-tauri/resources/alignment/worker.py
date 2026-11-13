"""One request per process. No downloads, ASR, fallback or fabricated timing."""
import argparse
import contextlib
import json
import math
import os
from pathlib import Path
import sys
import unicodedata
import wave

ALGORITHM_VERSION = "sentence-alignment-v2-emission-frames"
MODELS = {
    "zh": {"id": "jonatasgrosman/wav2vec2-large-xlsr-53-chinese-zh-cn", "revision": "99ccb2737be22b8bb50dcfcc39ad4d567fb90cfd"},
    "en": {"id": "facebook/wav2vec2-base-960h", "revision": "22aad52d435eb6dbaf354bdad9b0da84ce7d6156"},
}
MESSAGES = {"configuration": "Local alignment environment is not installed or is incomplete.", "invalid_input": "Invalid alignment request.", "invalid_audio": "Audio must be a readable, nonempty PCM WAV.", "task_failed": "Local sentence alignment failed. You may retry."}


class Failure(Exception):
    def __init__(self, code):
        self.code = code


def check_runtime(home):
    try:
        manifest = json.loads((home / "manifest.json").read_text(encoding="utf-8"))
        if manifest["algorithmVersion"] != ALGORITHM_VERSION or manifest["models"] != MODELS or not manifest["dependencies"]:
            raise ValueError()
        import importlib.metadata
        for name, version in manifest["dependencies"].items():
            if importlib.metadata.version(name) != version:
                raise ValueError()
        for language in MODELS:
            directory = home / "models" / language
            for filename in ("config.json", "preprocessor_config.json", "vocab.json"):
                if not (directory / filename).is_file():
                    raise ValueError()
            if not any(directory.glob("*.safetensors")) and not (directory / "pytorch_model.bin").is_file():
                raise ValueError()
        import nltk
        nltk.data.path[:] = [str(home / "nltk")]
        nltk.data.load("tokenizers/punkt_tab/english.pickle")
    except Exception as error:
        raise Failure("configuration") from error


def read_audio(path):
    try:
        import numpy as np
        from scipy.signal import resample_poly
        with wave.open(str(path), "rb") as source:
            channels, width, rate, frames = source.getnchannels(), source.getsampwidth(), source.getframerate(), source.getnframes()
            if source.getcomptype() != "NONE" or channels not in (1, 2) or width not in (1, 2, 3, 4) or rate <= 0 or frames <= 0:
                raise ValueError()
            raw = source.readframes(frames)
            if len(raw) != frames * channels * width:
                raise ValueError()
        if width == 1:
            audio = (np.frombuffer(raw, dtype=np.uint8).astype(np.float32) - 128) / 128
        elif width == 3:
            values = np.frombuffer(raw, dtype=np.uint8).reshape(-1, 3).astype(np.int32)
            values = values[:, 0] | (values[:, 1] << 8) | (values[:, 2] << 16)
            audio = ((values ^ 0x800000) - 0x800000).astype(np.float32) / 8388608
        else:
            audio = np.frombuffer(raw, dtype='<i2' if width == 2 else '<i4').astype(np.float32) / (2 ** (width * 8 - 1))
        audio = audio.reshape(-1, channels).mean(axis=1)
        if rate != 16000:
            divisor = math.gcd(rate, 16000)
            audio = resample_poly(audio, 16000 // divisor, rate // divisor)
        return audio.astype(np.float32, copy=False), frames / rate
    except Exception as error:
        raise Failure("invalid_audio") from error


def language_for(sentences):
    text = ''.join(sentences)
    if any('\u3400' <= char <= '\u9fff' or '\U00020000' <= char <= '\U000323af' for char in text):
        return 'zh'
    if any('LATIN' in unicodedata.name(char, '') and char.isalpha() for char in text):
        return 'en'
    raise Failure('task_failed')


def alignment_input(sentences, dictionary):
    chars, owners, uncovered = [], [], [False] * len(sentences)
    for index, sentence in enumerate(sentences):
        if chars and chars[-1] != ' ':
            chars.append(' ')
            owners.append(None)
        for char in sentence:
            lower = char.lower()
            if char.isspace():
                if chars and chars[-1] != ' ':
                    chars.append(' ')
                    owners.append(None)
            elif char.isalnum():
                if len(lower) == 1 and lower in dictionary:
                    chars.append(lower)
                    owners.append(index)
                else:
                    uncovered[index] = True
    while chars and chars[-1] == ' ':
        chars.pop()
        owners.pop()
    if not chars:
        raise Failure('task_failed')
    return ''.join(chars), owners, uncovered


def finite(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value)


def aggregate(sentences, text, owners, uncovered, output, duration):
    segments = output.get('segments', [])
    if len(segments) != 1:
        raise Failure('task_failed')
    chars = segments[0].get('chars')
    if not isinstance(chars, list) or len(chars) != len(text) or ''.join(item.get('char', '') for item in chars) != text:
        raise Failure('task_failed')
    times = [[] for _ in sentences]
    partial = uncovered.copy()
    for owner, char in zip(owners, chars):
        if owner is None:
            continue
        start, end, score = char.get('start'), char.get('end'), char.get('score')
        if all(finite(value) for value in (start, end, score)) and 0 <= start < end <= duration and score > 0:
            times[owner].append((start, end))
        else:
            partial[owner] = True
    result = [{"text": sentence, "start": min((t[0] for t in timing), default=None), "end": max((t[1] for t in timing), default=None), "partial": partial[index]} for index, (sentence, timing) in enumerate(zip(sentences, times))]
    invalid = set()
    previous = None
    for index, segment in enumerate(result):
        if segment['start'] is None:
            continue
        if previous is not None and segment['start'] < result[previous]['end']:
            invalid.update((previous, index))
        previous = index
    for index in invalid:
        result[index].update(start=None, end=None, partial=True)
    if not any(segment['start'] is not None for segment in result):
        raise Failure('task_failed')
    return result


def run(home, request):
    if not isinstance(request, dict) or type(request.get('protocolVersion')) is not int or request['protocolVersion'] != 1 or not isinstance(request.get('audioPath'), str) or not Path(request['audioPath']).is_absolute():
        raise Failure('invalid_input')
    sentences = request.get('sentences')
    if not isinstance(sentences, list) or not sentences or not all(isinstance(s, str) and s.strip() for s in sentences):
        raise Failure('invalid_input')
    language = language_for(sentences)
    check_runtime(home)
    audio, duration = read_audio(request['audioPath'])
    import whisperx
    try:
        model, metadata = whisperx.load_align_model(language_code=language, device='cpu', model_name=str(home / 'models' / language), model_cache_only=True)
    except Exception as error:
        raise Failure('configuration') from error
    text, owners, uncovered = alignment_input(sentences, metadata['dictionary'])
    from ctc_alignment import align_emission_frames
    output = align_emission_frames([{'text': text, 'start': 0.0, 'end': duration}], model, metadata, audio, 'cpu', return_char_alignments=True)
    return {'protocolVersion': 1, 'duration': duration, 'segments': aggregate(sentences, text, owners, uncovered, output, duration)}


def main():
    # Protocol output remains UTF-8 even on Windows legacy consoles/pipes.
    sys.stdin.reconfigure(encoding='utf-8')
    sys.stdout.reconfigure(encoding='utf-8')
    parser = argparse.ArgumentParser()
    parser.add_argument('--home', required=True, type=Path)
    args = parser.parse_args()
    try:
        if not args.home.is_absolute():
            raise Failure('configuration')
        os.environ.update(HF_HUB_OFFLINE='1', HF_HUB_DISABLE_TELEMETRY='1', TRANSFORMERS_OFFLINE='1', NLTK_DATA=str(args.home / 'nltk'))
        try:
            request = json.load(sys.stdin)
        except (ValueError, UnicodeError) as error:
            raise Failure('invalid_input') from error
        with contextlib.redirect_stdout(sys.stderr):
            result = run(args.home, request)
    except Exception as error:
        code = error.code if isinstance(error, Failure) else 'task_failed'
        print(json.dumps({'error': {'code': code, 'message': MESSAGES[code]}}), flush=True)
        return 1
    print(json.dumps(result, ensure_ascii=False, allow_nan=False), flush=True)
    return 0


if __name__ == '__main__':
    sys.exit(main())
