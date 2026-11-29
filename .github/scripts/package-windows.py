#!/usr/bin/env python3
"""Windows 发布包打包与安装验证（tasks.md T118；Check 118；ADR-013／ADR-043）。

纪律（与 AGENTS.md §5/§9、docs/guides/signal-chain-completeness.md 同源）：
  - 只用 Python 标准库；不调用 PowerShell 之外的 shell，不使用任何 GNU 工具；
  - 打包内容是**白名单**：不在清单里的文件一律不进包（防止把本地状态、密钥、
    工作区数据库随包发布）；
  - 安装验证必须在**仓库外**的临时目录解包运行，且 cwd 也切到解包目录——
    否则“能跑”可能只是因为仓库里的 `vendor/duckdb` 与 `target/` 仍在 DLL 搜索路径上；
  - 只记录可归因信号：每条命令记录退出码与 stdout/stderr 摘要，缺字段写
    `未取得`，不以 0 条输出冒充通过；
  - 产物为 UTF-8 无 BOM、LF。

架构口径（ADR-013／ADR-043／ADR-073）：
  - `--target x86_64-pc-windows-gnullvm`（默认，主机为该工具链时）：amd64 是唯一验收目标，
    可打包并安装验证；`x86_64-pc-windows-msvc` 保留为**回退通道**，仍可打包但不进验收结论
    （ADR-073；DuckDB 载荷仍是官方 MSVC 包，C ABI 兼容，见 `PAYLOAD_TRIPLE`）；
  - `--target aarch64-pc-windows-msvc`：ARM64 是构建交付目标（非验收目标）。exe 取自
    `target/<三元组>/release/`（交叉构建）或 `target/release/`（原生 ARM64 宿主构建）；
  - `--verify` 只在**宿主架构与目标架构一致**时允许：amd64 宿主无法运行 arm64 二进制，
    反之亦然。交叉产物的安装验证由原生 ARM64 runner / 设备取得，本机只打包。

用法：
    python .github/scripts/package-windows.py                      # 只打包（主机三元组）
    python .github/scripts/package-windows.py --verify             # 打包 + 仓库外解包运行验证
    python .github/scripts/package-windows.py --verify --record artifacts/install-verify-windows-amd64.txt
    python .github/scripts/package-windows.py --out target/dist --verify
    python .github/scripts/package-windows.py --target aarch64-pc-windows-msvc   # ARM64 包
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import pathlib
import platform
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]


def _safe_path(raw: str, *bases: pathlib.Path) -> pathlib.Path:
    """把 CLI 路径限制在允许根内（SonarCloud pythonsecurity:S8707）。

    打包产物只允许落在仓库根；安装验证在系统临时目录解包，另行允许 TEMP。
    """
    resolved = os.path.realpath(raw)
    for base in bases:
        base_dir = os.path.realpath(base)
        if resolved == base_dir or resolved.startswith(base_dir + os.sep):
            return pathlib.Path(resolved)
    allowed = "、".join(os.path.realpath(base) for base in bases)
    raise SystemExit(f"路径越界（必须在 {allowed} 内）：{raw}")

#: 目标三元组 -> 包名中的架构标识与人类可读描述（ADR-043；gnullvm 见 ADR-073）。
SUPPORTED_TARGETS: dict[str, str] = {
    "x86_64-pc-windows-gnullvm": "amd64",
    "x86_64-pc-windows-msvc": "amd64",
    "aarch64-pc-windows-gnullvm": "arm64",
    "aarch64-pc-windows-msvc": "arm64",
}

#: 编译目标三元组 -> DuckDB 官方载荷三元组（ADR-073：官方只发 MSVC 载荷，C ABI 兼容）。
PAYLOAD_TRIPLE: dict[str, str] = {
    "x86_64-pc-windows-gnullvm": "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-gnullvm": "aarch64-pc-windows-msvc",
}

#: amd64 验收目标的两种三元组（gnullvm 为当前验收目标，msvc 为回退通道）。
AMD64_TARGETS = frozenset({"x86_64-pc-windows-gnullvm", "x86_64-pc-windows-msvc"})

#: 随包发布的文档（仓库相对路径 -> 包内文件名）。兼容矩阵必须随包发布（Check 118）。
DOC_FILES: dict[str, str] = {
    "README.md": "README.md",
    "LICENSE": "LICENSE",
    "CHANGELOG.md": "CHANGELOG.md",
    "docs/matrices/compatibility.md": "compatibility.md",
    "docs/matrices/platform-matrix.md": "platform-matrix.md",
}

#: 内置字体的来源与许可（仓库相对路径 -> 包内路径）。
#: 可执行文件内嵌了 OFL 字体子集，按许可要求必须随包附版权声明与许可原文。
FONT_FILES: dict[str, str] = {
    "assets/fonts/SOURCES.md": "assets/fonts/SOURCES.md",
    "assets/fonts/source/inter/LICENSE.txt": "assets/fonts/Inter-LICENSE.txt",
    "assets/fonts/source/noto-sans-sc/LICENSE": "assets/fonts/NotoSansCJKsc-LICENSE.txt",
    "assets/fonts/source/jetbrains-mono/OFL.txt": "assets/fonts/JetBrainsMono-OFL.txt",
    "assets/fonts/source/sarasa-mono-sc/LICENSE": "assets/fonts/SarasaMonoSC-LICENSE.txt",
}


def fail(message: str) -> int:
    print(f"打包失败：{message}", file=sys.stderr)
    return 1


def sha256(path: pathlib.Path) -> str:
    path = _safe_path(str(path), REPO_ROOT, pathlib.Path(tempfile.gettempdir()))
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for block in iter(lambda: handle.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


#: zip 条目时间戳下限（zip 格式起点 1980-01-01；ADR-047）。
ZIP_EPOCH_FLOOR: tuple[int, int, int, int, int, int] = (1980, 1, 1, 0, 0, 0)


def source_epoch() -> int:
    """确定性打包基准（ADR-047）：`SOURCE_DATE_EPOCH` 存在时为基准秒，否则打包墙钟。

    发布链（build-release.yml）从 git 提交时间导出该值，使同一提交的打包产物
    字节一致；本地未设置时保持墙钟行为。非法值显式中止，不以未校验值继续。
    """
    raw = os.environ.get("SOURCE_DATE_EPOCH")
    if raw is None:
        return int(time.time())
    try:
        value = int(raw)
    except ValueError:
        raise SystemExit(f"SOURCE_DATE_EPOCH={raw!r} 不是整数秒，中止打包（不以未校验值继续）") from None
    if value < 0:
        raise SystemExit(f"SOURCE_DATE_EPOCH={raw!r} 为负数，中止打包")
    return value


def zip_date_time(epoch: int) -> tuple[int, int, int, int, int, int]:
    """zip 条目 `date_time`：UTC 时间元组；早于 1980 时钳到格式下限。"""
    return max(time.gmtime(epoch)[:6], ZIP_EPOCH_FLOOR)


def rustc_host_triple() -> str | None:
    """从 `rustc -vV` 读实际生效的主机三元组（尊重 rust-toolchain.toml 与机器级 override）。

    不能靠 `platform.machine()` 推断：同一台 amd64 机器上，msvc 与 gnullvm 两种主机工具链
    产出不同的三元组目录（ADR-073）。取不到时返回 None，由调用方显式失败而不是猜。
    """
    rustc = find_rustc()
    if rustc is None:
        return None
    proc = subprocess.run(
        [rustc, "-vV"],
        shell=False,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        check=False,
    )
    for line in proc.stdout.splitlines():
        if line.startswith("host:"):
            return line.split(":", 1)[1].strip()
    return None


def host_triple() -> str | None:
    """宿主 Windows 的**实际构建**三元组；非 Windows 或 rustc 不可用返回 None。"""
    if platform.system() != "Windows":
        return None
    host = rustc_host_triple()
    return host if host in SUPPORTED_TARGETS else None


def payload_triple(target: str) -> str:
    """编译目标 -> DuckDB 载荷三元组（ADR-073；未登记的原样返回）。"""
    return PAYLOAD_TRIPLE.get(target, target)


def read_version() -> str:
    """读发布版本号：优先 crate 显式 `version`，`version.workspace = true` 时回落根 Cargo.toml。

    不猜版本：两处都取不到就报错，让打包失败而不是发布一个 `whcode-true-*.zip`。
    """
    crate_text = (REPO_ROOT / "crates" / "whcode-bin" / "Cargo.toml").read_text(encoding="utf-8")
    in_package = False
    for line in crate_text.splitlines():
        stripped = line.strip()
        if stripped == "[package]":
            in_package = True
        elif stripped.startswith("["):
            in_package = False
        elif in_package and "=" in stripped:
            key, raw = (part.strip() for part in stripped.split("=", 1))
            if key == "version":
                if raw != "workspace":
                    return raw.strip('"')
                break
            if key.startswith("version."):
                # `version.workspace = true`：版本号在根 Cargo.toml 的 [workspace.package]。
                break

    root_text = (REPO_ROOT / "Cargo.toml").read_text(encoding="utf-8")
    in_workspace_package = False
    for line in root_text.splitlines():
        stripped = line.strip()
        if stripped == "[workspace.package]":
            in_workspace_package = True
        elif stripped.startswith("["):
            in_workspace_package = False
        elif in_workspace_package and stripped.startswith("version"):
            return stripped.split("=", 1)[1].strip().strip('"')
    raise RuntimeError("未能解析版本号（crate 与 workspace 均无显式 version）")


def find_duckdb_dll(target: str) -> pathlib.Path:
    """定位 fetch-duckdb.py 校验过的预编译 DLL（按载荷三元组；多版本缓存时取最高版本目录）。"""
    payload = payload_triple(target)
    roots = sorted((REPO_ROOT / "vendor" / "duckdb").glob(f"*/{payload}/duckdb.dll"))
    if not roots:
        raise RuntimeError(
            f"未找到 vendor/duckdb/<版本>/{payload}/duckdb.dll（编译目标 {target} 的载荷三元组），"
            "请先运行 python .github/scripts/fetch-duckdb.py "
            + ("" if payload == (host_triple() or "") else f"--target {payload}")
        )
    return roots[-1]


def binary_path(target: str) -> pathlib.Path:
    """发布 exe 路径：宿主构建在 target/release/，交叉构建在 target/<三元组>/release/。"""
    if target == host_triple():
        return REPO_ROOT / "target" / "release" / "whcode.exe"
    return REPO_ROOT / "target" / target / "release" / "whcode.exe"


def find_rustc() -> str | None:
    """定位 `rustc`：PATH 优先，其次 `CARGO_HOME`／`~/.cargo/bin`（CI 与本机 PATH 不同）。

    取不到时返回 None——记录写 `未取得`，不猜版本、也不因此让打包失败。
    """
    found = shutil.which("rustc") or shutil.which("rustc.exe")
    if found:
        return found
    home = os.environ.get("CARGO_HOME")
    candidates = [pathlib.Path(home) / "bin" / "rustc.exe"] if home else []
    candidates.append(pathlib.Path.home() / ".cargo" / "bin" / "rustc.exe")
    for candidate in candidates:
        if candidate.is_file():
            return str(candidate)
    return None


def collect_binaries(target: str) -> dict[str, pathlib.Path]:
    exe = binary_path(target)
    if not exe.is_file():
        raise RuntimeError(
            f"未找到 {exe.relative_to(REPO_ROOT)}，请先 cargo build --release --locked -p whcode-bin"
            + ("" if target == (host_triple() or "") else f" --target {target}")
        )
    return {"whcode.exe": exe, "duckdb.dll": find_duckdb_dll(target)}


def can_execute_locally(target: str) -> bool:
    """宿主能否直接运行该目标的二进制（决定 --version 戳记与 --verify 是否可用）。

    按**架构**比较而非三元组相等（ADR-074）：ARM64 交付包由 aarch64-msvc 主机交叉构建出
    aarch64-gnullvm 目标，产物是原生 ARM64，可在同一 runner 上直接运行；拿三元组比较会
    把这种本可验证的组合误判成“交叉不可验”。
    """
    host = host_triple()
    return host is not None and SUPPORTED_TARGETS.get(target) == SUPPORTED_TARGETS.get(host)


def build_package(out_dir: pathlib.Path, target: str) -> tuple[pathlib.Path, list[dict[str, object]]]:
    """组装包目录并压缩；返回 (zip 路径, 清单条目)。"""
    version = read_version()
    arch = SUPPORTED_TARGETS[target]
    package_name = f"whcode-{version}-windows-{arch}"
    staging = out_dir / package_name
    if staging.exists():
        shutil.rmtree(staging)
    staging.mkdir(parents=True)

    entries: list[dict[str, object]] = []
    for name, source in collect_binaries(target).items():
        shutil.copy2(source, staging / name)
        entries.append(
            {
                "file": name,
                "bytes": source.stat().st_size,
                "sha256": sha256(source),
                "origin": str(source.relative_to(REPO_ROOT)).replace("\\", "/"),
            }
        )
    for relative, packed in DOC_FILES.items():
        source = REPO_ROOT / relative
        if not source.is_file():
            raise RuntimeError(f"缺失随包文件：{relative}")
        shutil.copy2(source, staging / packed)
        entries.append(
            {
                "file": packed,
                "bytes": source.stat().st_size,
                "sha256": sha256(source),
                "origin": relative,
            }
        )
    for relative, packed in FONT_FILES.items():
        source = REPO_ROOT / relative
        if not source.is_file():
            raise RuntimeError(f"缺失字体许可文件：{relative}")
        target_path = staging / packed
        target_path.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target_path)
        entries.append(
            {
                "file": packed,
                "bytes": source.stat().st_size,
                "sha256": sha256(source),
                "origin": relative,
            }
        )

    executable_here = can_execute_locally(target)
    if executable_here:
        stamp_exe = _safe_path(
            str(staging / "whcode.exe"), REPO_ROOT, pathlib.Path(tempfile.gettempdir())
        )
        stamp = subprocess.run(
            [str(stamp_exe), "--version"],
            shell=False,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            check=False,
        )
        binary_version = stamp.stdout.strip() or "未取得（--version 无输出）"
    else:
        # 交叉构建产物不能在当前宿主运行：显式标注，不伪造“可执行”信号（信号链完备原则）。
        binary_version = f"未取得（{target} 产物不在 {platform.machine()} 宿主上执行）"
    rustc_path = find_rustc()
    rustc = (
        subprocess.run(
            [rustc_path, "-vV"],
            shell=False,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            check=False,
        )
        if rustc_path
        else None
    )
    rustc_line = "未取得（rustc 不在 PATH，也未在 CARGO_HOME/~/.cargo/bin 找到）"
    if rustc is not None:
        rustc_line = (rustc.stdout.splitlines() or ["未取得（rustc 无输出）"])[0] or "未取得（rustc 无输出）"
    scope_line = (
        "Windows 11 amd64 唯一验收目标（ADR-013／ADR-073：目标三元组 x86_64-pc-windows-gnullvm）；"
        "FreeBSD 有独立发布包（ADR-083），NetBSD/OpenBSD/DragonFly 延后，本包不作任何 BSD 运行结论"
        if target in AMD64_TARGETS
        else "Windows 11 amd64 为唯一验收目标（ADR-013）；ARM64 为构建交付目标（ADR-043），"
        "本包不作验收结论，运行证据以原生 ARM64 采集为准"
    )
    epoch = source_epoch()
    lines = [
        f"WHCode Windows {arch} 发布包",
        f"package = {package_name}",
        f"version = {version}",
        f"target_triple = {target}",
        f"binary_version = {binary_version}",
        f"rustc = {rustc_line}",
        f"python = {platform.python_version()}",
        f"os = {platform.platform()}",
        f"source_date_epoch = {epoch}",
        f"generated_utc = {time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime(epoch))}",
        f"platform_scope = {scope_line}",
        "",
        "清单（文件 / 字节 / SHA256 / 来源）：",
    ]
    for entry in entries:
        lines.append(f"  {entry['file']}  {entry['bytes']}  {entry['sha256']}  <- {entry['origin']}")
    lines += [
        "",
        "安装：解压到任意目录，运行该目录内的 whcode.exe（duckdb.dll 必须与其同目录）。",
        "自检：whcode doctor        （人类可读）",
        "      whcode doctor --json （脚本可读，含 duckdb_engine_version 与三档运行时等级）",
        "数据：默认在当前目录创建 whcode.duckdb；用 --workspace DIR 指定工作区。",
        "字体：可执行文件内嵌 SIL OFL 1.1 字体子集；来源与许可见 assets/fonts/SOURCES.md 与 *-LICENSE.txt。",
        "退出权：数据经 `whcode db archive --export <PATH>` 带走；删除该目录即完全卸载（无系统级注册）。",
    ]
    (staging / "PACKAGE-INFO.txt").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    info = staging / "PACKAGE-INFO.txt"
    entries.append(
        {
            "file": "PACKAGE-INFO.txt",
            "bytes": info.stat().st_size,
            "sha256": sha256(info),
            "origin": "本脚本生成",
        }
    )

    zip_path = out_dir / f"{package_name}.zip"
    # 确定性写包（ADR-047）：显式 ZipInfo 固定条目时间戳与属性——默认 write() 取文件
    # 磁盘 mtime，打包时刻不同即字节不同；条目顺序由 sorted() 保证，压缩级别恒定。
    with zipfile.ZipFile(zip_path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for child in sorted(staging.rglob("*")):
            if child.is_file():
                entry = zipfile.ZipInfo(f"{package_name}/{child.name}", date_time=zip_date_time(epoch))
                entry.create_system = 0
                entry.external_attr = 0o644 << 16
                entry.compress_type = zipfile.ZIP_DEFLATED
                archive.writestr(entry, child.read_bytes())
    shutil.rmtree(staging)
    return zip_path, entries


def run_command(argv: list[str], cwd: pathlib.Path) -> dict[str, object]:
    # 程序名必须落在解包目录内；参数是固定字面量或打包流程生成的内部路径
    # （SonarCloud pythonsecurity:S8701）。
    argv = [str(_safe_path(argv[0], cwd)), *argv[1:]]
    started = time.monotonic()
    try:
        completed = subprocess.run(
            argv,
            cwd=str(cwd),
            shell=False,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=120,
            check=False,
        )
        code, out, err = completed.returncode, completed.stdout, completed.stderr
    except (OSError, subprocess.TimeoutExpired) as exc:
        code, out, err = -1, "", f"{type(exc).__name__}: {exc}"
    return {
        "argv": argv,
        "exit_code": code,
        "elapsed_ms": round((time.monotonic() - started) * 1000),
        "stdout": out,
        "stderr": err,
    }


def verify_install(zip_path: pathlib.Path) -> tuple[int, list[dict[str, object]]]:
    """仓库外临时目录解包并运行三条命令；返回 (失败数, 结果列表)。"""
    workspace_root = pathlib.Path(tempfile.mkdtemp(prefix="whcode-install-check-"))
    results: list[dict[str, object]] = []
    try:
        with zipfile.ZipFile(zip_path) as archive:
            archive.extractall(workspace_root)
        package_dir = workspace_root / zip_path.name[: -len(".zip")]
        exe = package_dir / "whcode.exe"
        if not exe.is_file():
            return 1, [{"argv": ["<解包>"], "exit_code": -1, "stdout": "", "stderr": "解包后未找到 whcode.exe"}]

        results.append(run_command([str(exe), "--version"], package_dir))
        results.append(run_command([str(exe), "doctor", "--json"], package_dir))
        data_dir = workspace_root / "workspace"
        data_dir.mkdir()
        results.append(run_command([str(exe), "--workspace", str(data_dir), "db", "stats", "--json"], package_dir))

        failures = 0
        # 判据：退出码 + 可归因信号（版本串、schema_version、引擎版本、数据库文件实际生成）。
        version = results[0]
        if version["exit_code"] != 0 or not str(version["stdout"]).strip().startswith("whcode "):
            failures += 1
            version["assertion"] = "失败：--version 未返回 whcode 版本串"
        else:
            version["assertion"] = "通过"

        doctor = results[1]
        doctor_payload: dict[str, object] = {}
        try:
            doctor_payload = json.loads(str(doctor["stdout"]))
        except json.JSONDecodeError as exc:
            doctor["assertion"] = f"失败：doctor --json 不可解析（{exc}）"
            failures += 1
        else:
            missing = [key for key in ("schema_version", "whcode_version", "duckdb_engine_version") if key not in doctor_payload]
            if doctor["exit_code"] != 0 or missing or doctor_payload.get("duckdb_engine_version") is None:
                failures += 1
                doctor["assertion"] = (
                    f"失败：退出码 {doctor['exit_code']}；缺字段 {missing or '无'}；"
                    f"引擎版本 {doctor_payload.get('duckdb_engine_version')!r}"
                )
            else:
                doctor["assertion"] = "通过（DuckDB 引擎版本来自运行期实测）"

        stats = results[2]
        db_file = data_dir / "whcode.duckdb"
        try:
            stats_payload = json.loads(str(stats["stdout"]))
        except json.JSONDecodeError as exc:
            stats_payload = {}
            stats["assertion"] = f"失败：db stats --json 不可解析（{exc}）"
            failures += 1
        if stats["exit_code"] != 0 or not db_file.is_file():
            failures += 1
            stats["assertion"] = (
                f"失败：退出码 {stats['exit_code']}；whcode.duckdb 存在={db_file.is_file()}"
            )
        elif stats_payload:
            stats["assertion"] = f"通过（库文件 {db_file.stat().st_size} 字节）"
        return failures, results
    finally:
        shutil.rmtree(workspace_root, ignore_errors=True)


def write_record(path: pathlib.Path, zip_path: pathlib.Path, entries: list[dict[str, object]], results: list[dict[str, object]], target: str) -> None:
    epoch = source_epoch()
    lines = [
        f"WHCode Windows {SUPPORTED_TARGETS[target]} 发布包安装验证记录（tasks.md T118／Check 118；ADR-043 口径见 platform_scope）",
        f"utc = {time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime())}",
        f"package = {zip_path.name}（{zip_path.stat().st_size} 字节，sha256={sha256(zip_path)}）",
        f"target_triple = {target}",
        f"os = {platform.platform()}",
        f"machine = {platform.machine()}",
        f"python = {platform.python_version()}",
        f"source_date_epoch = {epoch}",
        "",
        "验证方式：解包到仓库外临时目录，并把 cwd 切到解包目录后运行；",
        "临时目录在记录生成后删除（不留本地状态）。",
        "",
        "包内清单：",
    ]
    for entry in entries:
        lines.append(f"  {entry['file']}  {entry['bytes']}  {entry['sha256']}")
    lines += ["", "命令与结果："]
    for result in results:
        lines.append(f"  argv = {' '.join(str(a) for a in result['argv'])}")
        lines.append(
            f"  exit_code = {result['exit_code']}"
            + (f"  elapsed_ms = {result['elapsed_ms']}" if "elapsed_ms" in result else "")
            + f"  assertion = {result.get('assertion', '未取得')}"
        )
        stdout = str(result["stdout"]).strip()
        stderr = str(result["stderr"]).strip()
        lines.append(f"  stdout（前 600 字符）= {stdout[:600]}" if stdout else "  stdout = 空")
        lines.append(f"  stderr（前 400 字符）= {stderr[:400]}" if stderr else "  stderr = 空")
        lines.append("")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


def main() -> int:
    parser = argparse.ArgumentParser(description="Windows 发布包打包与安装验证")
    parser.add_argument(
        "--target",
        default=None,
        choices=sorted(SUPPORTED_TARGETS),
        help="目标三元组（默认取 rustc 实际主机三元组；amd64 验收目标见 ADR-073，ARM64 见 ADR-043）",
    )
    parser.add_argument("--out", default=str(REPO_ROOT / "target" / "dist"), help="输出目录（默认 target/dist）")
    parser.add_argument("--verify", action="store_true", help="仓库外临时目录解包并运行验证")
    parser.add_argument("--record", default=None, help="验证记录输出路径（需与 --verify 同用）")
    args = parser.parse_args()

    host = host_triple()
    if host is None:
        return fail(
            f"无法确定本机 Windows 的构建三元组（rustc 取不到或非 Windows：{platform.platform()}）；"
            "请确认 llvm-mingw 与 gnullvm 工具链就位，或显式传 --target"
        )
    target = args.target if args.target is not None else host
    if args.verify and not can_execute_locally(target):
        return fail(
            f"宿主 {platform.machine()} 无法运行 {target} 产物，拒绝 --verify（交叉编译不冒充平台结论，"
            "ADR-013／G-01）；ARM64 包的安装验证须在原生 ARM64 runner 或设备上取得（ADR-043）。"
            "如只要打包，请去掉 --verify。"
        )

    out_dir = _safe_path(args.out, REPO_ROOT)
    out_dir.mkdir(parents=True, exist_ok=True)
    try:
        zip_path, entries = build_package(out_dir, target)
    except RuntimeError as exc:
        return fail(str(exc))

    print(f"发布包：{zip_path}（{zip_path.stat().st_size} 字节）")
    for entry in entries:
        print(f"  {entry['file']}: {entry['bytes']} 字节")

    if not args.verify:
        print("未做安装验证（加 --verify 在仓库外解包运行；仅宿主架构与目标一致时可用）")
        return 0

    failures, results = verify_install(zip_path)
    for result in results:
        argv = [str(item) for item in result["argv"]]
        label = " ".join([pathlib.Path(argv[0]).name] + argv[1:]) if argv else "（空）"
        print(f"  {label}: 退出码 {result['exit_code']} — {result.get('assertion', '未取得')}")
    if args.record:
        record = _safe_path(args.record, REPO_ROOT)
        write_record(record, zip_path, entries, results, target)
        print(f"验证记录：{record}")
    if failures:
        return fail(f"安装验证未通过（{failures} 项失败）")
    print("安装验证通过：三条命令均有可归因信号，库文件在临时工作区实际生成")
    return 0


if __name__ == "__main__":
    sys.exit(main())
