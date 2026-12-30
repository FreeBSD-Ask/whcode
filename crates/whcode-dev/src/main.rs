//! `whcode-dev` 构建前置入口（任务书 v3.1 TB-02）：不链接 DuckDB。
//!
//! 实际实现位于共享库 [`whcode_dev::duckdb_fetch`]（FR-853／ADR-147 抽取），
//! 本二进制保持 `cargo run -p whcode-dev -- fetch-duckdb [--check] [--target <三元组>]`
//! 旧命令与退出码完全不变；`whcode-xtask fetch-duckdb` 复用同一实现。

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(message) = whcode_dev::duckdb_fetch::run_cli(&args) {
        eprintln!("{message}");
        std::process::exit(1);
    }
}
