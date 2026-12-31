"""CPU LoRA pilot on isolated public training examples. Never reads the app queue."""

import argparse
import json
import math
import random
import time
from itertools import batched
from pathlib import Path

import torch
from peft import LoraConfig, get_peft_model
from rapidfuzz.distance import Levenshtein
from transformers import WhisperForConditionalGeneration, WhisperProcessor
from transformers.modeling_outputs import BaseModelOutput

from seamone_research import pilot_data
from seamone_research.cer import normalize
from seamone_research.pilot_cleanup import Cleanup

BATCH = 4
EPOCHS = 2
SEED = 20261217
LR = 0.0002
LIMIT = 96
DATA = Path(__file__).resolve().parents[1] / "data"


def partition(rows):
    groups = {"train": [], "validation": [], "listen": [], "synthetic": []}
    for row in rows:
        groups[row["role"]].append(row)
    if not groups["train"] or not groups["validation"]:
        raise ValueError("missing training or validation material")
    return groups["train"], groups["validation"] + groups["synthetic"]


def score(rows, before, after):
    summary = {}
    for row, old, new in zip(rows, before, after, strict=True):
        target = row["reference"]
        text = normalize(target)
        if not text:
            raise ValueError("empty reference")
        group = row["dataset"]
        counts = summary.setdefault(
            group,
            dict.fromkeys(
                [
                    "n",
                    "chars",
                    "old_errors",
                    "new_errors",
                    "old_exact",
                    "new_exact",
                    "better",
                    "worse",
                ],
                0,
            ),
        )
        a, b = (Levenshtein.distance(text, normalize(p)) for p in (old, new))
        counts["n"] += 1
        counts["chars"] += len(text)
        counts["old_errors"] += a
        counts["new_errors"] += b
        counts["old_exact"] += old == target
        counts["new_exact"] += new == target
        counts["better"] += b < a
        counts["worse"] += b > a
    return summary


class Speech:
    def __init__(self, root, *, spread=False):
        self.rows = pilot_data.speech(root, DATA / "eval_ids.json", spread=spread)
        path = pilot_data.verified_path(root, "whisper")
        self.proc = WhisperProcessor.from_pretrained(path, local_files_only=True)
        self.proc.tokenizer.set_prefix_tokens(language="korean", task="transcribe")
        base = WhisperForConditionalGeneration.from_pretrained(path, local_files_only=True)
        targets = r"model\.decoder\.layers\.\d+\.(self_attn|encoder_attn)\.(q_proj|v_proj)"
        self.model = get_peft_model(base, LoraConfig(r=8, lora_alpha=16, target_modules=targets))
        self.model.eval()
        with torch.no_grad():
            for batch in batched((r for r in self.rows if r["role"] != "listen"), BATCH):
                features = self.proc(
                    [r.pop("wave") for r in batch],
                    sampling_rate=pilot_data.RATE,
                    return_tensors="pt",
                    return_attention_mask=True,
                )
                encoded = base.model.encoder(features.input_features).last_hidden_state
                for row, states, mask in zip(batch, encoded, features.attention_mask, strict=True):
                    row["encoded"] = states
                    row["mask"] = mask
        self.model.generation_config.forced_decoder_ids = None

    @staticmethod
    def encode(batch):
        return BaseModelOutput(last_hidden_state=torch.stack([r["encoded"] for r in batch]))

    def loss(self, batch):
        ids = self.proc.tokenizer(
            [r["reference"] for r in batch], padding=True, return_tensors="pt"
        )
        labels = ids.input_ids.masked_fill(ids.attention_mask == 0, -100)[:, 1:]
        return self.model(encoder_outputs=self.encode(batch), labels=labels, use_cache=False).loss

    def predict(self, batch):
        ids = self.model.get_base_model().generate(
            encoder_outputs=self.encode(batch),
            attention_mask=torch.stack([row["mask"] for row in batch]),
            language="ko",
            task="transcribe",
            max_new_tokens=LIMIT,
            num_beams=1,
            do_sample=False,
        )
        return [s.strip() for s in self.proc.batch_decode(ids, skip_special_tokens=True)]


@torch.no_grad()
def predict(task, validation):
    task.model.eval()
    return [s for batch in batched(validation, BATCH) for s in task.predict(batch)]


def train(task, rows):
    params = {n: p for n, p in task.model.named_parameters() if p.requires_grad}
    if not params or any("lora_" not in n for n in params):
        raise ValueError("expected trainable LoRA only")
    initial = {n: p.detach().clone() for n, p in params.items()}
    optimizer = torch.optim.AdamW(params.values(), lr=LR)
    rng = random.Random(SEED)
    losses = []
    task.model.train()
    for _ in range(EPOCHS):
        rng.shuffle(rows)
        for batch in batched(rows, BATCH):
            optimizer.zero_grad(set_to_none=True)
            loss = task.loss(batch)
            if not math.isfinite(loss.item()):
                raise ValueError("nonfinite training loss")
            loss.backward()
            torch.nn.utils.clip_grad_norm_(list(params.values()), 1.0, error_if_nonfinite=True)
            optimizer.step()
            losses.append(loss.item())
        print("steps", len(losses), "last loss", losses[-1], flush=True)
    delta = sum(float((p.detach() - initial[n]).square().sum()) for n, p in params.items())
    if not math.isfinite(delta) or delta <= 0:
        raise ValueError("invalid LoRA update")
    return {
        "trainable": sum(p.numel() for p in params.values()),
        "delta_l2": math.sqrt(delta),
        "steps": len(losses),
        "losses": losses,
    }


def run(task, out):
    train_rows, validation = partition(task.rows)
    print("train", len(train_rows), "evaluate", len(validation), flush=True)
    old = predict(task, validation)
    print("baseline decoded", flush=True)
    report = train(task, train_rows)
    new = predict(task, validation)
    report["scores"] = score(validation, old, new)
    report["training_examples"] = len(train_rows)
    task.model.save_pretrained(out / "adapter", save_embedding_layers=False)
    pairs = [
        {"dataset": r["dataset"], "uid": r["uid"], "before": a, "after": b}
        for r, a, b in zip(validation, old, new, strict=True)
    ]
    (out / "predictions.json").write_text(
        json.dumps(pairs, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("task", choices=["speech", "speech-spread", "cleanup"])
    parser.add_argument("root", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    args.out.mkdir(exist_ok=False)
    torch.manual_seed(SEED)
    start = time.monotonic()
    root = args.root.resolve()
    task = (
        Cleanup(root)
        if args.task == "cleanup"
        else Speech(root, spread=args.task == "speech-spread")
    )
    report = run(task, args.out)
    report["task"] = args.task
    report["seconds"] = time.monotonic() - start
    print(json.dumps(report, indent=2))
    (args.out / "metrics.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
