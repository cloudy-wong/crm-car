#!/usr/bin/env node
/**
 * 真实浏览器 PNG 导出验证（S8.2）。
 *
 * 1. 用 esbuild 把 web/src/charts.ts 打成 IIFE；
 * 2. 启动本机 Chromium（headless=new，Blink 内核）并通过 CDP 注入；
 * 3. 调用真实的 exportSvgAsPng（SVG → Image → canvas → toDataURL），
 *    拦下下载锚点，把 PNG 字节落盘。
 *
 * 运行：node scripts/png_export_check.mjs <charts.js> <out.png>
 * 依赖：/usr/bin/chromium；不下载 Playwright 浏览器。
 */
import { spawn } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";

const chartsPath = process.argv[2] ?? "target/s8_2/charts.js";
const outPath = process.argv[3] ?? "deliverables/evidence/png/chart-export.png";
const port = 9333;
const userDir = "target/s8_2/chrome-profile";
mkdirSync(userDir, { recursive: true });
mkdirSync(dirname(outPath), { recursive: true });

const chrome = spawn(
  "/usr/bin/chromium",
  [
    "--headless=new",
    "--no-sandbox",
    "--disable-gpu",
    "--disable-dev-shm-usage",
    "--hide-scrollbars",
    `--remote-debugging-port=${port}`,
    `--user-data-dir=${userDir}`,
    "about:blank",
  ],
  { stdio: ["ignore", "pipe", "pipe"] },
);

let chromeLog = "";
chrome.stderr.on("data", (d) => (chromeLog += d.toString()));

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function waitForDevtools() {
  for (let i = 0; i < 100; i++) {
    try {
      const res = await fetch(`http://127.0.0.1:${port}/json/version`);
      if (res.ok) return (await res.json()).webSocketDebuggerUrl;
    } catch {
      /* retry */
    }
    await sleep(100);
  }
  throw new Error("Chromium DevTools 未启动");
}

function connect(wsUrl) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(wsUrl);
    const pending = new Map();
    let nextId = 1;
    ws.onopen = () => {
      const call = (method, params = {}, sessionId) => {
        const id = nextId++;
        ws.send(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }));
        return new Promise((res, rej) => {
          const timer = setTimeout(() => {
            pending.delete(id);
            rej(new Error(`CDP timeout: ${method}`));
          }, 30_000);
          pending.set(id, { res, rej, timer });
        });
      };
      ws.onmessage = (event) => {
        const msg = JSON.parse(event.data);
        if (msg.id && pending.has(msg.id)) {
          const { res, rej, timer } = pending.get(msg.id);
          clearTimeout(timer);
          pending.delete(msg.id);
          if (msg.error) rej(new Error(`${msg.error.message} (${msg.error.code})`));
          else res(msg.result);
        }
      };
      resolve({ call, close: () => ws.close() });
    };
    ws.onerror = (e) => reject(e);
  });
}

async function main() {
  const charts = readFileSync(chartsPath, "utf8");
  const wsUrl = await waitForDevtools();
  const { call, close } = await connect(wsUrl);
  try {
    const { targetId } = await call("Target.createTarget", { url: "about:blank" });
    const { sessionId } = await call("Target.attachToTarget", { targetId, flatten: true });
    await call("Runtime.enable", {}, sessionId);
    await call("Page.enable", {}, sessionId);

    await call("Runtime.evaluate", { expression: charts, awaitPromise: false }, sessionId);

    const expression = `(async () => {
      const svg = window.Charts.chartSvg("C-01", [{stage:"S0",count:3},{stage:"S1",count:8},{stage:"S2",count:5}]);
      if (!svg.startsWith("<svg")) throw new Error("chartSvg 未返回 SVG");
      let href = null;
      const proto = HTMLAnchorElement.prototype;
      const orig = proto.click;
      proto.click = function () { href = this.href; };
      try {
        await window.Charts.exportSvgAsPng(svg, "c01.png");
      } finally {
        proto.click = orig;
      }
      if (!href || !href.startsWith("data:image/png;base64,")) {
        throw new Error("未捕获到 PNG dataURL: " + String(href).slice(0, 40));
      }
      return href.slice("data:image/png;base64,".length);
    })()`;
    const result = await call("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }, sessionId);
    if (result.exceptionDetails) {
      throw new Error(result.exceptionDetails.text ?? JSON.stringify(result.exceptionDetails));
    }
    const png = Buffer.from(result.result.value, "base64");
    writeFileSync(outPath, png);
    const version = await call("Browser.getVersion").catch(() => ({ product: "unknown" }));
    console.log(
      JSON.stringify({
        ok: true,
        engine: version.product,
        out: outPath,
        bytes: png.length,
        width: png.readUInt32BE(16),
        height: png.readUInt32BE(20),
        pngSignature: png.subarray(1, 4).toString("ascii"),
      }),
    );
  } finally {
    close();
  }
}

main()
  .catch((err) => {
    console.error(JSON.stringify({ ok: false, error: String(err), chromeLog: chromeLog.slice(-2000) }));
    process.exitCode = 1;
  })
  .finally(() => {
    chrome.kill("SIGTERM");
    setTimeout(() => chrome.kill("SIGKILL"), 1000).unref();
  });
