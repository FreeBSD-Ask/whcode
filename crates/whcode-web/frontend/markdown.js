// ── 对话正文 markdown 最小集（T446／FR-817；z.M.135 链接渲染；z.M.087 扩展块）──
// 与 GUI `md_project`、TUI `markdown::project` 同规则：标题 1—6、无序／有序列表、
// 引用块、GFM 表格（表头＋分隔行＋数据行）、代码围栏、行内码、~~删除线~~ 与
// http／https 链接；其余语法按普通文本呈现。这是显式口径，不冒充完整 markdown
// 支持，也不引入第三方渲染器（ADR-014：原生 ESM、无打包器；mermaid 等图形语法不在
// 最小集内，按 LIC-020 登记为有意差异）。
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
// 普通文本。返回段：`{ code, url, strike, image, alt, text }`；链接段的 `text` 与
// `url` 相同；图片段的 `text` 为 alt 文本。
export const splitLinks = (text) => {
  const source = String(text ?? "");
  const segs = [];
  let cursor = 0;
  for (const match of source.matchAll(LINK_PATTERN)) {
    const start = match.index ?? 0;
    const url = trimLinkTail(match[0]);
    if (!url) continue;
    if (start > cursor) {
      segs.push({ code: false, url: null, strike: false, image: false, alt: "", text: source.slice(cursor, start) });
    }
    segs.push({ code: false, url, strike: false, image: false, alt: "", text: url });
    cursor = start + url.length;
  }
  if (cursor < source.length) {
    segs.push({ code: false, url: null, strike: false, image: false, alt: "", text: source.slice(cursor) });
  }
  return segs.length > 0 ? segs : [{ code: false, url: null, strike: false, image: false, alt: "", text: "" }];
};

// 图片地址安全校验：只允许 http(s) 或严格形态的 data:image Base64，拒绝脚本伪协议。
// 返回值一律取自 `new URL` 解析产物（新构造的字符串，不是原始输入）：解析失败即拒绝，
// 协议白名单 + data:image 路径校验保持原语义；规范化对浏览器加载无影响，且让数据流
// 分析可追踪消毒（Code Scanning 零告警，AGENTS §5.2；2027-01-01 的 4 条 open 告警即
// 源于此前的“正则校验后原样返回”不可被识别为净化）。
const safeImageUrl = (raw) => {
  const url = String(raw ?? "").trim();
  try {
    const parsed = new URL(url);
    if (parsed.protocol === "http:" || parsed.protocol === "https:") return parsed.href;
    if (
      parsed.protocol === "data:"
      && /^image\/(png|jpeg|jpg|gif|webp);base64,[A-Za-z0-9+/=]+$/i.test(parsed.pathname)
    ) {
      return parsed.href;
    }
  } catch {
    // 非法 URL 或相对路径：调用方保留字面文本。
  }
  return null;
};

// 图片切分：识别 `![alt](url)`，不安全地址保留为字面文本。
const splitImages = (text) => {
  const source = String(text ?? "");
  const parts = [];
  let cursor = 0;
  for (const match of source.matchAll(/!\[([^\]]*)\]\(([^)]+)\)/g)) {
    const start = match.index ?? 0;
    const alt = match[1];
    const url = safeImageUrl(match[2]);
    if (start > cursor) {
      parts.push({ image: false, alt: "", url: null, text: source.slice(cursor, start) });
    }
    if (url) {
      parts.push({ image: true, alt, url, text: alt });
    } else {
      parts.push({ image: false, alt: "", url: null, text: match[0] });
    }
    cursor = start + match[0].length;
  }
  if (cursor < source.length) {
    parts.push({ image: false, alt: "", url: null, text: source.slice(cursor) });
  }
  return parts.length > 0 ? parts : [{ image: false, alt: "", url: null, text: "" }];
};

// 删除线切分：只识别成对的 `~~`（GFM 双波浪线）；未闭合的 `~~` 保持字面。
// 返回 `{ strike, text }` 段（与 GUI `split_strike` 同规则）。
const splitStrike = (text) => {
  const source = String(text ?? "");
  const parts = [];
  let cursor = 0;
  while (cursor < source.length) {
    const open = source.indexOf("~~", cursor);
    if (open < 0) break;
    const close = source.indexOf("~~", open + 2);
    if (close < 0) break;
    if (open > cursor) parts.push({ strike: false, text: source.slice(cursor, open) });
    if (close > open + 2) {
      parts.push({ strike: true, text: source.slice(open + 2, close) });
    }
    cursor = close + 2;
  }
  if (cursor < source.length) {
    parts.push({ strike: false, text: source.slice(cursor) });
  }
  return parts.length > 0 ? parts : [{ strike: false, text: "" }];
};

// 行内分段：先按反引号切分，非行内码段再按图片、删除线与链接切分
// （行内码内不识别图片、删除线与链接）。
const inlineSegs = (line) =>
  splitInlineCode(line).flatMap((seg) => {
    if (seg.code) {
      return [{ code: true, url: null, strike: false, image: false, alt: "", text: seg.text }];
    }
    return splitImages(seg.text).flatMap((part) => {
      if (part.image) {
        return [{ code: false, url: part.url, strike: false, image: true, alt: part.alt, text: part.alt }];
      }
      return splitStrike(part.text).flatMap((s) =>
        splitLinks(s.text).map((l) => ({ ...l, strike: s.strike, image: false, alt: "" }))
      );
    });
  });

// 按管道字符切分表格单元格（逐字符扫描，支持省略首尾管道）。
const splitPipeCells = (body) => {
  const cells = [];
  let cell = "";
  for (const ch of body) {
    if (ch === "|") {
      cells.push(cell.trim());
      cell = "";
    } else {
      cell += ch;
    }
  }
  cells.push(cell.trim());
  return cells;
};

// 表格行切分：去掉首尾管道后按单元格切分并去空白；不含管道返回 null。
const splitTableRow = (raw) => {
  const trimmed = String(raw ?? "").trim();
  if (!trimmed.includes("|")) return null;
  let body = trimmed;
  if (body.startsWith("|")) body = body.slice(1);
  if (body.endsWith("|")) body = body.slice(0, -1);
  const cells = splitPipeCells(body);
  return cells.length > 0 ? cells : null;
};

// 分隔行单元格：`:?-+:?`（对齐冒号可省略，横线至少一条）。
const isDelimiterCell = (cell) => {
  let core = cell;
  if (core.startsWith(":")) core = core.slice(1);
  if (core.endsWith(":")) core = core.slice(0, -1);
  return core.length > 0 && [...core].every((ch) => ch === "-");
};

// 有序列表标记：最多 9 位数字＋`.`／`)`＋一个空格；返回标记文本与剩余正文。
const orderedMarker = (trimmed) => {
  let digits = 0;
  while (digits < trimmed.length && trimmed[digits] >= "0" && trimmed[digits] <= "9") {
    digits += 1;
  }
  if (digits === 0 || digits > 9) return null;
  const sep = trimmed[digits];
  if ((sep !== "." && sep !== ")") || trimmed[digits + 1] !== " ") return null;
  return {
    marker: `${trimmed.slice(0, digits + 1)} `,
    rest: trimmed.slice(digits + 2),
  };
};

// 表格单元格投影：每格一行内段；不足按空串补齐，多余截断（保持列数一致）。
const tableCells = (cells, columns) => {
  const out = [];
  for (let index = 0; index < columns; index += 1) {
    out.push(inlineSegs(cells[index] ?? ""));
  }
  return out;
};

// 标题标记：行首 1—6 个 `#` 后跟空格。
const headingHashes = (trimmed) => {
  let hashes = 0;
  while (hashes < trimmed.length && trimmed[hashes] === "#") {
    hashes += 1;
  }
  if (hashes >= 1 && hashes <= 6 && trimmed[hashes] === " ") return hashes;
  return 0;
};

// 代码块语法高亮（z.M.087 残余／Check 518；无第三方依赖，ADR-014）。
// 仅按行扫描，支持 rust/js/python/bash/json/toml/sql/c 的关键字、字符串、注释与数字；
// 未识别语言或行内语法按普通文本呈现（显式口径，不伪造完整高亮）。
const CODE_KEYWORDS = {
  rust: new Set(["fn","let","mut","const","pub","use","mod","struct","enum","impl","trait","match","if","else","for","while","loop","return","true","false","Some","None","Ok","Err","async","await","crate","self","super","type","where","break","continue","move","ref","dyn","static","extern"]),
  js: new Set(["function","const","let","var","if","else","for","while","return","true","false","null","undefined","import","export","default","class","new","this","async","await","try","catch","throw","switch","case","break","continue"]),
  python: new Set(["def","class","if","elif","else","for","while","return","True","False","None","import","from","as","try","except","finally","with","lambda","pass","break","continue","and","or","not","in","is","async","await","yield"]),
  bash: new Set(["if","then","else","fi","for","do","done","case","esac","while","function","export","local","return","echo","exit"]),
  sql: new Set(["SELECT","FROM","WHERE","AND","OR","INSERT","INTO","VALUES","UPDATE","SET","DELETE","CREATE","TABLE","INDEX","JOIN","LEFT","RIGHT","INNER","OUTER","ON","GROUP","BY","ORDER","HAVING","LIMIT","OFFSET","AS","DISTINCT","COUNT","SUM","AVG","MAX","MIN"]),
  toml: new Set(["true","false"]),
  json: new Set(["true","false","null"]),
  c: new Set(["int","char","void","float","double","if","else","for","while","return","struct","typedef","const","static","extern","sizeof","NULL","true","false"]),
};

const CODE_COMMENT_PREFIX = {
  rust: "//",
  js: "//",
  python: "#",
  bash: "#",
  sql: "--",
  c: "//",
};

function highlightCodeLine(line, lang) {
  const normalized = lang === "json" ? "json" : (lang.startsWith("j") ? "js" : lang);
  const keywords = CODE_KEYWORDS[normalized] || null;
  const commentPrefix = CODE_COMMENT_PREFIX[normalized];
  const tokens = [];
  let i = 0;
  const n = line.length;
  const trimmed = line.trimStart();
  if (commentPrefix && trimmed.startsWith(commentPrefix)) {
    return [{ cls: "comment", text: line }];
  }
  while (i < n) {
    const ch = line[i];
    if (ch === '"' || ch === "'" || ch === "`") {
      const quote = ch;
      let j = i + 1;
      let buf = quote;
      while (j < n) {
        const c = line[j];
        buf += c;
        if (c === "\\" && j + 1 < n) {
          buf += line[j + 1];
          j += 2;
          continue;
        }
        j += 1;
        if (c === quote) break;
      }
      tokens.push({ cls: "string", text: buf });
      i = j;
      continue;
    }
    if (commentPrefix && line.startsWith(commentPrefix, i)) {
      tokens.push({ cls: "comment", text: line.slice(i) });
      i = n;
      continue;
    }
    if (/[0-9]/.test(ch) && (i === 0 || !/[A-Za-z0-9_]/.test(line[i - 1]))) {
      let j = i;
      while (j < n && /[0-9.]/.test(line[j])) j += 1;
      tokens.push({ cls: "number", text: line.slice(i, j) });
      i = j;
      continue;
    }
    if (/[A-Za-z_]/.test(ch)) {
      let j = i;
      while (j < n && /[A-Za-z0-9_]/.test(line[j])) j += 1;
      const word = line.slice(i, j);
      const cls = keywords && keywords.has(word) ? "keyword" : null;
      tokens.push({ cls, text: word });
      i = j;
      continue;
    }
    tokens.push({ cls: null, text: ch });
    i += 1;
  }
  return tokens;
}

// 把正文投影为行列表；空行保留为空 Text 行（与 GUI 一致，保持结构）。
export const projectMarkdown = (text) => {
  const source = String(text ?? "").split("\n");
  const lines = [];
  let inFence = false;
  let fenceLang = "";
  let index = 0;
  while (index < source.length) {
    const raw = source[index];
    const fenceMatch = raw.trimStart().match(/^```(\w*)/);
    if (fenceMatch) {
      inFence = !inFence;
      if (inFence) fenceLang = (fenceMatch[1] || "").toLowerCase();
      else fenceLang = "";
      index += 1;
      continue;
    }
    if (inFence) {
      lines.push({ kind: "code", lang: fenceLang, segs: [{ code: true, url: null, strike: false, image: false, alt: "", text: raw }] });
      index += 1;
      continue;
    }
    const trimmed = raw.trimStart();
    const header = index + 1 < source.length ? splitTableRow(raw) : null;
    const delimiter = header ? splitTableRow(source[index + 1]) : null;
    if (
      header &&
      delimiter &&
      header.length === delimiter.length &&
      delimiter.every(isDelimiterCell)
    ) {
      const columns = header.length;
      lines.push({ kind: "table-header", cells: tableCells(header, columns) });
      index += 2;
      while (index < source.length) {
        const row = source[index];
        const rowTrimmed = row.trimStart();
        if (rowTrimmed.startsWith("```") || !rowTrimmed.startsWith("|")) break;
        const cells = splitTableRow(row);
        if (!cells) break;
        lines.push({ kind: "table-row", cells: tableCells(cells, columns) });
        index += 1;
      }
      continue;
    }
    const hashes = headingHashes(trimmed);
    if (hashes >= 1) {
      lines.push({
        kind: "heading",
        segs: inlineSegs(trimmed.slice(hashes).trimStart()),
      });
      index += 1;
      continue;
    }
    if (trimmed.startsWith("- ") || trimmed.startsWith("* ")) {
      lines.push({ kind: "bullet", segs: inlineSegs(trimmed.slice(2)) });
      index += 1;
      continue;
    }
    const ordered = orderedMarker(trimmed);
    if (ordered) {
      lines.push({
        kind: "ordered",
        segs: [
          { code: false, url: null, strike: false, text: ordered.marker },
          ...inlineSegs(ordered.rest),
        ],
      });
      index += 1;
      continue;
    }
    if (trimmed.startsWith(">")) {
      const rest = trimmed.slice(1);
      lines.push({
        kind: "quote",
        segs: inlineSegs(rest.startsWith(" ") ? rest.slice(1) : rest),
      });
      index += 1;
      continue;
    }
    const imageMatch = trimmed.match(/^!\[([^\]]*)\]\(([^)]+)\)$/);
    if (imageMatch) {
      const url = safeImageUrl(imageMatch[2]);
      if (url) {
        lines.push({ kind: "image", alt: imageMatch[1], url });
        index += 1;
        continue;
      }
    }
    lines.push({ kind: "text", segs: inlineSegs(raw) });
    index += 1;
  }
  return lines;
};

// 行内段追加到节点（只经 createElement／textContent；`<del>` 承载删除线；
// 图片只允许安全地址并惰性加载）。
const appendInline = (node, segs) => {
  for (const seg of segs) {
    let target = node;
    if (seg.strike) {
      const del = document.createElement("del");
      node.appendChild(del);
      target = del;
    }
    if (seg.image && seg.url) {
      const img = document.createElement("img");
      img.className = "proj-md__img";
      img.setAttribute("src", seg.url);
      img.setAttribute("alt", seg.alt ?? "");
      img.setAttribute("loading", "lazy");
      target.appendChild(img);
      continue;
    }
    if (seg.code) {
      const code = document.createElement("code");
      code.textContent = seg.text;
      target.appendChild(code);
    } else if (seg.url) {
      const link = document.createElement("a");
      link.className = "proj-md__link";
      link.setAttribute("href", seg.url);
      link.setAttribute("target", "_blank");
      link.setAttribute("rel", "noopener noreferrer");
      link.textContent = seg.text;
      target.appendChild(link);
    } else {
      target.appendChild(document.createTextNode(seg.text));
    }
  }
};

// 投影为 DOM 片段；调用方决定挂载位置。bullet 加显式“• ”前缀，heading 由 CSS 加权；
// 引用块用 blockquote，表格输出 table／thead／tbody，图片输出 img（惰性加载）。
// 链接段渲染为 `a.proj-md__link`（新标签打开，noopener／noreferrer）；右键菜单由
// chat.js 委托监听（本模块不承担交互）。
export const markdownNodes = (text) => {
  const fragment = document.createDocumentFragment();
  const lines = projectMarkdown(text);
  let index = 0;
  while (index < lines.length) {
    const line = lines[index];
    if (line.kind === "table-header") {
      const table = document.createElement("table");
      table.className = "proj-md proj-md--table";
      const thead = document.createElement("thead");
      const headRow = document.createElement("tr");
      for (const cell of line.cells) {
        const th = document.createElement("th");
        appendInline(th, cell);
        headRow.appendChild(th);
      }
      thead.appendChild(headRow);
      table.appendChild(thead);
      const tbody = document.createElement("tbody");
      let next = index + 1;
      while (next < lines.length && lines[next].kind === "table-row") {
        const tr = document.createElement("tr");
        for (const cell of lines[next].cells) {
          const td = document.createElement("td");
          appendInline(td, cell);
          tr.appendChild(td);
        }
        tbody.appendChild(tr);
        next += 1;
      }
      if (tbody.childNodes.length > 0) table.appendChild(tbody);
      fragment.appendChild(table);
      index = next;
      continue;
    }
    if (line.kind === "image") {
      // 相邻的纯图片块合并为一个画廊（上游 `markdown-image.tsx`：≥2 张相邻图片）。
      const run = [];
      let next = index;
      while (next < lines.length && lines[next].kind === "image") {
        run.push(lines[next]);
        next += 1;
      }
      if (run.length >= 2) {
        const gallery = document.createElement("div");
        gallery.className = "proj-md proj-md--gallery";
        for (const item of run) {
          const img = document.createElement("img");
          img.className = "proj-md__img";
          img.setAttribute("src", item.url);
          img.setAttribute("alt", item.alt ?? "");
          img.setAttribute("loading", "lazy");
          gallery.appendChild(img);
        }
        fragment.appendChild(gallery);
      } else {
        const img = document.createElement("img");
        img.className = "proj-md proj-md--image";
        img.setAttribute("src", line.url);
        img.setAttribute("alt", line.alt ?? "");
        img.setAttribute("loading", "lazy");
        fragment.appendChild(img);
      }
      index = next;
      continue;
    }
    let tag = "p";
    if (line.kind === "code") tag = "pre";
    else if (line.kind === "quote") tag = "blockquote";
    const node = document.createElement(tag);
    node.className = `proj-md proj-md--${line.kind}`;
    if (line.kind === "bullet") {
      node.appendChild(document.createTextNode("• "));
    }
    if (line.kind === "code") {
      const raw = line.segs && line.segs[0] ? (line.segs[0].text ?? "") : "";
      const tokens = highlightCodeLine(raw, line.lang || "");
      if (tokens.length === 0) {
        node.appendChild(document.createTextNode(raw));
      } else {
        for (const token of tokens) {
          if (token.cls) {
            const span = document.createElement("span");
            span.className = `proj-md__code--${token.cls}`;
            span.textContent = token.text;
            node.appendChild(span);
          } else {
            node.appendChild(document.createTextNode(token.text));
          }
        }
      }
    } else {
      appendInline(node, line.segs ?? []);
    }
    fragment.appendChild(node);
    index += 1;
  }
  return fragment;
};
