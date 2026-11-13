"""Explicit, online preparation; never imported by the offline worker."""
import argparse
import importlib.metadata
import json
import os
from pathlib import Path
import platform
import subprocess
import sys

ALGORITHM_VERSION = "sentence-alignment-v2-emission-frames"
MODELS = {
    "zh": {"id": "jonatasgrosman/wav2vec2-large-xlsr-53-chinese-zh-cn", "revision": "99ccb2737be22b8bb50dcfcc39ad4d567fb90cfd"},
    "en": {"id": "facebook/wav2vec2-base-960h", "revision": "22aad52d435eb6dbaf354bdad9b0da84ce7d6156"},
}


def prepare(home):
    if sys.version_info[:2] != (3, 11) or platform.architecture()[0] != "64bit":
        raise RuntimeError("Python 3.11 x64 is required")
    from huggingface_hub import snapshot_download
    import nltk
    import torch
    import torchaudio
    import torchvision
    import whisperx
    if torch.version.cuda is not None:
        raise RuntimeError("CPU-only PyTorch is required")
    for language, model in MODELS.items():
        snapshot_download(repo_id=model["id"], revision=model["revision"], local_dir=home / "models" / language,
                          allow_patterns=["*.json", "*.txt", "*.bin", "*.safetensors", "*.model", "README*", "LICENSE*"],
                          ignore_patterns=["flax*", "tf*", "*.h5", "training_args.bin", "optimizer*"])
    nltk_dir = home / "nltk"
    if not nltk.download("punkt_tab", download_dir=str(nltk_dir), raise_on_error=True):
        raise RuntimeError("NLTK preparation failed")
    nltk.data.path.insert(0, str(nltk_dir))
    nltk.data.load("tokenizers/punkt_tab/english.pickle").tokenize("Preparation is complete.")
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["NLTK_DATA"] = str(nltk_dir)
    for language in MODELS:
        model, metadata = whisperx.load_align_model(language_code=language, device="cpu", model_name=str(home / "models" / language), model_cache_only=True)
        if not metadata.get("dictionary"):
            raise RuntimeError("Model dictionary is empty")
        del model
    dependencies = {dist.metadata["Name"].lower(): dist.version for dist in importlib.metadata.distributions() if dist.metadata["Name"]}
    lock = subprocess.check_output([sys.executable, "-m", "pip", "freeze"], text=True)
    (home / "requirements.lock").write_text(lock, encoding="utf-8")
    manifest = {"algorithmVersion": ALGORITHM_VERSION, "models": MODELS, "dependencies": dependencies}
    temporary = home / "manifest.json.tmp"
    temporary.write_text(json.dumps(manifest, ensure_ascii=False, sort_keys=True, indent=2) + "\n", encoding="utf-8")
    temporary.replace(home / "manifest.json")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--home", required=True, type=Path)
    args = parser.parse_args()
    if not args.home.is_absolute():
        parser.error("--home must be absolute")
    args.home.mkdir(parents=True, exist_ok=True)
    prepare(args.home)
