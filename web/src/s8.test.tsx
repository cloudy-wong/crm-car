import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ApiClient } from "./api";
import { DashboardPage } from "./App";
import { CHART_CODES, chartCsv, chartSvg, metricText } from "./charts";

function seriesFor(code: string): unknown[] {
  switch (code) {
    case "C-01":
      return [{ stage: "S0", count: 2, amount_cny: 100 }];
    case "C-02":
      return [{ stage: "S1", min: 1, q1: 2, median: 3, q3: 4, max: 5, ongoing_count: 1 }];
    case "C-03":
      return [{ reason: "价格", count: 1, amount_cny: 100 }];
    case "C-04":
    case "C-05":
      return [{ date: "2026-01-01", value: 1 }];
    case "C-06":
      return [{ owner_id: "u1", count: 1, amount_cny: 100 }];
    case "C-07":
      return [{ period: "2026-01", ontime: 1, total: 2, rate: 50 }];
    case "C-08":
      return [{ level: "A", count: 1 }];
    case "C-09":
      return [{ industry: "制造", count: 1, amount_cny: 100 }];
    case "C-10":
      return [{ label: "数据完整率", value: 100, unit: "%" }];
    default:
      return [];
  }
}

describe("S8 分析仪表盘", () => {
  it("test_s8_web_dashboard_renders_twelve_metrics_and_ten_charts: 12 指标卡 + 10 图表 + 下钻过滤", async () => {
    const metrics = Array.from({ length: 12 }, (_, i) => ({
      code: `M-${String(i + 1).padStart(2, "0")}`,
      name: `指标${i + 1}`,
      value: i + 1,
      unit: "家",
    }));
    const api = {
      metrics: vi.fn(async () => ({ metrics })),
      chart: vi.fn(async (code: string) => ({ code, series: seriesFor(code) })),
    } as unknown as ApiClient;
    const onDrill = vi.fn();
    const { container } = render(<DashboardPage api={api} locale="zh-CN" onDrill={onDrill} />);

    await waitFor(() => expect(container.querySelectorAll('[data-testid^="metric-M-"]').length).toBe(12));
    expect(container.querySelectorAll('[data-testid^="chart-C-"]').length).toBe(10);
    expect(api.chart).toHaveBeenCalledTimes(10);
    expect(screen.getByText("管道漏斗")).toBeTruthy();

    const drill = container.querySelector('[data-testid="chart-C-08"] .chart-axis button') as HTMLElement;
    fireEvent.click(drill);
    expect(onDrill).toHaveBeenCalledWith({ code: "C-08", label: "A" });
  });

  it("test_s8_chart_svg_and_csv: 10 图均可生成 SVG/CSV，标签转义，Dash 显示为 —", () => {
    for (const code of CHART_CODES) {
      const svg = chartSvg(code, seriesFor(code));
      expect(svg.startsWith("<svg")).toBe(true);
      expect(svg).toContain("viewBox");
      expect(chartCsv(seriesFor(code)).startsWith("\uFEFF")).toBe(true);
    }
    const escaped = chartSvg("C-01", [{ stage: "<script>", count: 1 }]);
    expect(escaped).not.toContain("<script>");
    expect(escaped).toContain("&lt;script&gt;");
    const csv = chartCsv([{ label: 'a,"b"', value: 1 }]);
    expect(csv).toContain('"a,""b"""');
    expect(metricText(null, "%")).toBe("—");
    expect(metricText(5, "%")).toBe("5 %");
    expect(chartCsv([]).trim()).toBe("");
  });
});

describe("S8.1 XLSX 接线", () => {
  it("test_s8_1_web_xlsx_export_and_import_wiring: 导出 XLSX 走服务端、导入仍传 base64", async () => {
    const calls: string[] = [];
    const fetcher = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      calls.push(url);
      if (url.includes("/export/accounts.xlsx")) {
        return new Response(new Uint8Array([0x50, 0x4b, 0x03, 0x04]), { status: 200 });
      }
      return new Response(JSON.stringify({ batch_id: "b1", total_rows: 1, ok_rows: 1, error_rows: 0, errors: [], reused_mapping: false, aborted: false, message: "ok" }), {
        status: 200,
        headers: { "Content-Type": "application/json" },
      });
    });
    const api = new ApiClient("http://test", fetcher as unknown as typeof fetch);
    api.accessToken = "t";
    const blob = await api.downloadAccountsXlsx("v1");
    expect(blob.type).toContain("spreadsheetml");
    expect(calls[0]).toContain("/export/accounts.xlsx?view_id=v1");
    await api.importPreview({ file_name: "clients.xlsx", file_hash: "h", entity_type: "account", csv_base64: "UEsDBA==", mapping: { columns: { name: "name" } } });
    expect(calls[1]).toContain("/import/preview");
  });
});
