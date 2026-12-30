#!/usr/bin/env node
/**
 * One Gemini request per story. Gemini returns strict JSON art direction only.
 * Template IDs, motion presets, lighting grades, palettes and effect flags are enums.
 * The returned JSON is validated with Ajv before it is written to build/<slug>/selection.json.
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import Ajv from "ajv";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
export const PROJECT_ROOT = path.resolve(SCRIPT_DIR, "..");

export const DEFAULT_GEMINI_MODEL = "gemini-3.8-flash";
export const RETRY_DELAYS_MS = [5000, 15000, 45000, 90000];

const ALLOWED = {
  global_palettes: ["pastel-day", "neon-lab", "golden-hour", "supermarket-pop", "library-warm", "sky-arcade"],
  template_ids: [
    "hero-dolly",
    "whip-action",
    "snap-closeup",
    "orbit-high",
    "side-track",
    "drop-reveal",
    "pattern-interrupt",
    "outro-freeze",
  ],
  motion_presets: ["dolly-in", "dolly-out", "pan-left", "pan-right", "tilt-up", "tilt-down", "zoom-punch", "handheld-bob", "freeze-tilt"],
  lighting_grades: ["warm-sun", "cool-desat", "cyan-bounce", "golden-rim", "neon-glow", "warning-red", "spotlight-dark"],
  effect_flags: ["shake", "speedlines", "vignette", "flash", "particles-stars", "particles-bubbles", "particles-dust", "confetti"],
};

const TEMPLATE_GUIDE = [
  "hero-dolly: eye-level glide/dolly with a floating UI badge/counter.",
  "whip-action: fast whip-pan/impact shake with speed-lines and flash.",
  "snap-closeup: tight close-up snap-zoom with rim-light and focus ring.",
  "orbit-high: high-angle clockwise/counter-clockwise simulated parallax orbit.",
  "side-track: side-angle tracking shot with horizontal parallax layers.",
  "drop-reveal: vertical tilt/launch/drop motion with dust/burst particles.",
  "pattern-interrupt: dim vignette hold, chime/flash beat, contrast bloom.",
  "outro-freeze: freeze-frame tilt, warning vignette, zoom pulse end beat.",
];

export function buildRequestPayload(alignedPlan) {
  // Only these fields are sent to Gemini: slug, beat_index, shot_direction, interrupt, caption_chunks.
  return {
    slug: alignedPlan.slug,
    beats: alignedPlan.beats.map((beat) => ({
      beat_index: beat.beat_index,
      shot_direction: beat.shot_direction,
      interrupt: beat.interrupt,
      caption_chunks: beat.caption_chunks.map((chunk) => ({
        text: chunk.text,
        start: chunk.start,
        end: chunk.end,
        words: chunk.words.map((word) => ({
          text: word.text,
          original_upper: word.original_upper,
          start: word.start,
          end: word.end,
        })),
      })),
    })),
  };
}

export function buildPrompt(payload) {
  const allowedJson = JSON.stringify(ALLOWED, null, 2);
  return [
    "You are the art director for a 1080x1920 stylized 2D motion-graphics Short.",
    "Choose visual treatments ONLY. Return exactly one JSON object. No markdown, no code fences, no notes, no HTML, no CSS, no GSAP.",
    "",
    "HARD RULES:",
    `1. "slug" must be exactly ${JSON.stringify(payload.slug)}.`,
    `2. "beats" must contain exactly ${payload.beats.length} objects, in order, with beat_index 0 through ${payload.beats.length - 1}.`,
    "3. global_palette, template_id, motion_preset, lighting_grade and each effect flag MUST be copied from the ALLOWED VALUES below.",
    "4. effect_flags is an array of 0 to 4 unique allowed flags. Pick effects that support the shot direction and mood.",
    "5. highlight_word MUST be copied EXACTLY from that beat's caption_chunks words (same case and punctuation), preferably an uppercase stressed word. An uppercase run inside a mixed word is also valid (for example WHOSE from Wait—WHOSE). Never invent, translate, merge, or reword a caption word.",
    "6. badge_text is optional: a short UI label of at most 18 characters (for example \"3.2★\" or \"VIP\"), with no <, >, tabs or newlines. Use null when no badge is useful.",
    "7. If interrupt is \"pattern\", strongly prefer template_id \"pattern-interrupt\". If interrupt is \"outro\", strongly prefer \"outro-freeze\".",
    "8. Prefer motion_preset values that fit the chosen template and shot_direction. Vary templates across beats; avoid repeating the same template more than twice in a row.",
    "9. Never change caption wording, caption grouping, beat count, beat_index values, or shot_direction.",
    "",
    "TEMPLATE GUIDE:",
    ...TEMPLATE_GUIDE.map((line) => `- ${line}`),
    "",
    "REQUIRED JSON SHAPE:",
    "{",
    '  "slug": "story-slug",',
    '  "global_palette": "one allowed palette",',
    '  "beats": [',
    "    {",
    '      "beat_index": 0,',
    '      "template_id": "one allowed template",',
    '      "motion_preset": "one allowed motion preset",',
    '      "lighting_grade": "one allowed lighting grade",',
    '      "effect_flags": ["allowed flag"],',
    '      "highlight_word": "EXACT_WORD_FROM_CAPTION",',
    '      "badge_text": "optional short badge or null"',
    "    }",
    "  ]",
    "}",
    "",
    "ALLOWED VALUES:",
    allowedJson,
    "",
    "STORY INPUT (JSON):",
    JSON.stringify(payload, null, 2),
  ].join("\n");
}

export function extractGeminiText(responseJson) {
  const candidate = responseJson?.candidates?.[0];
  if (!candidate) {
    const block = responseJson?.promptFeedback?.blockReason;
    throw new Error(`Gemini returned no candidates${block ? ` (blockReason: ${block})` : ""}`);
  }
  const parts = candidate?.content?.parts || [];
  const text = parts
    .filter((part) => typeof part?.text === "string" && part.thought !== true)
    .map((part) => part.text)
    .join("");
  if (!text.trim()) {
    const reason = candidate?.finishReason ? ` (finishReason: ${candidate.finishReason})` : "";
    throw new Error(`Gemini returned an empty response${reason}`);
  }
  return text;
}

export function parseJsonOnly(text) {
  let cleaned = String(text).trim();
  const fence = cleaned.match(/^```(?:json)?\s*([\s\S]*?)\s*```$/i);
  if (fence) cleaned = fence[1].trim();
  try {
    return JSON.parse(cleaned);
  } catch (error) {
    throw new Error(`Gemini response was not valid JSON: ${error.message}`);
  }
}

export async function callGeminiJson({
  prompt,
  apiKey,
  model = DEFAULT_GEMINI_MODEL,
  fetchImpl = globalThis.fetch,
  sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
  retryDelaysMs = RETRY_DELAYS_MS,
  log = (message) => console.error(message),
}) {
  if (!apiKey) throw new Error("GEMINI_API_KEY is not set");
  if (typeof fetchImpl !== "function") throw new Error("fetch is not available in this Node.js runtime");
  const url = `https://generativelanguage.googleapis.com/v1beta/models/${encodeURIComponent(model)}:generateContent`;
  const body = {
    systemInstruction: {
      parts: [
        {
          text: "You are a strict JSON API. Return only one JSON object that follows the requested schema and uses only allowed enum values.",
        },
      ],
    },
    contents: [{ role: "user", parts: [{ text: prompt }] }],
    generationConfig: {
      responseMimeType: "application/json",
      temperature: 0.35,
      topP: 0.9,
      maxOutputTokens: 4096,
    },
  };
  const maxRetries = retryDelaysMs.length;
  let lastError = null;

  for (let attempt = 0; attempt <= maxRetries; attempt += 1) {
    let response;
    try {
      response = await fetchImpl(url, {
        method: "POST",
        headers: { "content-type": "application/json", "x-goog-api-key": apiKey },
        body: JSON.stringify(body),
      });
    } catch (error) {
      lastError = new Error(`Gemini request failed: ${error.message}`);
      if (attempt < maxRetries) {
        const delay = retryDelaysMs[attempt];
        log(`select-templates: network error, retry ${attempt + 1}/${maxRetries} in ${delay / 1000}s`);
        await sleep(delay);
        continue;
      }
      throw lastError;
    }

    if (response.ok) {
      let data;
      try {
        data = await response.json();
      } catch (error) {
        throw new Error(`Gemini returned an unreadable HTTP response: ${error.message}`);
      }
      return { text: extractGeminiText(data), attempts: attempt + 1 };
    }

    const errorText = await response.text().catch(() => "");
    const detail = errorText.replace(/\s+/g, " ").slice(0, 400);
    lastError = new Error(`Gemini HTTP ${response.status}${detail ? `: ${detail}` : ""}`);
    const retryable = response.status === 429 || response.status >= 500;
    if (!retryable) throw lastError;

    if (attempt < maxRetries) {
      const delay = retryDelaysMs[attempt];
      log(`select-templates: HTTP ${response.status}, retry ${attempt + 1}/${maxRetries} in ${delay / 1000}s`);
      await sleep(delay);
      continue;
    }
  }
  throw lastError || new Error("Gemini request failed");
}

function foldWord(word) {
  return String(word)
    .normalize("NFKC")
    .toLowerCase()
    .replace(/[\u2018\u2019\u02bc\u2032]/g, "'")
    .replace(/[^\p{L}\p{N}']/gu, "")
    .replace(/^'+|'+$/g, "");
}

function upperRunsIn(text) {
  const runs = [];
  const chars = Array.from(String(text));
  let i = 0;
  while (i < chars.length) {
    const ch = chars[i];
    const isUpper = ch.toUpperCase() === ch && ch.toLowerCase() !== ch;
    if (!isUpper) {
      i += 1;
      continue;
    }
    let j = i;
    while (j < chars.length) {
      const c = chars[j];
      if (!(c.toUpperCase() === c && c.toLowerCase() !== c)) break;
      j += 1;
    }
    const run = chars.slice(i, j).join("");
    if (run.length >= 2) runs.push(run);
    i = j;
  }
  return runs;
}

export function validateSelection(rawSelection, alignedPlan, schemaPath) {
  const resolvedSchemaPath = schemaPath || path.join(PROJECT_ROOT, "schemas", "gemini-selection.schema.json");
  const schema = JSON.parse(fs.readFileSync(resolvedSchemaPath, "utf8"));
  const ajv = new Ajv({ allErrors: true, strict: true });
  const validate = ajv.compile(schema);
  if (!validate(rawSelection)) {
    const details = (validate.errors || [])
      .map((err) => `${err.instancePath || "/"} ${err.message}`)
      .join("; ");
    throw new Error(`Gemini selection failed schema validation: ${details}`);
  }

  const selection = JSON.parse(JSON.stringify(rawSelection));
  if (selection.slug !== alignedPlan.slug) {
    throw new Error(`Gemini slug "${selection.slug}" does not match story slug "${alignedPlan.slug}"`);
  }
  if (selection.beats.length !== alignedPlan.beats.length) {
    throw new Error(`Gemini returned ${selection.beats.length} beats; story has ${alignedPlan.beats.length}`);
  }

  const warnings = [];
  const allowedTemplates = new Set(ALLOWED.template_ids);
  for (let i = 0; i < alignedPlan.beats.length; i += 1) {
    const planBeat = alignedPlan.beats[i];
    const beat = selection.beats[i];
    if (beat.beat_index !== i) {
      throw new Error(`Gemini beat ${i} has beat_index ${beat.beat_index}; expected ${i}`);
    }
    if (!allowedTemplates.has(beat.template_id)) {
      throw new Error(`Gemini beat ${i} has disallowed template_id "${beat.template_id}"`);
    }
    const words = planBeat.caption_chunks.flatMap((chunk) => chunk.words.map((w) => w.text));
    const targets = new Set(words);
    for (const word of words) for (const run of upperRunsIn(word)) targets.add(run);
    if (!targets.has(beat.highlight_word)) {
      // Be forgiving only for case/punctuation drift; never accept a word that is not in the caption.
      const folded = foldWord(beat.highlight_word);
      const matches = [...targets].filter((word) => foldWord(word) === folded);
      if (matches.length === 1) {
        warnings.push(`beat ${i}: highlight_word "${beat.highlight_word}" canonicalized to exact caption token "${matches[0]}"`);
        beat.highlight_word = matches[0];
      } else {
        throw new Error(
          `Gemini beat ${i} highlight_word "${beat.highlight_word}" is not an exact caption word. ` +
            `Use one of: ${[...targets].join(", ")}`
        );
      }
    }
  }
  return { selection, warnings };
}

function parseArgs(argv) {
  let slug = process.env.SLUG || "";
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--slug" && argv[i + 1]) slug = argv[++i];
    else if (arg === "--help" || arg === "-h") {
      console.log("Usage: GEMINI_API_KEY=... node scripts/select-templates.mjs --slug <slug>  (or SLUG=<slug>)");
      process.exit(0);
    } else {
      throw new Error(`unknown argument: ${arg}`);
    }
  }
  slug = slug.trim();
  if (!/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(slug)) throw new Error("pass --slug <slug> or set SLUG");
  return { slug };
}

const invokedDirectly = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (invokedDirectly) {
  (async () => {
    let slug;
    try {
      slug = parseArgs(process.argv.slice(2)).slug;
    } catch (error) {
      console.error(`select-templates: ${error.message}`);
      process.exit(1);
    }

    const apiKey = (process.env.GEMINI_API_KEY || "").trim();
    if (!apiKey) {
      console.error(
        "select-templates: GEMINI_API_KEY is missing. Add it as a GitHub Actions secret or export it locally. " +
          "Never commit keys to the repository."
      );
      process.exit(1);
    }

    const buildDir = path.join(PROJECT_ROOT, "build", slug);
    const alignedPath = path.join(buildDir, "aligned-plan.json");
    if (!fs.existsSync(alignedPath)) {
      console.error(`select-templates: ${alignedPath} not found. Run align-whisper.py first.`);
      process.exit(1);
    }
    const alignedPlan = JSON.parse(fs.readFileSync(alignedPath, "utf8"));
    const model = (process.env.GEMINI_MODEL || "").trim() || DEFAULT_GEMINI_MODEL;
    const payload = buildRequestPayload(alignedPlan);
    const prompt = buildPrompt(payload);

    try {
      console.error(`select-templates: one request for ${slug} using ${model} (${alignedPlan.beats.length} beats)`);
      const { text, attempts } = await callGeminiJson({ prompt, apiKey, model });
      const rawSelection = parseJsonOnly(text);
      const { selection, warnings } = validateSelection(rawSelection, alignedPlan);
      for (const warning of warnings) console.error(`select-templates: WARNING: ${warning}`);
      const outPath = path.join(buildDir, "selection.json");
      fs.writeFileSync(outPath, JSON.stringify(selection, null, 2) + "\n", "utf8");
      console.log(
        JSON.stringify(
          {
            ok: true,
            slug,
            model,
            attempts,
            palette: selection.global_palette,
            templates: selection.beats.map((b) => b.template_id),
            output: outPath,
          },
          null,
          2
        )
      );
    } catch (error) {
      console.error(`select-templates: ${error.message}`);
      process.exit(1);
    }
  })();
}
