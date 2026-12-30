#!/usr/bin/env python3
"""Kokoro-82M CPU narration builder with deterministic pauses and gentle pacing.

Usage: python scripts/generate-tts.py --slug <slug>   (or SLUG=<slug>)
Reads  build/<slug>/plan.json
Writes build/<slug>/audio/beat-01.wav ... , narration-raw.wav, narration.wav, audio-meta.json
"""
from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

PROJECT_ROOT = Path(__file__).resolve().parent.parent
SLUG_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")

TTS_SAMPLE_RATE = 24_000
FINAL_SAMPLE_RATE = 48_000
DEFAULT_VOICE = "af_heart"
LEADING_PAD_SEC = 0.15
TRAILING_HOLD_SEC = 0.50
GAP_NORMAL_SEC = 0.22
GAP_PATTERN_SEC = 0.45
GAP_OUTRO_SEC = 0.35
MIN_TEMPO = 0.92
MAX_TEMPO = 1.08


def gap_for_next_beat(beat: dict) -> float:
    interrupt = beat.get("interrupt", "none")
    if interrupt == "pattern":
        return GAP_PATTERN_SEC
    if interrupt == "outro":
        return GAP_OUTRO_SEC
    return GAP_NORMAL_SEC


def probe_duration(path: Path) -> float:
    ffprobe = shutil.which("ffprobe")
    if not ffprobe:
        raise RuntimeError("ffprobe is required but was not found on PATH")
    result = subprocess.run(
        [ffprobe, "-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1", str(path)],
        capture_output=True,
        text=True,
    )
    if result.returncode != 0:
        raise RuntimeError(f"ffprobe failed for {path}: {result.stderr.strip()}")
    try:
        return float(result.stdout.strip())
    except ValueError as exc:
        raise RuntimeError(f"ffprobe returned an invalid duration for {path}: {result.stdout!r}") from exc


def choose_tempo(raw_duration: float, target_duration: float | None, warnings: list[str]) -> float:
    """Return a tempo factor in [0.92, 1.08]. Never clips or trims words."""
    if not (20.0 <= raw_duration <= 45.0):
        warnings.append(
            f"Raw narration is {raw_duration:.3f}s, outside the natural 20-45s window. "
            "Keeping all spoken words; no clipping is applied."
        )
    if target_duration is None:
        return 1.0
    if target_duration <= 0:
        raise ValueError("TARGET_DURATION must be a positive number of seconds")
    needed = raw_duration / target_duration
    # A change below 1.5% is not audible and is not worth resampling.
    if abs(needed - 1.0) < 0.015:
        return 1.0
    applied = max(MIN_TEMPO, min(MAX_TEMPO, needed))
    applied = round(applied, 4)
    if abs(applied - needed) > 0.001:
        warnings.append(
            f"TARGET_DURATION={target_duration:g}s needs tempo {needed:.4f}, outside "
            f"[{MIN_TEMPO}, {MAX_TEMPO}]. Clamped to {applied:.4f}; narration is not clipped."
        )
    return applied


def _to_float32(audio):
    import numpy as np

    if hasattr(audio, "detach"):
        audio = audio.detach().cpu().numpy()
    return np.asarray(audio, dtype=np.float32).reshape(-1)


def synthesize_beats(plan: dict, audio_dir: Path, voice: str) -> list[Path]:
    try:
        import numpy as np
        import soundfile as sf
        from kokoro import KPipeline
    except ImportError as exc:
        raise RuntimeError(
            "Missing TTS dependency. Run: pip install --index-url https://download.pytorch.org/whl/cpu torch "
            "&& pip install -r requirements.txt"
        ) from exc

    beat_paths: list[Path] = []
    pipeline = None
    for idx, beat in enumerate(plan["beats"], start=1):
        narration = str(beat.get("narration", "")).strip()
        if not narration:
            raise RuntimeError(f"Beat {idx} has empty narration")
        if pipeline is None:
            print(f"[tts] loading Kokoro KPipeline(lang_code='a'), voice={voice}", flush=True)
            pipeline = KPipeline(lang_code="a")

        pieces = []
        for result in pipeline(narration, voice=voice, speed=1.0, split_pattern=r"\n+"):
            if isinstance(result, tuple):
                audio = result[2]
            else:
                audio = getattr(result, "audio", None)
            if audio is not None:
                part = _to_float32(audio)
                if part.size:
                    pieces.append(part)
        if not pieces:
            raise RuntimeError(f"Kokoro produced no audio for beat {idx}: {narration!r}")
        audio = np.concatenate(pieces).astype(np.float32)
        peak = float(np.max(np.abs(audio))) if audio.size else 0.0
        if peak > 0:
            audio = audio * (0.92 / peak)
        wav_path = audio_dir / f"beat-{idx:02d}.wav"
        sf.write(str(wav_path), audio, TTS_SAMPLE_RATE, subtype="PCM_16")
        beat_paths.append(wav_path)
        print(f"[tts] beat {idx:02d}: {len(audio) / TTS_SAMPLE_RATE:.3f}s -> {wav_path.name}", flush=True)
    return beat_paths


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--slug", default=os.environ.get("SLUG", ""), help="story slug from build/stories-index.json")
    args = parser.parse_args(argv)
    slug = args.slug.strip()
    if not slug or not SLUG_RE.match(slug):
        print("generate-tts: pass --slug <slug> or set SLUG (lowercase letters, digits, hyphens)", file=sys.stderr)
        return 1

    build_dir = PROJECT_ROOT / "build" / slug
    plan_path = build_dir / "plan.json"
    if not plan_path.exists():
        print(f"generate-tts: {plan_path} not found. Run scripts/parse-shots.mjs first.", file=sys.stderr)
        return 1
    plan = json.loads(plan_path.read_text(encoding="utf-8"))
    beats = plan.get("beats", [])
    if not beats:
        print("generate-tts: plan has no beats", file=sys.stderr)
        return 1

    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        print("generate-tts: ffmpeg is required but was not found on PATH", file=sys.stderr)
        return 1

    voice = os.environ.get("KOKORO_VOICE", DEFAULT_VOICE).strip() or DEFAULT_VOICE
    target_raw = os.environ.get("TARGET_DURATION", "").strip()
    try:
        target_duration = float(target_raw) if target_raw else None
    except ValueError:
        print(f"generate-tts: TARGET_DURATION must be numeric, got {target_raw!r}", file=sys.stderr)
        return 1

    audio_dir = build_dir / "audio"
    audio_dir.mkdir(parents=True, exist_ok=True)
    # Remove only this story's old generated audio so stale beats cannot leak into a new run.
    for old in audio_dir.glob("beat-*.wav"):
        old.unlink()

    try:
        import numpy as np
        import soundfile as sf

        beat_paths = synthesize_beats(plan, audio_dir, voice)
    except Exception as exc:  # noqa: BLE001 - keep CLI error short and actionable
        print(f"generate-tts: {exc}", file=sys.stderr)
        return 1

    raw_parts = [np.zeros(int(round(LEADING_PAD_SEC * TTS_SAMPLE_RATE)), dtype=np.float32)]
    raw_cursor = LEADING_PAD_SEC
    raw_windows: list[tuple[float, float, float, float]] = []  # start, end, gap_before, gap_after

    for idx, wav_path in enumerate(beat_paths):
        beat = beats[idx]
        gap_before = 0.0
        if idx > 0:
            gap_before = gap_for_next_beat(beat)
            raw_parts.append(np.zeros(int(round(gap_before * TTS_SAMPLE_RATE)), dtype=np.float32))
            raw_cursor += gap_before
        audio, sr = sf.read(str(wav_path), dtype="float32")
        if sr != TTS_SAMPLE_RATE:
            raise RuntimeError(f"{wav_path.name} is {sr} Hz, expected {TTS_SAMPLE_RATE}")
        start_sec = raw_cursor
        raw_parts.append(audio.astype(np.float32))
        raw_cursor += len(audio) / TTS_SAMPLE_RATE
        end_sec = raw_cursor
        raw_windows.append((start_sec, end_sec, gap_before, 0.0))

    raw_parts.append(np.zeros(int(round(TRAILING_HOLD_SEC * TTS_SAMPLE_RATE)), dtype=np.float32))
    raw_audio = np.concatenate(raw_parts).astype(np.float32)
    raw_path = audio_dir / "narration-raw.wav"
    sf.write(str(raw_path), raw_audio, TTS_SAMPLE_RATE, subtype="PCM_16")
    raw_duration_measured = probe_duration(raw_path)
    # Use the exact sample count for internal timing, and ffprobe for the recorded raw duration.
    raw_duration = len(raw_audio) / TTS_SAMPLE_RATE
    if abs(raw_duration - raw_duration_measured) > 0.02:
        raw_duration = raw_duration_measured

    warnings: list[str] = []
    try:
        tempo = choose_tempo(raw_duration, target_duration, warnings)
    except ValueError as exc:
        print(f"generate-tts: {exc}", file=sys.stderr)
        return 1

    narration_path = audio_dir / "narration.wav"
    if tempo == 1.0:
        audio_filter = [f"aresample={FINAL_SAMPLE_RATE}"]
    else:
        audio_filter = [f"atempo={tempo:.4f}", f"aresample={FINAL_SAMPLE_RATE}"]
    cmd = [
        ffmpeg, "-y", "-hide_banner", "-loglevel", "error", "-i", str(raw_path),
        "-filter:a", ",".join(audio_filter),
        "-ac", "2", "-ar", str(FINAL_SAMPLE_RATE), "-c:a", "pcm_s16le", str(narration_path),
    ]
    result = subprocess.run(cmd, capture_output=True, text=True)
    if result.returncode != 0:
        print(f"generate-tts: ffmpeg conform failed: {result.stderr.strip()}", file=sys.stderr)
        return 1

    try:
        total_duration = probe_duration(narration_path)
    except Exception as exc:  # noqa: BLE001
        print(f"generate-tts: {exc}", file=sys.stderr)
        return 1

    inv_tempo = 1.0 / tempo
    beat_meta = []
    for idx, ((start_raw, end_raw, gap_before_raw, _), beat) in enumerate(zip(raw_windows, beats)):
        gap_after_raw = 0.0
        if idx + 1 < len(beats):
            gap_after_raw = gap_for_next_beat(beats[idx + 1])
        else:
            gap_after_raw = TRAILING_HOLD_SEC
        start_sec = round(min(max(start_raw * inv_tempo, 0.0), total_duration), 6)
        end_sec = round(min(max(end_raw * inv_tempo, start_sec), total_duration), 6)
        beat_meta.append(
            {
                "beat_index": beat["beat_index"],
                "beat_number": idx + 1,
                "interrupt": beat.get("interrupt", "none"),
                "start_sec": start_sec,
                "end_sec": end_sec,
                "duration_sec": round(end_sec - start_sec, 6),
                "gap_before_sec": round(gap_before_raw * inv_tempo, 6),
                "gap_after_sec": round(gap_after_raw * inv_tempo, 6),
                "audio_file": f"audio/{beat_paths[idx].name}",
            }
        )

    if target_duration is not None and abs(total_duration - target_duration) > max(0.5, target_duration * 0.05):
        warnings.append(
            f"Final narration is {total_duration:.3f}s against TARGET_DURATION={target_duration:g}s. "
            "The target could not be reached within the +/-8% tempo limit; no words were trimmed."
        )

    meta = {
        "slug": slug,
        "title": plan.get("title", slug),
        "voice": voice,
        "sample_rate": FINAL_SAMPLE_RATE,
        "channels": 2,
        "sample_format": "pcm_s16le",
        "raw_sample_rate": TTS_SAMPLE_RATE,
        "total_duration": round(total_duration, 6),
        "raw_duration": round(raw_duration, 6),
        "tempo_factor": tempo,
        "target_duration": target_duration,
        "leading_pad_sec": LEADING_PAD_SEC,
        "trailing_hold_sec": round(TRAILING_HOLD_SEC * inv_tempo, 6),
        "warnings": warnings,
        "beats": beat_meta,
        "raw_audio_file": "audio/narration-raw.wav",
        "final_audio_file": "audio/narration.wav",
    }
    meta_path = build_dir / "audio-meta.json"
    meta_path.write_text(json.dumps(meta, indent=2) + "\n", encoding="utf-8")

    for warning in warnings:
        print(f"[tts] WARNING: {warning}", file=sys.stderr, flush=True)
    print(
        f"[tts] {slug}: raw={raw_duration:.3f}s tempo={tempo:.4f} final={total_duration:.3f}s "
        f"beats={len(beat_meta)} sample_rate={FINAL_SAMPLE_RATE} -> {meta_path}",
        flush=True,
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
