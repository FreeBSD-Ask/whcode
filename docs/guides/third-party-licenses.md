# 第三方许可与声明

**建立**：2026-12-29（SB-003，007 自审 F-005） | **强制级**：发布包随附文件（`THIRD-PARTY-LICENSES.md`）

本仓以 BSD-2-Clause 许可（见根目录 `LICENSE`）。随发布包或内嵌分发第三方组件时，按各组件许可要求
随附版权声明与许可原文；本文件是这些声明在仓库内的单一出处，`package-windows` 将其打入发布包。

## DuckDB（引擎动态库 `duckdb.dll`）

- **组件**：DuckDB 2.0.1 官方预编译动态库（`vendor/duckdb/2.0.1/<载荷三元组>/duckdb.dll`，
  来源与 SHA256 见同级 `PROVENANCE.txt`）。
- **许可**：MIT License，Copyright 2018-2026 Stichting DuckDB Foundation。
- **来源**：<https://github.com/duckdb/duckdb/blob/v2.0.1/LICENSE>。

```text
Copyright 2018-2026 Stichting DuckDB Foundation

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## 内置字体

- **组件**：Inter、Noto Sans CJK SC、JetBrains Mono、Sarasa Mono SC（可执行文件内嵌 OFL 1.1 子集）。
- **许可**：SIL Open Font License 1.1；来源与许可原文见 `assets/fonts/SOURCES.md` 与
  `assets/fonts/*-LICENSE.txt`，发布包内随附于 `assets/fonts/`。

## 内置根证书

- **组件**：Mozilla 根证书包 `assets/certs/ca-bundle.pem`。
- **许可**：MPL-2.0；许可原文与来源见 `assets/certs/LICENSE-MPL-2.0.txt` 与 `assets/certs/SOURCES.md`。

## 复审触发

- DuckDB 版本升级或更换许可时同步本文件与 `docs/adr/ADR-DB-BUILD.md`；
- 新增内嵌第三方组件或发布包条目时在本文件登记，并同步 `package_windows.rs` 的 `DOC_FILES`。
