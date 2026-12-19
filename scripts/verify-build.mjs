#!/usr/bin/env node
// Verify the exact deploy artifact and the policies that make versioned WASM
// releases safe to serve. This intentionally inspects dist/, not source files.
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { extname, join, resolve } from "node:path";

const outDir = resolve(process.cwd(), process.argv[2] || "dist");
const errors = [];
const requiredFiles = [
  "_headers",
  "favicon.svg",
  "index.html",
  "pkg/app_web.js",
  "pkg/app_web_bg.wasm",
  "pkg/env.js",
  "pkg/sentry-config.js",
  "robots.txt",
  "scheduler-worker.js",
  "sentry.js",
  "sitemap.xml",
  "social-preview.png",
];
const forbiddenFiles = [
  "pkg/LICENSE",
  "pkg/README.md",
  "pkg/app_web.d.ts",
  "pkg/app_web_bg.wasm.d.ts",
  "pkg/package.json",
];
const textExtensions = new Set(["", ".css", ".html", ".js", ".json", ".svg", ".txt", ".xml"]);
// Keep the release WASM payload lean so first-load latency stays low and
// accidental dependency bloat fails the build.
const MAX_WASM_BYTES = 400 * 1024;

if (!existsSync(outDir) || !statSync(outDir).isDirectory()) {
  console.error(`verify-build: deploy root does not exist: ${outDir}`);
  process.exit(1);
}

for (const file of requiredFiles) requireArtifact(file);
for (const file of forbiddenFiles) {
  if (existsSync(join(outDir, file))) errors.push(`raw wasm-pack artifact present: ${file}`);
}

for (const file of listFiles(outDir)) {
  if (file.endsWith(".map")) errors.push(`public source map present: ${relative(file)}`);
  if (!textExtensions.has(extname(file))) continue;
  const text = readFileSync(file, "utf8");
  if (/__[A-Z][A-Z0-9_]*__/.test(text)) {
    errors.push(`unstamped placeholder in ${relative(file)}`);
  }
}

const index = readText("index.html");
const headers = readText("_headers");
const env = readText("pkg/env.js");
const sentryConfig = readText("pkg/sentry-config.js");
const worker = readText("scheduler-worker.js");
const robots = readText("robots.txt");
const sitemap = readText("sitemap.xml");

for (const token of [
  '<link rel="canonical" href="https://geno-1.tre.systems/"',
  'content="https://geno-1.tre.systems/social-preview.png"',
  '"env": "./pkg/env.js"',
  "./pkg/app_web.js?v=${v}",
  "./pkg/app_web_bg.wasm?v=${v}",
  '<script src="pkg/sentry-config.js"></script>',
  '<script src="sentry.js" defer></script>',
]) {
  if (!index.includes(token)) errors.push(`index.html missing ${token}`);
}

for (const token of [
  "Content-Security-Policy:",
  "script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'",
  "img-src 'self' data: blob: https://storage.ko-fi.com",
  "worker-src 'self'",
  "object-src 'none'",
  "base-uri 'none'",
  "frame-ancestors 'none'",
  "X-Content-Type-Options: nosniff",
  "X-Frame-Options: DENY",
  "Referrer-Policy: no-referrer",
  "Strict-Transport-Security:",
  "/scheduler-worker.js",
  "/pkg/app_web.js",
  "/pkg/app_web_bg.wasm",
  "Cache-Control: public, max-age=31536000, immutable",
  "/pkg/env.js",
  "Cache-Control: no-cache",
]) {
  if (!headers.includes(token)) errors.push(`_headers missing ${token}`);
}

if (!worker.includes("postMessage")) {
  errors.push("scheduler-worker.js does not post timer ticks");
}
if (!/export const version = "[^"]+";/.test(env)) {
  errors.push("pkg/env.js does not contain a stamped version");
}
for (const token of ['"app": "geno-1"', '"dsn":', '"environment":', '"release":']) {
  if (!sentryConfig.includes(token)) errors.push(`pkg/sentry-config.js missing ${token}`);
}
if (!robots.includes("Sitemap: https://geno-1.tre.systems/sitemap.xml")) {
  errors.push("robots.txt does not advertise the canonical sitemap");
}
if (!sitemap.includes("<loc>https://geno-1.tre.systems/</loc>")) {
  errors.push("sitemap.xml does not contain the canonical root URL");
}
verifyPng("social-preview.png", 902, 607);
const wasmBytes = verifyWasmBudget("pkg/app_web_bg.wasm", MAX_WASM_BYTES);

if (errors.length) {
  console.error("verify-build failed:");
  for (const error of errors) console.error(`- ${error}`);
  process.exit(1);
}

const wasmKiB = (wasmBytes / 1024).toFixed(1);
const budgetKiB = (MAX_WASM_BYTES / 1024).toFixed(0);
console.log(
  `verify-build: ${requiredFiles.length} production artifacts and policies verified (wasm ${wasmKiB} KiB / ${budgetKiB} KiB budget)`,
);

function requireArtifact(file) {
  const path = join(outDir, file);
  if (!existsSync(path) || !statSync(path).isFile()) {
    errors.push(`missing required artifact: ${file}`);
  }
}

function readText(file) {
  const path = join(outDir, file);
  return existsSync(path) ? readFileSync(path, "utf8") : "";
}

function verifyPng(file, width, height) {
  const path = join(outDir, file);
  if (!existsSync(path)) return;
  const bytes = readFileSync(path);
  if (bytes.subarray(0, 8).toString("hex") !== "89504e470d0a1a0a") {
    errors.push(`${file} is not a PNG`);
    return;
  }
  const actualWidth = bytes.readUInt32BE(16);
  const actualHeight = bytes.readUInt32BE(20);
  if (actualWidth !== width || actualHeight !== height) {
    errors.push(`${file} is ${actualWidth}x${actualHeight}, expected ${width}x${height}`);
  }
}

function verifyWasmBudget(file, maxBytes) {
  const path = join(outDir, file);
  if (!existsSync(path)) return 0;
  const bytes = statSync(path).size;
  if (bytes === 0) {
    errors.push(`${file} is empty`);
  } else if (bytes > maxBytes) {
    errors.push(
      `${file} is ${(bytes / 1024).toFixed(1)} KiB, exceeding the ${(maxBytes / 1024).toFixed(0)} KiB size budget`,
    );
  }
  return bytes;
}

function listFiles(dir) {
  const files = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) files.push(...listFiles(path));
    else if (entry.isFile()) files.push(path);
  }
  return files;
}

function relative(path) {
  return path.slice(outDir.length + 1);
}
