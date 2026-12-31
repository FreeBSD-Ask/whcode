// 对话页（T251/FR-742）：原生 ESM，无构建链、无框架。
//
// 三条通道，职责分开：
// ① 历史：服务端直出（chat.html）——无 JS 时只读可读（渐进增强的底线）；
// ② 投影事实源（G1-01／FR-810）：`ProjectionStore` 消费快照＋resume／delta，渲染投影行
//    （turn 头／用户输入／assistant 正文／工具调用／交付物／时间线标记），状态只由投影裁决；
// ③ 实时尾：turn 期间经 `/ws` 接收 `llm.chunk`，按 `session` 归属后追加到临时尾。
// 发送仍走 `POST /api/llm/run`（同步等待完成，与 CUI/TUI 同语义）——WS 只承担呈现，
// 不改变完成信封；无 JavaScript 时历史仍完整可读（chat.html 的 noscript）。
//
// 认证约束（ADR-023／ADR-058 §3.3）：浏览器无法给 WebSocket 握手附加
// `Authorization` 头，且 token 禁止经 URL 传递。认证部署下 `/ws` 会被拒绝，
// 此时静默回落为“发送后重拉投影”，不伪造实时，也不把失败当成功。
import {
  ProjectionStore,
  ApplyOutcome,
  needsResync,
  turnStateKey,
} from "./projection.js";
import { markdownNodes } from "./markdown.js";
const viewport = document.getElementById("conversation-viewport");
const timeline = document.getElementById("chat-history");
const form = document.getElementById("chat-form");
const retryButton = document.getElementById("chat-retry");
if (retryButton) {
  retryButton.addEventListener("click", () => {
    const lastUser = [...projection.rows].reverse().find((row) => row.kind === "user_input");
    const text = lastUser && typeof lastUser.text === "string" ? lastUser.text.trim() : "";
    if (!text) return;
    const promptInput = document.getElementById("chat-prompt");
    if (promptInput) promptInput.value = text;
    form.requestSubmit();
  });
}
const sideButton = document.getElementById("chat-side");
if (sideButton) {
  sideButton.addEventListener("click", async () => {
    if (!session) return;
    const base = projection.base();
    const atSeq = base ? base.seq : 0;
    try {
      const response = await fetch("/api/sessions/fork", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ session, at_seq: atSeq, title: "辅助对话" }),
      });
      const body = await response.json().catch(() => ({}));
      if (!response.ok) {
        status.textContent = body.message ?? `HTTP ${response.status}`;
        return;
      }
      const child = body.session && body.session.id ? body.session.id : body.session;
      if (child) window.open(`/chat?session=${encodeURIComponent(child)}`, "_blank");
    } catch (error) {
      status.textContent = error.message;
    }
  });
}
const status = document.getElementById("chat-status");
// 错误横幅（z.M.079／FR-812）：pane-local 关闭状态，不写库；指纹由 session、error code、
// 时间与 message 组合，当前 pane 只保留最近 20 个 dismissed 指纹。
const errorBanner = document.getElementById("chat-error-banner");
const errorBannerText = document.getElementById("chat-error-banner-text");
const errorBannerDismiss = document.getElementById("chat-error-banner-dismiss");
let dismissedErrorKeys = [];
const MAX_DISMISSED_ERRORS = 20;
const showErrorBanner = (code, message) => {
  if (!errorBanner || !errorBannerText) return;
  const text = String(message ?? "");
  const key = [session, String(code ?? "error"), String(Date.now()), text].join("\u001f");
  if (dismissedErrorKeys.includes(key)) return;
  errorBannerText.textContent = `${t("gui.op.error", "操作失败")}: ${text}`;
  errorBanner.dataset.key = key;
  errorBanner.hidden = false;
  syncChatEmpty();
};
const dismissErrorBanner = () => {
  if (!errorBanner) return;
  const key = errorBanner.dataset.key;
  if (key && !dismissedErrorKeys.includes(key)) {
    dismissedErrorKeys = [
      ...dismissedErrorKeys.slice(-(MAX_DISMISSED_ERRORS - 1)),
      key,
    ];
  }
  errorBanner.hidden = true;
  errorBanner.dataset.key = "";
  syncChatEmpty();
};
errorBannerDismiss?.addEventListener("click", dismissErrorBanner);
// 空态问候与建议提示（z.M.096／FR-812）：本地小时分六段；建议只预填 Composer。
const chatEmpty = document.getElementById("chat-empty");
const chatEmptyGreeting = document.getElementById("chat-empty-greeting");
const chatEmptySuggestions = document.getElementById("chat-empty-suggestions");
const chatEmptyResult = document.getElementById("chat-empty-result");
const GREETING_KEYS = [
  "gui.chat.greeting.early",
  "gui.chat.greeting.morning",
  "gui.chat.greeting.noon",
  "gui.chat.greeting.afternoon",
  "gui.chat.greeting.evening",
  "gui.chat.greeting.late",
];
const SUGGESTION_KEYS = [
  "gui.chat.suggest.explain",
  "gui.chat.suggest.fix_tests",
  "gui.chat.suggest.review_changes",
];
const greetingKeyForHour = (hour) => {
  if (hour >= 5 && hour <= 8) return GREETING_KEYS[0];
  if (hour >= 9 && hour <= 11) return GREETING_KEYS[1];
  if (hour >= 12 && hour <= 13) return GREETING_KEYS[2];
  if (hour >= 14 && hour <= 17) return GREETING_KEYS[3];
  if (hour >= 18 && hour <= 22) return GREETING_KEYS[4];
  return GREETING_KEYS[5];
};
const renderChatEmpty = () => {
  if (!chatEmpty || !chatEmptyGreeting || !chatEmptySuggestions) return;
  chatEmptyGreeting.textContent = t(greetingKeyForHour(new Date().getHours()), "");
  chatEmptySuggestions.replaceChildren();
  for (const key of SUGGESTION_KEYS) {
    const item = document.createElement("li");
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = t(key, "");
    button.addEventListener("click", () => {
      const promptInput = document.getElementById("chat-prompt");
      if (!promptInput) return;
      promptInput.value = t(key, "");
      promptInput.focus();
    });
    item.appendChild(button);
    chatEmptySuggestions.appendChild(item);
  }
};
const syncChatEmpty = () => {
  if (!chatEmpty) return;
  const empty = projection.rows.length === 0;
  // 任务空结果态（上游 `task-empty-result-state`）：已绑定会话、投影已就绪、无消息、
  // 无可见错误、且不在运行阶段时，只说明本轮没有生成可展示内容；新建草稿（无 session）
  // 仍展示欢迎空态。
  const emptyResult = Boolean(session)
    && empty
    && projectionReady
    && !running
    && errorBanner?.hidden !== false;
  chatEmpty.hidden = !empty;
  if (chatEmptyGreeting) chatEmptyGreeting.hidden = emptyResult;
  if (chatEmptySuggestions) chatEmptySuggestions.hidden = emptyResult;
  if (chatEmptyResult) chatEmptyResult.hidden = !emptyResult;
  if (empty && !emptyResult) renderChatEmpty();
};
const tools = document.getElementById("tool-cards");
const approvals = document.getElementById("approval-list");
const approvalStatus = document.getElementById("approval-status");
const session = new URLSearchParams(location.search).get("session") ?? "";

// 同源 API 地址构造（SonarCloud jssecurity:S8476）：路径固定，参数走
// URLSearchParams，并显式校验 origin 未被拼入查询参数的输入改变。
const apiUrl = (path, params = {}) => {
  if (!path.startsWith("/api/")) {
    throw new Error("只允许同源 API 路径");
  }
  const url = new URL(path, window.location.origin);
  if (url.origin !== window.location.origin) {
    throw new Error("跨源请求被拒绝");
  }
  for (const [key, value] of Object.entries(params)) {
    const text = String(value);
    if (!/^[A-Za-z0-9_.-]{1,128}$/.test(text)) {
      throw new Error("非法查询参数");
    }
    url.searchParams.set(key, text);
  }
  return url;
};
const providerSelect = document.getElementById("chat-provider");

// 客户端安装身份（z.A.001／FR-810，设计卡决策 3）：首装生成、存 localStorage、跨连接持久；
// 与连接级 `ClientId` 无关，不参与鉴权与路由。只随请求体显式携带，**不**由服务端代填。
// 取值约束与服务端 `InputClientId` 同口径（≤128 字节、ASCII 字母数字与 `._:-`）；
// 存储不可用（隐私模式／配额满）时退回本页内存值——同一页面内稳定，不伪造跨会话持久。
const CLIENT_ID_KEY = "whcode-input-client-id";
const CLIENT_ID_PATTERN = /^[A-Za-z0-9._:-]{1,128}$/;
const clientIdentity = (() => {
  const generate = () => {
    const bytes = new Uint8Array(16);
    crypto.getRandomValues(bytes);
    return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  };
  try {
    const stored = localStorage.getItem(CLIENT_ID_KEY);
    if (stored !== null && CLIENT_ID_PATTERN.test(stored)) return { id: stored, persisted: true };
    const fresh = generate();
    localStorage.setItem(CLIENT_ID_KEY, fresh);
    return { id: fresh, persisted: true };
  } catch {
    // 存储不可用：本页内存内稳定，明确标记未持久（不谎报跨会话身份）。
    return { id: generate(), persisted: false };
  }
})();
const providerFree = document.getElementById("chat-provider-free");
const modelSelect = document.getElementById("chat-model");
const thinkingSelect = document.getElementById("chat-thinking");
const thinkingControl = document.getElementById("chat-thinking-control");
const thinkingLadder = document.getElementById("chat-thinking-ladder");
const modelBadge = document.getElementById("chat-model-badge");

// 文本层（FR-615）：与首页共用 `/api/i18n`；缺失键回退中文静态文案（不显示键名）。
const texts = {};
const t = (key, fallback, args = {}) => {
  let text = typeof texts[key] === "string" ? texts[key] : fallback;
  for (const [name, value] of Object.entries(args)) {
    text = text.split(`{${name}}`).join(String(value));
  }
  return text;
};

const loadTexts = async () => {
  try {
    const response = await fetch("/api/i18n");
    if (!response.ok) return;
    const payload = await response.json();
    Object.assign(texts, payload.entries ?? {});
    for (const node of document.querySelectorAll("[data-i18n]")) {
      const value = texts[node.dataset.i18n];
      if (value) node.textContent = value;
    }
    // 两态开关按当前勾选状态重取文案（初始静态文案可能已被上一行覆盖）。
    syncToolSearchLabel();
    syncPromptPlaceholder();
    syncThinkingControl();
    // `/` 候选面板按新文案重渲染（动态节点在构建时取 t()）。
    if (!slashPanel.hidden) updateSlashPanel();
    // 文本层到达后按新文案重渲染投影行与轮次导航（动态节点在构建时取 t()）。
    if (projection.rows.length > 0) renderProjection();
  } catch {
    // 文本层失败不阻断对话：静态中文兜底。
  }
};

// 实时尾：JS 动态创建，避免无 JS 时出现空节点（DOM 预算口径）。
const live = document.createElement("div");
live.id = "chat-live";
live.hidden = true;
live.setAttribute("aria-live", "polite");
timeline.appendChild(live);

const LIVE_LIMIT = 20_000;

// 底部跟随（FR-811）：只有用户原本贴近底部时才跟随，避免打断向上翻阅。
const isNearBottom = () =>
  viewport.scrollHeight - viewport.scrollTop - viewport.clientHeight < 48;

const scrollBottomButton = document.getElementById("scroll-bottom");
if (scrollBottomButton) {
  scrollBottomButton.addEventListener("click", () => { viewport.scrollTop = viewport.scrollHeight; });
  const syncScrollBottom = () => { scrollBottomButton.hidden = isNearBottom(); };
  viewport.addEventListener("scroll", syncScrollBottom, { passive: true });
  syncScrollBottom();
}

const resetLive = () => {
  live.textContent = "";
  live.hidden = true;
};

const appendChunk = (text) => {
  if (!text) return;
  const follow = isNearBottom();
  live.hidden = false;
  // 有界：只保留尾部窗口，长回答不无限增长文本节点。
  live.textContent = (live.textContent + text).slice(-LIVE_LIMIT);
  if (follow) viewport.scrollTop = viewport.scrollHeight;
};

// ── 投影事实源（G1-01／FR-810）────────────────────────────────────────────
// 投影行是会话结构的事实源：turn 头、用户输入、assistant 正文、工具调用、交付物、
// 时间线标记。turn 状态只由投影裁决——G1-03 负极性：没有 TurnFinished 时投影行仍是
// `running`，界面绝不显示“完成”，也不从消息正文推导 turn 边界。
// 无 JS 时服务端直出历史仍在（chat.html 的 noscript），本模块只做渐进增强。
const projection = new ProjectionStore();
let projectionReady = false;
const projectionRoot = document.getElementById("chat-projection");
const projectionNote = document.getElementById("chat-projection-note");
const rail = document.getElementById("chat-rail");

// z.M.087 残余／Check 518：表格工具条（复制为 Markdown／下载 CSV）。
// 只在投影渲染后幂等追加，不修改 markdown.js 的纯投影职责（markdown.js 禁止交互）。
const tableToMarkdown = (table) => {
  const rows = [];
  for (const tr of table.querySelectorAll("tr")) {
    const cells = Array.from(tr.querySelectorAll("th, td")).map((cell) => (cell.textContent || "").trim());
    rows.push(`| ${cells.join(" | ")} |`);
  }
  return rows.join("\n");
};

const tableToCsv = (table) => {
  const rows = [];
  for (const tr of table.querySelectorAll("tr")) {
    const cells = Array.from(tr.querySelectorAll("th, td")).map((cell) => {
      const value = (cell.textContent || "").trim().replace(/"/g, '""');
      return `"${value}"`;
    });
    rows.push(cells.join(","));
  }
  return rows.join("\n");
};

const decorateTables = () => {
  if (!projectionRoot) return;
  for (const table of projectionRoot.querySelectorAll(".proj-md--table")) {
    if (table.dataset.decorated === "1") continue;
    table.dataset.decorated = "1";
    const toolbar = document.createElement("div");
    toolbar.className = "proj-md__table-toolbar";
    const copyBtn = document.createElement("button");
    copyBtn.type = "button";
    copyBtn.textContent = "复制";
    copyBtn.addEventListener("click", () => {
      const md = tableToMarkdown(table);
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(md).catch(() => {});
      }
    });
    const downloadBtn = document.createElement("button");
    downloadBtn.type = "button";
    downloadBtn.textContent = "下载 CSV";
    downloadBtn.addEventListener("click", () => {
      const csv = tableToCsv(table);
      const blob = new Blob([csv], { type: "text/csv" });
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement("a");
      anchor.href = url;
      anchor.download = "table.csv";
      anchor.click();
      URL.revokeObjectURL(url);
    });
    toolbar.appendChild(copyBtn);
    toolbar.appendChild(downloadBtn);
    table.parentNode.insertBefore(toolbar, table);
  }
};

// 服务端直出的只读历史（`[data-role=entry]`）在投影接管后让位，避免重复渲染；
// 投影为空时不清理——保留服务端内容（正确的空 vs 读取缺失由服务端显式区分）。
const clearServerHistory = () => {
  timeline.querySelectorAll("[data-role=entry]").forEach((node) => node.remove());
};

// 编辑态（T464／FR-834）：点击“编辑”后记下回退边界，下一次发送先执行
// `POST /api/rewind` 再走原有发送；改触发一次即消费，不常驻。
let editPlan = null;

async function armEdit(messageId) {
  const response = await fetch(apiUrl("/api/chat/edit"), {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ session, message: messageId }),
  });
  const payload = await response.json();
  if (!response.ok) {
    throw new Error(payload.message ?? payload.error?.message ?? response.status);
  }
  editPlan = {
    messageId,
    rewindToSeq: payload.rewind_to_seq,
    originalKind: payload.original_kind ?? null,
  };
  document.getElementById("chat-prompt").value = payload.draft ?? "";
  status.textContent = t("web.chat.edit_armed", "编辑 {message}：发送时先回退到 {seq}", {
    message: messageId,
    seq: payload.rewind_to_seq,
  });
}

const projectionRowNode = (row) => {
  switch (row.kind) {
    case "turn_header": {
      const header = document.createElement("section");
      header.className = "proj-turn";
      header.dataset.state = row.state ?? "unknown";
      const label = document.createElement("span");
      label.className = "proj-turn__state";
      label.textContent = t(turnStateKey(row.state), row.state ?? "unknown");
      header.appendChild(label);
      return header;
    }
    case "user_input": {
      const line = document.createElement("p");
      line.className = `proj-entry proj-entry--${row.kind}`;
      const tag = document.createElement("strong");
      tag.textContent = `[${t("web.projection.role_user", "用户")}] `;
      line.appendChild(tag);
      line.appendChild(document.createTextNode(row.text ?? ""));
      // 编辑重发的来源标记（v7／z.A.001）：replacement_kind 存在即来自编辑替换，
      // 普通发送不携带该字段（不伪造编辑来源）。
      if (row.replacement_kind) {
        const edited = document.createElement("span");
        edited.className = "proj-edited";
        edited.textContent = t("web.projection.edited", "已编辑");
        line.appendChild(edited);
      }
      // z.M.108／FR-833：已发送行的附件落点——只读 chips（名称＋类型），正文仍为纯文本；
      // 无附件不渲染（不把空数组当“无附件证据”展示）。
      if (Array.isArray(row.attachments) && row.attachments.length > 0) {
        const list = document.createElement("span");
        list.className = "proj-attachments";
        for (const item of row.attachments) {
          const chip = document.createElement("span");
          chip.className = "proj-attachment";
          chip.dataset.kind = item.kind ?? "file";
          chip.textContent = item.name ?? "";
          chip.title = item.kind ?? "file";
          list.appendChild(chip);
        }
        line.appendChild(list);
      }
      // 行操作（z.M.109／FR-834）：用户行按纯文本呈现，提供复制与编辑入口；
      // 编辑入口只有投影标记 can_edit 的最后一条用户输入出现按钮，点击取回退计划，
      // 发送时先 rewind 到计划边界再发。
      const actions = document.createElement("span");
      actions.className = "proj-entry__actions";
      const copy = document.createElement("button");
      copy.type = "button";
      copy.className = "proj-copy";
      copy.textContent = t("web.chat.copy", "复制");
      copy.disabled = (row.text ?? "").length === 0;
      copy.addEventListener("click", () => {
        void copyUserMessage(row.text ?? "", copy);
      });
      actions.appendChild(copy);
      if (row.can_edit) {
        const edit = document.createElement("button");
        edit.type = "button";
        edit.className = "proj-edit";
        edit.textContent = t("web.chat.edit", "编辑");
        edit.addEventListener("click", () => {
          armEdit(row.message_id).catch((error) => {
            status.textContent = t("web.chat.edit_failed", "编辑不可用：{error}", {
              error: error.message,
            });
          });
        });
        actions.appendChild(edit);
      }
      line.appendChild(actions);
      return line;
    }
    case "assistant_text": {
      const line = document.createElement("div");
      line.className = `proj-entry proj-entry--${row.kind}`;
      const tag = document.createElement("strong");
      tag.textContent = `[${t("web.projection.role_assistant", "助手")}] `;
      line.appendChild(tag);
      // 正文走 markdown 最小集（T446／FR-817）；节点由 textContent 构造，不拼 HTML 字符串。
      line.appendChild(markdownNodes(row.text ?? ""));
      return line;
    }
    case "tool_call": {
      const line = document.createElement("p");
      line.className = "proj-tool";
      line.dataset.state = row.state ?? "unknown";
      const name = document.createElement("strong");
      name.textContent = row.tool_name ?? "?";
      const state = document.createElement("span");
      state.className = "proj-tool__state";
      let detail = row.state ?? "?";
      if (row.error_code) detail += ` · ${row.error_code}`;
      if (row.duration_ms != null) detail += ` · ${row.duration_ms}ms`;
      // v6（z.B.011／FR-727）：投影行携带工具正文；折叠空白并限长，保持单行紧凑。
      if (typeof row.output_text === "string" && row.output_text.length > 0) {
        const flat = row.output_text.replace(/\s+/g, " ").trim();
        if (flat) {
          detail += ` · ${flat.slice(0, 120)}`;
          if (flat.length > 120) detail += "…";
        }
      }
      state.textContent = detail;
      line.append(name, state);
      return line;
    }
    case "artifact": {
      const line = document.createElement("p");
      line.className = "proj-artifact";
      line.textContent = row.path ?? "";
      return line;
    }
    case "timeline_marker": {
      const line = document.createElement("p");
      line.className = "proj-marker";
      line.dataset.marker = row.marker ?? "";
      line.textContent = row.detail
        ? `${row.marker}: ${row.detail}`
        : (row.marker ?? "");
      return line;
    }
    default:
      return document.createComment("unknown projection row");
  }
};

// ── 消息正文链接右键菜单（z.M.135／FR-812）──────────────────────────────────
// 只挂在投影正文的 `a.proj-md__link` 上（预览卡片与文件链接不在本期范围）。
// 菜单分组与上游一致：打开组 → 分隔线 → 复制组；上游的“在 ZCode 中打开”调用
// 桌面内置浏览器，本仓无内嵌浏览器引擎（ADR-026 铁律、LIC-017），不伪造该入口，
// 只保留“在浏览器中打开”与“复制链接”。
// 键盘：Esc 关闭、方向键在菜单项间移动、Enter／Space 激活（原生 button）；弹出时
// 聚焦首项并把容器夹在视口内（窄屏不越界）。剪贴板不可用或写入失败只落 UI 警告，
// 不产生未处理的 Promise rejection。
let linkMenu = null;
let linkMenuReturnFocus = null;

const linkMenuItems = () => (linkMenu ? [...linkMenu.querySelectorAll('[role="menuitem"]')] : []);

const closeLinkMenu = () => {
  if (linkMenu) {
    linkMenu.remove();
    linkMenu = null;
  }
  if (linkMenuReturnFocus) {
    const trigger = linkMenuReturnFocus;
    linkMenuReturnFocus = null;
    if (trigger.isConnected) trigger.focus();
  }
};

const copyLink = async (url) => {
  try {
    if (!navigator.clipboard || typeof navigator.clipboard.writeText !== "function") {
      throw new Error("clipboard unavailable");
    }
    await navigator.clipboard.writeText(url);
    status.textContent = t("web.link_menu.copied", "已复制链接");
  } catch {
    // 剪贴板不可用或写入被拒绝：只落 UI 警告，不产生未处理的 Promise rejection。
    status.textContent = t("web.link_menu.copy_failed", "复制链接失败：剪贴板不可用");
  }
};

// 用户行复制（z.M.109／FR-834）：纯文本整行写入剪贴板；成功 1200ms 内按钮显示“已复制”，
// 失败只落 status 文案。上游同行为为 1200ms 打勾态。
let copyResetTimer = null;
const copyUserMessage = async (text, button) => {
  try {
    if (!text || !navigator.clipboard || typeof navigator.clipboard.writeText !== "function") {
      throw new Error("clipboard unavailable");
    }
    await navigator.clipboard.writeText(text);
    status.textContent = t("web.chat.copied", "已复制");
    if (button) {
      button.textContent = t("web.chat.copied", "已复制");
      if (copyResetTimer !== null) window.clearTimeout(copyResetTimer);
      copyResetTimer = window.setTimeout(() => {
        copyResetTimer = null;
        if (button.isConnected) button.textContent = t("web.chat.copy", "复制");
      }, 1_200);
    }
  } catch {
    // 剪贴板不可用或写入被拒绝：只落 UI 警告，不产生未处理的 Promise rejection。
    status.textContent = t("web.chat.copy_failed", "复制失败：剪贴板不可用");
  }
};

const showLinkMenu = (url, x, y, trigger) => {
  if (linkMenu) {
    linkMenu.remove();
    linkMenu = null;
  }
  linkMenuReturnFocus = trigger ?? null;
  const menu = document.createElement("div");
  menu.className = "ctx-menu";
  menu.dataset.contextMenu = "link";
  menu.setAttribute("role", "menu");
  menu.setAttribute("aria-label", t("web.link_menu.label", "链接菜单"));
  const item = (label, onSelect) => {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "ctx-menu__item";
    button.setAttribute("role", "menuitem");
    button.textContent = label;
    button.addEventListener("click", () => {
      onSelect();
      closeLinkMenu();
    });
    return button;
  };
  menu.appendChild(
    item(t("web.link_menu.open_browser", "在浏览器中打开"), () => {
      window.open(url, "_blank", "noopener,noreferrer");
    })
  );
  const separator = document.createElement("div");
  separator.className = "ctx-menu__sep";
  separator.setAttribute("role", "separator");
  menu.appendChild(separator);
  menu.appendChild(
    item(t("web.link_menu.copy", "复制链接"), () => {
      void copyLink(url);
    })
  );
  document.body.appendChild(menu);
  // 挂载后按实际尺寸夹到视口内（窄屏右侧／底部不越界）。
  const bounds = menu.getBoundingClientRect();
  const margin = 4;
  const left = Math.max(margin, Math.min(x, window.innerWidth - bounds.width - margin));
  const top = Math.max(margin, Math.min(y, window.innerHeight - bounds.height - margin));
  menu.style.left = `${left}px`;
  menu.style.top = `${top}px`;
  linkMenu = menu;
  const items = linkMenuItems();
  if (items.length > 0) items[0].focus();
};

timeline.addEventListener("contextmenu", (event) => {
  const target =
    event.target instanceof Element ? event.target.closest("a.proj-md__link") : null;
  if (!target) return;
  const url = target.getAttribute("href") ?? "";
  if (!/^https?:\/\//.test(url)) return;
  event.preventDefault();
  // 键盘触发（Shift+F10／菜单键）时坐标常为 0：退到链接下方定位。
  let x = event.clientX;
  let y = event.clientY;
  if (x === 0 && y === 0) {
    const rect = target.getBoundingClientRect();
    x = rect.left;
    y = rect.bottom;
  }
  showLinkMenu(url, x, y, target);
});

document.addEventListener("click", (event) => {
  if (linkMenu && !linkMenu.contains(event.target)) closeLinkMenu();
});
document.addEventListener("keydown", (event) => {
  if (!linkMenu) return;
  if (event.key === "Escape") {
    event.preventDefault();
    closeLinkMenu();
    return;
  }
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
  event.preventDefault();
  const items = linkMenuItems();
  if (items.length === 0) return;
  const index = items.indexOf(document.activeElement);
  const delta = event.key === "ArrowDown" ? 1 : -1;
  items[(index + delta + items.length) % items.length].focus();
});
window.addEventListener("resize", closeLinkMenu);
window.addEventListener("blur", closeLinkMenu);

// ── 轮次导航 rail（z.M.109／FR-834）──────────────────────────────────────────
// 按用户可见 query 顺序均匀堆叠的跳转条，与上游 conversation-turn-navigator 同语义：
// 目录只由投影 rows 派生，≥2 条 query 且具名 conversation 容器 ≥800px 才显示（低于阈值
// 由 CSS container query 隐藏且不预留正文占位）；悬停／聚焦显示两段提示——第一段该条
// query，第二段所属轮次回复摘要（空回复显“暂无回复”、进行中显“运行中”），点击按
// scrollIntoView 平滑滚动（prefers-reduced-motion 时瞬移）。只动画 transform、opacity、
// background-color；禁用 requestAnimationFrame（前端预算铁律），滚动监听只同步活动项。
const RAIL_TIP_LIMIT = 220;
const railQueriesData = [];
const railItems = [];
let railAnchors = [];
let railSignature = "";
let railTip = null;
let railStack = null;
let railPeak = -1;

const railReducedMotion = () =>
  typeof window.matchMedia === "function" &&
  window.matchMedia("(prefers-reduced-motion: reduce)").matches;

// 目录：每条 user_input 一行；同轮多条 query 共享所属轮次回复摘要；running 只强调同轮
// 最后一条 query（对齐上游 isRunning 口径）。摘要最多 RAIL_TIP_LIMIT 字（有界）。
const collectRailQueries = () => {
  const rows = projection.rows;
  const queries = [];
  let turnState = "unknown";
  let pending = [];
  const flushTurn = () => {
    pending.forEach((query, index) => {
      const isRunning = turnState === "running" && index === pending.length - 1;
      let reply = query.reply;
      if (!reply) {
        reply =
          turnState === "running"
            ? t("web.tool.running", "运行中")
            : t("web.rail.empty_reply", "暂无回复");
      }
      if (reply.length > RAIL_TIP_LIMIT) {
        reply = `${reply.slice(0, RAIL_TIP_LIMIT - 3).trimEnd()}…`;
      }
      queries.push({
        rowIndex: query.rowIndex,
        messageId: query.messageId,
        text: query.text,
        reply,
        isRunning,
      });
    });
    pending = [];
  };
  for (let index = 0; index < rows.length; index += 1) {
    const row = rows[index];
    if (!row) continue;
    if (row.kind === "turn_header") {
      flushTurn();
      turnState = row.state ?? "unknown";
    } else if (row.kind === "user_input") {
      pending.push({
        rowIndex: index,
        messageId: row.message_id ?? "",
        text: typeof row.text === "string" ? row.text : "",
        reply: "",
      });
    } else if (row.kind === "assistant_text" && pending.length > 0) {
      const flat =
        typeof row.text === "string"
          ? row.text.replace(/\s+/g, " ").trim()
          : "";
      if (flat) {
        for (const query of pending) {
          query.reply = query.reply ? `${query.reply} ${flat}` : flat;
        }
      }
    }
  }
  flushTurn();
  return queries;
};

const refreshRailAnchors = () => {
  railAnchors = projectionRoot
    ? Array.from(projectionRoot.querySelectorAll(".proj-entry--user_input"))
    : [];
};

const ensureRailTip = () => {
  if (railTip) return railTip;
  railTip = document.createElement("div");
  railTip.className = "query-rail__tip";
  railTip.setAttribute("role", "tooltip");
  railTip.hidden = true;
  const query = document.createElement("p");
  query.className = "query-rail__tip-query";
  const reply = document.createElement("p");
  reply.className = "query-rail__tip-reply";
  railTip.append(query, reply);
  document.body.appendChild(railTip);
  return railTip;
};

// HoverCard 两段提示：第一段该条 query（空时回退“用户”），第二段所属轮次回复摘要；
// 固定定位后按实际横条位置夹到视口内（窄屏右／底不越界）。
const showRailTip = (query, item) => {
  const tip = ensureRailTip();
  tip.querySelector(".query-rail__tip-query").textContent =
    query.text || t("web.projection.role_user", "用户");
  tip.querySelector(".query-rail__tip-reply").textContent = query.reply;
  tip.hidden = false;
  const rect = item.getBoundingClientRect();
  const bounds = tip.getBoundingClientRect();
  const margin = 8;
  const left = Math.min(rect.right + margin, window.innerWidth - bounds.width - margin);
  const top = Math.max(
    margin,
    Math.min(
      rect.top + rect.height / 2 - bounds.height / 2,
      window.innerHeight - bounds.height - margin,
    ),
  );
  tip.style.left = `${Math.max(margin, left)}px`;
  tip.style.top = `${top}px`;
};

const hideRailTip = () => {
  if (railTip) railTip.hidden = true;
};

// 山峰：hover／focus 接管视觉焦点（中心峰值 24px、相邻两级 20.4／15px）；离开后消失，
// 只保留滚动活动项的色彩状态。
const showRailPeak = (position) => {
  const item = railItems[position];
  if (!item) return;
  railPeak = position;
  railItems.forEach((node, index) => {
    const distance = Math.abs(index - position);
    node.classList.toggle("is-peak", distance === 0);
    node.classList.toggle("is-near-1", distance === 1);
    node.classList.toggle("is-near-2", distance === 2);
  });
  const query = railQueriesData[position];
  if (query) showRailTip(query, item);
};

const clearRailPeak = () => {
  railPeak = -1;
  for (const node of railItems) {
    node.classList.remove("is-peak", "is-near-1", "is-near-2");
  }
};

const hideRailPeak = () => {
  clearRailPeak();
  hideRailTip();
};

const setRailActive = (position) => {
  railItems.forEach((item, index) => {
    const active = index === position;
    item.classList.toggle("is-active", active);
    if (active) item.setAttribute("aria-current", "location");
    else item.removeAttribute("aria-current");
  });
};

// 活动 query：当前视口顶部附近正在显示的 real user query；只随语义变化更新，不回放
// 滚动像素。活动项对应的横条滚入 rail 自身视口（不牵动正文滚动）。
const updateRailActive = () => {
  if (railItems.length === 0 || railAnchors.length === 0) return;
  const viewportTop = viewport ? viewport.getBoundingClientRect().top : 0;
  let active = 0;
  for (let index = 0; index < railAnchors.length; index += 1) {
    if (railAnchors[index].getBoundingClientRect().top <= viewportTop + 24) {
      active = index;
    }
  }
  setRailActive(active);
  const item = railItems[active];
  if (item && railStack) {
    const itemTop = item.offsetTop;
    const itemBottom = itemTop + item.offsetHeight;
    const viewTop = railStack.scrollTop;
    const viewBottom = viewTop + railStack.clientHeight;
    if (itemTop < viewTop) railStack.scrollTop = itemTop;
    else if (itemBottom > viewBottom) {
      railStack.scrollTop = itemBottom - railStack.clientHeight;
    }
  }
};

const jumpToQuery = (position) => {
  const anchor = railAnchors[position];
  if (!anchor) return;
  anchor.scrollIntoView({
    block: "start",
    behavior: railReducedMotion() ? "auto" : "smooth",
  });
  setRailActive(position);
};

const railKeydown = (event) => {
  const position = Number(event.currentTarget.dataset.position ?? "-1");
  if (position < 0 || railItems.length === 0) return;
  let next = position;
  if (event.key === "ArrowDown") {
    next = Math.min(railItems.length - 1, position + 1);
  } else if (event.key === "ArrowUp") {
    next = Math.max(0, position - 1);
  } else if (event.key === "Home") {
    next = 0;
  } else if (event.key === "End") {
    next = railItems.length - 1;
  } else {
    return;
  }
  event.preventDefault();
  if (railItems[next]) railItems[next].focus();
};

const renderRail = () => {
  if (!rail) return;
  const queries = collectRailQueries();
  railQueriesData.length = 0;
  railQueriesData.push(...queries);
  refreshRailAnchors();
  if (queries.length < 2) {
    rail.hidden = true;
    rail.replaceChildren();
    railStack = null;
    railItems.length = 0;
    railAnchors = [];
    railSignature = "";
    railPeak = -1;
    hideRailTip();
    return;
  }
  rail.hidden = false;
  rail.setAttribute("aria-label", t("web.rail.label", "轮次导航"));
  const signature = queries
    .map((query) => `${query.rowIndex}:${query.messageId}:${query.text}`)
    .join("\u0001");
  if (signature !== railSignature || railItems.length !== queries.length) {
    // 只有 query 身份变化才重建 DOM（摘要／running／active 更新不重播入场动画）。
    railSignature = signature;
    clearRailPeak();
    hideRailTip();
    railItems.length = 0;
    const fragment = document.createDocumentFragment();
    const stack = document.createElement("div");
    stack.className = "query-rail__stack";
    queries.forEach((query, position) => {
      const item = document.createElement("button");
      item.type = "button";
      item.className = "query-rail__item";
      item.dataset.position = String(position);
      item.setAttribute("aria-label", `${t("web.rail.label", "轮次导航")} ${position + 1}`);
      item.setAttribute("aria-posinset", String(position + 1));
      item.setAttribute("aria-setsize", String(queries.length));
      const enter = document.createElement("span");
      enter.className = "query-rail__enter";
      enter.setAttribute("aria-hidden", "true");
      const bar = document.createElement("span");
      bar.className = "query-rail__bar";
      enter.appendChild(bar);
      item.appendChild(enter);
      item.addEventListener("pointerenter", () => showRailPeak(position));
      item.addEventListener("pointerleave", () => hideRailPeak());
      item.addEventListener("focus", () => showRailPeak(position));
      item.addEventListener("blur", () => hideRailPeak());
      item.addEventListener("click", () => jumpToQuery(position));
      item.addEventListener("keydown", railKeydown);
      stack.appendChild(item);
      railItems.push(item);
    });
    fragment.appendChild(stack);
    rail.replaceChildren(fragment);
    railStack = stack;
  }
  // 进行中轮次与活动项：不依赖 DOM 重建即可更新。
  railItems.forEach((item, position) => {
    item.classList.toggle("is-running", railQueriesData[position]?.isRunning === true);
  });
  if (railPeak >= 0 && railTip && !railTip.hidden && railQueriesData[railPeak]) {
    railTip.querySelector(".query-rail__tip-query").textContent =
      railQueriesData[railPeak].text || t("web.projection.role_user", "用户");
    railTip.querySelector(".query-rail__tip-reply").textContent =
      railQueriesData[railPeak].reply;
  }
  updateRailActive();
};

viewport.addEventListener("scroll", updateRailActive, { passive: true });

const renderProjection = () => {
  if (!projectionRoot) return;
  closeLinkMenu();
  const follow = isNearBottom();
  const fragment = document.createDocumentFragment();
  for (const row of projection.rows) fragment.appendChild(projectionRowNode(row));
  projectionRoot.replaceChildren(fragment);
  projectionRoot.hidden = projection.rows.length === 0;
  syncChatEmpty();
  if (projectionNote) projectionNote.hidden = !projection.truncated;
  if (projection.rows.length > 0) clearServerHistory();
  if (follow) viewport.scrollTop = viewport.scrollHeight;
  renderRail();
  syncPromptPlaceholder();
  decorateTables();
};

// 投影帧应用：applied→重渲染；gap／epoch／无 base→请求重同步；schema 失配显式报错
// （不重同步，避免死循环）；duplicate（迟到帧）丢弃且不覆盖。
const applySnapshotFrame = (snapshot) => {
  // 陈旧快照防护：HTTP 快照与 WS 增量并发时，同 epoch 且 seq 更小的快照会把已应用的
  // 增量倒退（Rust 单线程 store 无此竞态）。丢弃并改为续传，等值或新 epoch 才替换。
  const base = projection.base();
  if (base && snapshot.epoch === base.epoch && snapshot.seq < base.seq) {
    requestResync();
    return;
  }
  const outcome = projection.applySnapshot(snapshot);
  if (outcome === ApplyOutcome.SchemaMismatch) {
    status.textContent = t("web.projection.schema", "投影版本不兼容，请刷新页面");
    return;
  }
  renderProjection();
};

const applyResumeFrame = (frame) => {
  const outcome = projection.applyResume(frame);
  if (outcome === ApplyOutcome.Applied) {
    renderProjection();
  } else if (needsResync(outcome)) {
    requestResync();
  }
};

const applyDeltaFrame = (delta) => {
  const outcome = projection.applyDelta(delta);
  if (outcome === ApplyOutcome.Applied) {
    renderProjection();
  } else if (outcome === ApplyOutcome.Duplicate) {
    // 迟到／重复帧：丢弃，不覆盖更新状态。
  } else if (needsResync(outcome)) {
    requestResync();
  }
};

// 请求重同步：带当前 base（epoch＋seq）续传，无 base 时由服务端回完整快照。
const requestResync = () => {
  if (!socket || socket.readyState !== WebSocket.OPEN) return;
  const frame = { type: "projection.resync", session };
  const base = projection.base();
  if (base) {
    frame.epoch = base.epoch;
    frame.seq = base.seq;
  }
  socket.send(JSON.stringify(frame));
};

const loadProjectionSnapshot = async () => {
  if (!session) return;
  try {
    const response = await fetch(apiUrl("/api/chat/projection", { session }));
    if (!response.ok) return; // 失败保留服务端直出历史，不伪造空
    applySnapshotFrame(await response.json());
    projectionReady = true;
    syncPromptPlaceholder();
    syncChatEmpty();
    requestResync();
  } catch {
    // 网络失败：同上，保留服务端历史。
  }
};

// ── 工具调用卡（FR-743／T257）────────────────────────────────────────────
// 事件源是 `ToolCallStarted`／`ToolCallFinished`（顶层 `kind`）；参数不进入事件，
// 卡片只显示工具名、执行 id、状态与有界输出。卡片数有上限，旧卡先移除。
const MAX_TOOL_CARDS = 20;
const cards = new Map();

const ensureToolCard = (toolCallId, toolName, execId) => {
  if (!toolCallId) return null;
  let card = cards.get(toolCallId);
  if (card) return card;
  if (cards.size >= MAX_TOOL_CARDS) {
    const oldest = cards.keys().next().value;
    cards.get(oldest)?.remove();
    cards.delete(oldest);
  }
  const article = document.createElement("article");
  article.className = "tool-card";
  const header = document.createElement("header");
  const name = document.createElement("strong");
  name.textContent = toolName ?? "?";
  const state = document.createElement("span");
  state.className = "tool-card__state";
  state.textContent = t("web.tool.running", "运行中");
  header.append(name, state);
  const meta = document.createElement("p");
  meta.className = "meta-line";
  meta.textContent = `${t("web.tool.exec", "执行")}: ${execId ?? "-"}`;
  const output = document.createElement("pre");
  output.className = "tool-card__output";
  output.hidden = true;
  article.append(header, meta, output);
  tools.appendChild(article);
  tools.parentElement.hidden = false;
  card = { article, state, output };
  cards.set(toolCallId, card);
  return card;
};

const settleToolCard = (frame) => {
  const payload = frame.payload ?? {};
  const id = frame.tool_call_id ?? payload.tool_call_id;
  const card = cards.get(id) ?? ensureToolCard(id, payload.tool_name, payload.exec_id);
  if (!card) return;
  // z.B.011／FR-727：文本工具正文优先（`output_text`，保留换行）；结构化工具回落
  // `output_value`。两者都没有即正确的空（不伪造输出）。
  const text = payload.output_text;
  const value =
    typeof text === "string" && text.length > 0 ? text : payload.output_value;
  card.state.textContent = payload.state ?? payload.reason ?? "?";
  if (payload.error_code) {
    card.state.textContent += ` · ${payload.error_code}`;
  }
  if (typeof value === "string" && value.length > 0) {
    card.output.hidden = false;
    card.output.textContent = value;
  }
};

// ── 四态审批（FR-745／T257）─────────────────────────────────────────────
// 轮询只在 turn 运行期间启用（递归 setTimeout，不用 setInterval）；请求表不触库，
// turn 期间也能取到。答案映射：批准＝本回合、仅本次＝approve、记住规则＝
// approve_remember、拒绝＝reject_remember（写 deny 规则，可在设置页撤销）。
const APPROVAL_POLL_MS = 1_000;
let running = false;
let pollTimer = null;
let lastApprovals = "";

const submitDecision = async (requestId, answer, buttons) => {
  buttons.forEach((button) => {
    button.disabled = true;
  });
  try {
    const response = await fetch("/api/approvals/decide", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ request_id: requestId, answer }),
    });
    if (!response.ok) {
      const payload = await response.json().catch(() => ({}));
      approvalStatus.textContent =
        t("web.approval.failed", "审批失败") + `: ${payload.message ?? response.status}`;
      buttons.forEach((button) => {
        button.disabled = false;
      });
      return;
    }
    approvalStatus.textContent = t("web.approval.decided", "已处理");
    await refreshApprovals();
  } catch (error) {
    approvalStatus.textContent = `${t("web.approval.failed", "审批失败")}: ${error}`;
    buttons.forEach((button) => {
      button.disabled = false;
    });
  }
};

const renderApprovals = (requests) => {
  const signature = JSON.stringify(requests.map((request) => request.id));
  if (signature === lastApprovals) return;
  lastApprovals = signature;
  approvals.replaceChildren();
  approvals.parentElement.hidden = requests.length === 0;
  for (const request of requests) {
    const article = document.createElement("article");
    article.className = "tool-card approval-card";
    const header = document.createElement("header");
    const name = document.createElement("strong");
    name.textContent = `${t("web.approval.tool", "工具")}: ${request.tool}`;
    const rule = document.createElement("span");
    rule.className = "tool-card__state";
    rule.textContent = request.rule ?? "ask";
    header.append(name, rule);
    const meta = document.createElement("p");
    meta.className = "meta-line";
    meta.textContent = `${t("web.approval.exec", "执行")}: ${request.exec_id}`;
    const reason = document.createElement("p");
    reason.className = "meta-line";
    reason.textContent =
      `${t("web.approval.reason", "原因")}: ${request.display_reason ?? "-"}`;
    const actions = document.createElement("div");
    actions.className = "approval-card__actions";
    const buttons = [];
    for (const [answer, key, fallback] of [
      ["approve_turn", "web.approval.approve_turn", "本回合批准"],
      ["approve", "web.approval.approve_once", "仅本次"],
      ["approve_remember", "web.approval.remember", "记住规则"],
      ["reject_remember", "web.approval.reject", "拒绝"],
    ]) {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = t(key, fallback);
      button.addEventListener("click", () => {
        void submitDecision(request.id, answer, buttons);
      });
      buttons.push(button);
      actions.appendChild(button);
    }
    article.append(header, meta, reason, actions);
    approvals.appendChild(article);
  }
};


const refreshApprovals = async () => {
  try {
    const response = await fetch("/api/approvals/pending");
    if (!response.ok) return;
    const payload = await response.json();
    renderApprovals(payload.requests ?? []);
  } catch {
    // 网络抖动下保持现有卡片，不清空（不清空即不假装“没有待审批”）。
  }
};

const scheduleApprovalPoll = () => {
  if (!running) return;
  pollTimer = setTimeout(async () => {
    await refreshApprovals();
    scheduleApprovalPoll();
  }, APPROVAL_POLL_MS);
};

const startApprovalWatch = () => {
  running = true;
  syncPromptPlaceholder();
  syncChatEmpty();
  if (pollTimer === null) scheduleApprovalPoll();
};

const stopApprovalWatch = () => {
  running = false;
  if (pollTimer !== null) {
    clearTimeout(pollTimer);
    pollTimer = null;
  }
  syncPromptPlaceholder();
  syncChatEmpty();
  void refreshApprovals();
};

// 实时通道句柄（模块级：`requestResync` 在帧处理与表单提交后都要用）。
let socket = null;

const connectStream = () => {
  if (!session) return;
  const scheme = location.protocol === "https:" ? "wss" : "ws";
  try {
    socket = new WebSocket(`${scheme}://${location.host}/ws`);
  } catch {
    return; // 浏览器禁用 WS：保持同步发送路径。
  }
  // 连接建立即登记投影水位并请求续传（服务端在本 tick 应答 resume／snapshot）。
  socket.addEventListener("open", () => {
    requestResync();
  });
  socket.addEventListener("message", (event) => {
    if (typeof event.data !== "string") return;
    let frame;
    try {
      frame = JSON.parse(event.data);
    } catch {
      return;
    }
    // 跨会话帧不渲染：广播面覆盖全部订阅者（ADR-058 §3.3 的已知放宽）。
    // 事件帧（EventRecord）：`kind` 区分工具开始/结束；`session` 字段名是 `session_id`。
    if (frame.kind === "ToolCallStarted" || frame.kind === "ToolCallFinished") {
      if (frame.session_id !== session) return;
      if (frame.kind === "ToolCallStarted") {
        const payload = frame.payload ?? {};
        ensureToolCard(
          frame.tool_call_id ?? payload.tool_call_id,
          payload.tool_name,
          payload.exec_id,
        );
      } else {
        settleToolCard(frame);
      }
      void refreshApprovals();
      return;
    }
    if (frame.session !== session) return;
    // 投影帧（T439／FR-810）：快照／续传／增量／错误各有稳定 `type`。
    if (frame.type === "projection.snapshot") {
      applySnapshotFrame(frame.snapshot ?? {});
      return;
    }
    if (frame.type === "projection.resume") {
      applyResumeFrame(frame);
      return;
    }
    if (frame.type === "projection.delta") {
      applyDeltaFrame(frame);
      return;
    }
    if (frame.type === "projection.error") {
      status.textContent = t("web.projection.error", "投影同步失败") +
        `: ${frame.reason ?? "?"}`;
      return;
    }
    if (frame.type === "llm.chunk") {
      appendChunk(frame.delta ?? "");
    } else if (frame.type === "llm.loss") {
      status.textContent = `增量丢帧 ${frame.dropped} 块（有损通道，最终以完成信封为准）`;
    }
  });
  // 拒绝（认证部署）或断开：不提示、不重试；同步发送路径照旧可用。
  socket.addEventListener("close", () => {
    socket = null;
  });
};

form.hidden = false;

// 模型目录（FR-773／T286）：剖面与模型选择以剖面文件声明的目录为准。
// 目录不可用（未接线／默认离线／请求失败）时保持自由输入——不伪造空目录。
let catalogue = [];

// 能力徽标（T452／FR-823）：目录声明的闭集能力随模型展示；未声明即空，不猜测。
const modelLabel = (model) => {
  const base = model.label || model.id;
  const capabilities = Array.isArray(model.capabilities) ? model.capabilities : [];
  return capabilities.length > 0 ? `${base} · ${capabilities.join("/")}` : base;
};

const renderModels = () => {
  const profile = catalogue.find((item) => item.name === providerSelect.value);
  const models = profile?.models ?? [];
  modelSelect.textContent = "";
  for (const model of models) {
    const option = document.createElement("option");
    option.value = model.id;
    option.textContent = modelLabel(model);
    modelSelect.appendChild(option);
  }
  if (models.length > 0) {
    modelSelect.value = profile.default_model;
    modelSelect.hidden = false;
    // badge 显示实际发送的模型标识与声明能力（下拉文案与发送值可能不同）。
    const selected = models.find((model) => model.id === modelSelect.value);
    modelBadge.textContent = selected ? modelLabel(selected) : modelSelect.value;
    renderThinking(selected);
  } else {
    modelSelect.hidden = true;
    renderThinking(undefined);
    modelBadge.textContent = t("web.models.empty", "该剖面未声明模型目录，使用剖面默认模型");
  }
};

// 思考档位（T469／FR-839）：只列模型声明的档位，顺序即声明顺序；
// 思考档位展示词条（z.K.123／FR-839；对齐上游 `thoughtLevelLabels` 词表）：
// 已知档位值（去首尾空白后不区分大小写）映射到本地化词条；未知值回退剖面提供的
// 档位名或原始值。选中与提交始终保留原始 `value`。
const THOUGHT_LEVEL_LABELS = {
  disabled: ["gui.chat.thinking.level.off", "关闭"],
  false: ["gui.chat.thinking.level.off", "关闭"],
  no: ["gui.chat.thinking.level.off", "关闭"],
  none: ["gui.chat.thinking.level.off", "关闭"],
  nothink: ["gui.chat.thinking.level.off", "关闭"],
  "no-think": ["gui.chat.thinking.level.off", "关闭"],
  "no_think": ["gui.chat.thinking.level.off", "关闭"],
  off: ["gui.chat.thinking.level.off", "关闭"],
  enable: ["gui.chat.thinking.level.on", "开启"],
  enabled: ["gui.chat.thinking.level.on", "开启"],
  on: ["gui.chat.thinking.level.on", "开启"],
  true: ["gui.chat.thinking.level.on", "开启"],
  minimal: ["gui.chat.thinking.level.minimal", "极低"],
  low: ["gui.chat.thinking.level.low", "低"],
  medium: ["gui.chat.thinking.level.medium", "中"],
  high: ["gui.chat.thinking.level.high", "高"],
  xhigh: ["gui.chat.thinking.level.xhigh", "极高"],
  "extra-high": ["gui.chat.thinking.level.xhigh", "极高"],
  "extra_high": ["gui.chat.thinking.level.xhigh", "极高"],
  max: ["gui.chat.thinking.level.max", "最高"],
  ultra: ["gui.chat.thinking.level.ultra", "极致"],
};
const thoughtLevelLabel = (level) => {
  const normalized = String(level?.value ?? "").trim().toLowerCase();
  const entry = Object.prototype.hasOwnProperty.call(THOUGHT_LEVEL_LABELS, normalized)
    ? THOUGHT_LEVEL_LABELS[normalized]
    : null;
  if (entry) return t(entry[0], entry[1]);
  return level?.label || level?.value || "";
};

// 思考档位阶梯条与循环切换（z.K.123／FR-839；上游 `chat-thought-level-control`）：
// 关闭类 value 视为零强度；非关闭档位按声明顺序的非关闭序列位置递增（关闭项不占位）；
// 未选／失效值保持零进度并保留占位；单档有效选择满条（只读）。
const THOUGHT_LEVEL_OFF_VALUES = [
  "disabled",
  "false",
  "no",
  "none",
  "nothink",
  "no-think",
  "no_think",
  "off",
];
const thoughtLevelIsOff = (value) => {
  const normalized = String(value ?? "").trim().toLowerCase();
  return THOUGHT_LEVEL_OFF_VALUES.includes(normalized);
};
const thoughtLevelLadder = (value, levels) => {
  const nonOff = levels.filter((level) => !thoughtLevelIsOff(level.value));
  const total = nonOff.length;
  const normalized = String(value ?? "").trim().toLowerCase();
  if (!normalized || thoughtLevelIsOff(normalized)) return { step: 0, total };
  const index = nonOff.findIndex(
    (level) => String(level.value ?? "").trim().toLowerCase() === normalized,
  );
  return index < 0 ? { step: 0, total } : { step: index + 1, total };
};
const thoughtLevelNext = (value, levels) => {
  if (levels.length === 0) return null;
  const normalized = String(value ?? "").trim().toLowerCase();
  const index = normalized
    ? levels.findIndex((level) => String(level.value ?? "").trim().toLowerCase() === normalized)
    : -1;
  return levels[index < 0 ? 0 : (index + 1) % levels.length].value;
};
let currentThoughtLevels = [];
let thinkingLabelVisible = true;
const thinkingLabelQuery =
  typeof window.matchMedia === "function"
    ? window.matchMedia("(max-width: 767px)")
    : null;
if (thinkingLabelQuery) {
  thinkingLabelVisible = !thinkingLabelQuery.matches;
  const onThinkingLabelChange = (event) => {
    thinkingLabelVisible = !event.matches;
    syncThinkingControl();
  };
  if (typeof thinkingLabelQuery.addEventListener === "function") {
    thinkingLabelQuery.addEventListener("change", onThinkingLabelChange);
  }
}

/** 同步思考档位控件（z.K.123）：阶梯条分段、aria-label 用当前档位文案、
 * 工具提示在功能名可见时显示功能名、窄屏文案收起时显示当前档位文案。 */
const syncThinkingControl = () => {
  if (!thinkingSelect || thinkingSelect.hidden) {
    if (thinkingLadder) thinkingLadder.hidden = true;
    return;
  }
  const levels = currentThoughtLevels;
  const value = thinkingSelect.value;
  const normalized = String(value ?? "").trim().toLowerCase();
  const selected = levels.find(
    (level) => String(level.value ?? "").trim().toLowerCase() === normalized,
  );
  const currentLabel = value
    ? selected
      ? thoughtLevelLabel(selected)
      : value
    : t("gui.chat.thinking.auto", "自动");
  const { step, total } = thoughtLevelLadder(value, levels);
  if (thinkingLadder) {
    thinkingLadder.textContent = "";
    for (let index = 0; index < total; index += 1) {
      const segment = document.createElement("span");
      segment.className = "thinking-ladder__step";
      if (index < step) segment.classList.add("is-filled");
      thinkingLadder.appendChild(segment);
    }
    thinkingLadder.hidden = total === 0;
    thinkingLadder.dataset.step = String(step);
    thinkingLadder.dataset.total = String(total);
  }
  thinkingSelect.setAttribute("aria-label", currentLabel);
  const functionName = t("gui.chat.thinking", "思考档位");
  const title = thinkingLabelVisible ? functionName : currentLabel;
  thinkingSelect.setAttribute("title", title);
  if (thinkingControl) thinkingControl.setAttribute("title", title);
};

// “自动”为空值（不请求档位）。未声明档位时隐藏，不伪造选项。
const renderThinking = (model) => {
  const levels = Array.isArray(model?.thought_levels) ? model.thought_levels : [];
  currentThoughtLevels = levels;
  thinkingSelect.textContent = "";
  if (levels.length === 0) {
    thinkingSelect.hidden = true;
    syncThinkingControl();
    return;
  }
  const auto = document.createElement("option");
  auto.value = "";
  auto.textContent = t("gui.chat.thinking.auto", "自动");
  thinkingSelect.appendChild(auto);
  for (const level of levels) {
    const option = document.createElement("option");
    option.value = level.value;
    option.textContent = thoughtLevelLabel(level);
    thinkingSelect.appendChild(option);
  }
  thinkingSelect.value = model?.thought_level_default ?? "";
  thinkingSelect.hidden = false;
  syncThinkingControl();
};

// 思考档位菜单选择后同步阶梯条与 aria-label（与 `Ctrl+T` 循环同一口径）。
thinkingSelect?.addEventListener("change", syncThinkingControl);

// `Ctrl+T` 始终切到下一个声明档位（按声明顺序、末项回绕），不打开菜单。
document.addEventListener("keydown", (event) => {
  if (!event.ctrlKey || event.altKey || event.shiftKey || event.metaKey) return;
  if (String(event.key ?? "").toLowerCase() !== "t") return;
  if (currentThoughtLevels.length === 0) return;
  event.preventDefault();
  const next = thoughtLevelNext(thinkingSelect.value, currentThoughtLevels);
  if (next === null) return;
  thinkingSelect.value = next;
  syncThinkingControl();
});

const loadModels = async () => {
  try {
    const response = await fetch("/api/llm/models");
    if (!response.ok) return; // 未接线／离线：保持自由输入，不伪造目录
    const payload = await response.json();
    const profiles = payload.profiles ?? [];
    if (profiles.length === 0) return;
    catalogue = profiles;
    providerSelect.textContent = "";
    for (const profile of profiles) {
      const option = document.createElement("option");
      option.value = profile.name;
      option.textContent = profile.name;
      providerSelect.appendChild(option);
    }
    providerSelect.hidden = false;
    providerFree.hidden = true;
    renderModels();
  } catch {
    // 网络失败同上：回退自由输入。
  }
};

providerSelect.addEventListener("change", renderModels);
modelSelect.addEventListener("change", () => {
  const profile = catalogue.find((item) => item.name === providerSelect.value);
  const selected = (profile?.models ?? []).find((model) => model.id === modelSelect.value);
  modelBadge.textContent = selected ? modelLabel(selected) : modelSelect.value;
  renderThinking(selected);
});

// ── 附件（T463／ADR-128）───────────────────────────────────────────────
// 浏览器只负责选择与上传：上限（10 件／5 MiB／20 MiB）、类型（png／jpeg／webp／pdf）
// 与 PDF 页数一律由服务端裁决（POST /api/attachments），错误原样呈现。
const attachInput = document.getElementById("chat-attach");
const attachButton = document.getElementById("chat-attach-button");
// 工具搜索开关（z.B.012／FR-810）：默认关；打开才在请求体带 `toolSearch`。
const toolSearchToggle = document.getElementById("chat-tool-search");
const toolSearchLabel = document.getElementById("chat-tool-search-label");
// 开关文案随勾选状态在文本层两态键间切换（缺失时回退静态中文，不显示键名）。
const syncToolSearchLabel = () => {
  if (!toolSearchLabel) return;
  toolSearchLabel.textContent = toolSearchToggle?.checked
    ? t("gui.tool_search.on", "工具搜索：开")
    : t("gui.tool_search.off", "工具搜索：关");
};
toolSearchToggle?.addEventListener("change", syncToolSearchLabel);
// 权限模式（z.C.016／FR-813）：展示当前模式＋切换；切到 yolo 是提权，先勾选式风险确认
// （勾选后才能启用），降级回 ask 无需确认。后端 `/api/permission-mode` 用户即决策者、可撤销。
const permissionModeOutput = document.getElementById("chat-permission-mode");
const permissionToggle = document.getElementById("chat-permission-toggle");
const yoloConfirm = document.getElementById("chat-yolo-confirm");
const yoloCheckbox = document.getElementById("chat-yolo-checkbox");
const yoloEnable = document.getElementById("chat-yolo-enable");
const yoloCancel = document.getElementById("chat-yolo-cancel");
let currentPermissionMode = "ask";
// 同源断言（防 SSRF 回归与误判）：apiUrl 已校验 origin，此处再显式拒绝跨源。
const sameOrigin = (url) => {
  if (url.origin !== window.location.origin) {
    throw new Error("跨源请求被拒绝");
  }
  return url;
};
const renderPermissionMode = (mode) => {
  currentPermissionMode = mode === "yolo" ? "yolo" : "ask";
  if (permissionModeOutput) permissionModeOutput.textContent = currentPermissionMode;
  if (permissionToggle) {
    permissionToggle.textContent =
      currentPermissionMode === "yolo"
        ? t("web.permission_mode.back_ask", "切回 ask")
        : t("web.permission_mode.enable_yolo", "启用 yolo");
  }
  if (yoloConfirm) yoloConfirm.hidden = true;
  if (yoloCheckbox) yoloCheckbox.checked = false;
};
const loadPermissionMode = async () => {
  if (!session) return;
  try {
    const response = await fetch(sameOrigin(apiUrl("/api/permission-mode", { session })));
    if (!response.ok) return;
    const payload = await response.json();
    renderPermissionMode(payload.mode ?? "ask");
  } catch {
    // 读取失败保持当前展示（不伪造模式）。
  }
};
const postPermissionMode = async (mode) => {
  try {
    const response = await fetch(sameOrigin(apiUrl("/api/permission-mode")), {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ session, mode }),
    });
    if (!response.ok) {
      if (status) status.textContent = t("web.permission_mode.failed", "权限模式切换失败");
      return;
    }
    const payload = await response.json();
    renderPermissionMode(payload.mode ?? mode);
  } catch {
    if (status) status.textContent = t("web.permission_mode.failed", "权限模式切换失败");
  }
};
permissionToggle?.addEventListener("click", () => {
  if (!session) return;
  if (currentPermissionMode === "yolo") {
    void postPermissionMode("ask");
  } else if (yoloConfirm) {
    yoloConfirm.hidden = false;
  }
});
yoloEnable?.addEventListener("click", () => {
  if (yoloCheckbox?.checked) void postPermissionMode("yolo");
});
yoloCancel?.addEventListener("click", () => renderPermissionMode(currentPermissionMode));
renderPermissionMode("ask");
if (session) void loadPermissionMode();
// 上下文徽标（z.E.023／FR-816）：显示已用／预算 token、按角色组成、截断状态与缓存命中；
// 无窗口锚点不伪造比例，缓存字段未报告时显式说“未报告”（不伪造 0%）。与 TUI／GUI 同一
// `load_context`（/api/context）。
const contextBadge = document.getElementById("chat-context-badge");
const renderContextBadge = (payload) => {
  if (!contextBadge) return;
  if (!payload) {
    contextBadge.textContent = "";
    return;
  }
  const consumed = Number(payload.consumed_budget ?? 0);
  const budget = Number(payload.budget_tokens ?? 0);
  const parts = [`${t("web.context.used", "上下文")}：${consumed}/${budget} tokens`];
  // 组成分解（z.E.023）：按角色汇总 items 的 token 数；无 items 不追加（显空，不伪造）。
  const byRole = new Map();
  for (const item of payload.items ?? []) {
    const role = String(item.role ?? "");
    if (!role) continue;
    byRole.set(role, (byRole.get(role) ?? 0) + Number(item.token_count ?? 0));
  }
  if (byRole.size > 0) {
    const breakdown = [...byRole.entries()]
      .map(([role, tokens]) => `${role}=${tokens}`)
      .join(" ");
    parts.push(`${t("web.context.composition", "组成")}：${breakdown}`);
  }
  if (payload.truncated_reason) {
    parts.push(t("web.context.truncated", "已按预算截断"));
  }
  // 缓存命中（z.E.023／FR-816）：只展示供应商报告过的实测值；未报告显式说“未报告”，
  // 不把缺省当成 0%（与 `/api/context` 的 cache_hit 可空语义一致）。
  const cache = payload.cache_hit;
  if (cache) {
    const rate = cache.hit_rate;
    if (rate == null) {
      parts.push(
        `${t("web.context.cache", "缓存命中")}：${t("web.context.cache_unreported", "未报告")}`,
      );
    } else {
      const cached = Number(cache.cached_prompt_tokens ?? 0);
      const prompt = Number(cache.prompt_tokens ?? 0);
      const percent = (Number(rate) * 100).toFixed(1);
      parts.push(`${t("web.context.cache", "缓存命中")}：${percent}%（${cached}/${prompt}）`);
    }
  } else if (payload.cache_hit_error) {
    parts.push(
      `${t("web.context.cache", "缓存命中")}：${t("web.context.cache_read_failed", "读取失败")}`,
    );
  }
  contextBadge.textContent = parts.join(" · ");
};
const loadContextBadge = async () => {
  if (!session) return;
  try {
    // 同源只读（z.E.023）：固定路径 `/api/context`＋`apiUrl` 参数正则校验（session ≤128、
    // 仅 [A-Za-z0-9_.-]）＋`sameOrigin` origin 断言＋`redirect: "error"` 不跟随重定向。
    // 目标恒为本站点同源，不是用户提供的任意 URL（非 SSRF）。
    const target = sameOrigin(apiUrl("/api/context", { session }));
    const response = await fetch(target, { redirect: "error" });
    if (!response.ok) return;
    renderContextBadge(await response.json());
  } catch {
    // 读取失败保持空（不伪造）。
  }
};
const attachmentList = document.getElementById("chat-attachment-list");
/** @type {{ id: string, name: string }[]} 已上传到服务端暂存的附件（发送后清空）。 */
const pendingAttachments = [];

const renderAttachments = () => {
  attachmentList.replaceChildren();
  pendingAttachments.forEach((item, index) => {
    const row = document.createElement("li");
    const label = document.createElement("span");
    label.textContent = item.name;
    const remove = document.createElement("button");
    remove.type = "button";
    remove.textContent = "移除";
    remove.addEventListener("click", () => {
      pendingAttachments.splice(index, 1);
      renderAttachments();
    });
    row.append(label, remove);
    attachmentList.append(row);
  });
};

const toBase64 = async (file) => {
  const bytes = new Uint8Array(await file.arrayBuffer());
  let binary = "";
  const chunk = 0x8000;
  for (let offset = 0; offset < bytes.length; offset += chunk) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + chunk));
  }
  return btoa(binary);
};

const uploadAttachment = async (file) => {
  if (!session) return;
  const data = await toBase64(file);
  const response = await fetch("/api/attachments", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ session, name: file.name, data_base64: data }),
  });
  const payload = await response.json().catch(() => ({}));
  if (!response.ok) {
    status.textContent = t("web.chat.attach_failed", "附件失败：{error}", {
      error: payload.message ?? response.status,
    });
    return;
  }
  pendingAttachments.push({ id: payload.attachment_id, name: file.name });
  renderAttachments();
};

attachButton.addEventListener("click", () => attachInput.click());
attachInput.addEventListener("change", async () => {
  for (const file of attachInput.files ?? []) {
    await uploadAttachment(file);
  }
  attachInput.value = "";
});

// 运行中再次提交（z.A.002／FR-808，ADR-100）：投喂进当前 turn 的有界队列，不新起
// turn。队列满／无活跃 turn 由服务端按 invalid_state 拒绝（背压），前端如实显示、
// 不清空输入（用户可稍后重试），成功才清空。
const steerRunningTurn = async (text) => {
  try {
    const response = await fetch("/api/chat/steer", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ session, text }),
    });
    const payload = await response.json().catch(() => ({}));
    if (!response.ok) {
      status.textContent = `投喂被拒绝：${payload.message ?? response.status}`;
      return;
    }
    status.textContent = "已投喂（将在下一步生效）";
    document.getElementById("chat-prompt").value = "";
    historyIndex = null;
    pushPromptHistory(text);
    void persistDraft("");
  } catch (error) {
    status.textContent = `投喂失败：${error}`;
  }
};

// ── 草稿持久化（z.M.084／FR-811）────────────────────────────────────────────
// 与上游 composer-text-draft-persistence 同口径：只有 trim 后非空的正文才算草稿；
// 删空时显式清空服务端记录（POST body=""），发送成功清空，失败保留（不覆盖）。
const promptInput = document.getElementById("chat-prompt");
let draftTimer = null;

/** 输入框占位文案（上游 `chat-composer-placeholder`）：运行中提示可继续输入排队；
 * 投影已就绪且无消息（新会话）显示完整能力提示；其余（已有会话、投影等待期）显示追问提示。 */
const syncPromptPlaceholder = () => {
  if (!promptInput) return;
  let key = "gui.chat.placeholder.followup";
  if (running) {
    key = "gui.chat.placeholder.busy";
  } else if (projectionReady && projection.rows.length === 0) {
    key = "gui.chat.placeholder.new";
  }
  promptInput.placeholder = t(key, "");
};

const persistDraft = async (text) => {
  if (!session) return;
  try {
    await fetch("/api/sessions/draft", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ session, body: text.trim() === "" ? "" : text }),
    });
  } catch {
    // 草稿保存失败不阻断输入与发送：下次输入再尝试，不提示假成功。
  }
};

const scheduleDraftSave = () => {
  if (draftTimer !== null) window.clearTimeout(draftTimer);
  draftTimer = window.setTimeout(() => {
    draftTimer = null;
    void persistDraft(promptInput.value);
  }, 500);
};

const loadDraft = async () => {
  if (!session) return;
  try {
    const response = await fetch("/api/sessions/draft/load", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ session }),
    });
    if (!response.ok) return;
    const payload = await response.json().catch(() => ({}));
    if (payload.present && typeof payload.body === "string" && payload.body.trim() !== "") {
      if (promptInput.value === "") promptInput.value = payload.body;
    }
  } catch {
    // 读取失败不阻断页面：草稿缺席，不伪造。
  }
};

promptInput.addEventListener("input", scheduleDraftSave);

// ── `/` 候选面板（z.M.083／FR-815）────────────────────────────────────────────
// 命令目录来自服务端注入的共享目录（`whcode_app::slash` 单一事实源）；技能来自
// `/api/skills`（与 `$` 面板同源）；子代理为内置代理名只读展示。三组顺序：
// 命令→技能→子代理，前缀过滤；选中只改输入框（命令补 `/name `、技能补 `$name `），
// 不发明 `/skill` 协议。运行中隐藏（输入会进投喂队列，不走本地命令分派）。
const slashPanel = document.getElementById("chat-slash");
const slashCatalog = (() => {
  try {
    const node = document.getElementById("chat-slash-catalog");
    const parsed = node ? JSON.parse(node.textContent) : null;
    return {
      commands: Array.isArray(parsed?.commands) ? parsed.commands : [],
      subagents: Array.isArray(parsed?.subagents) ? parsed.subagents : [],
    };
  } catch {
    return { commands: [], subagents: [] };
  }
})();
const SLASH_MENTION_LIMIT = 8;
const slashSkills = { items: [], loaded: false, failed: false };
let slashItems = [];
let slashSelected = 0;
let slashNeedsBest = true;
let slashPickMode = "slash";
let slashDismissed = false;

/** 文本层插值：`{name}` 占位符由 `args` 替换（`t` 本身不带插值参数）。 */
const tf = (key, fallback, args = {}) => {
  let template = texts[key] ?? fallback;
  for (const [name, value] of Object.entries(args)) {
    template = template.replaceAll(`{${name}}`, String(value));
  }
  return template;
};

/** `/` 查询：以 `/` 开头且尚未进入参数（首个空白前）时返回命令前缀，否则 `null`。 */
const slashQuery = (value) => {
  const rest = value.trimStart();
  if (!rest.startsWith("/")) return null;
  const query = rest.slice(1);
  return /\s/.test(query) ? null : query;
};

/** 技能 mention 查询（上游 `chat-input-yen-skill-alias`）：取输入末尾空白分隔 token，
 * 以 `$`／`¥`／`￥` 开头时返回其后的前缀（别名只影响触发识别，不改写手输字符）。 */
const mentionQuery = (value) => {
  if (!value || /\s$/.test(value)) return null;
  const tokens = value.trimEnd().split(/\s+/);
  const token = tokens[tokens.length - 1] ?? "";
  const first = token.slice(0, 1);
  if (first !== "$" && first !== "¥" && first !== "￥") return null;
  return token.slice(1);
};

/** 把输入末尾 token 替换为 `$name `（保留前面正文与空白）。 */
const replaceTrailingMention = (value, name) => {
  let start = value.length;
  while (start > 0 && !/\s/.test(value[start - 1])) {
    start -= 1;
  }
  return `${value.slice(0, start)}$${name} `;
};

/** 模糊匹配评分（上游 `promptInputTriggers.ts`）：前缀 = 长度差；子串 = 100 + 下标；
 * 子序列 = 200 + 间隔总和 + 长度差；不匹配返回 `null`（大小写不敏感）。 */
const scoreFuzzy = (text, query) => {
  const normalizedText = String(text ?? "").trim().toLowerCase();
  const normalizedQuery = query.trim().toLowerCase();
  if (!normalizedText) return null;
  if (!normalizedQuery) return 0;
  if (normalizedText.startsWith(normalizedQuery)) {
    return normalizedText.length - normalizedQuery.length;
  }
  const substringIndex = normalizedText.indexOf(normalizedQuery);
  if (substringIndex !== -1) return 100 + substringIndex;
  let score = 200;
  let searchStart = 0;
  for (const char of normalizedQuery) {
    const foundIndex = normalizedText.indexOf(char, searchStart);
    if (foundIndex === -1) return null;
    score += foundIndex - searchStart;
    searchStart = foundIndex + 1;
  }
  return score + (normalizedText.length - normalizedQuery.length);
};

/** 建议评分：名称分与描述分（+250）取小，与 `whcode_app::slash` 同口径。 */
const scoreSuggestion = (name, description, query) => {
  const nameScore = scoreFuzzy(name, query);
  const descriptionScore = description ? scoreFuzzy(description, query) : null;
  const adjusted = descriptionScore === null ? null : descriptionScore + 250;
  if (nameScore === null && adjusted === null) return null;
  return Math.min(nameScore ?? Number.POSITIVE_INFINITY, adjusted ?? Number.POSITIVE_INFINITY);
};

/** 按评分升序 → 原下标 → 名称排序后截断（同分保持目录顺序）；同时返回评分供全局最佳项选择。 */
const rankSlashItems = (items, nameOf, descriptionOf, query, limit) => {
  const scored = items
    .map((item, index) => ({
      item,
      index,
      score: scoreSuggestion(nameOf(item), descriptionOf(item), query),
    }))
    .filter((row) => row.score !== null)
    .sort((left, right) =>
      left.score !== right.score
        ? left.score - right.score
        : left.index !== right.index
          ? left.index - right.index
          : nameOf(left.item).localeCompare(nameOf(right.item)),
    )
    .slice(0, limit);
  return { items: scored.map((row) => row.item), scores: scored.map((row) => row.score) };
};

const slashGroups = (query) => ({
  commands: rankSlashItems(
    slashCatalog.commands,
    (command) => command.name,
    () => "",
    query,
    Number.POSITIVE_INFINITY,
  ),
  skills: rankSlashItems(
    slashSkills.items,
    (skill) => skill.name,
    (skill) => skill.description ?? "",
    query,
    SLASH_MENTION_LIMIT,
  ),
  subagents: rankSlashItems(
    slashCatalog.subagents,
    (name) => name,
    () => "",
    query,
    SLASH_MENTION_LIMIT,
  ),
});

const loadSlashSkills = async () => {
  if (slashSkills.loaded || slashSkills.failed) return;
  try {
    const response = await fetch("/api/skills");
    if (!response.ok) throw new Error("skills");
    const data = await response.json();
    slashSkills.items = Array.isArray(data.skills) ? data.skills : [];
    slashSkills.loaded = true;
  } catch {
    slashSkills.failed = true;
  }
  if (!slashPanel.hidden) updateSlashPanel();
};

const hideSlashPanel = () => {
  slashPanel.hidden = true;
  slashPanel.textContent = "";
  slashItems = [];
  slashSelected = 0;
};

/** 选中候选：命令补 `/name `、技能补 `$name `（只改输入框，不提交、不发新协议）；
 * mention 模式只替换末尾 `$query`／`¥query`／`￥query` token。 */
const pickSlashItem = (index) => {
  const item = slashItems[index];
  if (!item) return;
  if (slashPickMode === "mention") {
    promptInput.value = replaceTrailingMention(promptInput.value, item.name);
  } else {
    promptInput.value = item.kind === "command" ? `/${item.name} ` : `$${item.name} `;
  }
  slashDismissed = true;
  hideSlashPanel();
  scheduleDraftSave();
  promptInput.focus();
};

/** 一组候选（组标题＋可选项；选中项 `aria-selected` 与样式类同步）。 */
const slashGroupNode = (title, rows) => {
  const group = document.createElement("div");
  group.className = "chat-slash__group";
  group.setAttribute("role", "presentation");
  const head = document.createElement("div");
  head.className = "chat-slash__head";
  head.textContent = title;
  group.append(head);
  for (const row of rows) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "chat-slash__item";
    button.setAttribute("role", "option");
    button.setAttribute("aria-selected", row.selected ? "true" : "false");
    if (row.selected) button.classList.add("is-selected");
    const name = document.createElement("span");
    name.className = "chat-slash__name";
    name.textContent = row.label;
    const desc = document.createElement("span");
    desc.className = "chat-slash__desc";
    desc.textContent = row.desc;
    button.append(name, desc);
    button.addEventListener("click", () => pickSlashItem(row.index));
    group.append(button);
  }
  return group;
};

const updateSlashPanel = () => {
  const value = promptInput.value;
  const slash = slashQuery(value);
  const mention = slash === null ? mentionQuery(value) : null;
  if ((slash === null && mention === null) || slashDismissed || running) {
    hideSlashPanel();
    return;
  }
  slashPickMode = slash === null ? "mention" : "slash";
  const groups =
    slashPickMode === "slash"
      ? slashGroups(slash)
      : {
          commands: { items: [], scores: [] },
          skills: rankSlashItems(
            slashSkills.items,
            (skill) => skill.name,
            (skill) => skill.description ?? "",
            mention,
            SLASH_MENTION_LIMIT,
          ),
          subagents: { items: [], scores: [] },
        };
  slashItems = [
    ...groups.commands.items.map((command) => ({
      kind: "command",
      name: command.name,
      desc: t(command.desc, ""),
    })),
    ...groups.skills.items.map((skill) => ({
      kind: "skill",
      name: skill.name,
      desc: skill.description ?? "",
    })),
  ];
  const slashScores = [...groups.commands.scores, ...groups.skills.scores];
  if (slashItems.length === 0 && groups.subagents.items.length === 0 && !slashSkills.failed) {
    hideSlashPanel();
    return;
  }
  // 上游：有 query 时全局键盘默认选中按统一评分选择最佳项（同分取靠前）。
  if (slashNeedsBest && slashScores.length > 0) {
    const bestScore = Math.min(...slashScores);
    slashSelected = slashScores.indexOf(bestScore);
    slashNeedsBest = false;
  }
  if (slashSelected >= slashItems.length) slashSelected = Math.max(slashItems.length - 1, 0);
  slashPanel.textContent = "";
  slashPanel.setAttribute(
    "aria-label",
    slashPickMode === "mention"
      ? tf("gui.slash.group.skills", "技能（{count}）", { count: groups.skills.items.length })
      : t("web.slash.panel", "斜杠命令候选"),
  );
  if (groups.commands.items.length > 0) {
    slashPanel.append(
      slashGroupNode(
        tf("gui.slash.group.commands", "命令（{count}）", {
          count: groups.commands.items.length,
        }),
        slashItems.slice(0, groups.commands.items.length).map((item, index) => ({
          index,
          label: `/${item.name}`,
          desc: item.desc,
          selected: index === slashSelected,
        })),
      ),
    );
  }
  if (groups.skills.items.length > 0 || slashSkills.failed) {
    const offset = groups.commands.items.length;
    const group = slashGroupNode(
      tf("gui.slash.group.skills", "技能（{count}）", {
        count: groups.skills.items.length,
      }),
      slashItems.slice(offset, offset + groups.skills.items.length).map((item, position) => ({
        index: offset + position,
        label: `$${item.name}`,
        desc: item.desc,
        selected: offset + position === slashSelected,
      })),
    );
    if (slashSkills.failed) {
      const note = document.createElement("div");
      note.className = "chat-slash__note";
      note.textContent = t("web.slash.skills_failed", "技能列表不可用");
      group.append(note);
    }
    slashPanel.append(group);
  }
  if (groups.subagents.items.length > 0) {
    const group = document.createElement("div");
    group.className = "chat-slash__group";
    group.setAttribute("role", "presentation");
    const head = document.createElement("div");
    head.className = "chat-slash__head";
    head.textContent = tf("gui.slash.group.subagents", "子代理（{count}）", {
      count: groups.subagents.items.length,
    });
    group.append(head);
    for (const name of groups.subagents.items) {
      const row = document.createElement("div");
      row.className = "chat-slash__item chat-slash__item--readonly";
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", "false");
      const label = document.createElement("span");
      label.className = "chat-slash__name";
      label.textContent = name;
      row.append(label);
      group.append(row);
    }
    slashPanel.append(group);
  }
  slashPanel.hidden = false;
};

/** 面板键盘：↑↓ 选择（回绕）、Enter／Tab 选中、Esc 关闭；返回是否已消费。 */
const handleSlashKeydown = (event) => {
  if (slashPanel.hidden) return false;
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    if (slashItems.length === 0) return false;
    event.preventDefault();
    slashSelected =
      event.key === "ArrowDown"
        ? (slashSelected + 1) % slashItems.length
        : (slashSelected + slashItems.length - 1) % slashItems.length;
    updateSlashPanel();
    return true;
  }
  if (event.key === "Tab" || event.key === "Enter") {
    if (slashItems.length === 0) return false;
    event.preventDefault();
    pickSlashItem(slashSelected);
    return true;
  }
  if (event.key === "Escape") {
    event.preventDefault();
    slashDismissed = true;
    hideSlashPanel();
    return true;
  }
  return false;
};

promptInput.addEventListener("input", () => {
  slashDismissed = false;
  slashSelected = 0;
  slashNeedsBest = true;
  updateSlashPanel();
  void loadSlashSkills();
});
promptInput.addEventListener("keydown", (event) => {
  handleSlashKeydown(event);
});
// 首字符顿号纠正（z.M.083／FR-815；上游 `slash-command-leading-dunhao-alias`）：仅真实输入
// `、`（`beforeinput` 的 `insertText`）且插入位置为全文开头（空选区）时替换为 ASCII `/`，
// 随后复用既有 `/` 面板、过滤与发送解析；粘贴、程序预填与正文中间位置不替换。
promptInput.addEventListener("beforeinput", (event) => {
  if (event.inputType !== "insertText" || event.data !== "、") return;
  if (promptInput.selectionStart !== 0 || promptInput.selectionEnd !== 0) return;
  event.preventDefault();
  promptInput.value = `/${promptInput.value}`;
  promptInput.setSelectionRange(1, 1);
  promptInput.dispatchEvent(new Event("input", { bubbles: true }));
});

// ── 输入历史（z.M.084／FR-811）──────────────────────────────────────────────
// 渲染端 localStorage，有界 30 条；连续重复（trim 后相同）不追加；读路径不去重。
// 空输入或已进入历史浏览态才接管 ↑/↓（不破坏非空草稿的光标移动）。
const PROMPT_HISTORY_KEY = "whcode-prompt-history";
const PROMPT_HISTORY_LIMIT = 30;
let promptHistory = (() => {
  try {
    const raw = window.localStorage.getItem(PROMPT_HISTORY_KEY);
    const parsed = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed)
      ? parsed.filter((entry) => typeof entry === "string").slice(-PROMPT_HISTORY_LIMIT)
      : [];
  } catch {
    return [];
  }
})();
let historyIndex = null;
let historyDraft = "";

const writePromptHistory = () => {
  try {
    window.localStorage.setItem(PROMPT_HISTORY_KEY, JSON.stringify(promptHistory));
  } catch {
    // 存储不可用：历史仅本次页面内存有效，不伪造跨会话持久。
  }
};

const pushPromptHistory = (text) => {
  const trimmed = text.trim();
  if (!trimmed) return;
  const last = promptHistory[promptHistory.length - 1];
  if (last !== undefined && last.trim() === trimmed) return;
  promptHistory.push(text);
  if (promptHistory.length > PROMPT_HISTORY_LIMIT) {
    promptHistory = promptHistory.slice(-PROMPT_HISTORY_LIMIT);
  }
  writePromptHistory();
};

promptInput.addEventListener("keydown", (event) => {
  if (!slashPanel.hidden) return;
  if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
  if (historyIndex === null && promptInput.value.trim() !== "") return;
  if (promptHistory.length === 0) return;
  event.preventDefault();
  if (event.key === "ArrowUp") {
    if (historyIndex === null) {
      historyDraft = promptInput.value;
      historyIndex = promptHistory.length - 1;
    } else if (historyIndex > 0) {
      historyIndex -= 1;
    }
    promptInput.value = promptHistory[historyIndex];
  } else if (historyIndex !== null) {
    if (historyIndex < promptHistory.length - 1) {
      historyIndex += 1;
      promptInput.value = promptHistory[historyIndex];
    } else {
      historyIndex = null;
      promptInput.value = historyDraft;
    }
  } else {
    return;
  }
  const end = promptInput.value.length;
  promptInput.setSelectionRange(end, end);
});

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  const provider = providerSelect.hidden
    ? providerFree.value.trim()
    : providerSelect.value;
  const model = modelSelect.hidden ? "" : modelSelect.value;
  // 思考档位（T469／FR-839）：空值为“自动”，不向请求体写字段。
  const thinking = thinkingSelect.hidden ? "" : thinkingSelect.value;
  const prompt = document.getElementById("chat-prompt").value.trim();
  if (!prompt || !session) return;
  // 运行中再次提交：入队投喂，不新起 turn（z.A.002／FR-808）。
  if (running) {
    await steerRunningTurn(prompt);
    return;
  }
  if (!provider) return;
  // 编辑态（T464／FR-834）：先回退到计划边界，再走原有发送；回退失败即不发送。
  // z.A.001：原消息输入类型随发送带出，服务端按 4.2.0 兼容规则解析替换意图。
  let editOriginalKind = null;
  if (editPlan) {
    editOriginalKind = editPlan.originalKind ?? null;
    try {
      const rewind = await fetch("/api/rewind", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ session, to_seq: editPlan.rewindToSeq }),
      });
      const rewindBody = await rewind.json().catch(() => ({}));
      editPlan = null;
      if (!rewind.ok) {
        status.textContent = t("web.chat.edit_failed", "编辑不可用：{error}", {
          error: rewindBody.message ?? rewind.status,
        });
        return;
      }
    } catch (error) {
      editPlan = null;
      status.textContent = t("web.chat.edit_failed", "编辑不可用：{error}", {
        error: error.message,
      });
      return;
    }
  }
  status.textContent = "生成中…";
  resetLive();
  startApprovalWatch();
  try {
    const body = { session, provider, prompt };
    if (model) body.model = model;
    if (thinking) body.thinking_level = thinking;
    // z.A.001：显式携带本客户端安装身份；匿名路径下不发送（不写空串、不代填）。
    body.clientId = clientIdentity.id;
    // 工具搜索（z.B.012／FR-810）：只在开关打开时发送，默认不带（不改变默认上下文）。
    if (toolSearchToggle?.checked) body.toolSearch = true;
    // 编辑重发的替换意图（z.A.001／FR-810）：只带原消息类型，类型解析在服务端同一
    // 解析器完成（旧客户端缺 `replacementKind` 的兼容口径）。
    if (editOriginalKind) body.editOriginalKind = editOriginalKind;
    // 附件（T463／ADR-128）：只带暂存 ID；字节已在上传时校验并暂存。
    if (pendingAttachments.length > 0) {
      body.attachment_ids = pendingAttachments.map((item) => item.id);
    }
    const response = await fetch("/api/llm/run", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    const payload = await response.json();
    if (!response.ok) {
      const detail = payload.message ?? payload.error?.message ?? response.status;
      status.textContent = `失败：${detail}`;
      showErrorBanner(payload.code ?? payload.error?.code ?? "error", detail);
      return;
    }
    // 非文本意图命令回执（z.A.001／FR-810）：Goal／压缩／副会话不产生 turn，
    // 回执带 `intent`；副会话创建成功后切到子会话（父链在服务端已写入）。
    if (payload.intent) {
      if (payload.intent === "createSelectionSideSession" && payload.session_id) {
        location.assign(`/chat?session=${encodeURIComponent(payload.session_id)}`);
        return;
      }
      status.textContent = t("web.chat.command_done", "已执行：{detail}", {
        detail: payload.applied ?? payload.intent,
      });
      document.getElementById("chat-prompt").value = "";
      void persistDraft("");
      await loadProjectionSnapshot();
      return;
    }
    status.textContent = "完成";
    document.getElementById("chat-prompt").value = "";
    historyIndex = null;
    pushPromptHistory(prompt);
    void persistDraft("");
    // 附件一次性消费（T463）：turn 结束后暂存已移除，本地列表同步清空。
    pendingAttachments.length = 0;
    renderAttachments();
    resetLive();
    // 完成后重取投影快照（turn 头状态只由投影裁决；WS 可用时再续传增量）。
    await loadProjectionSnapshot();
    void loadContextBadge();
  } catch (error) {
    status.textContent = `失败：${error}`;
    showErrorBanner("error", String(error));
  } finally {
    stopApprovalWatch();
  }
});

if (session) {
  connectStream();
  void loadTexts();
  void loadProjectionSnapshot();
  void refreshApprovals();
  void loadModels();
  void loadContextBadge();
  void loadDraft();
} else {
  status.textContent = "缺 session 参数（示例：/chat?session=S-1）";
}
