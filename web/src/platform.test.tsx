import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { LoginPage } from "./App";
import {
  API_BASE_STORAGE_KEY,
  isServerConfigurable,
  resolveApiBase,
  saveApiBase,
} from "./api";

type Globals = typeof globalThis & {
  __CRM_API_BASE__?: string;
  __TAURI_INTERNALS__?: { invoke?: unknown };
};

function memoryStorage() {
  const values = new Map<string, string>();
  return {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => {
      values.set(key, String(value));
    },
    removeItem: (key: string) => {
      values.delete(key);
    },
    clear: () => {
      values.clear();
    },
  };
}

beforeEach(() => {
  vi.stubGlobal("localStorage", memoryStorage());
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  delete (globalThis as Globals).__CRM_API_BASE__;
  delete (globalThis as Globals).__TAURI_INTERNALS__;
});

describe("在线客户端服务器地址", () => {
  it("test_platform_api_base_injected_wins: 宿主注入地址优先于 localStorage", () => {
    localStorage.setItem(API_BASE_STORAGE_KEY, "https://saved.example.com/api");
    (globalThis as Globals).__CRM_API_BASE__ = "http://127.0.0.1:18787/";
    expect(resolveApiBase()).toBe("http://127.0.0.1:18787");
    expect(isServerConfigurable()).toBe(false);
  });

  it("test_platform_api_base_saved_and_validated: 客户端地址可保存且拒绝非 http(s)", () => {
    expect(resolveApiBase()).toBe("http://127.0.0.1:8787");
    expect(saveApiBase(" https://crm.example.com/api/ ")).toBe("https://crm.example.com/api");
    expect(resolveApiBase()).toBe("https://crm.example.com/api");
    expect(() => saveApiBase("javascript:alert(1)")).toThrow();
    expect(() => saveApiBase("   ")).toThrow();
    expect(resolveApiBase()).toBe("https://crm.example.com/api");
  });

  it("test_platform_server_configurable_only_without_injection: 仅 Tauri 且无注入时可配置", () => {
    (globalThis as Globals).__TAURI_INTERNALS__ = { invoke: vi.fn() };
    expect(isServerConfigurable()).toBe(true);
    (globalThis as Globals).__CRM_API_BASE__ = "http://127.0.0.1:8787";
    expect(isServerConfigurable()).toBe(false);
  });

  it("test_platform_login_server_field: 登录页可编辑服务器地址且不改变原有登录提交", () => {
    const onSubmit = vi.fn();
    const onServerChange = vi.fn();
    render(
      <LoginPage
        locale="zh-CN"
        error=""
        onSubmit={onSubmit}
        serverUrl="https://crm.example.com/api"
        onServerChange={onServerChange}
      />,
    );
    const server = screen.getByLabelText("服务器地址") as HTMLInputElement;
    expect(server.value).toBe("https://crm.example.com/api");
    fireEvent.change(server, { target: { value: "https://crm2.example.com/api" } });
    expect(onServerChange).toHaveBeenCalledWith("https://crm2.example.com/api");

    const password = screen.getByLabelText("密码");
    fireEvent.change(password, { target: { value: "secret-value" } });
    fireEvent.click(screen.getByRole("button", { name: "登录" }));
    expect(onSubmit).toHaveBeenCalledWith("admin", "secret-value");
  });
});
