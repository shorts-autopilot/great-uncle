#!/usr/bin/env python3
"""Align faster-whisper word timestamps to the exact caption words in plan.json.

Usage: python scripts/align-whisper.py --slug <slug>   (or SLUG=<slug>)
Reads  build/<slug>/plan.json and build/<slug>/audio-meta.json
Writes build/<slug>/aligned-plan.json
"""
from __future__ import annotations

import argparse
import json
import os
import re
import sys
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parent.parent
SLUG_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
LOOKAHEAD = 6
FUZZY_MIN_LEN = 3
FUZZY_MIN_SIMILARITY = 0.70
WINDOW_SLOP_SEC = 0.12

_APOSTROPHES = str.maketrans({"\u2018": "'", "\u2019": "'", "\u02bc": "'", "\u2032": "'"})
_DASHES = re.compile(r"[\u2010-\u2015\u2212-]")


def normalize_word(word: str) -> str:
    """Lowercase, strip smart quotes/dashes/punctuation, keep inner apostrophes."""
    text = str(word).translate(_APOSTROPHES).lower()
    text = _DASHES.sub("", text)
    text = re.sub(r"[^\w']", "", text, flags=re.UNICODE)
    text = text.replace("_", "")
    text = re.sub(r"^'+|'+$", "", text)
    text = re.sub(r"'{2,}", "'", text)
    return text


def is_original_upper(word: str) -> bool:
    letters = [ch for ch in str(word) if ch.isalpha()]
    return bool(letters) and all(ch.isupper() for ch in letters)


def levenshtein(a: str, b: str) -> int:
    if a == b:
        return 0
    if not a:
        return len(b)
    if not b:
        return len(a)
    if len(a) < len(b):
        a, b = b, a
    previous = list(range(len(b) + 1))
    for i, ca in enumerate(a, start=1):
        current = [i]
        for j, cb in enumerate(b, start=1):
            current.append(min(previous[j] + 1, current[j - 1] + 1, previous[j - 1] + (ca != cb)))
        previous = current
    return previous[-1]


def similarity(a: str, b: str) -> float:
    longest = max(len(a), len(b), 1)
    return 1.0 - levenshtein(a, b) / longest


def _candidate_score(cap_norm: str, token_norms: list[str], start: int):
    """Return (cost, span_end) for the best single/joined match at start, or None."""
    if start >= len(token_norms):
        return None
    best = None
    token = token_norms[start]
    if token == cap_norm:
        best = (0.0, start)
    elif len(cap_norm) >= FUZZY_MIN_LEN and len(token) >= FUZZY_MIN_LEN:
        sim = similarity(cap_norm, token)
        if sim >= FUZZY_MIN_SIMILARITY:
            best = (0.12 + (1.0 - sim), start)
    # Whisper may split a dash-joined caption token into two or three tokens.
    joined = ""
    for end in range(start, min(len(token_norms), start + 3)):
        joined += token_norms[end]
        if len(joined) > len(cap_norm) + 1:
            break
        if end > start and joined == cap_norm:
            candidate = (0.04, end)
            if best is None or candidate[0] < best[0]:
                best = candidate
    return best


def match_word_sequence(caption_norms: list[str], whisper_tokens: list[dict]) -> list[dict | None]:
    """Sequential greedy/fuzzy window matching. Returns one match or None per caption word."""
    tokens = []
    for token in whisper_tokens:
        norm = normalize_word(token.get("word", token.get("text", "")))
        if norm:
            tokens.append({**token, "norm": norm})
    norms = [token["norm"] for token in tokens]
    cursor = 0
    matches: list[dict | None] = [None] * len(caption_norms)

    for i, cap in enumerate(caption_norms):
        if not cap:
            continue
        best = None  # (cost, start_index, span_end)
        for j in range(cursor, min(len(tokens), cursor + LOOKAHEAD)):
            scored = _candidate_score(cap, norms, j)
            if scored is None:
                continue
            cost, span_end = scored
            if best is None or (cost, j, span_end) < (best[0], best[1], best[2]):
                best = (cost, j, span_end)
        if best is not None:
            _, j, span_end = best
            matches[i] = {
                "start": float(tokens[j]["start"]),
                "end": float(tokens[span_end]["end"]),
                "whisper_text": " ".join(str(tokens[k].get("word", tokens[k].get("text", ""))).strip() for k in range(j, span_end + 1)),
                "token_start": j,
                "token_end": span_end,
            }
            cursor = span_end + 1
    return matches


def _fill_times(words: list[dict], matches: list[dict | None], beat_start: float, beat_end: float) -> list[dict]:
    n = len(words)
    times: list[tuple[float, float] | None] = [None] * n
    for i, match in enumerate(matches):
        if match is None:
            continue
        start = min(max(float(match["start"]), beat_start), beat_end)
        end = min(max(float(match["end"]), start), beat_end)
        times[i] = (start, end)

    # Interpolate every unmatched run, weighted by word length, inside the beat window.
    i = 0
    while i < n:
        if times[i] is not None:
            i += 1
            continue
        run_start = i
        while i < n and times[i] is None:
            i += 1
        run_end = i - 1
        left = times[run_start - 1][1] if run_start > 0 and times[run_start - 1] is not None else beat_start
        right = times[run_end + 1][0] if run_end + 1 < n and times[run_end + 1] is not None else beat_end
        left = min(max(left, beat_start), beat_end)
        right = min(max(right, left), beat_end)
        weights = [max(1, len(normalize_word(w["text"]))) for w in words[run_start : run_end + 1]]
        total_weight = sum(weights) or 1
        cursor = left
        for offset, weight in enumerate(weights):
            duration = (right - left) * (weight / total_weight)
            times[run_start + offset] = (cursor, cursor + duration)
            cursor += duration

    # Enforce order and clamp every word to the anchored beat window.
    result = []
    previous_end = beat_start
    for i, word in enumerate(words):
        start, end = times[i] if times[i] is not None else (beat_start, beat_end)
        start = min(max(start, previous_end), beat_end)
        end = min(max(end, start), beat_end)
        previous_end = end
        result.append(
            {
                "text": word["text"],
                "original_upper": bool(word.get("original_upper", is_original_upper(word["text"]))),
                "start": round(start, 3),
                "end": round(end, 3),
                "interpolated": matches[i] is None,
            }
        )
    return result


def align_beat(beat_plan: dict, beat_window: tuple[float, float], whisper_words: list[dict]) -> dict:
    beat_start, beat_end = beat_window
    flat_words: list[dict] = []
    chunk_counts: list[int] = []
    for chunk in beat_plan["caption_chunks"]:
        chunk_counts.append(len(chunk["words"]))
        for word in chunk["words"]:
            flat_words.append({"text": word["text"], "original_upper": bool(word.get("original_upper", is_original_upper(word["text"])))})

    tokens = [
        token
        for token in whisper_words
        if float(token["end"]) >= beat_start - WINDOW_SLOP_SEC and float(token["start"]) <= beat_end + WINDOW_SLOP_SEC
    ]
    tokens.sort(key=lambda t: (float(t["start"]), float(t["end"])))
    caption_norms = [normalize_word(w["text"]) for w in flat_words]
    matches = match_word_sequence(caption_norms, tokens)
    timed_words = _fill_times(flat_words, matches, beat_start, beat_end)

    caption_chunks = []
    offset = 0
    for chunk_plan, count in zip(beat_plan["caption_chunks"], chunk_counts):
        chunk_words = timed_words[offset : offset + count]
        offset += count
        caption_chunks.append(
            {
                "chunk_index": chunk_plan.get("chunk_index", len(caption_chunks)),
                "text": chunk_plan["text"],
                "start": chunk_words[0]["start"],
                "end": chunk_words[-1]["end"],
                "words": chunk_words,
            }
        )

    matched_count = sum(1 for m in matches if m is not None)
    return {
        "beat_index": beat_plan["beat_index"],
        "start_sec": round(beat_start, 6),
        "end_sec": round(beat_end, 6),
        "shot_direction": beat_plan["shot_direction"],
        "narration": beat_plan["narration"],
        "caption_raw": beat_plan["caption_raw"],
        "interrupt": beat_plan.get("interrupt", "none"),
        "normalized_words": [normalize_word(w["text"]) for w in flat_words],
        "caption_chunks": caption_chunks,
        "alignment_stats": {
            "caption_words": len(flat_words),
            "matched_words": matched_count,
            "interpolated_words": len(flat_words) - matched_count,
            "whisper_tokens_in_window": len(tokens),
        },
    }


def transcribe_words(audio_path: Path) -> tuple[list[dict], str, str]:
    try:
        from faster_whisper import WhisperModel
    except ImportError as exc:
        raise RuntimeError("Missing faster-whisper. Run: pip install -r requirements.txt") from exc

    model_name = os.environ.get("WHISPER_MODEL", "base").strip() or "base"
    kwargs = {"device": "cpu", "compute_type": "int8"}
    download_root = os.environ.get("WHISPER_DOWNLOAD_ROOT", "").strip()
    if download_root:
        kwargs["download_root"] = download_root
    print(f"[align] loading faster-whisper model={model_name} device=cpu compute_type=int8", flush=True)
    model = WhisperModel(model_name, **kwargs)
    segments, info = model.transcribe(
        str(audio_path),
        language="en",
        beam_size=5,
        word_timestamps=True,
        vad_filter=False,
        condition_on_previous_text=False,
    )
    words: list[dict] = []
    for segment in segments:
        for word in segment.words or []:
            if word.word and str(word.word).strip():
                words.append({"word": str(word.word), "start": float(word.start), "end": float(word.end)})
    return words, model_name, str(getattr(info, "language", "en") or "en")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--slug", default=os.environ.get("SLUG", ""), help="story slug")
    parser.add_argument("--dry-run-words", default="", help="Optional path to a JSON array of whisper words (testing only; skips model load)")
    args = parser.parse_args(argv)
    slug = args.slug.strip()
    if not slug or not SLUG_RE.match(slug):
        print("align-whisper: pass --slug <slug> or set SLUG", file=sys.stderr)
        return 1

    build_dir = PROJECT_ROOT / "build" / slug
    plan_path = build_dir / "plan.json"
    meta_path = build_dir / "audio-meta.json"
    audio_path = build_dir / "audio" / "narration.wav"
    for required in (plan_path, meta_path, audio_path):
        if not required.exists():
            print(f"align-whisper: missing {required}. Run parse-shots and generate-tts first.", file=sys.stderr)
            return 1

    plan = json.loads(plan_path.read_text(encoding="utf-8"))
    meta = json.loads(meta_path.read_text(encoding="utf-8"))
    beats = plan.get("beats", [])
    meta_beats = {int(b["beat_index"]): b for b in meta.get("beats", [])}
    if len(beats) != len(meta_beats):
        print(f"align-whisper: plan has {len(beats)} beats but audio-meta has {len(meta_beats)}", file=sys.stderr)
        return 1

    try:
        if args.dry_run_words:
            synthetic = json.loads(Path(args.dry_run_words).read_text(encoding="utf-8"))
            whisper_words = [{"word": w["word"], "start": float(w["start"]), "end": float(w["end"])} for w in synthetic]
            model_name, language = "dry-run-words", "en"
        else:
            import shutil

            if not shutil.which("ffmpeg"):
                raise RuntimeError("ffmpeg is required by faster-whisper but was not found on PATH")
            whisper_words, model_name, language = transcribe_words(audio_path)
    except Exception as exc:  # noqa: BLE001
        print(f"align-whisper: {exc}", file=sys.stderr)
        return 1

    print(f"[align] {len(whisper_words)} Whisper word tokens for {slug}", flush=True)
    aligned_beats = []
    total_words = 0
    total_interpolated = 0
    for beat in beats:
        window = meta_beats[int(beat["beat_index"])]
        beat_start = float(window["start_sec"])
        beat_end = float(window["end_sec"])
        aligned = align_beat(beat, (beat_start, beat_end), whisper_words)
        stats = aligned["alignment_stats"]
        total_words += stats["caption_words"]
        total_interpolated += stats["interpolated_words"]
        print(
            f"[align] beat {beat['beat_index'] + 1:02d}: matched {stats['matched_words']}/{stats['caption_words']} "
            f"(interpolated {stats['interpolated_words']})",
            flush=True,
        )
        aligned_beats.append(aligned)

    if beats and all(b["alignment_stats"]["matched_words"] == 0 for b in aligned_beats):
        print("[align] WARNING: no Whisper token matched; all word timings were interpolated from beat windows", file=sys.stderr)

    aligned_plan = {
        "title": plan.get("title", slug),
        "slug": slug,
        "beat_count": len(aligned_beats),
        "total_duration": meta["total_duration"],
        "sample_rate": meta["sample_rate"],
        "alignment": {
            "method": "sequential-greedy-fuzzy-window",
            "whisper_model": model_name,
            "language": language,
            "whisper_word_count": len(whisper_words),
            "caption_word_count": total_words,
            "interpolated_word_count": total_interpolated,
        },
        "beats": aligned_beats,
    }
    out_path = build_dir / "aligned-plan.json"
    out_path.write_text(json.dumps(aligned_plan, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"[align] wrote {out_path}", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
