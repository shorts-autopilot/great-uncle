# Vertical Shorts Pipeline

Turn plain-text story scripts into rendered **1080×1920 MP4 Shorts** on GitHub Actions. The pipeline uses **Kokoro-82M** for CPU text-to-speech, **faster-whisper** for word timing, the **free Gemini API** for JSON-only template selection, **HyperFrames (HTML + GSAP)** for deterministic motion graphics, and **FFmpeg** for one final audio mux.

No local PC, GPU, 3D renderer, or video-diffusion model is required.

> **Repository location:** This folder (`EXTRA STUFFS/`) is a self-contained repository. Copy or push its contents as the root of a new public GitHub repository. GitHub Actions reads `.github/workflows/` only from the repository root, not from a nested folder.

## What it makes

Stylized 2D motion-graphics Shorts: blocky animated avatar rigs, dynamic camera pans/zooms/shakes, lighting grades, vignettes, deterministic particles, UI badges, and bold kinetic captions. It does not produce 3D renders or live gameplay footage.

Target pacing is naturally about 27–38 seconds, not an exact 30.000-second lock. Spoken words are never trimmed.

## Pipeline

1. **`scripts/parse-shots.mjs`** reads `inputs/<file>.txt` and writes `build/<slug>/plan.json` and `build/stories-index.json`. It preserves exact caption casing and punctuation and creates normalized words only for Whisper matching.
2. **`scripts/generate-tts.py`** synthesizes each beat with Kokoro-82M at 24 kHz mono, inserts deliberate gaps (0.22s normal, 0.45s before a pattern interrupt, 0.35s before an outro interrupt, 0.15s intro pad, 0.50s outro hold), and conforms the track to 48 kHz stereo WAV with optional gentle `atempo` inside ±8%. No words are cut. `audio-meta.json` records beat windows.
3. **`scripts/align-whisper.py`** transcribes the conformed narration with faster-whisper (`base`, CPU, `int8`, word timestamps), aligns normalized words inside each beat window, maps times back to the original caption words, and interpolates any missed word. Output: `aligned-plan.json`.
4. **`scripts/select-templates.mjs`** sends **one request per story** to Gemini with only the slug, beat index, shot direction, interrupt type, and caption chunks. Gemini returns strict JSON selecting fixed enum values. Ajv validates the result against `schemas/gemini-selection.schema.json`. Retries: HTTP 429/5xx up to 4 times with 5s, 15s, 45s, and 90s backoff. Output: `selection.json`.
5. **`scripts/build-composition.mjs`** deterministically merges the plan, timings, selection, and pre-built templates into `build/<slug>/composition/index.html` plus copied CSS/JS assets. Gemini never writes HTML, CSS, GSAP, captions, or beat counts.
6. **`scripts/validate-composition.mjs`** fails on leftover `{{`/`}}` tokens, root duration drift over 0.05s, wrong scene clip count, missing or altered caption chunks, missing timeline registration, or forbidden `@keyframes`, `Math.random`, `setInterval`, `setTimeout`, `requestAnimationFrame`, or `Date.now` in the output composition.
7. **`scripts/finalize.sh`** runs `npx hyperframes lint`, `npx hyperframes check --json`, renders a **silent** video, muxes narration once with FFmpeg (`-c:v copy -c:a aac -b:a 192k -shortest -movflags +faststart`), and verifies size (>100 KB), 1080×1920, video and audio streams, and duration within ±0.05s.

Audio is never placed inside HyperFrames and FFmpeg at the same time. HyperFrames renders picture only; FFmpeg adds the single narration track.

## Repository layout

```
.
├── .github/workflows/render-shorts.yml
├── inputs/                        # add your .txt story files here
├── templates/
│   ├── base.html
│   ├── styles/core.css
│   ├── styles/captions.css
│   ├── js/timeline-runtime.js
│   └── scenes/
│       ├── hero-dolly.html
│       ├── whip-action.html
│       ├── snap-closeup.html
│       ├── orbit-high.html
│       ├── side-track.html
│       ├── drop-reveal.html
│       ├── pattern-interrupt.html
│       └── outro-freeze.html
├── scripts/
│   ├── parse-shots.mjs
│   ├── generate-tts.py
│   ├── align-whisper.py
│   ├── select-templates.mjs
│   ├── build-composition.mjs
│   ├── validate-composition.mjs
│   └── finalize.sh
├── schemas/gemini-selection.schema.json
├── package.json
├── requirements.txt
└── README.md
```

## Input format

Each story starts with a standalone quoted title, immediately followed by a `[shot direction]` line. Every beat is a shot direction, a quoted narration line, and a `[caption / chunks / with slashes]` line:

```text
"Your Story Title"
[Vertical 9:16 medium close-up at eye level; camera pushes in slowly.]
"Your first narration line goes here."
[Your FIRST / narration LINE / goes HERE]
[Whip-cut on the stressed word into a wide side-angle tracking shot.]
"Your second narration line goes here."
[Your SECOND / narration LINE / goes HERE]
[Pattern interrupt: 0.5-second dim vignette hold before the next line.]
"Your third narration line goes here."
[Your THIRD / narration LINE / goes HERE]
[Outro interrupt: fast whip-pan straight down into a freeze-frame zoom pulse.]
"Wait—why is this happening?"
[Wait—WHY / is THIS / happening?]
```

- Slash chunks become separate kinetic caption clips.
- Words in `caption_raw` keep exact casing and punctuation. Fully uppercase words and mixed uppercase runs (for example `WHY` in `Wait—WHY`) get the palette accent color.
- A shot direction starting with `Pattern interrupt:` sets `interrupt = "pattern"`; `Outro interrupt:` sets `interrupt = "outro"`. Any other value is `"none"`.
- No sample stories are included. Add your own `.txt` files under `inputs/`.
- The parser fails fast on unmatched quotes/brackets, missing captions, empty narration, empty caption chunks, or incomplete beat triplets. Double curly braces `{{` / `}}` are reserved for template tokens and are rejected in story text.

## Setup (new public repository)

1. Create a new **public** GitHub repository and copy the contents of this folder to its root. Commit and push.
2. Create a Gemini API key in [Google AI Studio](https://aistudio.google.com/apikey).
3. Add the key as a GitHub Actions secret:
   - Repository → **Settings → Secrets and variables → Actions → New repository secret**
   - Name: `GEMINI_API_KEY`
   - Value: your API key.
   Never commit the key. The workflow reads it only through `${{ secrets.GEMINI_API_KEY }}`.
4. (Optional) Add repository **variables** under the same settings page:
   - `GEMINI_MODEL` — default `gemini-3.8-flash` (a current Flash model as of December 2026). Override this if Google changes free-tier model access. Older `gemini-2.5-flash` is deprecated.
   - `WHISPER_MODEL` — default `base` (also used in the cache key). `KOKORO_VOICE` defaults to `af_heart`; `TARGET_DURATION` is optional.
5. Run the workflow:
   - **Actions → Render Shorts → Run workflow**
   - `input_file`: required path to your story file, for example `inputs/your-stories.txt`
   - `story_index`: optional 0-based index; blank renders every story in the file
   - `render_quality`: `draft` (default, faster testing) or `high`
   - Or push `.txt` file(s) under `inputs/**`. On a push, the workflow renders all stories in the single `.txt` file under `inputs/`. If `inputs/` holds more than one `.txt` file, start the workflow manually and set `input_file`.
6. Download artifacts from the workflow run: `short-<slug>` contains `out/<slug>.mp4`, `aligned-plan.json`, and `selection.json`.

The render jobs use `max-parallel: 1` to respect Gemini free-tier rate limits and avoid overlapping API spikes.

### Caches and CPU-only install

The workflow runs on `ubuntu-latest` (standard Linux CPU runner, about 16 GB RAM and 14 GB disk). It caches `node_modules`, pip packages, Kokoro weights, and faster-whisper weights. It installs `ffmpeg` and `espeak-ng`, installs CPU-only PyTorch from `https://download.pytorch.org/whl/cpu`, then installs `requirements.txt`. No CUDA packages are requested.

Gemini model weights are not used locally. Kokoro and Whisper model weights are cached under `.cache/` in the workspace. Temporary WAV, composition, silent video, and frame files are removed at the end of each render job after artifacts are uploaded.

## Local run (optional)

A local run is optional; GitHub Actions is the supported path. You need Node.js 22.19+ (24 recommended), Python 3.11+, and `ffmpeg`/`ffprobe` with `espeak-ng`.

```bash
npm install
python -m pip install --index-url https://download.pytorch.org/whl/cpu torch
python -m pip install -r requirements.txt

node scripts/parse-shots.mjs inputs/your-stories.txt
export SLUG="your-story-slug"   # slug printed by parse-shots.mjs
python scripts/generate-tts.py --slug "$SLUG"
python scripts/align-whisper.py --slug "$SLUG"
GEMINI_API_KEY="your-key" GEMINI_MODEL=gemini-3.8-flash node scripts/select-templates.mjs --slug "$SLUG"
node scripts/build-composition.mjs --slug "$SLUG"
node scripts/validate-composition.mjs --slug "$SLUG"
RENDER_QUALITY=draft bash scripts/finalize.sh "$SLUG"
```

Output: `out/<slug>.mp4`. HyperFrames downloads or locates a headless browser for `check` and `render`; in GitHub Actions it uses the runner's Chrome or its managed browser. If a local machine has no browser, run `npx hyperframes doctor` for its report.

## Secrets, privacy, and quotas

- **Public repositories expose everything committed under `inputs/`**, including story titles, narration, captions, and shot directions. Commit only content you are happy to publish. Generated artifacts uploaded from a public repository are also visible to anyone who can download workflow artifacts.
- **The Gemini API free tier is not private.** Under Google's Gemini API Additional Terms, unpaid/free-tier prompts and responses may be used to improve Google products and machine-learning technologies, and human reviewers may read, annotate, or process them. **Do not submit sensitive, confidential, or personal information.** Use a paid tier if your data terms require it.
- The prompt sent to Gemini contains only the story slug, beat index, shot direction, interrupt type, and caption chunks. Narration is not sent, but caption chunks still contain the on-screen words, which usually reflect the narration.
- **Free quotas, rate limits, and model availability change over time.** The default model is `gemini-3.8-flash` as of December 2026; Google can change free-tier access or limits at any time. Override `GEMINI_MODEL` with a currently available Flash model in AI Studio if needed. Retry/backoff handles temporary 429/5xx responses, but exhausted quotas fail the job.
- Never commit API keys, `.env` files, generated WAVs, or build output.

## Template-first design

`schemas/gemini-selection.schema.json` enforces these fixed choices:

- **Palettes:** `pastel-day`, `neon-lab`, `golden-hour`, `supermarket-pop`, `library-warm`, `sky-arcade`
- **Templates:** `hero-dolly`, `whip-action`, `snap-closeup`, `orbit-high`, `side-track`, `drop-reveal`, `pattern-interrupt`, `outro-freeze`
- **Motion presets:** `dolly-in`, `dolly-out`, `pan-left`, `pan-right`, `tilt-up`, `tilt-down`, `zoom-punch`, `handheld-bob`, `freeze-tilt`
- **Lighting grades:** `warm-sun`, `cool-desat`, `cyan-bounce`, `golden-rim`, `neon-glow`, `warning-red`, `spotlight-dark`
- **Effect flags:** `shake`, `speedlines`, `vignette`, `flash`, `particles-stars`, `particles-bubbles`, `particles-dust`, `confetti`

`build-composition.mjs` validates every selected value again and checks that `highlight_word` is an exact word from that beat's caption. Each scene template adds its own signature look (for example, `whip-action` always has speed-lines, flash, and shake; `drop-reveal` always has dust and landing shake; `pattern-interrupt` always has vignette and flash). Gemini effect flags add to those signatures.

### HyperFrames and GSAP contract

- Root: `id="root"`, `data-composition-id="short-composition"`, `data-start="0"`, `data-width="1080"`, `data-height="1920"`, and `data-duration` locked to the measured final audio duration from `audio-meta.json` (3 decimals, far inside one frame at 30 fps).
- Every scene wrapper and caption clip has `class="clip"`, `data-start`, and `data-duration`; scenes also have `data-role="scene"` and captions `data-role="captions"` with `data-track-kind="captions"`.
- One paused GSAP master timeline is created in `index.html` and registered as `window.__timelines["short-composition"] = tl`.
- GSAP loads from a pinned CDN build (`gsap@3.14.2`). All motion uses explicit absolute values. There are no CSS `@keyframes`, wall-clock timers, DOM measurements in callbacks, or unseeded random calls. Particle and speed-line positions are generated at build time with a seeded PRNG; trajectories use a seeded PRNG in `timeline-runtime.js`.
- Captions are centered at `bottom: 380px` inside side margins of 72px. Scene content and badges stay within the top 180px / bottom 340px / side 72px safe area. Background layers fill the frame edge to edge.

## Timing details

- Kokoro gaps: 0.15s intro pad, 0.22s between normal beats, 0.45s before a `pattern` beat, 0.35s before an `outro` beat, 0.50s trailing hold.
- Outside 20–45s raw narration, the script logs a warning but never trims words.
- If `TARGET_DURATION` is set, the script applies the needed `atempo` only inside `[0.92, 1.08]`. If the target cannot be reached in that range, it clamps, logs a warning, keeps all words, and continues; it never speeds up audio abruptly or inserts long dead silences. Changes below 1.5% are skipped.
- The final `narration.wav` is measured with `ffprobe`; that exact `T` is written to `audio-meta.json` and becomes the root `data-duration`.
- Whisper word matching lowercases and strips punctuation/dashes before comparing, so casing and punctuation changes do not break alignment. Dash-joined caption tokens such as `Wait—WHOSE` can match one Whisper token or a joined pair. Missing words are interpolated inside the beat window.

## Acceptance checks

The pipeline was checked with synthetic timing and selection fixtures (no model downloads and no Gemini call):

- The parser was tested on multi-beat story input (4 beats per story) and preserves stressed uppercase words and mixed uppercase runs such as `WHY` in `Wait—WHY`. Malformed inputs fail with a non-zero exit.
- Template scan confirms all 8 scene partials exist and contain no `@keyframes`, `Math.random`, or timer calls.
- Ajv schema validation accepts a valid selection and rejects invalid template IDs, motion presets, lighting grades, effect flags, missing beats, and extra properties.
- `validate-composition.mjs` passes the valid build and exits non-zero for a removed caption clip, a leftover `{{TOKEN}}`, duration drift over 0.05s, and each forbidden API.
- A synthetic 8-beat fixture using all 8 templates passes `npx hyperframes lint` and `npx hyperframes check --json` with 0 errors (`ok: true`, browser checks enabled).
- `RENDER_QUALITY=draft bash scripts/finalize.sh <slug>` passes on a synthetic 15.7s fixture: 471 frames rendered silent, one FFmpeg mux, ffprobe confirms 1080×1920, H.264 video + AAC audio, 1.33 MB, duration 15.700s (delta 0.000s).
- `select-templates.mjs` retry logic was tested with a mocked `fetch`: four retries at 5000/15000/45000/90000 ms for HTTP 429/5xx, no retry for HTTP 400, and a clear error when `GEMINI_API_KEY` is missing.

**Not run in the development sandbox:** real Kokoro TTS, real faster-whisper transcription, a real Gemini API call, and the GitHub Actions workflow itself. The first Actions run is the first true end-to-end test with model weights, network Gemini access, and a real runner browser. `npx hyperframes doctor` is the quickest CI diagnostic if the runner browser or Chrome libraries are missing.

## Limitations

- This is a template system, not a generative video model. Gemini chooses looks only; it cannot invent new scenes or rewrite text.
- Free-tier Gemini quotas and model IDs can change. Update `GEMINI_MODEL` or the enum lists in the schema, scripts, and templates together if you add new options.
- HyperFrames loads GSAP from jsDelivr at check/render time, so the runner needs network access to that CDN.
- `mode`/permissions: the workflow only needs `contents: read`. It uploads artifacts and does not publish videos automatically.
