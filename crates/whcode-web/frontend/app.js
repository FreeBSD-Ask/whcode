// WHCode Web 前端（T093/T094，原生 ESM，无构建链——ADR-014）。
// 断线重连与按游标补齐（T094/FR-605）：轮询 /api/events 以游标增量拉取，
// 连接失败指数退避重连，恢复后从上次游标继续（不重复、不遗漏）。

const state = {
  cursor: 0,
  session: null,
  diffExpanded: false,
  backoffMs: 500,
  backoffMaxMs: 8000,
  connected: false,
  // 工作区 Git（T465／FR-835）：提交两段式的预览说明；改输入即失效。
  gitConfirm: null,
};

// T136/FR-617：只接线挂起状态机；`probeGpu` 不被运行时路径调用——
// WHCode 前端不使用 Canvas/WebGL（ADR-014/FR-618），运行时调用探测即创建 GPU 上下文，
// 违反 NFR-212（默认不创建）。未来引入 Canvas 时按 gui-suspend §3.1 先探测后降级。
import { SuspendMachine, State } from "./suspend.js";
import { loadUiFontSize } from "./appearance.js";

const el = (id) => document.getElementById(id);

// z.M.073／FR-815：平台主修饰键。Apple 平台只认 Command（metaKey），其他平台只认
// Ctrl（ctrlKey）；两者同按不匹配；Primary + Shift／Alt 变体沿用同一主修饰键规则。
const isApplePlatform = () =>
  /Mac|iPhone|iPad|iPod/i.test(`${navigator.platform ?? ""} ${navigator.userAgent ?? ""}`);

const isPrimaryShortcut = (event, { shift = false, alt = false } = {}) => {
  const apple = isApplePlatform();
  const primary = apple ? event.metaKey : event.ctrlKey;
  const secondary = apple ? event.ctrlKey : event.metaKey;
  if (!primary || secondary) return false;
  if (Boolean(event.shiftKey) !== shift || Boolean(event.altKey) !== alt) return false;
  return true;
};

document.addEventListener("keydown", (event) => {
  if (event.defaultPrevented || event.isComposing) return;
  const key = String(event.key ?? "").toLowerCase();
  if (isPrimaryShortcut(event) && (key === "k" || key === "f")) {
    const search = el("session-search");
    if (!search) return;
    event.preventDefault();
    search.focus();
    search.select();
    return;
  }
  if (isPrimaryShortcut(event) && key === "n") {
    const title = el("session-title");
    if (!title) return;
    event.preventDefault();
    title.focus();
  }
});

// 文本层（FR-615，批次 3）：服务端 /api/i18n 下发 zh-CN/en 词条。
// 词条缺失时回落内置默认文本（可见降级，不显示键名）。
let texts = {};

function t(key, fallback, args = {}) {
  let text = typeof texts[key] === "string" ? texts[key] : fallback;
  for (const [name, value] of Object.entries(args)) {
    text = text.split(`{${name}}`).join(String(value));
  }
  return text;
}

/** 加载文本层并应用到静态标签（data-i18n）与 <html lang/dir>。 */
async function loadLocale() {
  // 语言选择（FR-625）：显式 `?locale=` 优先；否则交给服务端链解析
  // （Accept-Language → ui.locale → WHCODE_UI_LOCALE → LANG/LC_ALL → zh-CN）——
  // 不在客户端抢用 navigator.language，避免绕过服务端默认链。
  const explicit = new URL(window.location.href).searchParams.get("locale");
  const query = explicit ? `?locale=${encodeURIComponent(explicit)}` : "";
  const data = await fetchJson(`/api/i18n${query}`);
  texts = data.entries || {};
  document.documentElement.lang = data.locale || explicit || "zh-CN";
  document.documentElement.dir = data.rtl ? "rtl" : "ltr";
  for (const node of document.querySelectorAll("[data-i18n]")) {
    const key = node.dataset.i18n;
    if (typeof texts[key] === "string") {
      node.textContent = texts[key];
    }
  }
  for (const node of document.querySelectorAll("[data-i18n-placeholder]")) {
    const key = node.dataset.i18nPlaceholder;
    if (typeof texts[key] === "string") {
      node.placeholder = texts[key];
    }
  }
  setConnected(state.connected);
  updateCursorLabel();
  syncTaskGroupToggle();
}

function updateCursorLabel() {
  el("event-cursor").textContent = t("web.cursor", "游标 {n}", { n: state.cursor });
}

function setConnected(connected) {
  state.connected = connected;
  el("connection-state").textContent = connected
    ? t("web.conn.connected", "已连接")
    : t("web.conn.disconnected", "未连接");
}

// 动效总开关（T133/FR-613）：尊重 prefers-reduced-motion，默认关闭非必要动效。
const animationsEnabled =
  window.matchMedia("(prefers-reduced-motion: no-preference)").matches;

// 认证 token（ADR-023）：仅从 URL fragment（#token=…）读取——fragment 由浏览器本地
// 保存、**从不发送给服务器**（§10.2 禁止 query token）；内存保存，不写 localStorage。
const authToken = (() => {
  const hash = new URLSearchParams(window.location.hash.replace(/^#/, ""));
  const token = hash.get("token");
  return token && token.trim() ? token.trim() : null;
})();

// 同源守卫：请求路径必须是同源相对路径（以 / 开头且不以 // 开头）。浏览器前端不存在
// 服务端 SSRF，但绝对地址会把 Authorization 令牌发给外部主机，故在发出请求前显式拒绝。
function sameOriginPath(url) {
  if (typeof url !== "string" || !url.startsWith("/") || url.startsWith("//")) {
    throw new Error("请求路径必须是同源相对路径");
  }
  return url;
}

async function fetchJson(url) {
  const headers = {};
  if (authToken !== null) {
    headers["Authorization"] = `Bearer ${authToken}`;
  }
  const response = await fetch(sameOriginPath(url), { headers });
  if (!response.ok) {
    throw new Error(`HTTP ${response.status}`);
  }
  return response.json();
}

// 写命令（FR-609）：POST + JSON 体；错误信封与 CUI 同源（code/message/retryable/details）。
// 破坏性命令**默认只预览**，确认按钮在预览成功后才启用（与 CUI --dry-run/--yes 同语义）。
async function postJson(url, payload) {
  const headers = { "Content-Type": "application/json" };
  if (authToken !== null) {
    headers["Authorization"] = `Bearer ${authToken}`;
  }
  const response = await fetch(sameOriginPath(url), {
    method: "POST",
    headers,
    body: JSON.stringify(payload),
  });
  const data = await response.json().catch(() => ({}));
  if (!response.ok) {
    const reason = data.message ? `${data.code}: ${data.message}` : `HTTP ${response.status}`;
    throw new Error(reason);
  }
  return data;
}

function setActionStatus(text, isError = false) {
  const node = el("action-status");
  node.textContent = text;
  node.dataset.state = isError ? "error" : "ok";
}

/** 包装写命令：统一错误呈现（可操作、不责怪用户），成功后刷新视图。 */
async function runAction(label, action) {
  try {
    const result = await action();
    setActionStatus(`${label}：${result ?? "ok"}`);
    return true;
  } catch (error) {
    setActionStatus(t("web.action.failed", "操作失败", { error: error.message, label }), true);
    return false;
  }
}

// 会话清单（FR-101／FR-746）：搜索/排序/归档分组经同一应用服务
// （`session_directory`），GUI 与 Web 语义同源；渲染按签名去重（避免每秒重建 DOM）。
let lastSessionsSignature = "";

// 侧栏查询状态（初始值取 URL，便于深链；空值即默认）。
const initialParams = new URLSearchParams(location.search);
const sessionQuery = {
  q: initialParams.get("q") ?? "",
  sort: initialParams.get("sort") ?? "last_active",
  group: initialParams.get("group") === "all" ? "all" : "active",
  unread: initialParams.get("unread") === "1",
  page: Number.parseInt(initialParams.get("page") ?? "1", 10) || 1,
};

/** 每页会话数（T442／G2-06；与 GUI 14 行／页同量级，服务端再封顶 50）。 */
const SESSION_PAGE_SIZE = 20;

/** 有界输入去抖：侧栏搜索不按键触发请求风暴。 */
function debounce(fn, wait) {
  let timer = null;
  return (...args) => {
    clearTimeout(timer);
    timer = setTimeout(() => fn(...args), wait);
  };
}

// 会话行悬浮卡片（z.M.134／FR-813；上游 `task-row-hover-details`）：300ms 意图后
// 在行右侧显示任务上下文（会话 cwd／工作区根、最近活动、分支与变更统计、任务进度、
// 未读）；指针移入卡片不关闭；触屏不打开；Escape／点击外部关闭。
const SESSION_HOVER_DELAY_MS = 300;
const SESSION_HOVER_HIDE_MS = 150;
const SESSION_HOVER_GAP = 8;
const sessionHoverCard = el("session-hover-card");
const sessionHoverHoverable =
  typeof window.matchMedia !== "function" ||
  window.matchMedia("(hover: hover)").matches;
let sessionHoverTimer = null;
let sessionHoverHideTimer = null;
let sessionHoverSession = null;
let workspaceStatusCache = null;
let workspaceStatusPending = null;

/** 相对时间（与 GUI `relative_time_label` 同源口径：刚刚／分钟／小时／天）。 */
function relativeTimeLabel(thenMs) {
  const then = Number(thenMs);
  if (!Number.isFinite(then)) return t("gui.time.now", "刚刚");
  const minutes = Math.max(0, Math.floor((Date.now() - then) / 60000));
  if (minutes < 1) return t("gui.time.now", "刚刚");
  if (minutes < 60) return t("gui.time.minutes", "{n} 分钟前", { n: minutes });
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return t("gui.time.hours", "{n} 小时前", { n: hours });
  return t("gui.time.days", "{n} 天前", { n: Math.floor(hours / 24) });
}

/** 工作区状态按需读一次（首次悬停时取；失败静默隐藏分支行，不轮询）。 */
function ensureWorkspaceStatus() {
  if (workspaceStatusCache !== null) return Promise.resolve(workspaceStatusCache);
  if (workspaceStatusPending === null) {
    workspaceStatusPending = fetchJson("/api/workspace/status")
      .then((status) => {
        workspaceStatusCache = status;
        return status;
      })
      .catch(() => null);
  }
  return workspaceStatusPending;
}

/** 路径末尾分隔符裁剪（仅展示比较用）。 */
function trimHoverPath(value) {
  let text = String(value ?? "");
  while (text.endsWith("/") || text.endsWith("\\")) {
    text = text.slice(0, -1);
  }
  return text;
}

/** 会话展示路径：cwd 为相对路径时按工作区根拼接（z.M.134：worktree 会话显示完整目录）。 */
function sessionHoverPath(session, workspaceRoot) {
  const cwd = typeof session.cwd === "string" ? session.cwd.trim() : "";
  const root = typeof workspaceRoot === "string" ? workspaceRoot.trim() : "";
  if (!cwd) return root;
  const absolute =
    cwd.startsWith("/") ||
    (cwd.length >= 3 && cwd[1] === ":" && (cwd[2] === "/" || cwd[2] === "\\"));
  if (absolute || !root) return cwd;
  return `${trimHoverPath(root)}/${cwd}`;
}

/** 悬浮卡片文本行：只展示任务上下文，不复制项目身份；无来源的字段不伪造。 */
function sessionHoverLines(session, status, workspaceRoot) {
  const title =
    session.title && String(session.title).trim() ? session.title : session.id;
  const lines = [title];
  const path = sessionHoverPath(session, workspaceRoot);
  if (path) lines.push(`${t("gui.session.hover.path", "路径")} ${path}`);
  lines.push(
    `${t("gui.session.hover.recent", "最近活动")} ${relativeTimeLabel(session.last_active_at_ms)}`,
  );
  // 分支与变更统计取 `status`（z.M.134：worktree 会话按 cwd 单独查询的只读快照）；
  // 非 Git 或查询失败时静默隐藏分支行，不伪造。
  if (status && status.is_repository) {
    lines.push(
      status.branch
        ? `${t("gui.session.hover.branch", "分支")} ${status.branch}`
        : t("gui.session.hover.detached", "游离 HEAD"),
    );
    const staged = status.staged ?? 0;
    const unstaged = status.unstaged ?? 0;
    const untracked = status.untracked ?? 0;
    if (staged + unstaged + untracked > 0) {
      lines.push(
        t(
          "gui.session.hover.changes",
          "暂存 {staged} · 未暂存 {unstaged} · 未跟踪 {untracked}",
          { staged, unstaged, untracked },
        ),
      );
    }
  }
  const tasksTotal = Number(session.tasks_total ?? 0);
  if (tasksTotal > 0) {
    lines.push(
      t("gui.session.hover.tasks", "任务 {active}/{total}", {
        active: session.tasks_active ?? 0,
        total: tasksTotal,
      }),
    );
  }
  const unread = Number(session.unread ?? 0);
  if (unread > 0) {
    lines.push(t("gui.session.hover.unread", "未读 {count}", { count: unread }));
  }
  return lines;
}

function renderSessionHoverCard(session, status, workspaceRoot) {
  if (!sessionHoverCard) return;
  sessionHoverCard.textContent = "";
  sessionHoverLines(session, status, workspaceRoot).forEach((line, index) => {
    const row = document.createElement("div");
    row.className =
      index === 0 ? "session-hover-card__title" : "session-hover-card__line";
    row.textContent = line;
    sessionHoverCard.append(row);
  });
}

function positionSessionHoverCard(anchor) {
  if (!sessionHoverCard) return;
  sessionHoverCard.hidden = false;
  const rect = anchor.getBoundingClientRect();
  const card = sessionHoverCard.getBoundingClientRect();
  const viewportWidth = window.innerWidth || 1024;
  const viewportHeight = window.innerHeight || 768;
  let left = rect.right + SESSION_HOVER_GAP;
  if (left + card.width > viewportWidth) {
    left = Math.max(SESSION_HOVER_GAP, rect.left - SESSION_HOVER_GAP - card.width);
  }
  let top = rect.top;
  if (top + card.height > viewportHeight) {
    top = Math.max(SESSION_HOVER_GAP, viewportHeight - card.height - SESSION_HOVER_GAP);
  }
  sessionHoverCard.style.left = `${Math.round(left)}px`;
  sessionHoverCard.style.top = `${Math.round(top)}px`;
}

/** 会话 cwd 的只读 Git 快照（z.M.134）：每次悬停按需查询，失败返回 null，不轮询。 */
function fetchSessionCwdStatus(cwd) {
  return fetchJson(
    `/api/workspace/status?path=${encodeURIComponent(cwd)}`,
  ).catch(() => null);
}

/**
 * 解析悬浮卡片状态（z.M.134）：cwd 缺省或等于工作区根时用工作区状态；否则按 cwd
 * 单独查询只读快照。返回 `{ workspaceRoot, status }`。
 */
function resolveSessionHover(session) {
  return ensureWorkspaceStatus().then((workspaceStatus) => {
    const workspaceRoot =
      workspaceStatus && typeof workspaceStatus.root === "string"
        ? workspaceStatus.root.trim()
        : "";
    const cwd = typeof session.cwd === "string" ? session.cwd.trim() : "";
    if (
      !cwd ||
      !workspaceRoot ||
      trimHoverPath(cwd) === trimHoverPath(workspaceRoot)
    ) {
      return { workspaceRoot, status: workspaceStatus };
    }
    return fetchSessionCwdStatus(cwd).then((status) => ({
      workspaceRoot,
      status,
    }));
  });
}

function showSessionHoverCard(anchor, session) {
  if (!sessionHoverCard) return;
  sessionHoverSession = session.id;
  const cachedRoot =
    workspaceStatusCache && typeof workspaceStatusCache.root === "string"
      ? workspaceStatusCache.root.trim()
      : "";
  const cwd = typeof session.cwd === "string" ? session.cwd.trim() : "";
  const sameRoot =
    !cwd || !cachedRoot || trimHoverPath(cwd) === trimHoverPath(cachedRoot);
  renderSessionHoverCard(
    session,
    sameRoot ? workspaceStatusCache : null,
    cachedRoot,
  );
  positionSessionHoverCard(anchor);
  resolveSessionHover(session).then(({ workspaceRoot, status }) => {
    if (
      sessionHoverSession === session.id &&
      sessionHoverCard &&
      !sessionHoverCard.hidden
    ) {
      renderSessionHoverCard(session, status, workspaceRoot);
      positionSessionHoverCard(anchor);
    }
  });
}

function cancelSessionHoverTimers() {
  if (sessionHoverTimer !== null) {
    clearTimeout(sessionHoverTimer);
    sessionHoverTimer = null;
  }
  if (sessionHoverHideTimer !== null) {
    clearTimeout(sessionHoverHideTimer);
    sessionHoverHideTimer = null;
  }
}

function scheduleSessionHover(anchor, session) {
  if (!sessionHoverHoverable) return;
  if (sessionHoverHideTimer !== null) {
    clearTimeout(sessionHoverHideTimer);
    sessionHoverHideTimer = null;
  }
  if (sessionHoverTimer !== null) return;
  sessionHoverTimer = setTimeout(() => {
    sessionHoverTimer = null;
    showSessionHoverCard(anchor, session);
  }, SESSION_HOVER_DELAY_MS);
}

function hideSessionHoverCard() {
  cancelSessionHoverTimers();
  sessionHoverSession = null;
  if (sessionHoverCard) sessionHoverCard.hidden = true;
}

function scheduleSessionHoverHide() {
  if (sessionHoverTimer !== null) {
    clearTimeout(sessionHoverTimer);
    sessionHoverTimer = null;
  }
  if (sessionHoverHideTimer !== null) return;
  sessionHoverHideTimer = setTimeout(() => {
    sessionHoverHideTimer = null;
    hideSessionHoverCard();
  }, SESSION_HOVER_HIDE_MS);
}

if (sessionHoverCard) {
  sessionHoverCard.addEventListener("pointerenter", () => {
    if (sessionHoverHideTimer !== null) {
      clearTimeout(sessionHoverHideTimer);
      sessionHoverHideTimer = null;
    }
  });
  sessionHoverCard.addEventListener("pointerleave", scheduleSessionHoverHide);
}
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") hideSessionHoverCard();
});
document.addEventListener("pointerdown", (event) => {
  if (!sessionHoverCard || sessionHoverCard.hidden) return;
  if (event.target !== sessionHoverCard && !sessionHoverCard.contains(event.target)) {
    hideSessionHoverCard();
  }
});

async function loadSessions() {
  const params = new URLSearchParams({
    sort: sessionQuery.sort,
    group: sessionQuery.group,
    page: String(sessionQuery.page),
    page_size: String(SESSION_PAGE_SIZE),
  });
  if (sessionQuery.q.trim() !== "") {
    params.set("q", sessionQuery.q.trim());
  }
  if (sessionQuery.unread) {
    params.set("unread", "1");
  }
  const data = await fetchJson(`/api/sessions?${params.toString()}`);
  const sessions = data.sessions ?? [];
  // 组织态（T442／G2-06）：未读与任务进度参与重绘签名，否则游标/任务变化不刷新。
  const signature = JSON.stringify(
    sessions.map((s) => [
      s.id,
      s.title,
      s.stage,
      s.status,
      s.archived,
      s.group,
      s.pinned,
      s.unread,
      s.tasks_total,
      s.tasks_active,
    ]),
  );
  if (signature === lastSessionsSignature) {
    updateSessionHighlight();
  } else {
    lastSessionsSignature = signature;
    const list = el("session-list");
    list.textContent = "";
    let currentGroup = null;
    for (const session of sessions) {
      const group = session.group ?? "active";
      if (group !== currentGroup) {
        currentGroup = group;
        const heading = document.createElement("li");
        heading.className = "group-title";
        heading.dataset.group = group;
        heading.textContent =
          group === "archived"
            ? t("web.session.group_archived", "归档")
            : group === "pinned"
              ? t("web.session.group_pinned", "置顶")
              : t("web.session.group_active", "活跃");
        list.append(heading);
      }
      const item = document.createElement("li");
      // 行文本（T442／G2-06）：置顶、未读、任务进度与 GUI 同源（读取层派生，不复制状态）。
      const pin = session.pinned ? "★ " : "";
      const unread = session.unread > 0 ? `•${session.unread} ` : "";
      const tasks =
        session.tasks_total > 0
          ? ` ·${session.tasks_active}/${session.tasks_total}`
          : "";
      item.textContent = `${pin}${unread}${session.id} ${session.title} [${session.stage}]${tasks}`;
      if (session.unread > 0) {
        item.classList.add("unread");
        item.setAttribute(
          "aria-label",
          t("web.session.unread", "{title}（{count} 条未读）", {
            title: session.title,
            count: session.unread,
          }),
        );
      }
      item.dataset.session = session.id;
      item.tabIndex = 0;
      item.setAttribute("role", "button");
      item.addEventListener("click", () => selectSession(session.id));
      item.addEventListener("keydown", (event) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          selectSession(session.id);
        }
      });
      // z.M.134：指针悬停（300ms 意图）与键盘聚焦延迟打开悬浮卡片；触屏不打开。
      item.addEventListener("pointerenter", (event) => {
        if (event.pointerType === "touch") return;
        scheduleSessionHover(item, session);
      });
      item.addEventListener("pointerleave", scheduleSessionHoverHide);
      item.addEventListener("focus", () => scheduleSessionHover(item, session));
      item.addEventListener("blur", scheduleSessionHoverHide);
      list.append(item);
    }
    updateSessionHighlight();
  }
  renderSessionPages(data);
  // 页码越界（筛选或删除后）：夹到末页并重取一次，避免停在空页。
  const pages = Math.max(
    1,
    Math.ceil((data.total ?? sessions.length) / SESSION_PAGE_SIZE),
  );
  if (sessions.length === 0 && sessionQuery.page > pages) {
    sessionQuery.page = pages;
    loadSessions().catch(() => {});
    return;
  }
  if (state.session === null && sessions.length > 0) {
    selectSession(sessions[0].id); // 无 ?session= 参数时自动选中首个会话
  }
}

/** 分页条（T442／G2-06）：上一页／下一页与页码；单页时不渲染，减少噪音。 */
function renderSessionPages(data) {
  const bar = el("session-pages");
  if (!bar) {
    return;
  }
  bar.textContent = "";
  const total = data.total ?? (data.sessions ?? []).length;
  const pages = Math.max(1, Math.ceil(total / SESSION_PAGE_SIZE));
  if (pages <= 1) {
    return;
  }
  const prev = document.createElement("button");
  prev.type = "button";
  prev.textContent = t("web.session.page_prev", "上一页");
  prev.disabled = sessionQuery.page <= 1;
  prev.addEventListener("click", () => {
    sessionQuery.page = Math.max(1, sessionQuery.page - 1);
    loadSessions().catch(() => {});
  });
  const label = document.createElement("span");
  label.textContent = t("web.session.page_label", "{page}/{pages}", {
    page: sessionQuery.page,
    pages,
  });
  const next = document.createElement("button");
  next.type = "button";
  next.textContent = t("web.session.page_next", "下一页");
  next.disabled = sessionQuery.page >= pages;
  next.addEventListener("click", () => {
    sessionQuery.page = Math.min(pages, sessionQuery.page + 1);
    loadSessions().catch(() => {});
  });
  bar.append(prev, label, next);
}

/** 侧栏控件：搜索（去抖）/排序/含归档/仅未读；渐进增强（无 JS 时服务端直出默认列表）。 */
function wireSessionControls() {
  const search = el("session-search");
  const sort = el("session-sort");
  const archived = el("session-show-archived");
  const unread = el("session-unread-only");
  if (!search || !sort || !archived || !unread) {
    return;
  }
  search.value = sessionQuery.q;
  sort.value = sessionQuery.sort;
  archived.checked = sessionQuery.group === "all";
  unread.checked = sessionQuery.unread;
  search.addEventListener(
    "input",
    debounce(() => {
      sessionQuery.q = search.value;
      sessionQuery.page = 1;
      loadSessions().catch(() => {});
    }, 200),
  );
  sort.addEventListener("change", () => {
    sessionQuery.sort = sort.value;
    sessionQuery.page = 1;
    loadSessions().catch(() => {});
  });
  archived.addEventListener("change", () => {
    sessionQuery.group = archived.checked ? "all" : "active";
    sessionQuery.page = 1;
    loadSessions().catch(() => {});
  });
  unread.addEventListener("change", () => {
    sessionQuery.unread = unread.checked;
    sessionQuery.page = 1;
    loadSessions().catch(() => {});
  });
}

// ── 内容检索（z.M.080／FR-780）──────────────────────────────────────────────
// 经 `GET /api/search` 检索消息正文（最新命中优先、有界 20 条），与侧栏标题/ID
// 过滤（FR-746）分工；命中行只用 textContent 构造（正文不可信，不拼 HTML），
// 点选或回车切换会话；`ranked=false` 时在状态行显式标注“子串匹配”（不冒充排序）。
function wireContentSearch() {
  const form = el("content-search-form");
  const input = el("content-search");
  const status = el("content-search-status");
  const list = el("content-search-hits");
  if (!form || !input || !status || !list) {
    return;
  }
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    const needle = input.value.trim();
    if (!needle) {
      status.textContent = t("web.content.needle_required", "请输入检索词");
      list.textContent = "";
      return;
    }
    void searchContent(needle, status, list);
  });
}

async function searchContent(needle, status, list) {
  try {
    const data = await fetchJson(
      `/api/search?q=${encodeURIComponent(needle)}&limit=20`,
    );
    const hits = data.hits ?? [];
    list.textContent = "";
    if (hits.length === 0) {
      status.textContent = t("web.content.empty", "无命中");
      return;
    }
    let summary = t("web.content.result", "命中 {count} 条", { count: hits.length });
    if (data.ranked === false) {
      summary += t("web.content.substring", "（子串匹配）");
    }
    status.textContent = summary;
    for (const hit of hits) {
      const item = document.createElement("li");
      const role = hit.role ?? "?";
      const title = hit.session_title ?? hit.session_id ?? "";
      item.textContent = `${title} · ${role} · ${hit.snippet ?? ""}`;
      const sessionId = typeof hit.session_id === "string" ? hit.session_id : "";
      if (sessionId !== "") {
        item.tabIndex = 0;
        item.setAttribute("role", "button");
        item.dataset.session = sessionId;
        item.addEventListener("click", () => selectSession(sessionId));
        item.addEventListener("keydown", (event) => {
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            selectSession(sessionId);
          }
        });
      }
      list.appendChild(item);
    }
  } catch (error) {
    list.textContent = "";
    status.textContent = t("web.content.failed", "检索失败：{error}", {
      error: error.message,
    });
  }
}

/** 切换当前会话：重置游标与事件日志，立即拉取任务/状态/事件，并同步 URL。 */
function selectSession(sessionId) {
  if (state.session === sessionId) {
    updateSessionHighlight();
    return;
  }
  state.session = sessionId;
  state.cursor = 0;
  el("event-log").textContent = "";
  updateCursorLabel();
  const url = new URL(window.location.href);
  url.searchParams.set("session", sessionId);
  window.history.replaceState(null, "", url);
  updateSessionHighlight();
  loadTasks().catch(() => {});
  pollEvents().catch(() => {});
}

/** 选中态（aria-current；样式不依赖颜色）。 */
function updateSessionHighlight() {
  for (const item of document.querySelectorAll("#session-list li")) {
    item.setAttribute(
      "aria-current",
      item.dataset.session === state.session ? "true" : "false",
    );
  }
}

// 检查点浏览（FR-748）：列表＋差分摘要；回滚能力由服务端显式降级，不伪造可回滚。
async function loadCheckpoints(taskId) {
  const list = el("checkpoint-list");
  const hint = el("checkpoint-hint");
  list.textContent = "";
  try {
    const data = await fetchJson(`/api/checkpoints?task=${encodeURIComponent(taskId)}`);
    hint.textContent =
      data.rollback?.supported === false
        ? t("web.checkpoints.degraded", "回滚执行未实现（显式降级）：本页仅提供浏览与差分摘要")
        : t("web.checkpoints.ready", "回滚可用");
    if ((data.checkpoints ?? []).length === 0) {
      const empty = document.createElement("li");
      empty.textContent = t("web.checkpoints.empty", "该任务暂无检查点");
      list.append(empty);
      return;
    }
    for (const point of data.checkpoints) {
      const item = document.createElement("li");
      const bits = [`#${point.step}`, point.id, point.delta_summary];
      if (point.artifact_refs > 0) {
        bits.push(t("web.checkpoints.refs", "产物引用 {count}", { count: point.artifact_refs }));
      }
      item.textContent = bits.join(" · ");
      list.append(item);
    }
    if (data.truncated) {
      const truncated = document.createElement("li");
      truncated.className = "meta-line";
      truncated.textContent = t("web.checkpoints.truncated", "检查点超过上限，清单已截断");
      list.append(truncated);
    }
  } catch (error) {
    hint.textContent = t("web.checkpoints.failed", "读取检查点失败：{error}", {
      error: error.message,
    });
  }
}

// 任务视图（FR-103，批次 1）：会话范围的任务总览 + 活跃任务（有界）。
// 任务视图组织态（z.L.057）：阶段分组 ↔ 时间线分桶（九级阶梯，与 GUI
// `whcode_app::calendar::timeline_bucket` 同口径：本地日历日、自然周起点按 UI 语言
// en／ja／ko／pt-BR／id-ID／hi 从周日，其余从周一起）。偏好记 localStorage。
const TASK_TIMELINE_KEY = "whcode-task-timeline";
let taskTimeline = false;
try {
  taskTimeline = localStorage.getItem(TASK_TIMELINE_KEY) === "timeline";
} catch {
  taskTimeline = false;
}
const SUNDAY_FIRST_LOCALES = ["en", "ja", "ko", "pt-BR", "id-ID", "hi"];
const weekStartsOnSunday = (locale) => SUNDAY_FIRST_LOCALES.includes(locale);
const localDayNumber = (ms) => {
  const date = new Date(ms);
  return Math.round(Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) / 86400000);
};
const timelineBucketKey = (timestampMs, nowMs, sundayFirst) => {
  const now = new Date(nowMs);
  const today = localDayNumber(nowMs);
  const day = localDayNumber(timestampMs);
  const daysAgo = today - day;
  const weekday = now.getDay();
  const back = (weekday + (sundayFirst ? 0 : 6)) % 7;
  const weekStart = today - back;
  const monthStart = Math.round(Date.UTC(now.getFullYear(), now.getMonth(), 1) / 86400000);
  const lastMonthStart = Math.round(
    Date.UTC(now.getFullYear(), now.getMonth() - 1, 1) / 86400000,
  );
  if (daysAgo <= 0) return "today";
  if (daysAgo === 1) return "yesterday";
  if (daysAgo <= 3) return `daysAgo:${daysAgo}`;
  if (day >= weekStart) return "thisWeek";
  if (day >= weekStart - 7) return "lastWeek";
  if (day >= monthStart) return "thisMonth";
  if (day >= lastMonthStart) return "lastMonth";
  return "older";
};
const TIMELINE_BUCKET_FALLBACKS = {
  today: "今天",
  yesterday: "昨天",
  thisWeek: "本周",
  lastWeek: "上周",
  thisMonth: "本月",
  lastMonth: "上月",
  older: "更早",
};
const TIMELINE_BUCKET_ORDER = [
  "today",
  "yesterday",
  "daysAgo:2",
  "daysAgo:3",
  "thisWeek",
  "lastWeek",
  "thisMonth",
  "lastMonth",
  "older",
];
const timelineBucketLabel = (key) => {
  if (key.startsWith("daysAgo:")) {
    return t("gui.task.bucket.days_ago", "{days} 天前", {
      days: key.slice("daysAgo:".length),
    });
  }
  return t(`gui.task.bucket.${key}`, TIMELINE_BUCKET_FALLBACKS[key] ?? key);
};
/** 任务分组：阶段分组（默认）或时间线分桶；返回 [{label, count, tasks}]。 */
const taskGroups = (tasks, stageCounts) => {
  if (taskTimeline) {
    const now = Date.now();
    const sundayFirst = weekStartsOnSunday(document.documentElement.lang || "zh-CN");
    const buckets = new Map();
    for (const task of tasks) {
      const key = timelineBucketKey(Number(task.updated_at_ms ?? 0), now, sundayFirst);
      if (!buckets.has(key)) buckets.set(key, []);
      buckets.get(key).push(task);
    }
    return TIMELINE_BUCKET_ORDER.filter((key) => buckets.has(key)).map((key) => ({
      label: timelineBucketLabel(key),
      count: buckets.get(key).length,
      tasks: buckets.get(key),
    }));
  }
  const grouped = new Map();
  for (const task of tasks) {
    const key = task.stage || "";
    if (!grouped.has(key)) grouped.set(key, []);
    grouped.get(key).push(task);
  }
  const orderedStages = [
    ...Object.keys(stageCounts).filter((stage) => grouped.has(stage)),
    ...[...grouped.keys()].filter((stage) => !(stage in stageCounts)),
  ];
  return orderedStages.map((stage) => ({
    label: stage || "-",
    count: stageCounts[stage] ?? grouped.get(stage).length,
    tasks: grouped.get(stage),
  }));
};
function syncTaskGroupToggle() {
  const button = el("task-group-toggle");
  if (!button) return;
  button.textContent = taskTimeline
    ? t("gui.task.group_timeline", "按时间线分组")
    : t("gui.task.group_status", "按状态分组");
}

async function loadTasks() {
  const session = state.session;
  if (!session) {
    return;
  }
  const data = await fetchJson(`/api/tasks?session=${encodeURIComponent(session)}`);
  if (session !== state.session) {
    return; // 会话已切换：丢弃过期响应
  }
  const list = el("task-list");
  list.textContent = "";
  const summary = document.createElement("li");
  summary.textContent = t(
    "web.task.progress",
    "完成 {done}/{total} · 阻塞 {blocked}",
    { total: data.total, done: data.done, blocked: data.blocked },
  );
  list.append(summary);
  if (data.truncated) {
    const truncated = document.createElement("li");
    truncated.className = "meta-line";
    truncated.textContent = t(
      "web.task.truncated",
      "任务卡片超过上限，已截断（总览计数仍为全量）",
    );
    list.append(truncated);
  }
  // 组织态（z.L.057）：按阶段分组或按时间线分桶渲染（`taskGroups` 统一给出组与顺序）；
  // 组标题只放数据字段名／桶文案与计数；组内保留原卡片逻辑。
  const tasks = data.tasks ?? data.active ?? [];
  for (const group of taskGroups(tasks, data.by_stage ?? {})) {
    const header = document.createElement("li");
    header.className = "task-stage-header";
    header.textContent = `${group.label} · ${group.count}`;
    list.append(header);
    for (const task of group.tasks) {
      // 任务卡片（FR-747）：父链依赖做缩进呈现；重试计数原样展示（不推断）。
      const item = document.createElement("li");
    const depth = Math.min((task.depends_on ?? []).length, 3);
    item.style.paddingInlineStart = `${depth * 16}px`;
    const parts = [`${task.id} ${task.title} [${task.status}]`];
    if (task.retry_count > 0) {
      parts.push(t("web.task.retries", "重试 {count} 次", { count: task.retry_count }));
    }
    if ((task.depends_on ?? []).length > 0) {
      parts.push(
        t("web.task.depends", "依赖 {depends}", {
          depends: task.depends_on.join(" → "),
        }),
      );
    }
    item.textContent = parts.join(" · ");
    item.tabIndex = 0;
    item.setAttribute("role", "button");
    const openCheckpoints = () => loadCheckpoints(task.id);
    item.addEventListener("click", openCheckpoints);
    item.addEventListener("keydown", (event) => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        openCheckpoints().catch(() => {});
      }
    });
    // 写命令（FR-609）：重试/中止与 CUI `task retry|abort` 同一应用服务（仅运行中）。
    const actions =
      task.status === "running"
        ? [
            ["web.task.retry", "重试", retryTask],
            ["web.task.abort", "中止", abortTask],
          ]
        : [];
    for (const [labelKey, fallback, handler] of actions) {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = t(labelKey, fallback);
      button.dataset.task = task.id;
      button.addEventListener("click", () => {
        void runAction(t(labelKey, fallback), () => handler(task.id));
      });
      item.append(" ", button);
    }
      list.append(item);
    }
  }
}

// 事件增量（T094/FR-605）：从游标补齐，恢复后不重复不遗漏。
// 并发守卫：会话切换时 selectSession 与轮询循环可能同时从游标 0 拉取——
// 在途请求不重入；响应到达时会话已切换则丢弃；seq <= cursor 一律跳过（去重）。
let eventsInFlight = false;

async function pollEvents() {
  const session = state.session;
  if (!session || eventsInFlight) {
    return;
  }
  eventsInFlight = true;
  try {
    const data = await fetchJson(
      `/api/events?session=${encodeURIComponent(session)}&after=${state.cursor}`,
    );
    if (session !== state.session) {
      return; // 会话已切换：丢弃过期响应
    }
    const log = el("event-log");
    for (const event of data.events ?? []) {
      if (event.seq <= state.cursor) {
        continue; // 游标去重
      }
      log.textContent += `${event.seq} ${event.kind}\n`;
      state.cursor = event.seq;
    }
    updateCursorLabel();
  } finally {
    eventsInFlight = false;
  }
}

// ---- 写命令（FR-609）：会话、任务、清理与运行时 ----
// 每条命令与服务端 `POST /api/*` 一一对应，语义与 CUI 相同（FR-604）：
// 破坏性操作先预览，确认按钮在预览成功后才启用；删除当前会话后清空选择。

let archiveArmed = null; // 已预览的归档目标（防止对未预览的会话直接归档）
let deleteArmed = null; // 已预览的删除目标（防止对未预览的会话直接删除）
let purgeArmed = null; // 已预览的清理判据（毫秒时间点）

async function createSession(title) {
  const data = await postJson("/api/sessions/new", { title });
  lastSessionsSignature = ""; // 强制重建列表
  await loadSessions();
  selectSession(data.session.id);
  return data.session.id;
}

async function renameCurrentSession(title) {
  if (!state.session) {
    throw new Error(t("web.session.none", "未选择会话"));
  }
  const data = await postJson("/api/sessions/rename", {
    session: state.session,
    title,
  });
  lastSessionsSignature = "";
  await loadSessions();
  return data.session.title;
}

async function previewArchiveCurrentSession() {
  if (!state.session) {
    throw new Error(t("web.session.none", "未选择会话"));
  }
  const target = state.session;
  await postJson("/api/sessions/archive", {
    session: target,
    archived: true,
  });
  archiveArmed = target;
  el("session-archive-confirm").disabled = false;
  return t("web.session.archive_preview_result", "将归档会话 {session}——确认后执行", {
    session: target,
  });
}

async function confirmArchiveCurrentSession() {
  if (archiveArmed === null) {
    throw new Error(t("web.session.archive_preview_required", "须先预览再确认归档"));
  }
  const target = archiveArmed;
  await postJson("/api/sessions/archive", {
    session: target,
    archived: true,
    confirm: true,
  });
  archiveArmed = null;
  el("session-archive-confirm").disabled = true;
  lastSessionsSignature = "";
  await loadSessions();
  return t("web.session.archived", "已归档会话 {session}", { session: target });
}

async function previewDeleteCurrentSession() {
  if (!state.session) {
    throw new Error(t("web.session.none", "未选择会话"));
  }
  const data = await postJson("/api/sessions/delete", { session: state.session });
  deleteArmed = state.session;
  el("session-delete-confirm").disabled = false;
  return t("web.session.delete_preview_result", "将删除：事件 {events} · 任务 {tasks}", {
    events: data.counts?.events ?? 0,
    tasks: data.counts?.tasks ?? 0,
  });
}

async function confirmDeleteCurrentSession() {
  if (deleteArmed === null) {
    throw new Error(t("web.session.preview_required", "须先预览再确认删除"));
  }
  const target = deleteArmed;
  const data = await postJson("/api/sessions/delete", { session: target, confirm: true });
  deleteArmed = null;
  el("session-delete-confirm").disabled = true;
  if (state.session === target) {
    state.session = null;
    state.cursor = 0;
    el("event-log").textContent = "";
    el("task-list").textContent = "";
    const url = new URL(window.location.href);
    url.searchParams.delete("session");
    window.history.replaceState(null, "", url);
  }
  lastSessionsSignature = "";
  await loadSessions();
  return t("web.session.deleted", "已删除 {n} 个会话", {
    n: data.deleted_sessions?.length ?? 0,
  });
}

// ---- 会话分享（z.O.099／FR-822／FR-844）：两段式确认（预检→令牌→确认） ----
// 与 CUI／GUI 同口径：缺省只预检材料（事件／任务数、截断、降级计数）并给确认令牌；
// 带令牌才写盘（导出）或删除（撤销）；取消不落盘；`out`／`path` 为工作区相对路径，
// 越界与覆盖由服务端拒绝（前端只回显服务端结果，不自行拼路径）。
let sharePlan = null;
let shareRevokePlan = null;

async function planShareExport() {
  if (!state.session) {
    throw new Error(t("gui.share.no_session", "先选择一个会话"));
  }
  const data = await postJson("/api/sessions/share/plan", { session: state.session });
  sharePlan = { session: state.session, confirmation: data.confirmation };
  const groups = data.degraded?.groups ?? [];
  const degraded = groups.reduce((sum, group) => sum + (group.count ?? 0), 0);
  const parts = [
    t("gui.share.materials", "事件 {events} · 任务 {tasks}", {
      events: data.events ?? 0,
      tasks: data.tasks ?? 0,
    }),
  ];
  if (data.truncated) {
    parts.push(t("gui.share.truncated", "事件超出上限，导出将截断"));
  }
  if (degraded > 0) {
    parts.push(t("gui.share.degraded", "降级 {n} 项（未上传文件／简化显示）", { n: degraded }));
  }
  const view = el("share-plan-view");
  view.textContent = parts.join("；");
  view.hidden = false;
  el("share-confirm").disabled = false;
  return t("web.share.planned", "预检完成，确认后导出（取消不生成包）");
}

async function confirmShareExport() {
  if (sharePlan === null) {
    throw new Error(t("web.share.plan_required", "须先预检再确认导出"));
  }
  const out = el("share-out").value.trim();
  if (!out) {
    throw new Error(t("web.share.out_required", "请填写导出路径（工作区相对路径）"));
  }
  const data = await postJson("/api/sessions/share/export", {
    session: sharePlan.session,
    out,
    confirmation: sharePlan.confirmation,
  });
  sharePlan = null;
  el("share-confirm").disabled = true;
  const view = el("share-plan-view");
  view.hidden = true;
  view.textContent = "";
  return t("gui.share.done", "已导出：{path}（SHA-256 {hash}）", {
    path: data.path ?? out,
    hash: data.sha256 ?? "",
  });
}

function cancelShareExport() {
  sharePlan = null;
  el("share-confirm").disabled = true;
  const view = el("share-plan-view");
  view.hidden = true;
  view.textContent = "";
  setActionStatus(t("web.share.cancelled", "已取消（未生成分享包）"), false);
}

async function planShareRevoke() {
  const path = el("share-revoke-path").value.trim();
  if (!path) {
    throw new Error(t("web.share.revoke_path_required", "请填写分享包路径"));
  }
  const data = await postJson("/api/sessions/share/revoke/plan", { path });
  shareRevokePlan = { path: data.path ?? path, confirmation: data.confirmation };
  const view = el("share-revoke-view");
  view.textContent = t("gui.share.revoke_materials", "将删除本地分享包（{bytes} 字节）", {
    bytes: data.bytes ?? 0,
  });
  view.hidden = false;
  el("share-revoke-confirm").disabled = false;
  return t("web.share.revoke_planned", "撤销预检完成，确认后删除");
}

async function confirmShareRevoke() {
  if (shareRevokePlan === null) {
    throw new Error(t("web.share.revoke_plan_required", "须先撤销预检再确认"));
  }
  const data = await postJson("/api/sessions/share/revoke", {
    path: shareRevokePlan.path,
    confirmation: shareRevokePlan.confirmation,
  });
  shareRevokePlan = null;
  el("share-revoke-confirm").disabled = true;
  const view = el("share-revoke-view");
  view.hidden = true;
  view.textContent = "";
  el("share-revoke-path").value = "";
  return t("gui.share.revoked", "已撤销：{path}", { path: data.path ?? "" });
}

function cancelShareRevoke() {
  shareRevokePlan = null;
  el("share-revoke-confirm").disabled = true;
  const view = el("share-revoke-view");
  view.hidden = true;
  view.textContent = "";
}

async function retryTask(taskId) {
  const data = await postJson("/api/tasks/retry", { task: taskId });
  await loadTasks();
  return `${data.task.id} → ${data.task.status}`;
}

async function abortTask(taskId) {
  const data = await postJson("/api/tasks/abort", { task: taskId });
  await loadTasks();
  return `${data.task.id} → ${data.task.status}`;
}

function purgeCutoffMs() {
  const days = Number.parseInt(el("purge-days").value, 10);
  if (!Number.isFinite(days) || days < 1) {
    throw new Error(t("web.cleanup.bad_days", "保留天数必须 ≥ 1"));
  }
  return Date.now() - days * 86_400_000;
}

async function previewPurge() {
  const cutoff = purgeCutoffMs();
  const data = await postJson("/api/purge", { before_ms: cutoff });
  purgeArmed = cutoff;
  el("purge-confirm").disabled = false;
  el("purge-result").textContent = JSON.stringify(data, null, 2);
  return t("web.cleanup.preview_result", "将清理 {sessions} 个会话", {
    sessions: data.selected_sessions?.length ?? 0,
  });
}

async function confirmPurge() {
  if (purgeArmed === null) {
    throw new Error(t("web.cleanup.preview_required", "须先预览再确认清理"));
  }
  const data = await postJson("/api/purge", {
    before_ms: purgeArmed,
    confirm: true,
  });
  purgeArmed = null;
  el("purge-confirm").disabled = true;
  el("purge-result").textContent = JSON.stringify(data, null, 2);
  lastSessionsSignature = "";
  await loadSessions();
  return t("web.cleanup.done", "已清理 {sessions} 个会话", {
    sessions: data.deleted_sessions?.length ?? 0,
  });
}

/** 运行时清单（FR-702/609）：只读声明，`available = null` 表示本路径未探测。 */
async function loadRuntimes() {
  const data = await fetchJson("/api/runtimes");
  const list = el("runtime-list");
  list.textContent = "";
  if (!data.wired) {
    const item = document.createElement("li");
    item.textContent = t("web.runtimes.unwired", "运行时清单未接线");
    list.append(item);
    return;
  }
  for (const runtime of data.runtimes ?? []) {
    const item = document.createElement("li");
    const stateText =
      runtime.available === null
        ? t("web.runtimes.unknown", "未探测")
        : runtime.available
          ? t("web.runtimes.available", "可用")
          : t("web.runtimes.unavailable", "不可用");
    item.textContent = `${runtime.name} [${runtime.capability}] ${stateText}`;
    list.append(item);
  }
}

// 轮询循环：失败退避重连（T094/FR-605），恢复后重置退避。
// FR-617：挂起期间**暂停主动轮询**——取消定时器、游标保留，恢复后从游标续拉
// （不重复、不遗漏）。实测缺陷修复（2026-10-22）：此前挂起期间定时器照常触发。
let pollTimer = null;
let suspendMachine = null;
let pollTicks = 0;

function schedulePoll(delayMs) {
  if (pollTimer !== null) {
    window.clearTimeout(pollTimer);
    pollTimer = null;
  }
  if (suspendMachine !== null && suspendMachine.state !== State.Active) {
    return; // 挂起/恢复中不排轮询；恢复由 onChange(Active) 重启（FR-617）。
  }
  pollTimer = window.setTimeout(pollLoop, delayMs);
}

async function pollLoop() {
  pollTimer = null;
  if (suspendMachine !== null && suspendMachine.state !== State.Active) {
    return; // 挂起竞态：即使定时器已触发也不再发起请求。
  }
  try {
    await loadSessions();
    await pollEvents();
    pollTicks += 1;
    if (pollTicks % 15 === 0) {
      await loadTasks(); // 任务变化低频：每 15 个轮询（≈15s）刷新一次
    }
    if (!state.connected) {
      state.backoffMs = 500;
    }
    setConnected(true);
  } catch {
    setConnected(false);
    state.backoffMs = Math.min(state.backoffMs * 2, state.backoffMaxMs);
  }
  schedulePoll(state.connected ? 1000 : state.backoffMs);
}

// 上下文读取面（FR-622）：/api/context 与 TUI/GUI 同源（预算/来源/截断原因）。
async function loadContext() {
  const list = el("context-list");
  const summary = el("context-summary");
  const usageLine = el("context-usage");
  if (!state.session) {
    summary.textContent = t("web.context.no_session", "未选择会话");
    if (usageLine) {
      usageLine.textContent = "";
    }
    list.textContent = "";
    return;
  }
  const body = await fetchJson(`/api/context?session=${encodeURIComponent(state.session)}`);
  summary.textContent = t("web.context.summary", "预算 {consumed}/{budget} · 来源 {sources} · 截断 {truncated}", {
    consumed: body.consumed_budget ?? 0,
    budget: body.budget_tokens ?? 0,
    sources: (body.sources ?? []).join("、") || "-",
    truncated: body.truncated_reason ?? "-",
  });
  // 用量合计（REC-006 增量四-a）：与 /api/context 的 usage／usage_error 同源投影。
  // 读取失败与“无用量”分开：前者显式标“未读取”，不把缺省当成零合计（信号链完备）。
  if (usageLine) {
    if (body.usage_error != null) {
      usageLine.textContent = t("web.context.usage_unavailable", "用量未读取");
    } else {
      const usage = body.usage ?? {};
      usageLine.textContent = t(
        "web.context.usage",
        "用量：{turns} 轮 · {model_requests} 次请求 · {tool_calls} 次工具调用 · {input_tokens}/{output_tokens} tokens · 缓存 {cached_prompt_tokens}",
        {
          turns: usage.turns ?? 0,
          model_requests: usage.model_requests ?? 0,
          tool_calls: usage.tool_calls ?? 0,
          input_tokens: usage.input_tokens ?? 0,
          output_tokens: usage.output_tokens ?? 0,
          cached_prompt_tokens: usage.cached_prompt_tokens ?? 0,
        },
      );
    }
  }
  const items = body.items ?? [];
  if (items.length === 0) {
    list.textContent = "";
    const empty = document.createElement("li");
    empty.textContent = t("web.context.empty", "（正确的空：预算内无可装入条目）");
    list.append(empty);
    return;
  }
  list.textContent = "";
  for (const item of items) {
    const row = document.createElement("li");
    row.textContent = `${item.role} · ${item.content_ref} · ${item.token_count}t`;
    list.append(row);
  }
}

// diff 读取面（FR-622）：/api/diff 与 TUI/GUI 同一 converge 路径（有界 ≤200 行）。
async function loadDiff() {
  const list = el("diff-list");
  const summary = el("diff-summary");
  const toggle = el("diff-toggle");
  if (!state.session) {
    summary.textContent = t("web.diff.no_session", "未选择会话");
    list.textContent = "";
    if (toggle) {
      toggle.hidden = true; // 无会话时隐藏开关
    }
    return;
  }
  // T446／FR-817 跟进：折叠/展开开关。默认折叠（不传 expanded）；展开态加
  // `expanded=1` 让服务端返回完整行（与 GUI diff 视图同语义）。渲染逻辑不变，
  // 折叠态读 body.folded、展开态服务端回平铺的 differences。
  const params = new URLSearchParams({ session: state.session });
  if (state.diffExpanded) {
    params.set("expanded", "1");
  }
  const body = await fetchJson(`/api/diff?${params.toString()}`);
  // 切换按钮：折叠态显示「展开」，展开态显示「折叠」；复用既有 13 语言词条。
  if (toggle) {
    toggle.hidden = false;
    toggle.textContent = state.diffExpanded
      ? t("gui.diff.collapse", "折叠")
      : t("gui.diff.expand", "展开");
  }
  summary.textContent = t("web.diff.summary", "任务 {total} · 通过 {pass} / 失败 {fail} / 未测 {untested}{truncated}", {
    total: body.task_count ?? 0,
    pass: body.pass_count ?? 0,
    fail: body.fail_count ?? 0,
    untested: body.not_tested_count ?? 0,
    truncated: body.truncated ? t("web.diff.truncated", "（超限截断）") : "",
  });
  const differences = body.differences ?? [];
  // T446／FR-817：`folded` 由服务端用 app 同一折叠函数产出（与 GUI diff 视图同语义：
  // 变更行全留、上下文只留变更前后与首尾若干行，其余连续上下文折叠为计数行）。
  // 缺省回退平铺 `differences`（旧服务端或展开态）。折叠计数复用 `gui.diff.folded`
  // 词条（13 语言已覆盖，语义相同），避免重复新增同名文案。
  const folded = Array.isArray(body.folded) ? body.folded : null;
  list.textContent = "";
  if (differences.length === 0) {
    const empty = document.createElement("li");
    empty.textContent = t("web.diff.empty", "（无差异：全部验收条件通过）");
    list.append(empty);
    return;
  }
  if (folded) {
    for (const row of folded) {
      const li = document.createElement("li");
      if (typeof row.folded === "number") {
        li.className = "diff-line folded";
        li.textContent = t("gui.diff.folded", "已折叠 {n} 行上下文", { n: row.folded });
      } else {
        const marker = row.marker ?? " ";
        // T260：+ 增 / - 删 / 上下文；颜色只是增强，标记字符始终保留。
        li.className =
          marker === "+" ? "diff-line add" : marker === "-" ? "diff-line del" : "diff-line ctx";
        li.textContent = `${marker}${row.text ?? ""}`;
      }
      list.append(li);
    }
    return;
  }
  for (const line of differences) {
    const row = document.createElement("li");
    // T260：+ 增 / - 删 / 上下文；颜色只是增强，标记字符始终保留。
    row.className =
      line.marker === "+" ? "diff-line add" : line.marker === "-" ? "diff-line del" : "diff-line ctx";
    row.textContent = `${line.marker}${line.text}`;
    list.append(row);
  }
}

// 工作区 Git（T465／FR-835）：状态与条目来自应用层有界解析（与 GUI 顶栏同源）；
// 暂存可逆、提交两段确认（先预览，说明未改动才可确认）。非 Git 与失败都显式。
const GIT_LIST_LIMIT = 50;

async function loadGit() {
  const summary = el("git-summary");
  const list = el("git-list");
  let status;
  try {
    status = await fetchJson("/api/workspace/status");
  } catch (error) {
    summary.textContent = t("web.git.error", "工作区状态读取失败：{error}", {
      error: error.message,
    });
    list.textContent = "";
    return;
  }
  if (!status.is_repository) {
    summary.textContent = t("web.git.not_repo", "非 Git 工作区：{path}", {
      path: status.root || "",
    });
    list.textContent = "";
    return;
  }
  const branch = status.branch || t("web.git.detached", "分离头指针");
  summary.textContent = t(
    "web.git.summary",
    "分支 {branch} · 已暂存 {staged} · 未暂存 {unstaged} · 未跟踪 {untracked}",
    {
      branch,
      staged: status.staged ?? 0,
      unstaged: status.unstaged ?? 0,
      untracked: status.untracked ?? 0,
    },
  );
  list.textContent = "";
  const entries = Array.isArray(status.entries) ? status.entries : [];
  if (entries.length === 0) {
    const empty = document.createElement("li");
    empty.textContent = t("web.git.empty", "（工作区干净）");
    list.append(empty);
    return;
  }
  for (const entry of entries.slice(0, GIT_LIST_LIMIT)) {
    const item = document.createElement("li");
    const code = document.createElement("code");
    code.textContent = entry.code || "";
    const pathText = document.createElement("span");
    pathText.textContent = entry.path || "";
    item.append(code, pathText);
    // 冲突条目不提供单边动作（需先解决冲突），与 GUI 同口径。
    if (!entry.conflicted) {
      const staged = entry.index && entry.index !== "." && entry.index !== "?";
      const label = staged ? t("web.git.unstage", "取消暂存") : t("web.git.stage", "暂存");
      const button = document.createElement("button");
      button.type = "button";
      button.className = staged ? "ghost" : "";
      button.textContent = label;
      button.addEventListener("click", () => {
        void runAction(label, async () => {
          await postJson("/api/workspace/git/stage", {
            paths: [entry.path],
            stage: !staged,
          });
          await loadGit();
          return t("web.git.stage_done", "已更新索引");
        });
      });
      item.append(button);
    }
    list.append(item);
  }
  const rest = entries.length - GIT_LIST_LIMIT;
  if (rest > 0) {
    const more = document.createElement("li");
    more.textContent = t("web.git.rest", "另有 {n} 项未列出", { n: rest });
    list.append(more);
  }
}

/** 接线 Git 区域：刷新、暂存（逐条）、提交预览→确认（说明未改动才可确认）。 */
function wireGit() {
  el("git-refresh").addEventListener("click", () => {
    void runAction(t("web.git.refresh", "刷新"), async () => {
      await loadGit();
      return t("web.git.refreshed", "已刷新");
    });
  });
  el("git-commit-preview").addEventListener("click", () => {
    const message = el("git-message").value;
    void runAction(t("web.git.commit_preview", "提交预览"), async () => {
      const body = await postJson("/api/workspace/git/commit", { message });
      state.gitConfirm = message;
      el("git-commit-confirm").disabled = false;
      return t("web.git.commit_planned", "预览通过（{n} 字符）；确认后执行", {
        n: body.message_chars ?? 0,
      });
    });
  });
  el("git-commit-confirm").addEventListener("click", () => {
    const message = el("git-message").value;
    if (state.gitConfirm !== message) {
      setActionStatus(t("web.git.commit_changed", "说明已改动：请重新预览"), true);
      return;
    }
    void runAction(t("web.git.commit_confirm", "确认提交"), async () => {
      await postJson("/api/workspace/git/commit", { message, confirm: true });
      state.gitConfirm = null;
      el("git-commit-confirm").disabled = true;
      el("git-message").value = "";
      await loadGit();
      return t("web.git.commit_done", "已提交");
    });
  });
  loadGit().catch(() => {});
}

// 事件导出（FR-205）：/api/events/export 复用与 CUI 同一脱敏口径，下载为文件。
async function exportEvents(format) {
  if (!state.session) {
    setActionStatus(t("web.context.no_session", "未选择会话"), true);
    return;
  }
  const url = `/api/events/export?session=${encodeURIComponent(state.session)}&format=${format}`;
  const headers = {};
  if (authToken !== null) {
    headers["Authorization"] = `Bearer ${authToken}`;
  }
  const response = await fetch(url, { headers });
  if (!response.ok) {
    throw new Error(`HTTP ${response.status}`);
  }
  const text = await response.text();
  const blob = new Blob([text], {
    type: format === "jsonl" ? "application/x-ndjson" : "application/json",
  });
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  link.download = `events-${state.session}.${format}`;
  link.click();
  URL.revokeObjectURL(link.href);
  setActionStatus(t("web.export.done", "导出完成"), false);
}

// 标签切换（T197/T198）：ARIA tablist 标准模式——roving tabindex + 方向键/Home/End
// 循环切换；面板用 role="tabpanel" 与 aria-labelledby 关联。不新增定时器。
function selectTab(name, options = {}) {
  const tabs = Array.from(document.querySelectorAll("#tabs button"));
  const target = tabs.find((tab) => tab.dataset.tab === name);
  if (!target) {
    return;
  }
  for (const tab of tabs) {
    const selected = tab === target;
    tab.setAttribute("aria-selected", selected ? "true" : "false");
    tab.tabIndex = selected ? 0 : -1;
  }
  // ADR-102：顶栏标题跟随当前视图——侧栏标签是导航主入口，标题只作位置提示。
  const titleNode = document.getElementById("view-title");
  if (titleNode) {
    titleNode.textContent = (target.textContent || "").trim();
  }
  for (const section of document.querySelectorAll("main section")) {
    section.hidden = section.id !== `view-${name}`;
  }
  if (options.focus) {
    target.focus();
  }
  // 读取面按需加载（FR-622）：切到上下文/diff 时拉取当前会话数据。
  if (name === "context") {
    loadContext().catch(() => {});
  } else if (name === "diff") {
    loadDiff().catch(() => {});
    loadGit().catch(() => {});
  }
  if (animationsEnabled) {
    // 仅 opacity（GPU 合成友好，T133）；reduced-motion 时无动效。
    el("main").style.opacity = "0.6";
    window.setTimeout(() => {
      el("main").style.opacity = "";
    }, 150);
  }
}

/** 接线 tablist：点击选中；方向键循环（RTL 下方向反转）；Home/End 首尾。 */
function wireTabs() {
  const tabs = Array.from(document.querySelectorAll("#tabs button"));
  for (const tab of tabs) {
    tab.addEventListener("click", () => selectTab(tab.dataset.tab));
    tab.addEventListener("keydown", (event) => {
      const index = tabs.indexOf(tab);
      // `dir` 由异步语言解析写入，必须在按键时读取；在接线时快照会漏掉 RTL。
      const step = document.documentElement.dir === "rtl" ? -1 : 1;
      let next = null;
      if (event.key === "ArrowRight" || event.key === "ArrowDown") {
        next = tabs[(index + step + tabs.length) % tabs.length];
      } else if (event.key === "ArrowLeft" || event.key === "ArrowUp") {
        next = tabs[(index - step + tabs.length) % tabs.length];
      } else if (event.key === "Home") {
        next = tabs[0];
      } else if (event.key === "End") {
        next = tabs[tabs.length - 1];
      }
      if (next !== null) {
        event.preventDefault();
        selectTab(next.dataset.tab, { focus: true });
      }
    });
  }
}

document.addEventListener("DOMContentLoaded", () => {
  loadUiFontSize();
  const params = new URLSearchParams(window.location.search);
  state.session = params.get("session");
  // 标签导航（T198）：先接线，保证键盘可用性与首屏状态一致。
  wireTabs();
  // 侧栏过滤/排序/归档/未读控件与内容检索面板（z.M.080）：只在启动时接线一次。
  wireSessionControls();
  wireContentSearch();

  // 挂起状态机（T136/FR-617）：visibilitychange + blur/focus 判定；恢复去抖
  // ≥250 ms；恢复时取一次快照并丢弃中间帧（轮询游标即快照——不重复不遗漏）。
  const machine = new SuspendMachine(() => {
    // 恢复（去抖到期、单次）：从游标续拉；后续轮询由 onChange(Active) 重启。
    loadTasks().catch(() => {});
    loadStatus().catch(() => {});
    pollEvents().catch(() => {});
  });
  suspendMachine = machine;
  machine.attach(() => state.cursor);
  machine.onChange((newState) => {
    if (newState === State.Active) {
      if (state.connected) {
        setConnected(true);
      }
      schedulePoll(250); // 恢复后尽快续拉（FR-617：单次全量刷新后继续正常节奏）。
    } else {
      // 挂起/恢复中：暂停主动轮询（FR-617）。
      if (pollTimer !== null) {
        window.clearTimeout(pollTimer);
        pollTimer = null;
      }
      if (newState === State.Recovering) {
        el("connection-state").textContent = t("web.recovering", "恢复中…");
      }
    }
  });
  window.addEventListener("unload", () => machine.detach());

  // 主题运行时切换（T175/FR-625）：服务端注入 data-theme 为默认；`?theme=` 与
  // 选择器写 localStorage（可见、可改、可撤销——选“默认”即移除恢复服务端默认）。
  const THEMES = ["eink-day", "eink-night", "amoled-night", "terminal-green"];
  const urlTheme = params.get("theme");
  if (urlTheme && THEMES.includes(urlTheme)) {
    localStorage.setItem("whcode-theme", urlTheme);
  }
  const applyTheme = (theme) => {
    if (THEMES.includes(theme)) {
      document.documentElement.dataset.theme = theme;
    }
  };
  const storedTheme = localStorage.getItem("whcode-theme");
  if (storedTheme) {
    applyTheme(storedTheme);
  }
  const themeSelect = el("theme-select");
  if (storedTheme) {
    themeSelect.value = storedTheme;
  }
  themeSelect.addEventListener("change", () => {
    const value = themeSelect.value;
    if (!value) {
      localStorage.removeItem("whcode-theme");
      document.documentElement.dataset.theme = "";
      delete document.documentElement.dataset.theme;
      return;
    }
    localStorage.setItem("whcode-theme", value);
    applyTheme(value);
  });
  // 文本层失败不阻塞界面（内置默认文本可见）。
  loadLocale().catch(() => {});
  // 任务视图组织态切换（z.L.057）：阶段分组 ↔ 时间线分桶；偏好记 localStorage。
  const taskGroupToggle = el("task-group-toggle");
  if (taskGroupToggle) {
    syncTaskGroupToggle();
    taskGroupToggle.addEventListener("click", () => {
      taskTimeline = !taskTimeline;
      try {
        localStorage.setItem(TASK_TIMELINE_KEY, taskTimeline ? "timeline" : "stage");
      } catch {
        // 存储不可用：仅本页内存生效（不阻断切换）。
      }
      syncTaskGroupToggle();
      loadTasks().catch(() => {});
    });
  }
  // 带 ?session= 直接进入时首屏即拉取任务（否则要等第 15 个轮询周期）。
  if (state.session) {
    loadTasks().catch(() => {});
  }

  // 写命令接线（FR-609）：所有按钮走同一 POST 路径；破坏性命令须先预览。
  el("session-create").addEventListener("submit", (event) => {
    event.preventDefault();
    const title = el("session-title").value.trim();
    if (!title) {
      setActionStatus(t("web.session.title_required", "请输入会话标题"), true);
      return;
    }
    void runAction(t("web.session.create", "新建"), () => createSession(title)).then((ok) => {
      if (ok) el("session-title").value = "";
    }).catch(() => {});
  });
  el("session-rename").addEventListener("click", () => {
    const title = el("session-rename-title").value.trim();
    if (!title) {
      setActionStatus(t("web.session.title_required", "请输入会话标题"), true);
      return;
    }
    void runAction(t("web.session.rename", "重命名"), () => renameCurrentSession(title));
  });
  el("session-archive").addEventListener("click", () => {
    void runAction(t("web.session.archive_preview", "归档预览"), previewArchiveCurrentSession);
  });
  el("session-archive-confirm").addEventListener("click", () => {
    void runAction(t("web.session.archive_confirm", "确认归档"), confirmArchiveCurrentSession);
  });
  el("session-delete-preview").addEventListener("click", () => {
    void runAction(t("web.session.delete_preview", "删除预览"), previewDeleteCurrentSession);
  });
  el("session-delete-confirm").addEventListener("click", () => {
    void runAction(t("web.session.delete_confirm", "确认删除"), confirmDeleteCurrentSession);
  });
  // 会话分享两段式（z.O.099／FR-844）：预检→确认导出；撤销预检→确认删除；取消不落盘。
  el("share-plan").addEventListener("click", () => {
    void runAction(t("gui.share.title", "分享会话"), planShareExport);
  });
  el("share-confirm").addEventListener("click", () => {
    void runAction(t("gui.share.confirm", "确认导出"), confirmShareExport);
  });
  el("share-cancel").addEventListener("click", () => cancelShareExport());
  el("share-revoke-plan").addEventListener("click", () => {
    void runAction(t("web.share.revoke_plan", "撤销预检"), planShareRevoke);
  });
  el("share-revoke-confirm").addEventListener("click", () => {
    void runAction(t("gui.share.revoke_confirm", "确认删除"), confirmShareRevoke);
  });
  el("share-revoke-cancel").addEventListener("click", () => cancelShareRevoke());
  el("purge-preview").addEventListener("click", () => {
    void runAction(t("web.cleanup.preview", "预览"), previewPurge);
  });
  el("purge-confirm").addEventListener("click", () => {
    void runAction(t("web.cleanup.confirm", "确认清理"), confirmPurge);
  });
  el("export-json").addEventListener("click", () => {
    void runAction(t("web.export.json", "导出 JSON"), () => exportEvents("json"));
  });
  el("export-jsonl").addEventListener("click", () => {
    void runAction(t("web.export.jsonl", "导出 JSONL"), () => exportEvents("jsonl"));
  });
  // diff 展开/折叠开关（T446／FR-817 跟进）：切换后重新拉取，保持滚动位置尽量不跳
  // （按钮位于列表上方，重渲染 #diff-list 不影响其自身位置）。
  el("diff-toggle").addEventListener("click", () => {
    state.diffExpanded = !state.diffExpanded;
    loadDiff().catch(() => {});
  });
  wireGit();
  loadRuntimes().catch(() => {});
  pollLoop().catch(() => {});
});
