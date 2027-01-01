//! `build-info` 子命令（FR-853／ADR-147）：输出版本与目标三元组等构建信息。
//!
//! 数据源为共享库 `whcode_dev::build_info`；`--json` 输出 2 空格缩进 JSON 供 CI 与脚本消费，
//! 无 `--json` 时输出人读行。未知参数按约定返回错误（上层退出码 2）。

use std::io::Write;

/// 子命令入口（`whcode-xtask build-info [--json]`）。
///
/// # Errors
///
/// 未知参数时返回用法错误文本。
pub(crate) fn gate_build_info(args: &[String]) -> Result<i32, String> {
    let mut json = false;
    for arg in args {
        match arg.as_str() {
            "--json" => json = true,
            other => return Err(format!("build-info 未知参数：{other}（仅支持 --json）")),
        }
    }
    let info = whcode_dev::build_info::BuildInfo::collect();
    if json {
        let _written = write!(std::io::stdout(), "{}", info.to_json());
    } else {
        println!("duckdb_version: {}", info.duckdb_version);
        println!("llvm_mingw_version: {}", info.llvm_mingw_version);
        println!("target_triple: {}", info.target_triple);
        println!("rustc_version: {}", info.rustc_version);
        println!("rustc_vv_hash: {}", info.rustc_vv_hash);
        println!("package_version: {}", info.package_version);
    }
    Ok(0)
}
