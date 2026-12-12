/** 浏览器下载辅助：UI 组件不直接触碰 document（K2 静态检查）。 */
export function downloadText(fileName: string, text: string, mime = "text/csv;charset=utf-8"): void {
  downloadBlob(fileName, new Blob([text], { type: mime }));
}

export function downloadBlob(fileName: string, blob: Blob): void {
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = fileName;
  anchor.click();
  URL.revokeObjectURL(url);
}
