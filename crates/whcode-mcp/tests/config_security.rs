//! 配置加载安全边界（Unix）：符号链接配置不得跟随。
#![cfg(unix)]

use std::os::unix::fs::symlink;

#[test]
fn symlink_config_is_rejected() {
    let dir =
        std::env::temp_dir().join(format!("whcode-mcp-config-symlink-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".whcode")).expect("建目录");
    let target = dir.join("real.json");
    std::fs::write(&target, br#"{"servers":[]}"#).expect("写目标");
    symlink(&target, dir.join(".whcode").join("mcp.json")).expect("建符号链接");
    let err = whcode_mcp::McpConfig::load(&dir).expect_err("符号链接配置必须拒绝");
    assert!(err.message.contains("普通文件"), "指名普通文件：{err}");
    let _ = std::fs::remove_dir_all(&dir);
}
