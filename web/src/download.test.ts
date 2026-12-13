import { afterEach, describe, expect, it, vi } from "vitest";
import { downloadText, isTauriRuntime, saveBlob } from "./download";

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
type Internals = { __TAURI_INTERNALS__?: { invoke: Invoke } };

function setTauri(invoke: Invoke | null): void {
  const w = window as unknown as Internals;
  if (invoke === null) {
    delete w.__TAURI_INTERNALS__;
  } else {
    w.__TAURI_INTERNALS__ = { invoke };
  }
}

afterEach(() => {
  setTauri(null);
  vi.restoreAllMocks();
});

describe("S8.4-A 桌面导出落盘接线", () => {
  it("test_s8_4_web_download_uses_tauri_save_command: Tauri 模式把字节交给 save_export_file", async () => {
    const invoke = vi.fn<Invoke>(async () => "/home/u/accounts.csv");
    setTauri(invoke);
    expect(isTauriRuntime()).toBe(true);

    const outcome = await downloadText("accounts.csv", "name,amount\n甲,100\n");

    expect(outcome).toEqual({ saved: true, mode: "tauri", path: "/home/u/accounts.csv" });
    expect(invoke).toHaveBeenCalledTimes(1);
    const [command, args] = invoke.mock.calls[0] as unknown as [string, { fileName: string; dataBase64: string }];
    expect(command).toBe("save_export_file");
    expect(args.fileName).toBe("accounts.csv");
    const decoded = new TextDecoder().decode(Uint8Array.from(atob(args.dataBase64), (c) => c.charCodeAt(0)));
    expect(decoded).toBe("name,amount\n甲,100\n");
  });

  it("test_s8_4_web_download_binary_blob_and_cancel: XLSX 二进制与取消保存", async () => {
    const xlsxBytes = new Uint8Array([0x50, 0x4b, 0x03, 0x04, 0xff]);
    const invoke = vi.fn<Invoke>(async () => "/home/u/accounts.xlsx");
    setTauri(invoke);
    const ok = await saveBlob("accounts.xlsx", new Blob([xlsxBytes], { type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" }));
    expect(ok.saved).toBe(true);
    const args = invoke.mock.calls[0][1] as unknown as { dataBase64: string };
    expect(Array.from(atob(args.dataBase64)).map((c) => c.charCodeAt(0))).toEqual(Array.from(xlsxBytes));

    invoke.mockResolvedValueOnce(null);
    const cancelled = await saveBlob("accounts.xlsx", new Blob([xlsxBytes]));
    expect(cancelled).toEqual({ saved: false, mode: "tauri" });
  });

  it("test_s8_4_web_download_browser_anchor_fallback: 浏览器模式仍走 anchor 下载", async () => {
    setTauri(null);
    const createObjectURL = vi.fn(() => "blob:test-url");
    const revokeObjectURL = vi.fn();
    const originalCreate = URL.createObjectURL;
    const originalRevoke = URL.revokeObjectURL;
    Object.defineProperty(URL, "createObjectURL", { value: createObjectURL, configurable: true });
    Object.defineProperty(URL, "revokeObjectURL", { value: revokeObjectURL, configurable: true });
    const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});

    const outcome = await downloadText("accounts.csv", "a,b\n1,2\n");

    expect(outcome).toEqual({ saved: true, mode: "browser" });
    expect(click).toHaveBeenCalledTimes(1);
    expect(createObjectURL).toHaveBeenCalledTimes(1);
    expect(revokeObjectURL).toHaveBeenCalledWith("blob:test-url");
    const anchor = click.mock.instances[0] as unknown as HTMLAnchorElement;
    expect(anchor.download).toBe("accounts.csv");
    expect(anchor.href).toBe("blob:test-url");
    Object.defineProperty(URL, "createObjectURL", { value: originalCreate, configurable: true });
    Object.defineProperty(URL, "revokeObjectURL", { value: originalRevoke, configurable: true });
  });

  it("test_s8_4_web_download_surfaces_tauri_error: 命令失败时抛出，调用方可提示", async () => {
    const invoke = vi.fn<Invoke>(async () => {
      throw new Error("保存对话框不可用");
    });
    setTauri(invoke);
    await expect(downloadText("x.csv", "a")).rejects.toThrow("保存对话框不可用");
  });
});
