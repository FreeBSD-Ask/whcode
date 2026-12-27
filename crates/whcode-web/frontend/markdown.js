// ── 对话正文 markdown 最小集（T446／FR-817；z.M.135 链接渲染）──────────────
// 与 GUI `md_project` 同规则：标题 1—6、无序列表、代码围栏、行内码、http／https
// 链接；其余语法按普通文本呈现。这是显式口径，不冒充完整 markdown 支持，也不引入
// 第三方渲染器（ADR-014：原生 ESM、无打包器；mermaid 等图形语法不在最小集内，登记
// 为缺口）。
//
// 安全边界：模型正文按不可信数据处理。本模块只返回由 `createElement` 与
// `textContent` 构造的节点，不拼接 HTML 字符串，正文里的标签与实体一律保持字面。
// 链接只识别 `http://` 与 `https://` 前缀（不识别其他 scheme、相对路径与裸域名）；
// `href` 与链接文本都是原始完整 URL（含查询参数与片段）。

// 行内切分：反引号配对，奇数段为行内码（与 GUI `split_inline_code` 同规则）。
export const splitInlineCode = (line) => {
  const parts = [];
  String(line ?? "")
    .split("`")
    .forEach((part, index) => {
      if (part === "") return;
      parts.push({ code: index % 2 === 1, text: part });
    });
  return parts.length > 0 ? parts : [{ code: false, text: "" }];
};

// 链接候选：以 `http://` 或 `https://` 起始，到空白或尖括号／引号／反引号为止。
const LINK_PATTERN = /https?:\/\/[^\s<>"'`]+/g;

// 尾随标点：URL 落在句尾或括号里时，句读不属于链接本身（与 GUI 同规则）。
const LINK_TRAILING = new Set([
  ".", ",", ";", ":", "!", "?",
  "。", "，", "；", "：", "！", "？", "、", "）", "》", "」",
]);
const OPEN_TO_CLOSE = { ")": "(", "]": "[", "}": "{" };

// 剥离链接尾部的句读与不配对的右括号。
export const trimLinkTail = (raw) => {
  let url = String(raw ?? "");
  for (;;) {
    const last = url.at(-1);
    if (last === undefined) break;
    if (LINK_TRAILING.has(last)) {
      url = url.slice(0, -1);
      continue;
    }
    const open = OPEN_TO_CLOSE[last];
    if (open) {
      const opens = url.split(open).length - 1;
      const closes = url.split(last).length - 1;
      if (closes > opens) {
        url = url.slice(0, -1);
        continue;
      }
    }
    break;
  }
  return url;
};

// 文本段切分：把非代码段中的 http／https 链接切为独立段；`url` 为 null 的段是
// 普通文本。返回段：`{ code, url, text }`；链接段的 `text` 与 `url` 相同。
export const splitLinks = (text) => {
  const source = String(text ?? "");
  const segs = [];
  let cursor = 0;
  for (const match of source.matchAll(LINK_PATTERN)) {
    const start = match.index ?? 0;
    const url = trimLinkTail(match[0]);
    if (!url) continue;
    if (start > cursor) {
      segs.push({ code: false, url: null, text: source.slice(cursor, start) });
    }
    segs.push({ code: false, url, text: url });
    cursor = start + url.length;
  }
  if (cursor < source.length) {
    segs.push({ code: false, url: null, text: source.slice(cursor) });
  }
  return segs.length > 0 ? segs : [{ code: false, url: null, text: "" }];
};

// 行内分段：先按反引号切分，再对非行内码段做链接识别（行内码内不识别链接）。
const inlineSegs = (line) =>
  splitInlineCode(line).flatMap((seg) =>
    seg.code
      ? [{ code: true, url: null, text: seg.text }]
      : splitLinks(seg.text)
  );

// 把正文投影为行列表；空行保留为空 Text 行（与 GUI 一致，保持结构）。
export const projectMarkdown = (text) => {
  const lines = [];
  let inFence = false;
  for (const raw of String(text ?? "").split("\n")) {
    if (raw.trimStart().startsWith("```")) {
      inFence = !inFence;
      continue;
    }
    if (inFence) {
      lines.push({ kind: "code", segs: [{ code: true, url: null, text: raw }] });
      continue;
    }
    const trimmed = raw.trimStart();
    const hashes = /^#+/.exec(trimmed)?.[0].length ?? 0;
    if (hashes >= 1 && hashes <= 6 && trimmed[hashes] === " ") {
      lines.push({
        kind: "heading",
        segs: inlineSegs(trimmed.slice(hashes).trimStart()),
      });
      continue;
    }
    if (trimmed.startsWith("- ") || trimmed.startsWith("* ")) {
      lines.push({ kind: "bullet", segs: inlineSegs(trimmed.slice(2)) });
      continue;
    }
    lines.push({ kind: "text", segs: inlineSegs(raw) });
  }
  return lines;
};

// 投影为 DOM 片段；调用方决定挂载位置。bullet 加显式“• ”前缀，heading 由 CSS 加权。
// 链接段渲染为 `a.proj-md__link`（新标签打开，noopener／noreferrer）；右键菜单由
// chat.js 委托监听（本模块不承担交互）。
export const markdownNodes = (text) => {
  const fragment = document.createDocumentFragment();
  for (const line of projectMarkdown(text)) {
    const node = document.createElement(line.kind === "code" ? "pre" : "p");
    node.className = `proj-md proj-md--${line.kind}`;
    if (line.kind === "bullet") {
      node.appendChild(document.createTextNode("• "));
    }
    for (const seg of line.segs) {
      if (seg.code) {
        const code = document.createElement("code");
        code.textContent = seg.text;
        node.appendChild(code);
      } else if (seg.url) {
        const link = document.createElement("a");
        link.className = "proj-md__link";
        link.setAttribute("href", seg.url);
        link.setAttribute("target", "_blank");
        link.setAttribute("rel", "noopener noreferrer");
        link.textContent = seg.text;
        node.appendChild(link);
      } else {
        node.appendChild(document.createTextNode(seg.text));
      }
    }
    fragment.appendChild(node);
  }
  return fragment;
};
