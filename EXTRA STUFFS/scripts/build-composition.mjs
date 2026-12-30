#!/usr/bin/env node
/**
 * Deterministic composition builder.
 * Merges aligned-plan.json + selection.json + audio-meta.json + templates/ into
 * build/<slug>/composition/index.html with copied CSS and JS assets.
 *
 * Gemini output is data only. It never supplies HTML, CSS, GSAP, or caption text.
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
export const PROJECT_ROOT = path.resolve(SCRIPT_DIR, "..");

export const ALLOWED_TEMPLATES = [
  "hero-dolly",
  "whip-action",
  "snap-closeup",
  "orbit-high",
  "side-track",
  "drop-reveal",
  "pattern-interrupt",
  "outro-freeze",
];
export const ALLOWED_PALETTES = [
  "pastel-day",
  "neon-lab",
  "golden-hour",
  "supermarket-pop",
  "library-warm",
  "sky-arcade",
];
export const ALLOWED_MOTIONS = [
  "dolly-in",
  "dolly-out",
  "pan-left",
  "pan-right",
  "tilt-up",
  "tilt-down",
  "zoom-punch",
  "handheld-bob",
  "freeze-tilt",
];
export const ALLOWED_LIGHTING = [
  "warm-sun",
  "cool-desat",
  "cyan-bounce",
  "golden-rim",
  "neon-glow",
  "warning-red",
  "spotlight-dark",
];
export const ALLOWED_EFFECTS = [
  "shake",
  "speedlines",
  "vignette",
  "flash",
  "particles-stars",
  "particles-bubbles",
  "particles-dust",
  "confetti",
];
export const PARTICLE_FLAGS = ["particles-stars", "particles-bubbles", "particles-dust", "confetti"];

/** Each scene keeps its named signature look even if Gemini does not request those flags. */
export const TEMPLATE_SIGNATURE_EFFECTS = {
  "hero-dolly": [],
  "whip-action": ["speedlines", "flash", "shake"],
  "snap-closeup": ["vignette"],
  "orbit-high": ["particles-stars"],
  "side-track": [],
  "drop-reveal": ["particles-dust", "shake"],
  "pattern-interrupt": ["vignette", "flash"],
  "outro-freeze": ["vignette", "shake"],
};

const TEMPLATE_DEFAULT_BADGES = {
  "hero-dolly": "★ 5.0 LIVE",
  "whip-action": "WHIP CUT",
  "snap-closeup": "CLOSE-UP",
  "orbit-high": "ORBIT 360°",
  "side-track": "TRACKING",
  "drop-reveal": "DROP!",
  "pattern-interrupt": "WAIT…",
  "outro-freeze": "FREEZE FRAME",
};

const AVATAR_VARIANTS = {
  "hero-dolly": [["pose-wave", "eyes-open"], ["pose-open", "eyes-scan"]],
  "whip-action": [["pose-point", "eyes-sharp"], ["pose-cheer", "eyes-wide"]],
  "snap-closeup": [["pose-brace", "eyes-wide"], ["pose-guard", "eyes-sharp"]],
  "orbit-high": [["pose-open", "eyes-scan"], ["pose-wave", "eyes-side"]],
  "side-track": [["pose-stride", "eyes-side"], ["pose-point", "eyes-open"]],
  "drop-reveal": [["pose-drop", "eyes-wide"], ["pose-cheer", "eyes-wide"]],
  "pattern-interrupt": [["pose-guard", "eyes-blink"], ["pose-brace", "eyes-sharp"]],
  "outro-freeze": [["pose-point", "eyes-wide"], ["pose-cheer", "eyes-sharp"]],
};

function round3(value) {
  return Math.round((Number(value) + Number.EPSILON) * 1000) / 1000;
}

function format3(value) {
  return round3(value).toFixed(3);
}

function escapeHtml(value) {
  return String(value)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

function hashString(text) {
  let h = 2166136261;
  for (let i = 0; i < text.length; i += 1) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

function mulberry32(seed) {
  let state = seed >>> 0;
  return function next() {
    state = (state + 0x6D2B79F5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function pickInt(rng, min, max) {
  return Math.floor(rng() * (max - min + 1)) + min;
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

function highlightTargetsForWords(words) {
  const targets = new Set();
  for (const word of words) {
    targets.add(word.text);
    for (const run of upperRunsIn(word.text)) targets.add(run);
  }
  return targets;
}

function renderWordInner(text, originalUpper, highlightWord) {
  if (originalUpper) return escapeHtml(text);
  // Colour uppercase runs inside mixed tokens such as "Wait—WHOSE" without changing the text.
  let result = "";
  let i = 0;
  const chars = Array.from(String(text));
  while (i < chars.length) {
    const ch = chars[i];
    const isUpper = ch.toUpperCase() === ch && ch.toLowerCase() !== ch;
    if (!isUpper) {
      result += escapeHtml(ch);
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
    if (run.length >= 2) {
      const hl = run === highlightWord ? " is-highlight-seg" : "";
      result += `<span class="stress-seg${hl}">${escapeHtml(run)}</span>`;
    } else {
      result += escapeHtml(run);
    }
    i = j;
  }
  return result;
}

function sizeClassFor(text) {
  const len = String(text).length;
  if (len <= 12) return "cap-size-xl";
  if (len <= 18) return "cap-size-lg";
  if (len <= 26) return "cap-size-md";
  if (len <= 36) return "cap-size-sm";
  return "cap-size-xs";
}

function buildSpeedlines(seedKey) {
  const rng = mulberry32(hashString(`${seedKey}|speedlines`));
  const lines = [];
  for (let i = 0; i < 10; i += 1) {
    const top = pickInt(rng, 250, 1300);
    const left = i % 2 === 0 ? pickInt(rng, 20, 420) : pickInt(rng, 420, 720);
    const width = pickInt(rng, 220, 480);
    const height = pickInt(rng, 5, 11);
    lines.push(
      `<span class="speedline${i % 2 === 0 ? "" : " sl-alt"}" style="left:${left}px;top:${top}px;width:${width}px;height:${height}px"></span>`
    );
  }
  return lines.join("");
}

function buildParticleGroups(effectFlags, seedKey, templateId) {
  const groups = [];
  for (const flag of effectFlags) {
    if (!PARTICLE_FLAGS.includes(flag)) continue;
    const kind = flag === "confetti" ? "confetti" : flag.replace("particles-", "");
    const rng = mulberry32(hashString(`${seedKey}|${flag}`));
    const parts = [];
    for (let i = 0; i < 8; i += 1) {
      let x;
      let y;
      let w;
      let h;
      if (kind === "dust" && templateId === "drop-reveal") {
        x = pickInt(rng, 290, 760);
        y = pickInt(rng, 1030, 1250);
        w = pickInt(rng, 10, 26);
        h = w;
      } else {
        x = pickInt(rng, 80, 1000);
        y = pickInt(rng, 250, 1330);
        if (kind === "bubbles") {
          w = pickInt(rng, 28, 68);
          h = w;
        } else if (kind === "stars") {
          w = pickInt(rng, 16, 34);
          h = w;
        } else if (kind === "confetti") {
          w = pickInt(rng, 16, 28);
          h = pickInt(rng, 10, 18);
        } else {
          w = pickInt(rng, 10, 24);
          h = w;
        }
      }
      parts.push(
        `<span class="particle kind-${kind}" data-particle-kind="${kind}" style="left:${x}px;top:${y}px;width:${w}px;height:${h}px"></span>`
      );
    }
    groups.push(`<div class="particle-group" data-kind="${kind}">${parts.join("")}</div>`);
  }
  return groups.join("");
}

function buildCaptionClips(alignedPlan, selection, totalR) {
  const htmlParts = [];
  const captionData = [];
  const selectionByIndex = new Map(selection.beats.map((beat) => [beat.beat_index, beat]));

  for (const beat of alignedPlan.beats) {
    const beatIndex = Number(beat.beat_index);
    const selBeat = selectionByIndex.get(beatIndex);
    const beatNumber = String(beatIndex + 1).padStart(2, "0");
    const highlightWord = selBeat.highlight_word;
    const beatStartR = round3(beat.start_sec);
    const beatEndR = round3(beat.end_sec);
    let previousEnd = beatStartR;

    for (const chunk of beat.caption_chunks) {
      const chunkIndex = Number(chunk.chunk_index ?? 0);
      let start = round3(Math.max(beatStartR, previousEnd, Number(chunk.start)));
      let end = round3(Math.max(Number(chunk.end), start + 0.033));
      if (end > beatEndR + 0.033) end = round3(Math.min(totalR, beatEndR + 0.033));
      if (end <= start) end = round3(Math.min(totalR, start + 0.033));
      if (end <= start) start = round3(Math.max(0, totalR - 0.033));
      if (end <= start) end = totalR;
      const duration = round3(end - start);
      previousEnd = end;

      const clipId = `cap-${beatNumber}-${String(chunkIndex + 1).padStart(2, "0")}`;
      const wordsHtml = chunk.words
        .map((word, wordIndex) => {
          const classes = ["cap-word"];
          if (word.original_upper) classes.push("stress");
          if (word.text === highlightWord) classes.push("is-highlight");
          return `<span class="${classes.join(" ")}" data-word-index="${wordIndex}">${renderWordInner(word.text, Boolean(word.original_upper), highlightWord)}</span>`;
        })
        .join(" ");

      htmlParts.push(
        [
          `<section id="${clipId}" class="clip caption-clip cap-beat-${beatNumber} ${sizeClassFor(chunk.text)}"`,
          `  data-role="captions" data-track-kind="captions" data-track-index="2"`,
          `  data-beat-index="${beatIndex}" data-chunk-index="${chunkIndex}"`,
          `  data-start="${format3(start)}" data-duration="${format3(duration)}"`,
          `  data-caption-text="${escapeHtml(chunk.text)}">`,
          `  <div class="cap-inner"><div class="cap-chunk">${wordsHtml}</div></div>`,
          `</section>`,
        ].join("\n")
      );

      captionData.push({
        beatId: beatNumber,
        beatIndex,
        chunkIndex,
        clipId,
        start,
        end,
        duration,
        text: chunk.text,
        words: chunk.words.map((word) => ({
          text: word.text,
          start: round3(word.start),
          end: round3(word.end),
        })),
      });
    }
  }
  return { htmlParts, captionData };
}

function replaceTokens(templateText, values, label) {
  const replaced = templateText.replace(/\{\{([A-Z0-9_]+)\}\}/g, (match, key) => {
    if (!Object.prototype.hasOwnProperty.call(values, key)) {
      throw new Error(`Unknown placeholder ${match} in ${label}`);
    }
    return String(values[key]);
  });
  if (replaced.includes("{{") || replaced.includes("}}")) {
    throw new Error(`Unreplaced or stray double braces remain in ${label}`);
  }
  return replaced;
}

function readJson(filePath, label) {
  if (!fs.existsSync(filePath)) throw new Error(`${label} not found: ${filePath}`);
  return JSON.parse(fs.readFileSync(filePath, "utf8"));
}

export function validateInputs(alignedPlan, selection, audioMeta, slug) {
  if (selection.slug !== slug) throw new Error(`selection slug "${selection.slug}" does not match "${slug}"`);
  if (!ALLOWED_PALETTES.includes(selection.global_palette)) {
    throw new Error(`invalid global_palette: ${selection.global_palette}`);
  }
  if (!Array.isArray(alignedPlan.beats) || alignedPlan.beats.length === 0) {
    throw new Error("aligned-plan has no beats");
  }
  if (!Array.isArray(selection.beats) || selection.beats.length !== alignedPlan.beats.length) {
    throw new Error(`selection has ${selection.beats?.length ?? 0} beats; aligned-plan has ${alignedPlan.beats.length}`);
  }
  if (!Array.isArray(audioMeta.beats) || audioMeta.beats.length !== alignedPlan.beats.length) {
    throw new Error(`audio-meta has ${audioMeta.beats?.length ?? 0} beats; aligned-plan has ${alignedPlan.beats.length}`);
  }
  if (!(Number(audioMeta.total_duration) > 0)) throw new Error("audio-meta.total_duration must be positive");

  const metaByIndex = new Map(audioMeta.beats.map((b) => [Number(b.beat_index), b]));
  for (let i = 0; i < alignedPlan.beats.length; i += 1) {
    const beat = alignedPlan.beats[i];
    const selBeat = selection.beats[i];
    if (Number(beat.beat_index) !== i) throw new Error(`aligned-plan beat ${i} has beat_index ${beat.beat_index}`);
    if (Number(selBeat.beat_index) !== i) throw new Error(`selection beat ${i} has beat_index ${selBeat.beat_index}`);
    if (!ALLOWED_TEMPLATES.includes(selBeat.template_id)) throw new Error(`invalid template_id: ${selBeat.template_id}`);
    if (!ALLOWED_MOTIONS.includes(selBeat.motion_preset)) throw new Error(`invalid motion_preset: ${selBeat.motion_preset}`);
    if (!ALLOWED_LIGHTING.includes(selBeat.lighting_grade)) throw new Error(`invalid lighting_grade: ${selBeat.lighting_grade}`);
    if (!Array.isArray(selBeat.effect_flags)) throw new Error("effect_flags must be an array");
    for (const flag of selBeat.effect_flags) {
      if (!ALLOWED_EFFECTS.includes(flag)) throw new Error(`invalid effect flag: ${flag}`);
    }
    const metaBeat = metaByIndex.get(i);
    if (!metaBeat) throw new Error(`audio-meta is missing beat_index ${i}`);
    if (Math.abs(Number(metaBeat.start_sec) - Number(beat.start_sec)) > 0.001 || Math.abs(Number(metaBeat.end_sec) - Number(beat.end_sec)) > 0.001) {
      throw new Error(`aligned-plan beat ${i} timings do not match audio-meta`);
    }
    const allWords = beat.caption_chunks.flatMap((chunk) => chunk.words.map((w) => ({ text: w.text })));
    const validTargets = highlightTargetsForWords(allWords);
    if (!validTargets.has(selBeat.highlight_word)) {
      throw new Error(
        `beat ${i} highlight_word "${selBeat.highlight_word}" is not an exact word or uppercase run from its caption chunks`
      );
    }
  }
}

export function buildComposition({ slug, projectRoot = PROJECT_ROOT }) {
  const buildDir = path.join(projectRoot, "build", slug);
  const alignedPlan = readJson(path.join(buildDir, "aligned-plan.json"), "aligned-plan.json");
  const selection = readJson(path.join(buildDir, "selection.json"), "selection.json");
  const audioMeta = readJson(path.join(buildDir, "audio-meta.json"), "audio-meta.json");
  validateInputs(alignedPlan, selection, audioMeta, slug);

  const templatesRoot = path.join(projectRoot, "templates");
  const baseTemplate = fs.readFileSync(path.join(templatesRoot, "base.html"), "utf8");
  const totalR = round3(audioMeta.total_duration);
  const totalStr = format3(audioMeta.total_duration);
  const beats = alignedPlan.beats;
  const selectionByIndex = new Map(selection.beats.map((beat) => [beat.beat_index, beat]));

  // Scene windows cover the whole audio timeline, including pads and gaps.
  const boundaries = [0];
  for (let i = 1; i < beats.length; i += 1) {
    const midpoint = (Number(beats[i - 1].end_sec) + Number(beats[i].start_sec)) / 2;
    const minimum = boundaries[i - 1] + 0.1;
    const value = round3(Math.min(totalR - 0.1 * (beats.length - i), Math.max(minimum, midpoint)));
    boundaries.push(value);
  }
  boundaries.push(totalR);

  const sceneHtml = [];
  const sceneData = [];
  for (let i = 0; i < beats.length; i += 1) {
    const beat = beats[i];
    const selBeat = selectionByIndex.get(beat.beat_index);
    const beatIndex = Number(beat.beat_index);
    const beatNumber = String(beatIndex + 1).padStart(2, "0");
    const beatId = `b${beatNumber}`;
    const templateId = selBeat.template_id;
    const sceneStart = boundaries[i];
    const sceneEnd = boundaries[i + 1];
    const sceneDuration = round3(sceneEnd - sceneStart);
    if (sceneDuration <= 0) throw new Error(`beat ${beatIndex} has no scene window`);

    const sceneTemplate = fs.readFileSync(path.join(templatesRoot, "scenes", `${templateId}.html`), "utf8");
    const selectedEffects = [...selBeat.effect_flags];
    const effectiveEffects = [...new Set([...selectedEffects, ...TEMPLATE_SIGNATURE_EFFECTS[templateId]])];
    const hasParticles = effectiveEffects.some((flag) => PARTICLE_FLAGS.includes(flag));
    const badgeText = String(selBeat.badge_text ?? "").trim() || TEMPLATE_DEFAULT_BADGES[templateId] || "SHORT";
    const pose = AVATAR_VARIANTS[templateId][beatIndex % AVATAR_VARIANTS[templateId].length];
    const seedKey = `${slug}|${beatIndex}|${templateId}|${selBeat.motion_preset}`;
    // Only fx-vignette belongs on the scene wrapper. Classes such as fx-flash and
    // fx-speedlines style the dedicated inner effect layers, not the whole scene.
    const sceneClasses = [`grade-${selBeat.lighting_grade}`, ...(effectiveEffects.includes("vignette") ? ["fx-vignette"] : [])].join(" ");
    const particlesHtml = hasParticles ? buildParticleGroups(effectiveEffects, seedKey, templateId) : "";
    const speedlinesHtml = effectiveEffects.includes("speedlines") ? buildSpeedlines(seedKey) : "";

    const values = {
      BEAT_ID: beatId,
      BEAT_INDEX: String(beatIndex),
      BEAT_NUMBER: beatNumber,
      SCENE_START: format3(sceneStart),
      SCENE_DURATION: format3(sceneDuration),
      TEMPLATE_ID: templateId,
      SCENE_CLASSES: sceneClasses,
      LIGHTING_GRADE: selBeat.lighting_grade,
      BADGE_TEXT: escapeHtml(badgeText),
      AVATAR_POSE: pose[0],
      AVATAR_EYES: pose[1],
      PARTICLE_GROUPS: particlesHtml,
      SPEEDLINES: speedlinesHtml,
      FX_PARTICLES_CLASS: hasParticles ? "fx-particles-on" : "",
    };
    sceneHtml.push(replaceTokens(sceneTemplate, values, `templates/scenes/${templateId}.html`).trim());

    sceneData.push({
      beatId,
      beatIndex,
      templateId,
      motionPreset: selBeat.motion_preset,
      lightingGrade: selBeat.lighting_grade,
      effectFlags: effectiveEffects,
      selectedEffectFlags: selectedEffects,
      highlightWord: selBeat.highlight_word,
      badgeText,
      speechStart: round3(beat.start_sec),
      speechEnd: round3(beat.end_sec),
      sceneStart,
      sceneEnd,
      sceneDuration,
    });
  }

  const { htmlParts: captionHtml, captionData } = buildCaptionClips(alignedPlan, selection, totalR);

  const compositionData = {
    slug,
    title: alignedPlan.title || slug,
    totalDuration: round3(audioMeta.total_duration),
    fps: 30,
    palette: selection.global_palette,
    beats: sceneData,
    captions: captionData,
  };
  const dataJson = JSON.stringify(compositionData, null, 2)
    .replace(/</g, "\\u003c")
    .replace(/\u2028/g, "\\u2028")
    .replace(/\u2029/g, "\\u2029");

  const baseValues = {
    TITLE: escapeHtml(alignedPlan.title || slug),
    SLUG: slug,
    PALETTE: selection.global_palette,
    TOTAL_DURATION: totalStr,
    SCENE_CLIPS: sceneHtml.map((block) => block.replace(/^/gm, "      ")).join("\n"),
    CAPTION_CLIPS: captionHtml.map((block) => block.replace(/^/gm, "      ")).join("\n"),
    COMPOSITION_DATA: dataJson,
  };
  const indexHtml = replaceTokens(baseTemplate, baseValues, "templates/base.html");

  const compositionDir = path.join(buildDir, "composition");
  fs.rmSync(compositionDir, { recursive: true, force: true });
  fs.mkdirSync(path.join(compositionDir, "styles"), { recursive: true });
  fs.mkdirSync(path.join(compositionDir, "js"), { recursive: true });
  fs.writeFileSync(path.join(compositionDir, "index.html"), indexHtml, "utf8");
  fs.copyFileSync(path.join(templatesRoot, "styles", "core.css"), path.join(compositionDir, "styles", "core.css"));
  fs.copyFileSync(path.join(templatesRoot, "styles", "captions.css"), path.join(compositionDir, "styles", "captions.css"));
  fs.copyFileSync(path.join(templatesRoot, "js", "timeline-runtime.js"), path.join(compositionDir, "js", "timeline-runtime.js"));

  return {
    slug,
    compositionDir,
    indexFile: path.join(compositionDir, "index.html"),
    totalDuration: round3(audioMeta.total_duration),
    sceneCount: sceneData.length,
    captionClipCount: captionData.length,
    palette: selection.global_palette,
  };
}

function parseArgs(argv) {
  let slug = process.env.SLUG || "";
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--slug" && argv[i + 1]) slug = argv[++i];
    else if (arg === "--help" || arg === "-h") {
      console.log("Usage: node scripts/build-composition.mjs --slug <slug>  (or SLUG=<slug>)");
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
  try {
    const { slug } = parseArgs(process.argv.slice(2));
    const result = buildComposition({ slug });
    console.log(JSON.stringify({ ok: true, ...result }, null, 2));
  } catch (error) {
    console.error(`build-composition: ${error.message}`);
    process.exit(1);
  }
}
