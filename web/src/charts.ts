import { detectLocale, t } from "./i18n";
/** S8 图表渲染/导出纯函数：服务端算好 series，Web 只画图、导出与下钻。 */
export const CHART_CODES = ["C-01", "C-02", "C-03", "C-04", "C-05", "C-06", "C-07", "C-08", "C-09", "C-10"] as const;
export type ChartCode = (typeof CHART_CODES)[number];
export type ChartRow = Record<string, unknown>;

const LABEL_KEY: Record<string, string> = {
  "C-01": "stage",
  "C-02": "stage",
  "C-03": "reason",
  "C-04": "date",
  "C-05": "date",
  "C-06": "owner_id",
  "C-07": "period",
  "C-08": "level",
  "C-09": "industry",
  "C-10": "label",
};

const VALUE_KEY: Record<string, string> = {
  "C-01": "count",
  "C-02": "median",
  "C-03": "count",
  "C-04": "value",
  "C-05": "value",
  "C-06": "amount_cny",
  "C-07": "rate",
  "C-08": "count",
  "C-09": "count",
  "C-10": "value",
};

const LINE_CODES = new Set(["C-04", "C-05", "C-07"]);
const HORIZONTAL_CODES = new Set(["C-01", "C-03", "C-06", "C-09"]);

export function chartRows(series: unknown): ChartRow[] {
  return Array.isArray(series) ? (series as ChartRow[]).filter((row) => row && typeof row === "object") : [];
}

export function chartPoints(code: string, series: unknown): Array<{ label: string; value: number }> {
  return chartRows(series).map((row) => {
    const label = row[LABEL_KEY[code] ?? "label"] ?? row.label ?? row.stage ?? row.reason ?? "";
    const raw = row[VALUE_KEY[code] ?? "value"] ?? row.value ?? row.count ?? 0;
    const value = Number(raw);
    return { label: String(label), value: Number.isFinite(value) ? value : 0 };
  });
}

function escapeXml(text: string): string {
  return text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&apos;");
}

function fmt(value: number): string {
  if (Math.abs(value) >= 10000) return (value / 10000).toFixed(1) + t(detectLocale(), "chart.unitTenThousand");
  if (Number.isInteger(value)) return String(value);
  return value.toFixed(2);
}

/** 生成可导出/可内联的 SVG；所有文本转义，避免服务端标签注入。 */
export function chartSvg(code: string, series: unknown, width = 360, height = 180): string {
  const rows = chartRows(series);
  const pad = 28;
  if (rows.length === 0) {
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" role="img"><text x="${width / 2}" y="${height / 2}" text-anchor="middle" fill="#9ca3af" font-size="12">${t(detectLocale(), "chart.noData")}</text></svg>`;
  }
  if (code === "C-02") {
    const values = rows.flatMap((r) => [Number(r.min ?? 0), Number(r.max ?? 0), Number(r.q1 ?? 0), Number(r.q3 ?? 0), Number(r.median ?? 0)]).filter((v) => Number.isFinite(v));
    const max = Math.max(1, ...values);
    const chartH = height - pad * 2;
    const step = (width - pad * 2) / rows.length;
    const y = (value: number) => height - pad - (value / max) * chartH;
    const boxes = rows
      .map((row, i) => {
        const x = pad + i * step + step * 0.2;
        const bw = step * 0.6;
        const label = escapeXml(String(row.stage ?? ""));
        return [
          `<line x1="${x + bw / 2}" y1="${y(Number(row.min ?? 0))}" x2="${x + bw / 2}" y2="${y(Number(row.max ?? 0))}" stroke="#6b7280" />`,
          `<rect x="${x}" y="${y(Number(row.q3 ?? 0))}" width="${bw}" height="${Math.max(1, y(Number(row.q1 ?? 0)) - y(Number(row.q3 ?? 0)))}" fill="#bfdbfe" stroke="#2563eb" />`,
          `<line x1="${x}" y1="${y(Number(row.median ?? 0))}" x2="${x + bw}" y2="${y(Number(row.median ?? 0))}" stroke="#1d4ed8" stroke-width="2" />`,
          `<text x="${x + bw / 2}" y="${height - 8}" text-anchor="middle" font-size="10" fill="#4b5563">${label}</text>`,
        ].join("");
      })
      .join("");
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" role="img">${boxes}</svg>`;
  }
  const points = chartPoints(code, rows);
  const max = Math.max(1, ...points.map((p) => p.value));
  if (LINE_CODES.has(code)) {
    const chartW = width - pad * 2;
    const chartH = height - pad * 2;
    const step = points.length > 1 ? chartW / (points.length - 1) : 0;
    const xy = points.map((p, i) => [pad + i * step, height - pad - (p.value / max) * chartH] as const);
    const polyline = xy.map(([x, y]) => `${x},${y}`).join(" ");
    const dots = xy.map(([x, y]) => `<circle cx="${x}" cy="${y}" r="2.5" fill="#2563eb" />`).join("");
    const labels = points
      .map((p, i) => `<text x="${pad + i * step}" y="${height - 8}" text-anchor="middle" font-size="9" fill="#6b7280">${escapeXml(p.label.slice(-5))}</text>`)
      .join("");
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" role="img"><polyline fill="none" stroke="#2563eb" stroke-width="2" points="${polyline}" />${dots}${labels}</svg>`;
  }
  if (HORIZONTAL_CODES.has(code)) {
    const barH = (height - pad * 2) / Math.max(1, points.length);
    const bars = points
      .map((p, i) => {
        const y = pad + i * barH + barH * 0.15;
        const w = Math.max(1, (p.value / max) * (width - pad * 2 - 70));
        return `<rect x="${pad + 70}" y="${y}" width="${w}" height="${barH * 0.7}" fill="#93c5fd" /><text x="${pad + 64}" y="${y + barH * 0.5}" text-anchor="end" font-size="9" fill="#374151">${escapeXml(p.label.slice(0, 8))}</text><text x="${pad + 74 + w}" y="${y + barH * 0.55}" font-size="9" fill="#1f2937">${fmt(p.value)}</text>`;
      })
      .join("");
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" role="img">${bars}</svg>`;
  }
  const barW = (width - pad * 2) / Math.max(1, points.length);
  const bars = points
    .map((p, i) => {
      const h = Math.max(1, (p.value / max) * (height - pad * 2));
      const x = pad + i * barW + barW * 0.15;
      return `<rect x="${x}" y="${height - pad - h}" width="${barW * 0.7}" height="${h}" fill="#93c5fd" /><text x="${x + barW * 0.35}" y="${height - 8}" text-anchor="middle" font-size="9" fill="#6b7280">${escapeXml(p.label.slice(0, 8))}</text>`;
    })
    .join("");
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${width} ${height}" role="img">${bars}</svg>`;
}

function csvCell(value: unknown): string {
  const text = value == null ? "" : String(value);
  return /[",\n]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
}

/** 图表底层数据导出 CSV（UTF-8 BOM）。 */
export function chartCsv(series: unknown): string {
  const rows = chartRows(series);
  if (rows.length === 0) return "\uFEFF";
  const keys = Array.from(new Set(rows.flatMap((row) => Object.keys(row))));
  const lines = [keys.map(csvCell).join(",")];
  for (const row of rows) lines.push(keys.map((key) => csvCell(row[key])).join(","));
  return "\uFEFF" + lines.join("\n");
}

/** 浏览器内把图表 SVG 渲染成 PNG 下载；jsdom 不执行该路径，单测覆盖 SVG/CSV。 */
export async function exportSvgAsPng(svg: string, fileName: string): Promise<void> {
  const blob = new Blob([svg], { type: "image/svg+xml;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  try {
    const image = new Image();
    await new Promise<void>((resolve, reject) => {
      image.onload = () => resolve();
      image.onerror = () => reject(new Error(t(detectLocale(), "error.svgLoadFailed")));
      image.src = url;
    });
    const canvas = document.createElement("canvas");
    canvas.width = 720;
    canvas.height = 360;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error(t(detectLocale(), "error.canvasUnsupported"));
    ctx.fillStyle = "#ffffff";
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    ctx.drawImage(image, 0, 0, canvas.width, canvas.height);
    const anchor = document.createElement("a");
    anchor.href = canvas.toDataURL("image/png");
    anchor.download = fileName;
    anchor.click();
  } finally {
    URL.revokeObjectURL(url);
  }
}

/** 指标值展示：null/undefined 为服务端 Dash（—），不渲染成 "null"。 */
export function metricText(value: unknown, unit: string): string {
  if (value == null || value === "—") return unit === "%" ? "—" : "—";
  if (typeof value === "number") {
    const text = Number.isInteger(value) ? String(value) : value.toFixed(2);
    return unit ? `${text} ${unit}` : text;
  }
  return String(value);
}
