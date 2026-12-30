#!/usr/bin/env bash
# HyperFrames checks, silent render, single FFmpeg audio mux, and ffprobe verification.
# Usage: bash scripts/finalize.sh <slug>   (or SLUG=<slug> bash scripts/finalize.sh)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
SLUG="${1:-${SLUG:-}}"
if [[ ! "${SLUG}" =~ ^[a-z0-9]+(-[a-z0-9]+)*$ ]]; then
  echo "finalize: pass a URL-safe slug as the first argument or set SLUG" >&2
  exit 1
fi

BUILD_DIR="${ROOT}/build/${SLUG}"
COMP_DIR="${BUILD_DIR}/composition"
OUT_DIR="${ROOT}/out"
OUT_FILE="${OUT_DIR}/${SLUG}.mp4"
QUALITY="${RENDER_QUALITY:-high}"
if [[ "${QUALITY}" != "draft" && "${QUALITY}" != "high" ]]; then
  echo "finalize: RENDER_QUALITY must be draft or high (got '${QUALITY}')" >&2
  exit 1
fi

for required in "${COMP_DIR}/index.html" "${COMP_DIR}/js/timeline-runtime.js" "${BUILD_DIR}/audio/narration.wav" "${BUILD_DIR}/audio-meta.json"; do
  if [[ ! -f "${required}" ]]; then
    echo "finalize: missing required file: ${required}" >&2
    exit 1
  fi
done
for tool in npx ffmpeg ffprobe node; do
  if ! command -v "${tool}" >/dev/null 2>&1; then
    echo "finalize: required tool not found on PATH: ${tool}" >&2
    exit 1
  fi
done
mkdir -p "${OUT_DIR}"
cd "${COMP_DIR}"

echo "==> hyperframes lint (${SLUG})"
npx hyperframes lint

echo "==> hyperframes check --json (${SLUG})"
CHECK_JSON="${BUILD_DIR}/hyperframes-check.json"
if ! npx hyperframes check --json > "${CHECK_JSON}"; then
  echo "finalize: hyperframes check failed; report follows" >&2
  cat "${CHECK_JSON}" >&2 || true
  exit 1
fi
cat "${CHECK_JSON}"
node - "${CHECK_JSON}" <<'NODE'
const fs = require("node:fs");
const file = process.argv[2];
let data;
try {
  data = JSON.parse(fs.readFileSync(file, "utf8"));
} catch (error) {
  console.error(`finalize: hyperframes check did not return valid JSON: ${error.message}`);
  process.exit(1);
}
if (data && data.ok === false) {
  console.error("finalize: hyperframes check reported ok=false");
  process.exit(1);
}
NODE

echo "==> hyperframes render --quality ${QUALITY} (silent video)"
rm -f "${BUILD_DIR}/video-silent.mp4"
npx hyperframes render --quality "${QUALITY}" --output "../video-silent.mp4"
if [[ ! -s "${BUILD_DIR}/video-silent.mp4" ]]; then
  echo "finalize: silent render was not created" >&2
  exit 1
fi

echo "==> single FFmpeg mux (${SLUG}.mp4)"
rm -f "${OUT_FILE}"
ffmpeg -y -hide_banner -loglevel error \
  -i "${BUILD_DIR}/video-silent.mp4" -i "${BUILD_DIR}/audio/narration.wav" \
  -c:v copy -c:a aac -b:a 192k -shortest -movflags +faststart \
  "${OUT_FILE}"

echo "==> ffprobe verification"
FFPROBE_JSON="${BUILD_DIR}/ffprobe-final.json"
ffprobe -v error -show_entries stream=codec_type,codec_name,width,height,duration:format=duration,size -of json "${OUT_FILE}" > "${FFPROBE_JSON}"
node - "${FFPROBE_JSON}" "${BUILD_DIR}/audio-meta.json" "${OUT_FILE}" <<'NODE'
const fs = require("node:fs");
const [probeFile, metaFile, outFile] = process.argv.slice(2);
const probe = JSON.parse(fs.readFileSync(probeFile, "utf8"));
const meta = JSON.parse(fs.readFileSync(metaFile, "utf8"));
const errors = [];
const size = fs.statSync(outFile).size;
if (!(size > 100 * 1024)) errors.push(`file size ${size} bytes is not greater than 100 KB`);

const streams = Array.isArray(probe.streams) ? probe.streams : [];
const video = streams.find((s) => s.codec_type === "video");
const audio = streams.find((s) => s.codec_type === "audio");
if (!video) errors.push("no video stream found");
if (!audio) errors.push("no audio stream found");
if (video && (Number(video.width) !== 1080 || Number(video.height) !== 1920)) {
  errors.push(`resolution is ${video.width}x${video.height}, expected 1080x1920`);
}
const audioMetaDuration = Number(meta.total_duration);
const videoDuration = Number(video && video.duration ? video.duration : probe.format && probe.format.duration);
const formatDuration = Number(probe.format && probe.format.duration);
if (!Number.isFinite(videoDuration) || videoDuration <= 0) {
  errors.push("could not read a positive video duration");
} else if (!Number.isFinite(audioMetaDuration) || audioMetaDuration <= 0) {
  errors.push("audio-meta.json total_duration is invalid");
} else if (Math.abs(videoDuration - audioMetaDuration) > 0.05) {
  errors.push(
    `video duration ${videoDuration.toFixed(3)}s differs from audio-meta ${audioMetaDuration.toFixed(3)}s by more than 0.05s`
  );
}
if (errors.length) {
  console.error("finalize: ffprobe verification FAILED");
  for (const error of errors) console.error(`  - ${error}`);
  process.exit(1);
}
console.log(
  JSON.stringify(
    {
      ok: true,
      file: outFile,
      size_bytes: size,
      width: Number(video.width),
      height: Number(video.height),
      video_codec: video.codec_name,
      audio_codec: audio.codec_name,
      video_duration: Number(videoDuration.toFixed(3)),
      format_duration: Number.isFinite(formatDuration) ? Number(formatDuration.toFixed(3)) : null,
      audio_meta_duration: Number(audioMetaDuration.toFixed(3)),
      duration_delta: Number((videoDuration - audioMetaDuration).toFixed(3)),
    },
    null,
    2
  )
);
NODE

echo "==> done: ${OUT_FILE}"
