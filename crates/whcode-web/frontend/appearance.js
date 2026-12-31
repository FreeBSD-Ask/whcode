// Web 外观偏好（z.M.130／Check 517）：UI 字号 12—20 px（默认 14），经 localStorage
// `whcode-ui-font-size` 持久化，并按比例缩放 `--text-*` token，不改变根 `html` 字号
//（与上游 Appearance 约定一致）。主题仍由各页既有机制处理。

const TEXT_TOKENS = ["--text-2xs", "--text-xs", "--text-sm", "--text-base", "--text-lg", "--text-xl"];
const DEFAULT_UI_FONT = 14;
const MIN_UI_FONT = 12;
const MAX_UI_FONT = 20;

let baseSizes = null;

function captureBase() {
  if (baseSizes) return;
  const style = getComputedStyle(document.documentElement);
  baseSizes = {};
  for (const name of TEXT_TOKENS) {
    const value = parseFloat(style.getPropertyValue(name));
    baseSizes[name] = Number.isFinite(value) ? value : 0;
  }
}

export function applyUiFontSize(px) {
  const size = Math.min(MAX_UI_FONT, Math.max(MIN_UI_FONT, Number(px) || DEFAULT_UI_FONT));
  captureBase();
  const scale = size / DEFAULT_UI_FONT;
  for (const name of TEXT_TOKENS) {
    if (baseSizes[name] > 0) {
      document.documentElement.style.setProperty(name, `${baseSizes[name] * scale}px`);
    }
  }
  try {
    localStorage.setItem("whcode-ui-font-size", String(size));
  } catch (_) {
    // localStorage 不可用时仅内存生效，不阻塞渲染。
  }
  return size;
}

export function loadUiFontSize() {
  let size = DEFAULT_UI_FONT;
  try {
    const stored = localStorage.getItem("whcode-ui-font-size");
    if (stored) {
      const parsed = Number(stored);
      if (Number.isFinite(parsed)) size = parsed;
    }
  } catch (_) {
    // 忽略存储读取失败，回落默认。
  }
  return applyUiFontSize(size);
}