#!/usr/bin/env python3
"""GUI 自动化证据（FR-715／T151）：四套主题截图、按键验证、空闲资源采样。

判据（见 `specs/001-whcode-harness/spec.md` FR-712／FR-713／FR-714）：
- 四套主题的客户端区域只出现该主题的精确色值（另计中间灰比例；真灰口径见 pixel_stats）；
- 先经命令面板离开默认对话视图（该视图内全局字符快捷键被门控），再验证
  按键 `3` 切视图（窗口标题随之变化）、`t` 循环六套主题（不重启）、`q` 退出码 0；
- 空闲 10 s 的 RSS／私有内存／线程／句柄／CPU 落盘，供 Check 252 判定；
- 最小化 10 s 的 CPU 增量（停绘）与还原后的标题／画面（FR-714）。

用法：
    python .github/scripts/gui-probe.py [--exe target/release/whcode.exe] [--out artifacts/gui-run-2026-10-23]

工作区建在仓库外的临时目录，避免污染仓库。

坐标与尺寸口径：脚本先声明 per-monitor v2 DPI 感知（全部按物理像素），再把窗口
调整到能完整落在主屏内的尺寸后截图；报告记录 `dpi_scale`、默认客户端尺寸与
调整后尺寸，避免把“窗口超出屏幕”误当成渲染问题。
"""

from __future__ import annotations

import argparse
import ctypes
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time
from ctypes import wintypes

from PIL import ImageGrab

REPO = pathlib.Path(__file__).resolve().parents[2]


def _safe_path(raw: str, *bases: pathlib.Path) -> pathlib.Path:
    """把 CLI 路径限制在允许根内（SonarCloud pythonsecurity:S8707）。

    exe/out 限定在仓库根；workspace 另允许系统临时目录（脚本自己也会在其中
    创建临时工作区）。realpath 规范化后按 base + 分隔符前缀判定。
    """
    resolved = os.path.realpath(raw)
    for base in bases:
        base_dir = os.path.realpath(base)
        if resolved == base_dir or resolved.startswith(base_dir + os.sep):
            return pathlib.Path(resolved)
    allowed = "、".join(os.path.realpath(base) for base in bases)
    raise SystemExit(f"路径越界（必须在 {allowed} 内）：{raw}")
THEMES = ("eink-day", "eink-night", "amoled-night", "terminal-green")
# 主题环序＝GuiTheme::next 的真实顺序（crates/whcode-gui/src/lib.rs）：四套铁律
# 主题之后是 whcode-day／whcode-night（FR-739／FR-740）。循环断言必须按六拍
# 计算，否则第三拍起会落到调色板之外而被判 None（2026-11-23 CI 实测）。
CYCLE_ORDER = (
    "eink-day",
    "eink-night",
    "amoled-night",
    "terminal-green",
    "whcode-day",
    "whcode-night",
)
THEME_PALETTES = {
    "eink-day": ("#FFFFFF", "#000000"),
    "eink-night": ("#000000", "#FFFFFF"),
    "amoled-night": ("#000000", "#E6E6E6"),
    "terminal-green": ("#000000", "#00FF00"),
    # whcode 系色值与 whcode_domain::theme_tokens 冻结值一致（单一事实源）。
    "whcode-day": ("#F8F8F8", "#262626"),
    "whcode-night": ("#161616", "#D4D4D4"),
}

# 坐标口径统一为物理像素：否则 GetClientRect 返回的是 DPI 虚拟化后的逻辑像素，
# 与 ImageGrab 的物理像素不一致，会在非 100% 缩放下截错区域。
try:
    if not ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4)):
        raise OSError("SetProcessDpiAwarenessContext 失败")
except (AttributeError, OSError):
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(2)
    except (AttributeError, OSError):
        ctypes.windll.user32.SetProcessDPIAware()

user32 = ctypes.WinDLL("user32", use_last_error=True)
kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
user32.EnumWindows.argtypes = [
    ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM),
    wintypes.LPARAM,
]
user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
user32.GetWindowThreadProcessId.restype = wintypes.DWORD
user32.GetForegroundWindow.restype = wintypes.HWND
user32.AttachThreadInput.argtypes = [wintypes.DWORD, wintypes.DWORD, wintypes.BOOL]
user32.BringWindowToTop.argtypes = [wintypes.HWND]
user32.SetFocus.argtypes = [wintypes.HWND]
user32.IsWindowVisible.argtypes = [wintypes.HWND]
user32.GetWindowRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
user32.GetClientRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
user32.ClientToScreen.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.POINT)]
user32.SetForegroundWindow.argtypes = [wintypes.HWND]
user32.ShowWindow.argtypes = [wintypes.HWND, ctypes.c_int]
user32.GetWindowTextW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
user32.GetWindowTextLengthW.argtypes = [wintypes.HWND]
user32.IsIconic.argtypes = [wintypes.HWND]
user32.SetWindowPos.argtypes = [
    wintypes.HWND,
    wintypes.HWND,
    ctypes.c_int,
    ctypes.c_int,
    ctypes.c_int,
    ctypes.c_int,
    ctypes.c_uint,
]
user32.GetDpiForWindow.argtypes = [wintypes.HWND]
user32.GetDpiForWindow.restype = ctypes.c_uint
user32.keybd_event.argtypes = [wintypes.BYTE, wintypes.BYTE, wintypes.DWORD, ctypes.c_size_t]
user32.VkKeyScanW.argtypes = [wintypes.WCHAR]
user32.VkKeyScanW.restype = ctypes.c_short

VK_3 = 0x33
VK_6 = 0x36
VK_CONTROL = 0x11
VK_K = 0x4B
VK_Q = 0x51
VK_R = 0x52
VK_RETURN = 0x0D
VK_T = 0x54
SW_MINIMIZE = 6
SW_RESTORE = 9
SWP_NOZORDER = 0x0004
SWP_NOACTIVATE = 0x0010


def find_window(pid: int) -> int:
    found: list[int] = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def callback(hwnd, _):  # noqa: ANN001
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and user32.IsWindowVisible(hwnd):
            found.append(hwnd)
            return False
        return True

    user32.EnumWindows(callback, 0)
    return found[0] if found else 0


def fit_window(hwnd: int, client_w: int = 1100, client_h: int = 900) -> list[int]:
    """把窗口移到左上角并调整到完整可见的物理尺寸，返回调整后的客户端尺寸。

    应用默认窗口是 1200×800 **逻辑**像素；在 200% 缩放的屏幕上等于 2400×1600
    物理像素，超出屏幕后截图会被裁切。这里按物理像素给出可完整容纳的客户端区域，
    并把实际尺寸记入证据（资源预算仍以帧缓冲像素数为准）。
    """
    window_rect = wintypes.RECT()
    client_rect = wintypes.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(window_rect))
    user32.GetClientRect(hwnd, ctypes.byref(client_rect))
    frame_w = (window_rect.right - window_rect.left) - client_rect.right
    frame_h = (window_rect.bottom - window_rect.top) - client_rect.bottom
    screen_w = user32.GetSystemMetrics(0)
    screen_h = user32.GetSystemMetrics(1)
    width = min(client_w, screen_w - 20) + frame_w
    height = min(client_h, screen_h - 80) + frame_h
    user32.SetWindowPos(hwnd, 0, 10, 10, width, height, SWP_NOZORDER | SWP_NOACTIVATE)
    time.sleep(0.5)
    user32.GetClientRect(hwnd, ctypes.byref(client_rect))
    return [client_rect.right, client_rect.bottom]


def on_screen(box: list[int]) -> bool:
    """客户端区域是否完整落在主屏内（截图有效性的前置条件）。"""
    return (
        box[0] >= 0
        and box[1] >= 0
        and box[2] <= user32.GetSystemMetrics(0)
        and box[3] <= user32.GetSystemMetrics(1)
    )


def window_title(hwnd: int) -> str:
    length = user32.GetWindowTextLengthW(hwnd)
    buffer = ctypes.create_unicode_buffer(length + 1)
    user32.GetWindowTextW(hwnd, buffer, length + 1)
    return buffer.value


def client_box(hwnd: int) -> tuple[int, int, int, int]:
    rect = wintypes.RECT()
    user32.GetClientRect(hwnd, ctypes.byref(rect))
    origin = wintypes.POINT(0, 0)
    user32.ClientToScreen(hwnd, ctypes.byref(origin))
    return (origin.x, origin.y, origin.x + rect.right, origin.y + rect.bottom)


def client_size(hwnd: int) -> tuple[int, int]:
    rect = wintypes.RECT()
    user32.GetClientRect(hwnd, ctypes.byref(rect))
    return rect.right, rect.bottom


def grab_client(hwnd: int, path: pathlib.Path, timeout: float = 10.0):  # noqa: ANN201
    """等待窗口可见且客户端区域非空后截图；超时返回 `None` 并保留失败原因。

    最小化后窗口可能尚未完成还原（`IsIconic` 仍为真或客户端区为 0×0），
    此时 `ImageGrab.grab` 会得到空图并触发 Pillow 的 `cannot write empty image`。
    """
    deadline = time.time() + timeout
    box = (0, 0, 0, 0)
    while time.time() < deadline:
        if not user32.IsIconic(hwnd):
            box = client_box(hwnd)
            if box[2] - box[0] > 0 and box[3] - box[1] > 0:
                break
        time.sleep(0.2)
    if box[2] - box[0] <= 0 or box[3] - box[1] <= 0:
        return None, list(box)
    image = ImageGrab.grab(bbox=box)
    if image.width <= 0 or image.height <= 0:
        return None, list(box)
    image.save(path)
    return image, list(box)


def focus(hwnd: int) -> bool:
    """把目标窗口切到前台；返回是否成功。

    `SetForegroundWindow` 对后台进程有限制，需先附加到当前前台线程的输入队列，
    否则按键会发到别的窗口、截图也会截到别的窗口（表现为“q 不退出”）。
    """
    if user32.GetForegroundWindow() == hwnd:
        return True
    foreground = user32.GetForegroundWindow()
    foreground_thread = user32.GetWindowThreadProcessId(foreground, None)
    current_thread = kernel32.GetCurrentThreadId()
    attached = bool(user32.AttachThreadInput(foreground_thread, current_thread, True))
    user32.BringWindowToTop(hwnd)
    user32.SetForegroundWindow(hwnd)
    user32.SetFocus(hwnd)
    if attached:
        user32.AttachThreadInput(foreground_thread, current_thread, False)
    time.sleep(0.3)
    return user32.GetForegroundWindow() == hwnd


def press(vk: int, hwnd: int) -> bool:
    """向目标窗口注入一次按键；窗口不在前台时先尝试切前台。"""
    if not focus(hwnd):
        return False
    user32.keybd_event(vk, 0, 0, 0)
    time.sleep(0.05)
    user32.keybd_event(vk, 0, 0x0002, 0)
    time.sleep(0.2)
    return True


def press_combo(modifier: int, vk: int, hwnd: int) -> bool:
    """注入一次「修饰键＋键」组合（Ctrl+K 打开命令面板）；窗口须在前台。"""
    if not focus(hwnd):
        return False
    user32.keybd_event(modifier, 0, 0, 0)
    user32.keybd_event(vk, 0, 0, 0)
    time.sleep(0.05)
    user32.keybd_event(vk, 0, 0x0002, 0)
    user32.keybd_event(modifier, 0, 0x0002, 0)
    time.sleep(0.3)
    return True


def type_text(text: str, hwnd: int) -> bool:
    """向已聚焦的文本输入逐字符注入文本（命令面板查询串）。

    字符经 `VkKeyScanW` 取虚拟键码；面板查询匹配 `palette.rs` 的英文别名，
    与界面语言无关（中文语言下英文别名同样可匹配，见 palette.rs 单测）。
    """
    if not focus(hwnd):
        return False
    for character in text:
        vk = user32.VkKeyScanW(character) & 0xFF
        user32.keybd_event(vk, 0, 0, 0)
        user32.keybd_event(vk, 0, 0x0002, 0)
        time.sleep(0.05)
    time.sleep(0.3)
    return True


def leave_chat_view(hwnd: int) -> dict[str, object]:
    """从默认对话视图切到会话视图，返回导航证据。

    对话视图内全局字符快捷键被整组门控（`state.view == ViewId::Chat`：
    `t`／`q`／数字键是输入内容而非命令，见 crates/whcode-gui/src/lib.rs），
    按键断言必须先离开该视图。命令面板（Ctrl+K）不受该门控；查询串
    `sessions` 命中会话视图命令的唯一英文别名（palette.rs REGISTRY）。
    """
    before = window_title(hwnd)
    opened = press_combo(VK_CONTROL, VK_K, hwnd)
    time.sleep(0.5)
    typed = type_text("sessions", hwnd)
    confirmed = press(VK_RETURN, hwnd)
    time.sleep(0.8)
    after = window_title(hwnd)
    return {
        "title_before": before,
        "title_after": after,
        "palette_opened": opened,
        "query_typed": typed,
        "confirmed": confirmed,
        "ok": after != before,
    }


def sample(pid: int) -> dict[str, float]:
    script = (
        "$p = Get-Process -Id {pid}; "
        "[pscustomobject]@{{"
        "ws=[math]::Round($p.WorkingSet64/1MB,1);"
        "pm=[math]::Round($p.PrivateMemorySize64/1MB,1);"
        "threads=$p.Threads.Count;"
        "handles=$p.HandleCount;"
        "cpu=$p.TotalProcessorTime.TotalSeconds"
        "}} | ConvertTo-Json -Compress"
    ).format(pid=pid)
    out = subprocess.run(
        ["powershell", "-NoProfile", "-Command", script],
        shell=False,
        capture_output=True,
        text=True,
        check=True,
    )
    return json.loads(out.stdout.strip())


def color_ratios(image, colors: tuple[str, ...]) -> dict[str, float]:  # noqa: ANN001
    """返回给定十六进制色值在截图中的精确像素占比（含抗锯齿误差容限 ±2）。

    `top_colors` 只给前三名，无法回答"某套主题的精确色值是否在场"——文字抗锯齿产生的
    混合色往往比原色像素更多，导致按 top-2 比色的旧口径误判（2026-11-03 实测：
    amoled-night 的 #E6E6E6 只占 1.1%，被 #EEEEEE 挤出前三）。本函数直接统计目标色。
    """
    rgb = image.convert("RGB")
    total = rgb.width * rgb.height
    targets = []
    for item in colors:
        text = item.lstrip("#")
        targets.append((int(text[0:2], 16), int(text[2:4], 16), int(text[4:6], 16)))
    counts = [0] * len(targets)
    for pixel in rgb.getdata():
        for index, (red, green, blue) in enumerate(targets):
            if (
                abs(pixel[0] - red) <= 2
                and abs(pixel[1] - green) <= 2
                and abs(pixel[2] - blue) <= 2
            ):
                counts[index] += 1
    return {item: round(count / total, 4) for item, count in zip(colors, counts)}


def classify_theme(image) -> tuple[str | None, dict[str, float]]:  # noqa: ANN001
    """按调色板把截图归到六套主题之一：取「背景占比 + 前景占比」最高的主题。

    四套铁律主题的 (bg, fg) 互不相同（eink-day 白底黑字／eink-night 黑底白字／
    amoled-night 黑底 #E6E6E6／terminal-green 黑底 #00FF00），用两色占比之和即可
    唯一识别，且对背景比例不敏感（前景像素少也能识别）。

    whcode-day／whcode-night 例外：GUI 的升起面板占画面大部分，主题背景 token 只占
    5.9%／27.8%（2026-12-08 CI 实测），「背景占主导」的判据不适用。两者改用**主题专属
    色合计**识别（背景 token＋升起面板色＋正文色，来自 theme_tokens 的表面层级），
    命中即判；未命中再回落到四套铁律主题的判据。
    """
    detail: dict[str, float] = {}
    scores: dict[str, float] = {}
    # 主题专属色：{背景, 升起面板, 正文}。合计 ≥20% 即判该主题（实测 27.9%／93.4%），
    # 其余主题在这些颜色上的占比接近 0，不会误判。
    whcode_surfaces = {
        "whcode-day": ("#F8F8F8", "#F0F0F0", "#262626"),
        "whcode-night": ("#161616", "#2B2B2B", "#D4D4D4"),
    }
    all_colors = tuple(
        dict.fromkeys(
            color
            for pair in THEME_PALETTES.values()
            for color in pair
        )
    ) + tuple(
        dict.fromkeys(color for colors in whcode_surfaces.values() for color in colors)
    )
    ratios_all = color_ratios(image, all_colors)
    detail.update(ratios_all)
    for theme, colors in whcode_surfaces.items():
        if sum(ratios_all[color] for color in colors) >= 0.2:
            return theme, detail
    for theme, (background, foreground) in THEME_PALETTES.items():
        if theme.startswith("whcode-"):
            continue
        ratios = color_ratios(image, (background, foreground))
        detail.update({f"{theme}:{color}": ratio for color, ratio in ratios.items()})
        # eink-day 与 eink-night 共用 {#FFFFFF, #000000} 两色，仅靠「两色之和」无法区分
        # （两者都是 0.98 量级）。判据必须先要求**背景色占主导**（≥50% 像素），再用
        # 前景占比区分黑底三主题（eink-night 白字 / amoled-night #E6E6E6 / terminal-green #00FF00）。
        background_ratio = ratios[background]
        scores[theme] = (
            background_ratio + ratios[foreground] if background_ratio >= 0.5 else -1.0
        )
    best = max(scores, key=lambda item: scores[item])
    # 最高分过低说明画面不是任一主题（例如空白/其他进程的窗口），宁可不判。
    if scores[best] < 0.5:
        return None, detail
    return best, detail


def pixel_stats(image) -> dict[str, float]:  # noqa: ANN001
    """统计最多三种出现最多的颜色与中间灰比例（墨水屏关键判据）。

    `mid_gray_ratio` 按亮度（32—223）计，是 FR-713 的历史口径——对彩色前景主题
    （terminal-green 的 #00FF00 亮度 ≈150）会把正常文字全部计入，不设达标线；
    `true_gray_ratio` 只统计无彩色灰（R=G=B 且亮度 32—223），是抗锯齿污染的
    真实口径，四套主题统一以此判定 ≤ 5%。
    """
    rgb = image.convert("RGB")
    total = rgb.width * rgb.height
    counts: dict[tuple[int, int, int], int] = {}
    gray = 0
    true_gray = 0
    for red, green, blue in rgb.getdata():
        counts[(red, green, blue)] = counts.get((red, green, blue), 0) + 1
        luminance = (red * 299 + green * 587 + blue * 114) // 1000
        if 32 <= luminance <= 223:
            gray += 1
            if red == green == blue:
                true_gray += 1
    top = sorted(counts.items(), key=lambda item: item[1], reverse=True)[:3]
    return {
        "pixels": total,
        "top_colors": [
            {"rgb": f"#{r:02X}{g:02X}{b:02X}", "ratio": round(count / total, 4)} for (r, g, b), count in top
        ],
        "mid_gray_ratio": round(gray / total, 4),
        "true_gray_ratio": round(true_gray / total, 4),
    }


def seed_sessions(exe: pathlib.Path, workspace: pathlib.Path) -> None:
    stamp = time.strftime("%H%M%S")
    for title in (
        f"整理需求基线与验收场景 {stamp}",
        f"验证事件游标重放 {stamp}",
        f"核对四套主题色值 {stamp}",
    ):
        subprocess.run(
            [str(exe), "--workspace", str(workspace), "session", "new", "--title", title],
            shell=False,
            capture_output=True,
            check=False,
        )


def run_theme(
    exe: pathlib.Path,
    workspace: pathlib.Path,
    theme: str,
    out_dir: pathlib.Path,
    measure_resources: bool,
    screenshots: bool = True,
) -> dict[str, object]:
    env = dict(os.environ, WHCODE_UI_THEME=theme)
    process = subprocess.Popen(
        [str(exe), "gui", "--workspace", str(workspace)],
        shell=False,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        env=env,
    )
    result: dict[str, object] = {"theme": theme}
    try:
        # 就绪判据（2026-11-03 修正）：窗口句柄出现 ≠ 应用就绪——冷启动时可能先出现
        # 一个零尺寸/无标题的顶层窗口（实测 eink-day 首轮：client_size [0,0]、标题为空、
        # 按键全部落空、q 超时）。要求「客户区 ≥ 400×300 且标题非空，且连续两次采样一致」，
        # 每轮重新解析窗口句柄（跳过零尺寸窗口），总期限 90 秒。
        hwnd = 0
        deadline = time.time() + 90
        last_signature: tuple[int, tuple[int, int], str] | None = None
        while time.time() < deadline:
            if process.poll() is not None:
                stdout, stderr = process.communicate()
                result["error"] = (
                    f"进程提前退出 code={process.returncode} out={stdout!r} err={stderr!r}"
                )
                return result
            candidate = find_window(process.pid)
            if candidate:
                size = client_size(candidate)
                title = window_title(candidate)
                if size[0] >= 400 and size[1] >= 300 and title:
                    signature = (candidate, size, title)
                    if signature == last_signature:
                        hwnd = candidate
                        break
                    last_signature = signature
            time.sleep(0.5)
        if not hwnd:
            result["error"] = "窗口未在 90 秒内就绪（客户区 ≥400×300 且标题非空）"
            return result

        user32.ShowWindow(hwnd, SW_RESTORE)
        result["focus_initial"] = focus(hwnd)
        time.sleep(1.0)
        result["dpi_scale"] = round(user32.GetDpiForWindow(hwnd) / 96.0, 2)
        result["default_client_size"] = list(client_size(hwnd))
        result["fitted_client_size"] = fit_window(hwnd)
        time.sleep(1.0)

        result["title_initial"] = window_title(hwnd)
        if screenshots:
            shot = out_dir / f"gui-{theme}.png"
            image, box = grab_client(hwnd, shot)
            result["client_box"] = box
            result["client_on_screen"] = on_screen(box)
            if image is None:
                result["error"] = "初始截图失败：客户端区域为空"
                return result
            result["screenshot"] = str(shot)
            result["client_size"] = [image.width, image.height]
            result["pixels"] = pixel_stats(image)
        else:
            # 资源专用模式（--resources-only）：非交互会话（无桌面直流访问权）无法截屏，
            # 但 ADR-027 预算判据是 RSS／私有／线程／句柄／CPU，与像素无关——分开取证，
            # 不因拿不到像素而连带放弃资源证据。
            result["screenshots"] = False

        # FR-712：空闲基准必须在注入任何按键之前采样（交互后的句柄数不代表空闲态）
        if measure_resources:
            first = sample(process.pid)
            time.sleep(10)
            second = sample(process.pid)
            result["resources"] = {
                "working_set_mb": second["ws"],
                "private_mb": second["pm"],
                "threads": second["threads"],
                "handles": second["handles"],
                "idle_cpu_single_core_pct": round((second["cpu"] - first["cpu"]) / 10.0 * 100, 3),
            }

        # 默认视图是对话（第 7 视图）：全局字符快捷键在该视图被整组门控，
        # 先经命令面板切到会话视图，再验证 `3`／`r`／`6`／`t`／`q`。
        result["view_navigation"] = leave_chat_view(hwnd)

        press(VK_3, hwnd)
        press(VK_R, hwnd)
        press(VK_R, hwnd)
        time.sleep(1.0)
        result["title_after_keys"] = window_title(hwnd)
        if screenshots:
            grab_client(hwnd, out_dir / f"gui-{theme}-view3.png")

        # 等宽字体证据：diff 预览使用 JetBrains Mono（拉丁）+ Sarasa Mono SC（CJK）
        press(VK_6, hwnd)
        time.sleep(0.8)
        result["title_after_diff"] = window_title(hwnd)
        if screenshots:
            grab_client(hwnd, out_dir / f"gui-{theme}-diff.png")
        press(VK_3, hwnd)
        time.sleep(0.5)

        # FR-713：`t` 键循环主题，切换不重启（六步后回到起始主题）。
        # 判定口径（2026-11-03 修正）：按**调色板归主题**，而非 top-2 精确色值——文字
        # 抗锯齿的混合色像素数往往多于原色（amoled-night 的 #E6E6E6 仅占 1.1%，被
        # #EEEEEE 挤出前三，旧口径必然误判）；切换后轮询至画面稳定（软件光栅 + WM
        # 重绘有延迟，固定 0.4s 会拍到上一帧）。
        start = CYCLE_ORDER.index(theme)
        expected_themes = [
            CYCLE_ORDER[(start + step) % len(CYCLE_ORDER)]
            for step in range(1, len(CYCLE_ORDER) + 1)
        ]
        actual_themes: list[str | None] = []
        observed: list[dict[str, float]] = []
        if not screenshots:
            # 资源专用模式：仍按六次 `t` 走完主题循环（验证按键不使应用退出），
            # 但不做像素归类——主题色值断言需像素证据，此处显式 skip，不冒充通过。
            delivered = [press(VK_T, hwnd) for _ in range(len(CYCLE_ORDER))]
            time.sleep(0.5)
            result["theme_cycle"] = {
                "skipped": True,
                "reason": "资源专用模式（--resources-only）：无截屏权限，未做像素归类",
                "keys_delivered": delivered,
                "title_after_cycle": window_title(hwnd),
            }
        else:
            for step in range(1, len(CYCLE_ORDER) + 1):
                if not press(VK_T, hwnd):
                    actual_themes.append(None)
                    observed.append({})
                    continue
                expected_theme = expected_themes[step - 1]
                seen: str | None = None
                detail: dict[str, float] = {}
                deadline = time.time() + 6
                while time.time() < deadline:
                    time.sleep(0.4)
                    image, _ = grab_client(hwnd, out_dir / f"gui-{theme}-theme{step}.png")
                    if image is None:
                        continue
                    seen, detail = classify_theme(image)
                    if seen == expected_theme:
                        break
                actual_themes.append(seen)
                observed.append(detail)
            result["theme_cycle"] = {
                "expected_themes": expected_themes,
                "actual_themes": actual_themes,
                "observed_ratios": observed,
                "ok": actual_themes == expected_themes,
            }

        if measure_resources:
            # FR-714：最小化期间必须停止绘制（实测 CPU 增量 + 还原后一次重绘）
            user32.ShowWindow(hwnd, SW_MINIMIZE)
            time.sleep(1.5)
            before = sample(process.pid)
            result["minimized_iconic"] = bool(user32.IsIconic(hwnd))
            time.sleep(10)
            after = sample(process.pid)
            result["minimized"] = {
                "cpu_single_core_pct": round((after["cpu"] - before["cpu"]) / 10.0 * 100, 3),
                "cpu_seconds_delta": round(after["cpu"] - before["cpu"], 3),
            }
            user32.ShowWindow(hwnd, SW_RESTORE)
            result["focus_after_restore"] = focus(hwnd)
            time.sleep(1.0)
            result["title_after_restore"] = window_title(hwnd)
            if screenshots:
                restored = out_dir / f"gui-{theme}-restored.png"
                image, box = grab_client(hwnd, restored)
                result["restored_client_box"] = box
                result["restored_on_screen"] = on_screen(box)
                if image is None:
                    result["restored_error"] = "还原后截图失败：客户端区域为空"
                else:
                    result["restored_screenshot"] = str(restored)
                    result["restored_pixels"] = pixel_stats(image)

        result["quit_key_delivered"] = press(VK_Q, hwnd)
        try:
            result["exit_code"] = process.wait(timeout=20)
        except subprocess.TimeoutExpired:
            result["exit_code"] = "未退出（超时）"
        return result
    finally:
        if process.poll() is None:
            process.terminate()
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()


def main() -> int:
    parser = argparse.ArgumentParser(description="GUI 自动化证据（FR-715）")
    parser.add_argument("--exe", default=str(REPO / "target" / "release" / "whcode.exe"))
    parser.add_argument(
        "--workspace",
        default="",
        help="留空则每次新建临时工作区（跑完删除），保证截图内容可复现",
    )
    parser.add_argument("--out", default=str(REPO / "artifacts" / "gui-run-2026-10-23"))
    parser.add_argument(
        "--resources-only",
        action="store_true",
        help=(
            "只取资源/按键证据，跳过全部截屏与像素断言。用于非交互会话"
            "（无桌面直流访问权，PIL 报 screen grab failed）：ADR-027 预算判据"
            "（RSS/私有/线程/句柄/CPU）与像素无关，可独立取证；主题色值仍须完整模式。"
        ),
    )
    args = parser.parse_args()

    exe = _safe_path(args.exe, REPO)
    out_dir = _safe_path(args.out, REPO)
    if not exe.is_file():
        print(f"缺少可执行文件：{exe}（先 cargo build --release -p whcode-bin）", file=sys.stderr)
        return 2
    out_dir.mkdir(parents=True, exist_ok=True)
    if args.workspace:
        workspace = _safe_path(args.workspace, REPO, pathlib.Path(tempfile.gettempdir()))
        workspace.mkdir(parents=True, exist_ok=True)
        ephemeral = False
    else:
        workspace = pathlib.Path(tempfile.mkdtemp(prefix="whcode-gui-run-"))
        ephemeral = True
    seed_sessions(exe, workspace)

    report: dict[str, object] = {"schema_version": 1, "exe": str(exe), "workspace": str(workspace)}
    results = []
    try:
        for theme in THEMES:
            outcome = run_theme(
                exe,
                workspace,
                theme,
                out_dir,
                measure_resources=theme == "eink-day",
                screenshots=not args.resources_only,
            )
            results.append(outcome)
            print(json.dumps(outcome, ensure_ascii=False))
        report["themes"] = results

        summary = out_dir / "summary.json"
        summary.write_text(
            json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8", newline="\n"
        )
        print(f"证据写入 {summary}")
        def theme_ok(item: dict[str, object]) -> bool:
            cycle = item.get("theme_cycle", {})
            # 资源专用模式显式 skip 像素归类：不计失败，也不冒充通过（报告里带 skipped 标记）。
            if cycle.get("skipped") is True:
                return True
            return bool(cycle.get("ok", False))

        if args.resources_only:
            # 资源专用模式：无桌面交互权时焦点/按键/正常退出均不可达，这些不是本模式判据；
            # 只要求「起得来、采到样本」——样本数为 0 仍判失败（零样本不等于达标）。
            failures = [
                item
                for item in results
                if "error" in item
                or (item.get("theme") == "eink-day" and "resources" not in item)
            ]
            print(
                "资源专用模式：交互断言（焦点/按键/正常退出）未作判据，"
                "像素与主题色值未取证；ADR-027 预算以 resources 字段判定。",
                file=sys.stderr,
            )
        else:
            failures = [
                item
                for item in results
                if "error" in item
                or item.get("exit_code") != 0
                or not theme_ok(item)
                or item.get("focus_initial") is False
                or item.get("focus_after_restore") is False
            ]
        if failures:
            names = "、".join(str(item.get("theme")) for item in failures)
            print(f"未达标主题：{names}（详见 summary.json）", file=sys.stderr)
        return 1 if failures else 0
    finally:
        if ephemeral:
            shutil.rmtree(workspace, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
