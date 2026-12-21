const fs = require("node:fs");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright");

const REQUIRE_WEBGPU = process.env.REQUIRE_WEBGPU === "1";

async function gotoWithRetry(page, url, totalTimeoutMs = 15000, intervalMs = 300) {
  const start = Date.now();
  for (;;) {
    try {
      await page.goto(url, { waitUntil: "networkidle", timeout: 5000 });
      return;
    } catch (_) {
      if (Date.now() - start > totalTimeoutMs) {
        throw new Error(`Server did not become ready at ${url} within ${totalTimeoutMs}ms`);
      }
      await new Promise((r) => setTimeout(r, intervalMs));
    }
  }
}

async function waitForAppReady(page) {
  return page.evaluate(async () => {
    const started = performance.now();
    while (!window.geno?.whenReady && performance.now() - started < 10000) {
      await new Promise((r) => setTimeout(r, 50));
    }
    return window.geno?.whenReady ? window.geno.whenReady(15000) : false;
  });
}

async function waitFrames(page, count = 2) {
  await page.evaluate(
    (n) =>
      new Promise((resolve) => {
        let i = 0;
        const step = () => (++i >= n ? resolve() : requestAnimationFrame(step));
        requestAnimationFrame(step);
      }),
    count
  );
}

async function verifyHeadersPolicy() {
  const headersPath = path.join(__dirname, "dist", "_headers");
  if (!fs.existsSync(headersPath)) {
    throw new Error("dist/_headers missing");
  }
  const text = fs.readFileSync(headersPath, "utf8");
  for (const token of [
    "Content-Security-Policy:",
    "worker-src 'self'",
    "'wasm-unsafe-eval'",
    "X-Content-Type-Options: nosniff",
    "X-Frame-Options: DENY",
    "/scheduler-worker.js",
    "/pkg/app_web.js",
    "/pkg/app_web_bg.wasm",
    "Cache-Control: public, max-age=31536000, immutable",
    "Cache-Control: no-cache",
  ]) {
    if (!text.includes(token)) {
      throw new Error(`dist/_headers missing required token: ${token}`);
    }
  }

  // Exercise worker.js directly with a stub ASSETS binding to verify cache policy parity.
  const workerSource = fs.readFileSync(path.join(__dirname, "worker.js"), "utf8");
  const workerMod = await import(
    `data:text/javascript;base64,${Buffer.from(workerSource).toString("base64")}`
  );
  const stubEnv = {
    ASSETS: {
      async fetch() {
        return new Response("ok", { status: 200 });
      },
    },
  };
  const expectCache = async (route, expected) => {
    const res = await workerMod.default.fetch(
      new Request(`https://geno-1.tre.systems${route}`),
      stubEnv
    );
    const actual = res.headers.get("Cache-Control");
    if (actual !== expected) {
      throw new Error(
        `worker.js Cache-Control mismatch for ${route}: got "${actual}", expected "${expected}"`
      );
    }
  };
  await expectCache("/", "no-cache");
  await expectCache("/index.html", "no-cache");
  await expectCache("/pkg/env.js", "no-cache");
  await expectCache("/pkg/sentry-config.js", "no-cache");
  await expectCache("/scheduler-worker.js", "no-cache");
  await expectCache("/pkg/app_web.js", "public, max-age=31536000, immutable");
  await expectCache("/pkg/app_web_bg.wasm", "public, max-age=31536000, immutable");
  console.log("[headers] dist/_headers and worker.js cache policies passed");
}

(async () => {
  await verifyHeadersPolicy();

  let ownedServer = null;
  let targetUrl = process.env.TEST_URL;
  if (!targetUrl) {
    const { startStaticServer } = await import(
      pathToFileURL(path.join(__dirname, "scripts", "serve-static.mjs")).href
    );
    const started = await startStaticServer({ dir: "dist", host: "127.0.0.1", port: 0 });
    ownedServer = started.server;
    targetUrl = started.url.replace(/\/$/, "");
  }

  const browser = await chromium.launch({
    headless: true,
    args: [
      "--no-sandbox",
      "--disable-setuid-sandbox",
      "--disable-dev-shm-usage",
      "--enable-unsafe-webgpu",
      "--enable-unsafe-swiftshader",
      "--ignore-gpu-blocklist",
      "--use-gl=angle",
      "--use-angle=swiftshader",
    ],
  });

  try {
    const context = await browser.newContext({ viewport: { width: 1280, height: 720 } });
    const page = await context.newPage();
    const logs = [];
    const pageErrors = [];

    page.on("pageerror", (e) => pageErrors.push(e.message));
    page.on("console", (m) => {
      const t = m.text();
      logs.push(t);
      console.log("[console]", t);
    });

    await gotoWithRetry(page, targetUrl);

    const discovery = await page.evaluate(async () => {
      const canonical = document.querySelector('link[rel="canonical"]')?.href;
      const description = document.querySelector('meta[name="description"]')?.content;
      const image = document.querySelector('meta[property="og:image"]')?.content;
      const robots = await fetch("/robots.txt");
      const sitemap = await fetch("/sitemap.xml");
      const worker = await fetch("/scheduler-worker.js");
      const preview = await fetch(new URL(image).pathname);
      const xml = new DOMParser().parseFromString(await sitemap.text(), "application/xml");
      return {
        canonical,
        description,
        image,
        robotsOk: robots.ok && /text\/plain/.test(robots.headers.get("content-type") || ""),
        robotsText: await robots.text(),
        workerOk: worker.ok && /javascript/.test(worker.headers.get("content-type") || ""),
        sitemapOk: sitemap.ok && /xml/.test(sitemap.headers.get("content-type") || ""),
        locations: [...xml.querySelectorAll("loc")].map((node) => node.textContent),
        xmlError: !!xml.querySelector("parsererror"),
        previewOk: preview.ok && (preview.headers.get("content-type") || "").includes("image/png"),
      };
    });
    const canonical = "https://geno-1.tre.systems/";
    if (
      discovery.canonical !== canonical ||
      !discovery.description ||
      discovery.image !== `${canonical}social-preview.png` ||
      !discovery.robotsOk ||
      !discovery.robotsText.includes("Allow: /") ||
      !discovery.robotsText.includes(`Sitemap: ${canonical}sitemap.xml`) ||
      !discovery.workerOk ||
      !discovery.sitemapOk ||
      discovery.xmlError ||
      JSON.stringify(discovery.locations) !== JSON.stringify([canonical]) ||
      !discovery.previewOk
    ) {
      throw new Error(
        `Discovery metadata, worker script, or published assets failed validation: ${JSON.stringify(discovery)}`
      );
    }

    await page.waitForSelector("#app-canvas", { timeout: 10000 });
    const appReady = await waitForAppReady(page);
    await waitFrames(page, 2);

    const gpuInitialized = logs.some((l) => l.includes("WebGPU initialized successfully"));
    console.log("[gpu] SwiftShader/WebGPU GpuState initialized:", gpuInitialized, "ready:", appReady);
    if (REQUIRE_WEBGPU && !gpuInitialized) {
      throw new Error("REQUIRE_WEBGPU=1 but WebGPU GpuState did not initialize");
    }
    const autoplayWarnings = logs.filter((l) =>
      l.includes("AudioContext was not allowed to start")
    );
    if (autoplayWarnings.length > 0) {
      throw new Error(`Unexpected autoplay warnings on load (${autoplayWarnings.length})`);
    }

    const box = await page.$eval("#app-canvas", (el) => {
      const r = el.getBoundingClientRect();
      return { x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width, h: r.height };
    });

    await page.mouse.click(box.x, box.y);
    await waitFrames(page, 2);

    // Overlay should be present initially; close it, then bring it back with 'H'
    const overlayInitially = await page.$("#start-overlay");
    if (!overlayInitially) throw new Error("start overlay not found");

    await page.click("#overlay-close");
    await waitFrames(page, 2);

    const isOverlayHidden = () =>
      page.evaluate(() => {
        const el = document.getElementById("start-overlay");
        if (!el) return "missing";
        if (el instanceof HTMLDialogElement) {
          return el.open ? "visible" : "hidden";
        }
        const style = el.getAttribute("style") || "";
        return /display:\s*none/.test(style) || el.classList.contains("hidden")
          ? "hidden"
          : "visible";
      });

    if ((await isOverlayHidden()) !== "hidden") {
      throw new Error("start overlay did not hide after close");
    }

    const engineStarted = logs.some((l) => l.includes("[engine] voices="));
    if (engineStarted) {
      // Empty-space click triggers an immediate scale-quantised one-shot note.
      const noteBefore = logs.filter((l) => l.includes("[click] note voice")).length;
      await page.mouse.click(box.w * 0.25, box.h * 0.25);
      await waitFrames(page, 2);
      if (logs.filter((l) => l.includes("[click] note voice")).length <= noteBefore) {
        throw new Error("Empty-space click did not trigger scale-quantised note");
      }

      // Voice drag on Voice 0 (left) starts drag cleanly without muting.
      const vx = box.w * 0.23;
      const vy = box.h * 0.5;
      await page.mouse.move(vx, vy);
      await page.mouse.down();
      await page.mouse.move(vx + 45, vy, { steps: 4 });
      await page.mouse.up();
      await waitFrames(page, 2);
      if (!logs.some((l) => l.includes("[mouse] begin drag on voice 0"))) {
        throw new Error("Voice 0 drag did not begin");
      }
      console.log("[pointer] voice drag & quantised click-to-play passed");
    }

    // Press H to show overlay again, then H once more to close back to the canvas
    await page.keyboard.press("KeyH");
    await waitFrames(page, 2);
    if ((await isOverlayHidden()) !== "visible") {
      throw new Error("start overlay did not show after H");
    }
    await page.keyboard.press("KeyH");
    await waitFrames(page, 2);
    if ((await isOverlayHidden()) !== "hidden") {
      throw new Error("start overlay did not hide after second H");
    }

    const waitForLog = async (predicate, description, timeoutMs = 4000) => {
      const start = Date.now();
      while (Date.now() - start < timeoutMs) {
        if (logs.some(predicate)) return;
        await new Promise((r) => setTimeout(r, 40));
      }
      throw new Error(`Timed out waiting for log: ${description}`);
    };

    if (engineStarted) {
      if (!logs.some((l) => l.includes("[scheduler] worker timer active"))) {
        console.warn("[warn] worker scheduler did not log active status (fallback used?)");
      }

      await page.keyboard.press("KeyR");
      await waitForLog((l) => l.includes("[keys] reseeded all voices"), "reseed log");

      await page.keyboard.press("Space");
      await waitForLog((l) => l.includes("[keys] paused=true"), "paused=true log");
      await page.keyboard.press("Space");
      await waitForLog((l) => l.includes("[keys] paused=false"), "paused=false log");

      const bpmBeforeText = await page.$eval("#hint-overlay", (el) => el.textContent);
      const bpmBefore = Number((bpmBeforeText.match(/BPM:\s*(\d+)/) || [])[1] || 86);
      await page.keyboard.press("ArrowRight");
      await waitFrames(page, 2);
      const hintAfterTempo = await page.$eval("#hint-overlay", (el) => el.textContent);
      const bpmAfter = Number((hintAfterTempo.match(/BPM:\s*(\d+)/) || [])[1] || 0);
      if (bpmAfter !== Math.min(240, bpmBefore + 5)) {
        throw new Error(
          `ArrowRight did not raise BPM from ${bpmBefore} by 5 (hint: "${hintAfterTempo}")`
        );
      }
      await page.keyboard.press("ArrowLeft");
      await waitFrames(page, 2);

      // Synthesis depth controls + URL hash sync
      await page.keyboard.press("KeyX");
      await waitForLog((l) => l.includes("[keys] fm=Warm Bell"), "FM Warm Bell log");
      await page.keyboard.press("KeyQ");
      await waitForLog((l) => l.includes("[keys] grid=1/16"), "grid 1/16 log");
      await page.keyboard.press("KeyL");
      await waitForLog((l) => l.includes("[keys] memory=Loop"), "memory Loop log");
      await page.keyboard.press("KeyK");
      await waitForLog((l) => l.includes("[keys] drift=true"), "harmonic drift log");
      await page.keyboard.press("KeyJ");
      await waitFrames(page, 2);
      const hintAfterSynth = await page.$eval("#hint-overlay", (el) => el.textContent);
      for (const token of [
        "Grid: 1/16",
        "FM: Warm Bell",
        "Mem: Loop",
        "Drift: On",
        "Drift Just Pentatonic",
      ]) {
        if (!hintAfterSynth.includes(token)) {
          throw new Error(`hint missing "${token}" (got "${hintAfterSynth}")`);
        }
      }
      const syncedHash = await page.evaluate(() => location.hash);
      for (const token of ["scale=just", "fm=bell", "grid=16", "mem=loop", "drift=1"]) {
        if (!syncedHash.includes(token)) {
          throw new Error(`URL hash did not sync "${token}" (hash: "${syncedHash}")`);
        }
      }

      await page.keyboard.press("BracketLeft");
      await page.keyboard.press("BracketRight");
      await waitForLog((l) => l.includes("[keys] filter_brightness="), "filter brightness log");

      await page.keyboard.press("KeyM");
      await waitForLog((l) => /\[keys\] master muted=true/.test(l), "master muted=true log");
      await page.keyboard.press("KeyM");
      await waitForLog((l) => /\[keys\] master muted=false/.test(l), "master muted=false log");

      // Click center to toggle mute on voice 2, then Alt+click to solo
      await page.mouse.move(box.x, box.y);
      await page.mouse.click(box.x, box.y);
      await waitForLog((l) => /\[click\] toggle mute voice \d+/.test(l), "toggle mute click log");

      await page.keyboard.down("Alt");
      await page.mouse.click(box.x, box.y);
      await page.keyboard.up("Alt");
      await waitForLog((l) => /\[click\] solo voice \d+/.test(l), "solo click log");

      for (const key of ["KeyA", "KeyB", "KeyC", "KeyD", "KeyE", "KeyF", "KeyG"]) {
        await page.keyboard.press(key);
      }
      for (const key of ["Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7"]) {
        await page.keyboard.press(key);
      }
      await page.keyboard.press("KeyT");
      await waitFrames(page, 2);

      // Deterministic offline audio check via OfflineAudioContext + mastering
      const offline = await page.evaluate(async () => {
        const ready = await window.geno.whenReady(10000);
        if (!ready) return { ready: false };
        const r1 = await window.geno.generatePiece(1.0, 7, -16.0);
        const r2 = await window.geno.generatePiece(1.0, 7, -16.0);
        const ascii = (bytes, start, end) => String.fromCharCode(...bytes.slice(start, end));
        let nonZero = 0;
        for (let i = 44; i < Math.min(r1.wav.length, 44 + 4096); i++) {
          if (r1.wav[i] !== 0) nonZero++;
        }
        return {
          ready: true,
          riff: ascii(r1.wav, 0, 4),
          wave: ascii(r1.wav, 8, 12),
          len1: r1.wav.length,
          len2: r2.wav.length,
          lufs1: r1.lufs,
          lufs2: r2.lufs,
          peak1: r1.truePeakDb,
          sampleRate: r1.sampleRate,
          nonZero,
        };
      });
      if (
        !offline.ready ||
        offline.riff !== "RIFF" ||
        offline.wave !== "WAVE" ||
        offline.len1 !== offline.len2 ||
        offline.len1 < 100000 ||
        offline.sampleRate !== 48000 ||
        !Number.isFinite(offline.lufs1) ||
        Math.abs(offline.lufs1 - offline.lufs2) > 0.2 ||
        offline.peak1 > -0.95 ||
        offline.nonZero === 0
      ) {
        throw new Error(`Offline audio verification failed: ${JSON.stringify(offline)}`);
      }
      console.log(
        `[offline-audio] verified deterministic WAV (${offline.len1} bytes, ${offline.lufs1.toFixed(1)} LUFS, peak ${offline.peak1.toFixed(1)} dBTP)`
      );
    } else {
      console.log("[note] engine not started in CI (init incomplete); skipping engine assertions");
    }

    // Performance monitoring (only if engine started)
    if (engineStarted) {
      const perfMetrics = await page.evaluate(() => {
        return new Promise((resolve) => {
          let frameCount = 0;
          let startTime = performance.now();
          let minFrameTime = Infinity;
          let maxFrameTime = 0;
          const frameTimes = [];
          function measureFrame() {
            const currentTime = performance.now();
            const frameTime = currentTime - startTime;
            if (frameCount > 0) {
              frameTimes.push(frameTime);
              minFrameTime = Math.min(minFrameTime, frameTime);
              maxFrameTime = Math.max(maxFrameTime, frameTime);
            }
            frameCount++;
            startTime = currentTime;
            if (frameCount < 30) {
              requestAnimationFrame(measureFrame);
            } else {
              const avgFrameTime = frameTimes.reduce((a, b) => a + b, 0) / frameTimes.length;
              resolve({
                avgFPS: Math.round((1000 / avgFrameTime) * 10) / 10,
                minFPS: Math.round((1000 / maxFrameTime) * 10) / 10,
                maxFPS: Math.round((1000 / minFrameTime) * 10) / 10,
                frameCount: frameTimes.length,
              });
            }
          }
          requestAnimationFrame(measureFrame);
        });
      });
      console.log(
        `[perf] avg=${perfMetrics.avgFPS} min=${perfMetrics.minFPS} max=${perfMetrics.maxFPS} frames=${perfMetrics.frameCount}`
      );
    }

    const hasWebGPU = await page.evaluate(() => !!navigator.gpu);
    console.log("WEBGPU", hasWebGPU);
    await context.close();

    // Regression checks, each on a fresh context ------------------------------
    const fresh = async ({ contextOptions = {}, urlSuffix = "", initScript = null } = {}) => {
      const ctx = await browser.newContext(contextOptions);
      if (initScript) await ctx.addInitScript(initScript);
      const p = await ctx.newPage();
      await p.bringToFront();
      const pLogs = [];
      const pErrors = [];
      p.on("console", (m) => pLogs.push(m.text()));
      p.on("pageerror", (e) => pErrors.push(e.message));
      await gotoWithRetry(p, `${targetUrl}${urlSuffix}`);
      await p.waitForSelector("#app-canvas", { timeout: 10000 });
      await waitForAppReady(p);
      await waitFrames(p, 2);
      return { ctx, p, pLogs, pErrors };
    };

    // Shareable URL hash preset restores all parameters on startup.
    {
      const { ctx, p } = await fresh({
        urlSuffix: "/#root=A&scale=just&bpm=72&fm=glass&grid=8t&mem=evolve&drift=1",
      });
      const presetHint = await p.$eval("#hint-overlay", (el) => el.textContent);
      for (const token of [
        "BPM: 72",
        "Drift Just Pentatonic",
        "Grid: 1/8T",
        "FM: Glass",
        "Mem: Evolve",
        "Drift: On",
      ]) {
        if (!presetHint.includes(token)) {
          throw new Error(`URL preset did not restore "${token}" (hint: "${presetHint}")`);
        }
      }
      console.log("[session] URL hash preset restore verified");
      await ctx.close();
    }

    // Desktop viewports fit the full help dialog (header, body, and bottom action bar)
    // without clipping or overflow, and light-dismiss closes it cleanly.
    for (const vp of [
      { width: 1280, height: 800 },
      { width: 1280, height: 720 },
    ]) {
      const { ctx, p } = await fresh({ contextOptions: { viewport: vp } });
      const fit = await p.evaluate(() => {
        const dialog = document.getElementById("start-overlay");
        const body = dialog?.querySelector(".overlay-body");
        const rect = (sel) => {
          const el = document.querySelector(sel);
          if (!el) return null;
          const r = el.getBoundingClientRect();
          return { top: r.top, bottom: r.bottom, left: r.left, right: r.right, width: r.width, height: r.height };
        };
        return {
          vw: window.innerWidth,
          vh: window.innerHeight,
          docScrollW: document.documentElement.scrollWidth,
          open: dialog instanceof HTMLDialogElement && dialog.open,
          bodyOverflowY: body ? body.scrollHeight - body.clientHeight : 0,
          dialog: rect("#start-overlay"),
          title: rect("#start-title"),
          close: rect("#overlay-close"),
          kofi: rect(".kofi-link"),
          ok: rect("#overlay-ok"),
        };
      });
      const inView = (r) =>
        r && r.height > 0 && r.top >= 0 && r.bottom <= fit.vh && r.left >= 0 && r.right <= fit.vw;
      if (
        !fit.open ||
        fit.docScrollW > fit.vw ||
        fit.bodyOverflowY > 1 ||
        !inView(fit.dialog) ||
        !inView(fit.title) ||
        !inView(fit.close) ||
        !inView(fit.kofi) ||
        !inView(fit.ok)
      ) {
        throw new Error(
          `Desktop ${vp.width}x${vp.height} help dialog fit failed: ${JSON.stringify(fit)}`
        );
      }
      // Click backdrop outside the dialog to verify light-dismiss.
      await p.mouse.click(10, 10);
      await waitFrames(p, 2);
      const openAfterBackdrop = await p.$eval("#start-overlay", (el) => el.open);
      if (openAfterBackdrop) {
        throw new Error(`Desktop ${vp.width}x${vp.height} backdrop click did not dismiss dialog`);
      }
      await ctx.close();
    }
    console.log("[layout] desktop 1280x800 & 1280x720 help dialog fit and light-dismiss verified");

    // On a phone the help dialog fits inside the viewport with pinned header & footer,
    // comfortable touch targets, and zero horizontal overflow.
    {
      const { ctx, p } = await fresh({
        contextOptions: {
          viewport: { width: 390, height: 844 },
          isMobile: true,
          hasTouch: true,
        },
      });
      const mobile = await p.evaluate(() => {
        const dialog = document.getElementById("start-overlay");
        const rect = (sel) => {
          const el = document.querySelector(sel);
          if (!el) return null;
          const r = el.getBoundingClientRect();
          return { top: r.top, bottom: r.bottom, left: r.left, right: r.right, width: r.width, height: r.height };
        };
        return {
          vw: window.innerWidth,
          vh: window.innerHeight,
          docScrollW: document.documentElement.scrollWidth,
          dialogScrollW: dialog ? dialog.scrollWidth : 0,
          dialogClientW: dialog ? dialog.clientWidth : 0,
          dialog: rect("#start-overlay"),
          title: rect("#start-title"),
          close: rect("#overlay-close"),
          kofi: rect(".kofi-link"),
          ok: rect("#overlay-ok"),
        };
      });
      const inView = (r) =>
        r && r.height > 0 && r.top >= 0 && r.bottom <= mobile.vh && r.left >= 0 && r.right <= mobile.vw;
      if (
        mobile.docScrollW > mobile.vw ||
        mobile.dialogScrollW > mobile.dialogClientW + 1 ||
        !inView(mobile.dialog) ||
        !inView(mobile.title) ||
        !inView(mobile.close) ||
        !inView(mobile.kofi) ||
        !inView(mobile.ok) ||
        mobile.ok.height < 44 ||
        mobile.close.height < 44 ||
        mobile.kofi.height < 44
      ) {
        throw new Error(`Mobile 390x844 help dialog fit failed: ${JSON.stringify(mobile)}`);
      }
      await ctx.close();
    }
    console.log("[layout] mobile 390x844 help dialog fit and touch targets verified");

    // Without WebGPU the first screen says so and keeps header/footer unclipped;
    // dismissing reveals the stage note.
    {
      const { ctx, p } = await fresh({
        contextOptions: { viewport: { width: 1280, height: 800 } },
        initScript: () => {
          delete Navigator.prototype.gpu;
        },
      });
      const notice = await p.evaluate(() => {
        const check = (sel) => {
          const el = document.querySelector(sel);
          if (!el) return { shown: false, onScreen: false };
          const r = el.getBoundingClientRect();
          return {
            shown: getComputedStyle(el).display !== "none",
            onScreen: r.height > 0 && r.top >= 0 && r.bottom <= window.innerHeight,
          };
        };
        return {
          notice: check("#webgpu-notice"),
          ok: check("#overlay-ok"),
          kofi: check(".kofi-link"),
        };
      });
      if (!notice.notice.shown || !notice.notice.onScreen || !notice.ok.onScreen || !notice.kofi.onScreen) {
        throw new Error(`no-WebGPU notice/footer check failed: ${JSON.stringify(notice)}`);
      }
      await p.click("#overlay-ok");
      await waitFrames(p, 2);
      const noteShown = await p.$eval(
        "#webgpu-note",
        (el) => getComputedStyle(el).display !== "none"
      );
      if (!noteShown) {
        throw new Error("no-WebGPU stage note did not appear after dismissing help dialog");
      }
      await ctx.close();
    }

    // H as the first gesture starts playback; Shift+. is a fine detune step;
    // Esc outside fullscreen raises nothing.
    {
      const { ctx, p, pLogs, pErrors } = await fresh();
      if (pLogs.some((l) => l.includes("[engine] voices="))) {
        const waitPLog = async (pred, desc) => {
          const start = Date.now();
          while (Date.now() - start < 4000) {
            if (pLogs.some(pred)) return;
            await new Promise((r) => setTimeout(r, 40));
          }
          throw new Error(`Timed out waiting for log: ${desc}`);
        };
        await p.keyboard.press("KeyH");
        await waitPLog((l) => l.includes("[keys] help closed, playback started"), "H start");

        await p.keyboard.down("Shift");
        await p.keyboard.press("Period");
        await p.keyboard.up("Shift");
        await waitFrames(p, 2);
        const hint = await p.$eval("#hint-overlay", (el) => el.textContent);
        if (!hint.includes("Detune: +10¢")) {
          throw new Error(`Shift+. did not detune by 10 cents (hint: "${hint}")`);
        }

        const errorsBefore = pErrors.length;
        await p.keyboard.press("Escape");
        await waitFrames(p, 2);
        if (pErrors.length > errorsBefore) {
          throw new Error(`Esc outside fullscreen raised: ${pErrors[errorsBefore]}`);
        }
        console.log("[regression] H start, fine detune and Esc checks passed");
      } else {
        console.log("[note] engine not started; skipping key regression checks");
      }
      await ctx.close();
    }

    if (pageErrors.length > 0) {
      throw new Error(`Unexpected page errors: ${pageErrors.join("; ")}`);
    }
  } finally {
    await browser.close();
    if (ownedServer) ownedServer.close();
  }

  process.exit(0);
})().catch((err) => {
  console.error("TEST_ERROR", err);
  process.exit(1);
});
