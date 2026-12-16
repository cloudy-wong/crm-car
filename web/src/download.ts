import { detectLocale, t } from "./i18n";
/** 下载/导出辅助：UI 组件不直接触碰 document 或 Tauri 全局（K2 静态检查）。
 *
 * 浏览器：保留 `<a download>` 行为。
 * 桌面（Tauri WebKitGTK）：把 Blob 字节交给 `save_export_file` 命令，
 * 由 Rust 侧弹 GTK 保存对话框并原子写入真实文件。
 */
export type SaveMode = "tauri" | "browser";

export interface SaveOutcome {
  /** 用户取消保存对话框时为 false。 */
  saved: boolean;
  mode: SaveMode;
  /** Tauri 模式下真实落盘路径。 */
  path?: string;
}

type TauriInvoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;

interface TauriInternals {
  invoke?: TauriInvoke;
}

function tauriInvoker(): TauriInvoke | null {
  const internals = (window as unknown as { __TAURI_INTERNALS__?: TauriInternals }).__TAURI_INTERNALS__;
  return internals && typeof internals.invoke === "function" ? internals.invoke.bind(internals) : null;
}

export function isTauriRuntime(): boolean {
  return tauriInvoker() !== null;
}

function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

async function blobToBytes(blob: Blob): Promise<Uint8Array> {
  if (typeof blob.arrayBuffer === "function") {
    return new Uint8Array(await blob.arrayBuffer());
  }
  // 旧 WebKitGTK / jsdom 的 Blob 可能没有 arrayBuffer，退回 FileReader。
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(new Uint8Array(reader.result as ArrayBuffer));
    reader.onerror = () => reject(reader.error ?? new Error(t(detectLocale(), "error.exportReadFailed")));
    reader.readAsArrayBuffer(blob);
  });
}

export async function saveBlob(fileName: string, blob: Blob): Promise<SaveOutcome> {
  const invoke = tauriInvoker();
  if (invoke) {
    const bytes = await blobToBytes(blob);
    const path = await invoke("save_export_file", { fileName, dataBase64: bytesToBase64(bytes) });
    return typeof path === "string" ? { saved: true, mode: "tauri", path } : { saved: false, mode: "tauri" };
  }
  downloadViaAnchor(fileName, blob);
  return { saved: true, mode: "browser" };
}

function downloadViaAnchor(fileName: string, blob: Blob): void {
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = fileName;
  anchor.rel = "noopener";
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  URL.revokeObjectURL(url);
}

/** 兼容原有调用点：返回 Promise，调用方负责展示错误。 */
export async function downloadText(
  fileName: string,
  text: string,
  mime = "text/csv;charset=utf-8",
): Promise<SaveOutcome> {
  return saveBlob(fileName, new Blob([text], { type: mime }));
}

export async function downloadBlob(fileName: string, blob: Blob): Promise<SaveOutcome> {
  return saveBlob(fileName, blob);
}
