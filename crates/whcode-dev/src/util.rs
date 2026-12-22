//! `whcode-dev` 两个入口（`whcode-dev` 与 `whcode-xtask`）共用的十六进制与摘要原语。
//!
//! 收敛前 `hex`／`hex_lower` 有六份、SHA-256 辅助有六份（含一处内联），大小写与编码
//! 方式虽一致，但重复实现让后续修正只能逐份生效。此处是唯一来源：
//!
//! - [`hex_lower`]：小写十六进制，每字节两位、无前缀；
//! - [`sha256_hex`]：内存字节的摘要；
//! - [`sha256_reader`]：流式读取的摘要（有界堆缓冲）。
//!
//! 为什么不是 `whcode_domain::hash::hex_lower`：本构建工具按架构纪律不依赖 workspace
//! 内任何 crate（`crates/whcode-dev/Cargo.toml` 注释与分层门禁），无法引入该依赖；
//! 此处实现与域层逐字节同形（同为小写、每字节两位、无前缀），由本文件文档登记这一
//! 有意重复，待构建工具获得域依赖的授权再改为复用。
//!
//! 本文件经 `#[path]` 并入多个编译单元（含 `tests/` 的独立测试夹具），每个单元只用
//! 其中一部分，未用项属预期。

#![allow(
    dead_code,
    reason = "util.rs 作为共享文件被多个 xtask 编译单元以 #[path] 引入，各单元只使用其中一部分，未用项属预期"
)]

use std::io::Read;

use sha2::{Digest, Sha256};

/// 小写十六进制编码（与 `whcode_domain::hash::hex_lower` 同形）。
pub(crate) fn hex_lower(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

/// 内存字节的 SHA-256 小写十六进制摘要。
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex_lower(&Sha256::digest(bytes))
}

/// 流式计算读取器的 SHA-256 小写十六进制摘要。
///
/// 64 KiB 堆缓冲：内存占用与输入大小无关，且是原有各调用点中最小的既有缓冲
/// （1 MiB 分块只为减少系统调用）。分块大小不影响摘要值（SHA-256 为流式
/// Merkle–Damgård 构造），输出与一次性计算逐字节一致。
///
/// # Errors
///
/// 读取失败时原样返回 [`std::io::Error`]，由调用方加上路径与阶段文案。
pub(crate) fn sha256_reader(mut reader: impl Read) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    // 堆缓冲：Windows 主线程栈仅 1 MiB，栈上的大数组会直接溢出（历史实跑缺陷）。
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex_lower(&hasher.finalize()))
}
