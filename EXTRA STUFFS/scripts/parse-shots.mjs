#!/usr/bin/env node
/**
 * Deterministic parser for inputs/*.txt.
 *
 * Story grammar:
 *   "Title"
 *   [shot direction]
 *   "Narration."
 *   [Caption chunk / CAPTION CHUNK]
 *   [Next shot direction]
 *   "Next narration."
 *   ...
 *
 * A quoted line at the start of a story (or after a completed beat) is a title.
 * Beat caption words keep their exact casing and punctuation. A parallel
 * normalized_words list is stored for Whisper matching only.
 */
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
export const PROJECT_ROOT = path.resolve(SCRIPT_DIR, "..");

export class ParseError extends Error {
  constructor(message, lineNumber) {
    super(lineNumber ? `Line ${lineNumber}: ${message}` : message);
    this.name = "ParseError";
    this.lineNumber = lineNumber;
  }
}

/** Lowercase and strip smart quotes, dashes and punctuation, but keep inner apostrophes. */
export function normalizeWord(word) {
  return String(word)
    .normalize("NFKC")
    .toLowerCase()
    .replace(/[\u2018\u2019\u02BC\u2032]/g, "'")
    .replace(/[\u2010-\u2015\u2212-]/g, "")
    .replace(/[^\p{L}\p{N}']/gu, "")
    .replace(/^'+|'+$/g, "")
    .replace(/'{2,}/g, "'");
}

/** True when the word has letters and every letter is uppercase. */
export function isOriginalUpper(word) {
  const letters = String(word).match(/\p{L}/gu) || [];
  return letters.length > 0 && letters.every((ch) => ch === ch.toUpperCase() && ch !== ch.toLowerCase());
}

export function slugify(title) {
  const slug = String(title)
    .normalize("NFKD")
    .replace(/[\u0300-\u036f]/g, "")
    .toLowerCase()
    .replace(/&/g, " and ")
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .replace(/-{2,}/g, "-");
  return slug || "story";
}

function parseQuotedLine(rawLine, lineNumber) {
  const line = rawLine.trim();
  if (!line.startsWith('"') || !line.endsWith('"') || line.length < 2) {
    throw new ParseError("unmatched quote: expected a line wrapped in double quotes", lineNumber);
  }
  const inner = line.slice(1, -1);
  if (inner.includes('"')) {
    throw new ParseError("unmatched quote: a quote line must contain no inner double quotes", lineNumber);
  }
  return inner.trim();
}

function parseBracketLine(rawLine, lineNumber, label) {
  const line = rawLine.trim();
  if (!line.startsWith("[") || !line.endsWith("]") || line.length < 2) {
    throw new ParseError(`missing or unmatched ${label} brackets`, lineNumber);
  }
  const inner = line.slice(1, -1);
  if (inner.includes("[") || inner.includes("]")) {
    throw new ParseError(`unmatched brackets inside ${label}`, lineNumber);
  }
  const text = inner.trim();
  if (!text) {
    throw new ParseError(`empty ${label}`, lineNumber);
  }
  return text;
}

function assertTemplateSafe(text, lineNumber, label) {
  if (text.includes("{{") || text.includes("}}")) {
    throw new ParseError(`${label} contains reserved template braces "{{" or "}}"`, lineNumber);
  }
}

function detectInterrupt(shotDirection) {
  if (/^pattern\s+interrupt\s*:/i.test(shotDirection)) return "pattern";
  if (/^outro\s+interrupt\s*:/i.test(shotDirection)) return "outro";
  return "none";
}

function parseBeat(shot, narration, captionRaw, lines, beatIndex) {
  if (!narration.trim()) {
    throw new ParseError("empty narration", lines.narration);
  }
  const chunks = captionRaw.split("/").map((part) => part.trim().replace(/\s+/g, " "));
  if (chunks.some((chunk) => chunk.length === 0)) {
    throw new ParseError("empty caption chunk around '/' in caption brackets", lines.caption);
  }

  const caption_chunks = chunks.map((chunkText, chunkIndex) => {
    const words = chunkText.split(/\s+/).filter(Boolean).map((text, wordIndex) => ({
      word_index: wordIndex,
      text,
      original_upper: isOriginalUpper(text),
      normalized: normalizeWord(text),
    }));
    if (words.length === 0) {
      throw new ParseError("caption chunk has no words", lines.caption);
    }
    return {
      chunk_index: chunkIndex,
      text: chunkText,
      words,
      normalized_words: words.map((w) => w.normalized),
    };
  });

  const normalized_words = caption_chunks.flatMap((chunk) => chunk.normalized_words);
  if (normalized_words.some((w) => w.length === 0)) {
    throw new ParseError("a caption word normalizes to an empty string", lines.caption);
  }
  if (normalized_words.length > 80) {
    throw new ParseError("beat has more than 80 caption words", lines.caption);
  }

  return {
    beat_index: beatIndex,
    shot_direction: shot,
    narration,
    caption_raw: captionRaw,
    interrupt: detectInterrupt(shot),
    caption_chunks,
    normalized_words,
    source_lines: { shot: lines.shot, narration: lines.narration, caption: lines.caption },
  };
}

/** Parse the full text. Returns { stories }. Throws ParseError on malformed input. */
export function parseStories(text) {
  const rawLines = String(text).replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n").split("\n");
  const lines = [];
  rawLines.forEach((raw, idx) => {
    const trimmed = raw.trim();
    if (trimmed && !trimmed.startsWith("#")) lines.push({ number: idx + 1, text: trimmed });
  });
  if (lines.length === 0) throw new ParseError("input is empty", 1);

  const stories = [];
  const usedSlugs = new Map();
  let i = 0;

  const next = () => (i < lines.length ? lines[i++] : null);
  const peek = () => (i < lines.length ? lines[i] : null);
  const requireLine = (message) => {
    const line = next();
    if (!line) throw new ParseError(message, rawLines.length);
    return line;
  };

  while (i < lines.length) {
    // A story always starts with a standalone quoted title.
    const titleLine = requireLine("expected a quoted story title");
    if (!titleLine.text.startsWith('"')) {
      throw new ParseError(`expected a quoted story title, found: ${titleLine.text.slice(0, 60)}`, titleLine.number);
    }
    const title = parseQuotedLine(titleLine.text, titleLine.number);
    if (!title) throw new ParseError("empty story title", titleLine.number);
    assertTemplateSafe(title, titleLine.number, "title");

    const firstShot = requireLine("story title must be followed by a [shot direction] line");
    if (!firstShot.text.startsWith("[")) {
      throw new ParseError("story title must be immediately followed by a [shot direction] line", firstShot.number);
    }

    const beats = [];
    let pendingShot = firstShot;

    // Read beats until the next quoted line starts a new story or input ends.
    for (;;) {
      const shot = parseBracketLine(pendingShot.text, pendingShot.number, "shot direction");
      assertTemplateSafe(shot, pendingShot.number, "shot direction");

      const narrationLine = requireLine("missing narration line after shot direction");
      if (narrationLine.text.startsWith("[")) {
        throw new ParseError("mismatched beat: shot direction is not followed by quoted narration", narrationLine.number);
      }
      if (!narrationLine.text.startsWith('"')) {
        throw new ParseError("mismatched beat: expected quoted narration", narrationLine.number);
      }
      const narration = parseQuotedLine(narrationLine.text, narrationLine.number);
      assertTemplateSafe(narration, narrationLine.number, "narration");

      const captionLine = requireLine("missing [caption] line after narration");
      if (!captionLine.text.startsWith("[")) {
        throw new ParseError("missing caption brackets: narration must be followed by a [caption] line", captionLine.number);
      }
      const captionRaw = parseBracketLine(captionLine.text, captionLine.number, "caption");
      assertTemplateSafe(captionRaw, captionLine.number, "caption");

      const beatLines = {
        shot: pendingShot.number,
        narration: narrationLine.number,
        caption: captionLine.number,
      };
      // Fail here, not later, if a narration is empty or a caption is malformed.
      if (!narration) throw new ParseError("empty narration", narrationLine.number);
      beats.push(parseBeat(shot, narration, captionRaw, beatLines, beats.length));

      const look = peek();
      if (!look) break;
      if (look.text.startsWith('"')) {
        // A new story title. It must be followed by a shot bracket.
        const after = lines[i + 1];
        if (!after || !after.text.startsWith("[")) {
          throw new ParseError("quoted story title must be immediately followed by a [shot direction] line", look.number);
        }
        break;
      }
      if (look.text.startsWith("[")) {
        pendingShot = next();
        continue;
      }
      throw new ParseError(`unexpected line outside a beat: ${look.text.slice(0, 60)}`, look.number);
    }

    if (beats.length === 0) {
      throw new ParseError(`story "${title}" has no beats`, titleLine.number);
    }

    const baseSlug = slugify(title);
    const seen = usedSlugs.get(baseSlug) || 0;
    usedSlugs.set(baseSlug, seen + 1);
    const slug = seen === 0 ? baseSlug : `${baseSlug}-${seen + 1}`;

    stories.push({
      title,
      slug,
      beat_count: beats.length,
      beats,
    });
  }

  return { stories };
}

export function parseFile(inputPath) {
  const absolute = path.resolve(inputPath);
  if (!fs.existsSync(absolute)) throw new ParseError(`input file not found: ${inputPath}`);
  return parseStories(fs.readFileSync(absolute, "utf8"));
}

export function writeBuildOutputs(parsed, inputFile, projectRoot = PROJECT_ROOT) {
  const buildRoot = path.join(projectRoot, "build");
  fs.mkdirSync(buildRoot, { recursive: true });
  const index = {
    source_file: path.relative(projectRoot, path.resolve(inputFile)).split(path.sep).join("/"),
    generated_from: "scripts/parse-shots.mjs",
    story_count: parsed.stories.length,
    slugs: parsed.stories.map((s) => s.slug),
    stories: parsed.stories.map((s) => ({ title: s.title, slug: s.slug, beat_count: s.beat_count })),
  };
  for (const story of parsed.stories) {
    const dir = path.join(buildRoot, story.slug);
    fs.mkdirSync(dir, { recursive: true });
    const plan = {
      title: story.title,
      slug: story.slug,
      source_file: index.source_file,
      beat_count: story.beat_count,
      beats: story.beats,
    };
    fs.writeFileSync(path.join(dir, "plan.json"), JSON.stringify(plan, null, 2) + "\n");
  }
  fs.writeFileSync(path.join(buildRoot, "stories-index.json"), JSON.stringify(index, null, 2) + "\n");
  return index;
}

function parseArgs(argv) {
  const args = { input: null };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--help" || arg === "-h") {
      console.log("Usage: node scripts/parse-shots.mjs <input-file> [--output-dir <dir>]");
      process.exit(0);
    }
    if (arg === "--input" && argv[i + 1]) {
      args.input = argv[++i];
    } else if (!arg.startsWith("-") && !args.input) {
      args.input = arg;
    } else {
      throw new ParseError(`unknown argument: ${arg}`);
    }
  }
  if (!args.input) throw new ParseError("usage: node scripts/parse-shots.mjs <input-file>");
  return args;
}

const invokedDirectly = process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (invokedDirectly) {
  try {
    const args = parseArgs(process.argv.slice(2));
    const parsed = parseFile(args.input);
    const index = writeBuildOutputs(parsed, args.input);
    console.log(JSON.stringify({ ok: true, ...index }, null, 2));
  } catch (error) {
    console.error(`parse-shots: ${error.message}`);
    process.exit(1);
  }
}
