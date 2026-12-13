// FLOW_SCENARIO=studio-canvas npm run test:flows. Use the real development
// fixture, Svelte actions, CSS and Canvas 2D contexts in the harness's isolated
// Edge tab. All instrumentation lives in this tab and leaves native code alone.
import { mkdirSync, writeFileSync } from "node:fs";

export async function checkStudioCanvas(cdp, url) {
  const scale = (deviceScaleFactor, width = 900, height = 640) => cdp.send("Emulation.setDeviceMetricsOverride",
    { width, height, deviceScaleFactor, mobile: false });
  await scale(1);
  await cdp.navigate(url);
  await cdp.waitReady();
  await cdp.eval(`(${checkFrames})()`);
  const output = new URL("../../../target/", import.meta.url);
  mkdirSync(output, { recursive: true });
  // Check the minimum window and larger drawing areas. Leave the sizing of
  // the canvas to Studio, including room for the toolbar and inspector.
  for (const [w, h] of [[720, 560], [900, 640], [1280, 560], [1280, 900]]) for (const dpr of [1.25, 1.5]) {
    await scale(dpr, w, h);
    const width = await cdp.eval(`(${checkFit})(${dpr})`);
    // Canvas readback cannot show how Edge sampled the different backing
    // resolutions together. Keep the actual composited viewport for review.
    const screenshot = await cdp.send("Page.captureScreenshot", { format: "png", fromSurface: true });
    if (!screenshot.result?.data) throw Error("No Fit screenshot at " + dpr);
    const file = new URL(`studio-canvas-fit-${w}x${h}-${dpr * 100}.png`, output);
    writeFileSync(file, Buffer.from(screenshot.result.data, "base64"));
    console.log("Studio Fit alignment", { dpr, width, screenshot: file.href });
  }
  await scale(1);
  const profile = await cdp.eval(`(${withPendingPublication})(${checkStroke})`);
  console.log("STUDIO_CANVAS_PROFILE", JSON.stringify(profile));
}

// These functions run in the page via CDP. Compare the entire frame to the
// fixture's decoded indexes, independently of Studio's flattening and RGBA path.
async function checkFrames() {
  const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
  const settle = async () => { await frame(); await frame(); };
  async function wait(get, label) {
    const until = performance.now() + 15000;
    while (performance.now() < until) {
      const value = get();
      if (value) return value;
      await frame();
    }
    throw Error("Timed out waiting for " + label);
  }
  const { decodePix } = await import(location.origin + "/src/pix.ts");
  const ipc = window.__TAURI_INTERNALS__, invoke = ipc.invoke;
  const images = new Map();
  ipc.invoke = async function (command, args, ...rest) {
    const result = await invoke.call(this, command, args, ...rest);
    if (command === "request_blob_bounded" && result?.bytes_b64) {
      images.set(args.cid, decodePix(Uint8Array.from(atob(result.bytes_b64), c => c.charCodeAt(0))));
    }
    return result;
  };
  try {
    const button = (selector, text) => [...document.querySelectorAll(selector)]
      .find(el => el.textContent.toLowerCase().includes(text));
    (await wait(() => button(".surface-bar button", "studio"), "Studio tab")).click();
    (await wait(() => button(".studio-obj", "moon cat"), "Moon cat")).click();
    await wait(() => document.querySelector(".st-canvas-wrap:not(.locked)") &&
      document.querySelectorAll(".st-thumb .fr:not(.fetching) canvas").length === 3, "three loaded frames");
  } finally { ipc.invoke = invoke; }

  const thumbs = [...document.querySelectorAll(".st-thumb")];
  // Settle the palette first so a later theme paint cannot conceal stale art.
  const adapt = document.querySelector(".st-theme-colors input");
  const originalAdapt = adapt.checked;
  if (adapt.checked) adapt.click();
  await settle();
  // Force several selections before a paint. Only the last should appear.
  for (const i of [1, 0, 2]) { thumbs[i].click(); await Promise.resolve(); }
  await settle();
  const art = document.querySelector(".st-canvas"), onion = document.querySelector(".st-onion");
  if (!onion || getComputedStyle(onion).opacity !== "0.3") throw Error("Missing previous-frame ghost or wrong opacity");
  function compare(canvas, index, ghost) {
    // visual-studio-fixture.ts assigns Moon cat consecutive CIDs starting at 100.
    const image = images.get((100 + index).toString(16).padStart(64, "0"));
    if (!image || canvas.width !== image.w || canvas.height !== image.h) throw Error("Wrong frame size or reference");
    const data = canvas.getContext("2d").getImageData(0, 0, image.w, image.h).data;
    for (const [i, pixel] of image.pixels.entries()) {
      const { r, g, b } = image.palette[pixel], at = 4 * i;
      // Transparent canvas readback has zeroed RGB regardless of the paper colour.
      const paper = ghost && pixel === 0;
      if (data[at + 3] !== (paper ? 0 : 255) ||
          (!paper && (data[at] !== r || data[at + 1] !== g || data[at + 2] !== b))) {
        throw Error("Wrong RGBA in frame " + index + " at pixel " + i);
      }
    }
  }
  compare(art, 2, false);
  compare(onion, 1, true);

  const proto = CanvasRenderingContext2D.prototype;
  const put = proto.putImageData, draw = proto.drawImage;
  const paints = { art: 0, onion: 0, thumbs: 0 };
  proto.putImageData = function (...args) {
    if (this.canvas === art) paints.art++;
    if (this.canvas === onion) paints.onion++;
    return put.apply(this, args);
  };
  proto.drawImage = function (...args) {
    if (this.canvas.closest(".st-thumb")) paints.thumbs++;
    return draw.apply(this, args);
  };
  const root = document.documentElement.style;
  const original = ["--bg-0", "--studio-unrelated"].map(key =>
    [key, root.getPropertyValue(key), root.getPropertyPriority(key)]);
  const change = async (key, value, expectPaint) => {
    const before = { ...paints };
    root.setProperty(key, value);
    await settle();
    for (const name of Object.keys(paints)) {
      if ((paints[name] > before[name]) !== expectPaint) throw Error("Unexpected " + name + " invalidation on " + key);
    }
  };
  try {
    await change("--bg-0", "#123456", false);
    adapt.click();
    await settle();
    await change("--studio-unrelated", "1px", false);
    await change("--bg-0", "#ab12ef", true);
    for (const canvas of [art, onion, thumbs[2].querySelector("canvas")]) {
      const rgba = canvas.getContext("2d").getImageData(0, 0, 1, 1).data;
      if (rgba.join() !== "171,18,239,255") throw Error("Adaptive background did not reach " + canvas.className);
    }
  } finally {
    proto.putImageData = put;
    proto.drawImage = draw;
    // Do not carry the diagnostic colours into the Fit screenshots or stroke.
    for (const [key, value, priority] of original) root.setProperty(key, value, priority);
    if (adapt.checked !== originalAdapt) adapt.click();
  }
  document.querySelector('[aria-label="brush 1"]').click();
  await settle();
}

async function checkFit(dpr) {
  const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
  await frame();
  if (devicePixelRatio !== dpr) throw Error("Display scale was not applied");
  const art = document.querySelector(".st-canvas"), overlay = document.querySelector(".st-overlay");
  if (document.querySelector("#native-member-list, .sb-members")) throw Error("Studio did not reserve the member column");
  document.querySelector(".st-row").scrollIntoView({ block: "nearest" });
  await frame();
  for (const selector of ['[title="zoom in [+]"]', '[title="redo [ctrl+shift+z]"]']) {
    const button = document.querySelector(selector), rect = button.getBoundingClientRect();
    const hit = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
    if (!button.contains(hit)) throw Error("Unreachable Studio control " + selector + " at " + innerWidth);
  }
  const bounds = art.getBoundingClientRect();
  const scroll = document.querySelector(".st-canvas-scroll"), viewport = scroll.getBoundingClientRect();
  if (bounds.width <= 0 || bounds.height <= 0 ||
      Math.abs(bounds.height - bounds.width * art.height / art.width) > 0.5) throw Error("Fit distorted the artwork");
  if (scroll.scrollWidth > scroll.clientWidth + 1 || scroll.scrollHeight > scroll.clientHeight + 1 ||
      bounds.left < viewport.left || bounds.top < viewport.top ||
      bounds.right > viewport.left + scroll.clientWidth + 0.5 || bounds.bottom > viewport.top + scroll.clientHeight + 0.5) {
    throw Error("Fit requires scrolling at " + innerWidth + "×" + innerHeight);
  }
  if (scroll.clientWidth - bounds.width > 3 && scroll.clientHeight - bounds.height > 3) {
    throw Error("Fit is not using the available drawing space");
  }
  for (const [x, y] of [[bounds.left + 1, bounds.top + 1], [bounds.right - 1, bounds.bottom - 1]]) {
    if (document.elementFromPoint(x, y) !== overlay) throw Error("Fit corner is clipped or covered");
  }
  for (const label of document.querySelectorAll(".st-readout, .st-zoom")) {
    const box = label.getBoundingClientRect();
    if (box.top < bounds.bottom && box.bottom > bounds.top && box.left < bounds.right && box.right > bounds.left) {
      throw Error("Canvas controls obscure the artwork");
    }
  }
  for (const selector of [".st-grid", ".st-onion", ".st-overlay", ".st-cursor"]) {
    const layer = document.querySelector(selector).getBoundingClientRect();
    for (const edge of ["top", "left", "right", "bottom"]) {
      if (Math.abs(bounds[edge] - layer[edge]) * dpr > 0.5) throw Error(selector + " drifted at " + edge);
    }
  }
  // The white star at (16,16) sits on major grid lines. Move away first so
  // the second scale has to repaint the guide even if its target is unchanged.
  for (const cell of [10, 16]) {
    const clientX = bounds.left + bounds.width * (cell + 0.5) / art.width;
    const clientY = bounds.top + bounds.height * (cell + 0.5) / art.height;
    if (cell === 16 && document.elementFromPoint(clientX, clientY) !== overlay) {
      throw Error("Reference star is clipped or covered at " + dpr);
    }
    overlay.dispatchEvent(new PointerEvent("pointermove", { bubbles: true, clientX, clientY }));
    await frame();
  }
  await frame();
  if (art.getContext("2d").getImageData(16, 16, 1, 1).data.join() !== "255,255,255,255") throw Error("Missing star");
  const grid = document.querySelector("svg.st-grid"), cursor = document.querySelector("svg.st-cursor");
  const view = grid.viewBox.baseVal, z = view.width / art.width, edge = 16 * z + 0.5;
  if (z < 3 || view.height !== art.height * z ||
      cursor.getAttribute("viewBox") !== grid.getAttribute("viewBox") ||
      !grid.querySelector("path:last-child").getAttribute("d").includes(`M${edge} 0V${view.height}`) ||
      !grid.querySelector("path:last-child").getAttribute("d").includes(`M0 ${edge}H${view.width}`) ||
      cursor.querySelector("path").getAttribute("d") !== `M${edge} ${edge}h${z - 1}v${z - 1}h${1 - z}Z`) {
    throw Error("Misaligned vector guide at " + dpr);
  }
  return bounds.width;
}

// The first changed pixel starts autosave, even with the pointer held down.
// Intercept before drawing and keep publication pending through history checks.
// All other commands retain the fixture's normal validation and error handling.
async function withPendingPublication(run) {
  const ipc = window.__TAURI_INTERNALS__, invoke = ipc.invoke;
  const pending = new Promise(() => {});
  let observed;
  const attempted = new Promise(resolve => { observed = resolve; });
  ipc.invoke = function (command, ...args) {
    if (command !== "publish_pix") return invoke.call(this, command, ...args);
    observed(performance.now());
    return pending;
  };
  try { return await run(attempted); }
  finally { ipc.invoke = invoke; }
}

async function checkStroke(autosave) {
  const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
  document.querySelector(".st-thumb").click();
  await frame();
  document.querySelector(".st-layer .pick").click(); // foreground
  const zoomIn = document.querySelector('[title="zoom in [+]"]');
  for (let i = 0; i < 3; i++) { zoomIn.click(); await Promise.resolve(); }
  await frame(); await frame();
  const art = document.querySelector(".st-canvas"), overlay = document.querySelector(".st-overlay");
  const rect = art.getBoundingClientRect();
  const cursor = document.querySelector("svg.st-cursor path"), grid = document.querySelector("svg.st-grid");
  if (art.width !== 192 || art.height !== 144 || overlay.width !== 192 || overlay.height !== 144 ||
      grid?.getAttribute("viewBox") !== "0 0 1152 864" || !cursor) throw Error("Expected native-size bitmaps and vector guides at 6×");
  const measure = art.getBoundingClientRect, ctx = art.getContext("2d"), upload = ctx.putImageData;
  const background = ctx.getImageData(24, 40, 1, 1).data.join();
  if (background === "0,0,0,255") throw Error("The test stroke needs a contrasting background");
  const guide = overlay.getContext("2d"), clear = guide.clearRect;
  const setCursor = cursor.setAttribute;
  let image;
  const stats = { layoutReads: 0, resets: 0, bitmapWrites: 0, imageInstances: 0, overlayClears: 0, cursorWrites: 0, frames: 12, events: 96 };
  const sizes = new MutationObserver(records => { stats.resets += records.length; });
  sizes.observe(art.parentElement, { subtree: true, attributes: true, attributeFilter: ["width", "height"] });
  art.getBoundingClientRect = function () { stats.layoutReads++; return measure.call(this); };
  ctx.putImageData = function (...args) {
    stats.bitmapWrites++;
    if (args[0] !== image) { stats.imageInstances++; image = args[0]; }
    return upload.apply(this, args);
  };
  guide.clearRect = function (...args) { stats.overlayClears++; return clear.apply(this, args); };
  cursor.setAttribute = function (name, value) {
    if (name === "d") stats.cursorWrites++;
    return setCursor.call(this, name, value);
  };
  // Synthetic pen input cannot acquire browser capture. All events target
  // the overlay directly, including three coalesced samples per movement.
  overlay.setPointerCapture = () => {};
  const pen = (type, x, y = 40) => new PointerEvent(type, { bubbles: true, pointerType: "pen", pressure: 1,
    clientX: rect.left + rect.width * (x + 0.5) / 192, clientY: rect.top + rect.height * (y + 0.5) / 144 });
  const started = performance.now();
  try {
    overlay.dispatchEvent(pen("pointerdown", 24));
    for (let batch = 0; batch < stats.frames; batch++) {
      for (let n = 0; n < 8; n++) {
        const x = 25 + batch * 8 + n, event = pen("pointermove", x);
        // Only the coalesced path reaches (60,45). Interpolating between
        // dispatched events alone would still produce the entire straight line.
        const middle = x === 60 ? pen("pointermove", x, 45) : pen("pointermove", x - 0.5);
        const samples = [pen("pointermove", x - 0.75), middle, event];
        Object.defineProperty(event, "getCoalescedEvents", { value: () => samples });
        overlay.dispatchEvent(event);
        await Promise.resolve(); // give Svelte a flush between input events
      }
      await frame();
    }
    stats.milliseconds = Math.round(performance.now() - started);
    stats.resets += sizes.takeRecords().length;
  } finally {
    sizes.disconnect();
    delete art.getBoundingClientRect;
    delete overlay.setPointerCapture;
    delete ctx.putImageData;
    delete guide.clearRect;
    delete cursor.setAttribute;
  }
  if (stats.resets || stats.layoutReads !== 97 || stats.bitmapWrites !== 12 || stats.imageInstances !== 1 ||
      stats.overlayClears !== 0 || stats.cursorWrites !== 12) {
    throw Error("Unexpected drawing work " + JSON.stringify(stats));
  }
  // Hold the stroke open until Studio's five-second deadline actually fires.
  // Keep this wait outside the 12-frame timing and accept a delayed callback
  // on a busy machine. The guard must see the attempt before pointer-up.
  let timer;
  try {
    const attempted = await Promise.race([autosave, new Promise((_, reject) => {
      timer = setTimeout(() => reject(Error("No guarded autosave during the held stroke")), 15000);
    })]);
    stats.autosaveMilliseconds = Math.round(attempted - started);
    // Allow timer rounding, but reject publication during setup or an
    // immediate save that would bypass the five-second first-edit deadline.
    if (stats.autosaveMilliseconds < 4900) throw Error("Premature publication " + JSON.stringify(stats));
  } finally { clearTimeout(timer); }
  const checkLine = async (visible, label) => {
    await frame(); await frame();
    const expected = visible ? "0,0,0,255" : background;
    if (ctx.getImageData(60, 45, 1, 1).data.join() !== expected) throw Error(label + " at coalesced sample");
    const data = ctx.getImageData(24, 40, 97, 1).data;
    for (let i = 0; i < data.length; i += 4) {
      if (data.subarray(i, i + 4).join() !== expected) {
        throw Error(label + " at x=" + (24 + i / 4));
      }
    }
  };
  overlay.dispatchEvent(pen("pointerup", 120));
  await checkLine(true, "stroke");
  const eye = document.querySelector(".st-layer.on .eye");
  eye.click(); await checkLine(false, "hide layer");
  eye.click(); await checkLine(true, "show layer");
  document.querySelector('[title="undo [ctrl+z]"]').click();
  await checkLine(false, "undo");
  document.querySelector('[title="redo [ctrl+shift+z]"]').click();
  await checkLine(true, "redo");
  return stats;
}
