//! WHCode 构建前置工具共享库（不链接 DuckDB、不依赖 workspace 内任何 crate）。
//!
//! 供两个二进制入口（`whcode-dev` 与 `whcode-xtask`）共用版本单一事实源、
//! DuckDB 载荷抓取逻辑与摘要原语（FR-853／ADR-147）。

pub mod build_info;
pub mod duckdb_fetch;
pub mod testing;
pub mod util;
