// ── 对话正文 markdown 最小集（T446／FR-817）──────────────────────────────
// 与 GUI `md_project` 同规则：标题 1—6、无序列表、代码围栏、行内码；其余语法按普通
// 文本呈现。这是显式口径，不冒充完整 markdown 支持，也不引入第三方渲染器（ADR-014：
// 原生 ESM、无打包器；mermaid 等图形语法不在最小集内，登记为缺口）。
//
// 安全边界：模型正文按不可信数据处理。本模块只返回由 `createElement` 与
// `textContent` 构造的节点，不拼接 HTML 字符串，正文里的标签与实体一律保持字面。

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
      lines.push({ kind: "code", segs: [{ code: true, text: raw }] });
      continue;
    }
    const trimmed = raw.trimStart();
    const hashes = /^#+/.exec(trimmed)?.[0].length ?? 0;
    if (hashes >= 1 && hashes <= 6 && trimmed[hashes] === " ") {
      lines.push({
        kind: "heading",
        segs: splitInlineCode(trimmed.slice(hashes).trimStart()),
      });
      continue;
    }
    if (trimmed.startsWith("- ") || trimmed.startsWith("* ")) {
      lines.push({ kind: "bullet", segs: splitInlineCode(trimmed.slice(2)) });
      continue;
    }
    lines.push({ kind: "text", segs: splitInlineCode(raw) });
  }
  return lines;
};

// 投影为 DOM 片段；调用方决定挂载位置。bullet 加显式“• ”前缀，heading 由 CSS 加权。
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
      } else {
        node.appendChild(document.createTextNode(seg.text));
      }
    }
    fragment.appendChild(node);
  }
  return fragment;
};