#!/usr/bin/env node
/**
 * Strict post-build content validator. Exits non-zero if any required check fails.
 * Checks: template tokens, root attributes/duration, scene clip count, every caption
 * chunk verbatim inside a caption clip, and forbidden nondeterministic code.
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
export const PROJECT_ROOT = path.resolve(SCRIPT_DIR, "..");

function decodeHtml(text) {
  return String(text)
    .replace(/&#x([0-9a-f]+);/gi, (_, hex) => String.fromCodePoint(parseInt(hex, 16)))
    .replace(/&#(\d+);/g, (_, dec) => String.fromCodePoint(parseInt(dec, 10)))
    .replace(/&quot;/g, '"')
    .replace(/&#39;|&apos;/g, "'")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&amp;/g, "&");
}

function getAttr(tag, name) {
  const re = new RegExp(`\\b${name}\\s*=\\s*"([^"]*)"`, "i");
  const match = tag.match(re);
  return match ? decodeHtml(match[1]) : null;
}

function walkTextFiles(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) walkTextFiles(full, out);
    else if (/\.(html|js|css|mjs)$/i.test(entry.name)) out.push(full);
  }
  return out;
}

export function validateComposition({ slug, projectRoot = PROJECT_ROOT }) {
  const errors = [];
  const buildDir = path.join(projectRoot, "build", slug);
  const compositionDir = path.join(buildDir, "composition");
  const indexPath = path.join(compositionDir, "index.html");
  const planPath = path.join(buildDir, "plan.json");
  const metaPath = path.join(buildDir, "audio-meta.json");
  const selectionPath = path.join(buildDir, "selection.json");

  for (const [label, file] of [
    ["index.html", indexPath],
    ["plan.json", planPath],
    ["audio-meta.json", metaPath],
    ["selection.json", selectionPath],
  ]) {
    if (!fs.existsSync(file)) errors.push(`missing required file: ${label} (${file})`);
  }
  if (errors.length) return { ok: false, errors, warnings: [] };

  const html = fs.readFileSync(indexPath, "utf8");
  const plan = JSON.parse(fs.readFileSync(planPath, "utf8"));
  const audioMeta = JSON.parse(fs.readFileSync(metaPath, "utf8"));
  const selection = JSON.parse(fs.readFileSync(selectionPath, "utf8"));

  // 1. Leftover template tokens in the rendered HTML.
  if (html.includes("{{") || html.includes("}}")) {
    const samples = [];
    const re = /\{\{[^{}]{0,60}\}\}|\{\{|\}\}/g;
    let match;
    while ((match = re.exec(html)) && samples.length < 5) samples.push(match[0]);
    errors.push(`leftover "{{" or "}}" template token in index.html: ${samples.join(", ")}`);
  }

  // 2. Root element attributes and duration.
  const rootMatch = html.match(/<div\b[^>]*\bid="root"[^>]*>/i);
  if (!rootMatch) {
    errors.push('root element with id="root" not found');
  } else {
    const rootTag = rootMatch[0];
    const compositionId = getAttr(rootTag, "data-composition-id");
    if (!compositionId) errors.push("root element is missing data-composition-id");
    if (compositionId && compositionId !== "short-composition") {
      errors.push(`root data-composition-id is "${compositionId}", expected "short-composition"`);
    }
    const dataStart = getAttr(rootTag, "data-start");
    if (dataStart !== "0") errors.push(`root data-start is "${dataStart}", expected "0"`);
    const width = getAttr(rootTag, "data-width");
    const height = getAttr(rootTag, "data-height");
    if (width !== "1080") errors.push(`root data-width is "${width}", expected "1080"`);
    if (height !== "1920") errors.push(`root data-height is "${height}", expected "1920"`);
    const durationRaw = getAttr(rootTag, "data-duration");
    const duration = Number(durationRaw);
    const audioDuration = Number(audioMeta.total_duration);
    if (!Number.isFinite(duration) || duration <= 0) {
      errors.push(`root data-duration is not a positive number: "${durationRaw}"`);
    } else if (!Number.isFinite(audioDuration) || audioDuration <= 0) {
      errors.push(`audio-meta.json total_duration is invalid: "${audioMeta.total_duration}"`);
    } else if (Math.abs(duration - audioDuration) > 0.05) {
      errors.push(
        `duration drift: root data-duration=${duration.toFixed(3)}s vs audio-meta total_duration=${audioDuration.toFixed(3)}s ` +
          `(difference ${Math.abs(duration - audioDuration).toFixed(3)}s > 0.05s)`
      );
    }
  }

  // 3. Scene clip count and timing.
  const sceneTags = html.match(/<section\b[^>]*\bdata-role="scene"[^>]*>/g) || [];
  const planBeats = plan.beats || [];
  if (sceneTags.length !== planBeats.length) {
    errors.push(`scene clip count ${sceneTags.length} does not equal plan beat count ${planBeats.length}`);
  }
  if (selection.beats && selection.beats.length !== planBeats.length) {
    errors.push(`selection beat count ${selection.beats.length} does not equal plan beat count ${planBeats.length}`);
  }
  sceneTags.forEach((tag, index) => {
    if (!/\bclass="[^"]*\bclip\b[^"]*"/.test(tag)) errors.push(`scene clip ${index + 1} is missing class="clip"`);
    const start = Number(getAttr(tag, "data-start"));
    const duration = Number(getAttr(tag, "data-duration"));
    if (!Number.isFinite(start) || !Number.isFinite(duration) || duration <= 0) {
      errors.push(`scene clip ${index + 1} has invalid data-start/data-duration`);
    }
    const beatIndex = getAttr(tag, "data-beat-index");
    if (beatIndex !== String(index)) errors.push(`scene clip ${index + 1} has data-beat-index "${beatIndex}", expected "${index}"`);
  });

  // 4. Every caption chunk from plan.json must appear verbatim in a caption clip.
  const captionBlockRe = /<section\b[^>]*\bdata-role="captions"[^>]*>([\s\S]*?)<\/section>/g;
  const captionClips = [];
  let clipMatch;
  while ((clipMatch = captionBlockRe.exec(html))) {
    const openTag = clipMatch[0].slice(0, clipMatch[0].indexOf(">") + 1);
    const body = clipMatch[1];
    const chunkMatch = body.match(/<div\b[^>]*class="[^"]*\bcap-chunk\b[^"]*"[^>]*>([\s\S]*?)<\/div>/);
    const renderedText = chunkMatch ? decodeHtml(chunkMatch[1].replace(/<[^>]+>/g, "")) : "";
    const attrText = getAttr(openTag, "data-caption-text");
    captionClips.push({
      start: getAttr(openTag, "data-start"),
      duration: getAttr(openTag, "data-duration"),
      beatIndex: getAttr(openTag, "data-beat-index"),
      textAttr: attrText,
      textRendered: renderedText,
      openTag,
    });
  }

  const expectedChunks = planBeats.flatMap((beat) =>
    (beat.caption_chunks || []).map((chunk) => ({ beatIndex: String(beat.beat_index), text: chunk.text }))
  );
  if (captionClips.length !== expectedChunks.length) {
    errors.push(`caption clip count ${captionClips.length} does not equal plan caption chunk count ${expectedChunks.length}`);
  }
  let searchFrom = 0;
  for (const expected of expectedChunks) {
    let foundIndex = -1;
    for (let i = searchFrom; i < captionClips.length; i += 1) {
      if (captionClips[i].textRendered === expected.text && captionClips[i].textAttr === expected.text) {
        foundIndex = i;
        break;
      }
    }
    if (foundIndex === -1) {
      const anywhere = captionClips.some((c) => c.textRendered === expected.text || c.textAttr === expected.text);
      errors.push(
        `caption chunk missing verbatim in caption clips: beat ${expected.beatIndex} "${expected.text}"` +
          (anywhere ? " (found out of order or with mismatched rendered/attribute text)" : "")
      );
    } else {
      const clip = captionClips[foundIndex];
      if (!/\bclass="[^"]*\bclip\b[^"]*"/.test(clip.openTag)) {
        errors.push(`caption clip for "${expected.text}" is missing class="clip"`);
      }
      if (!(Number(clip.duration) > 0) || !Number.isFinite(Number(clip.start))) {
        errors.push(`caption clip for "${expected.text}" has invalid data-start/data-duration`);
      }
      searchFrom = foundIndex + 1;
    }
  }

  // 5. Forbidden nondeterministic output in HTML/CSS/JS assets.
  const sourceFiles = walkTextFiles(compositionDir);
  for (const file of sourceFiles) {
    const text = fs.readFileSync(file, "utf8");
    const rel = path.relative(compositionDir, file).split(path.sep).join("/");
    if (/@keyframes\b/i.test(text)) errors.push(`forbidden @keyframes found in ${rel}`);
    if (/\bMath\s*\.\s*random\b/.test(text)) errors.push(`forbidden Math.random found in ${rel}`);
    if (/\bsetInterval\b/.test(text)) errors.push(`forbidden setInterval found in ${rel}`);
    if (/\bsetTimeout\b/.test(text)) errors.push(`forbidden setTimeout found in ${rel}`);
    if (/\brequestAnimationFrame\b/.test(text)) errors.push(`forbidden requestAnimationFrame found in ${rel}`);
    if (/\bDate\s*\.\s*now\b/.test(text)) errors.push(`forbidden Date.now found in ${rel}`);
  }

  // 6. Timeline registration must exist in the rendered HTML.
  if (!html.includes('window.__timelines["short-composition"] = tl')) {
    errors.push('paused master timeline is not registered on window.__timelines["short-composition"]');
  }

  const warnings = [];
  if (selection.global_palette) {
    const paletteClass = `palette-${selection.global_palette}`;
    if (!html.includes(paletteClass)) warnings.push(`root palette class ${paletteClass} was not found`);
  }

  return {
    ok: errors.length === 0,
    slug,
    errors,
    warnings,
    summary: {
      beats: planBeats.length,
      sceneClips: sceneTags.length,
      captionChunks: expectedChunks.length,
      captionClips: captionClips.length,
      rootDuration: Number(getAttr(rootMatch ? rootMatch[0] : "", "data-duration")),
      audioDuration: Number(audioMeta.total_duration),
    },
  };
}

function parseArgs(argv) {
  let slug = process.env.SLUG || "";
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--slug" && argv[i + 1]) slug = argv[++i];
    else if (arg === "--help" || arg === "-h") {
      console.log("Usage: node scripts/validate-composition.mjs --slug <slug>  (or SLUG=<slug>)");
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
    const result = validateComposition({ slug });
    if (result.ok) {
      for (const warning of result.warnings) console.error(`validate-composition: WARNING: ${warning}`);
      console.log(JSON.stringify(result, null, 2));
    } else {
      console.error(`validate-composition: FAILED for ${slug}`);
      for (const error of result.errors) console.error(`  - ${error}`);
      console.error(JSON.stringify(result.summary || {}, null, 2));
      process.exit(1);
    }
  } catch (error) {
    console.error(`validate-composition: ${error.message}`);
    process.exit(1);
  }
}
