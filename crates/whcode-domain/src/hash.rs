//! # 哈希与编码原语：十六进制、FNV-1a 64 与 SHA-256
//!
//! 全仓共用一份实现（2026-12-20 安全审计）：`hex` 曾有六份拷贝、FNV-1a 两份、
//! SHA-256 辅助跨 crate 三份。FNV 与摘要都是持久化格式（审计 ID、迁移校验和、
//! 分块校验和、信任清单），实现漂移会让既有数据校验失配。
//!
//! 边界：FNV-1a 64 是**完整性**校验，不是密码学哈希，不提供抗碰撞或真实性；
//! SHA-256 提供抗碰撞摘要，但不提供真实性（无签名）。

/// 小写十六进制编码。
#[must_use]
pub fn hex_lower(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

/// SHA-256 增量摘要（小写十六进制输出，与既有各 crate 的辅助函数逐字节一致）。
#[derive(Debug, Clone)]
pub struct Sha256Hex(sha2::Sha256);

impl Default for Sha256Hex {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256Hex {
    /// 新建空摘要。
    #[must_use]
    pub fn new() -> Self {
        use sha2::Digest as _;
        Self(sha2::Sha256::new())
    }

    /// 追加字节。
    pub fn update(&mut self, bytes: &[u8]) {
        use sha2::Digest as _;
        self.0.update(bytes);
    }

    /// 完成并输出小写十六进制摘要。
    #[must_use]
    pub fn finish_hex(self) -> String {
        use sha2::Digest as _;
        hex_lower(&self.0.finalize())
    }

    /// 一次性摘要。
    #[must_use]
    pub fn digest_hex(bytes: &[u8]) -> String {
        use sha2::Digest as _;
        hex_lower(&sha2::Sha256::digest(bytes))
    }
}

/// FNV-1a 64 位增量哈希（与既有持久化值同算法）。
#[derive(Debug, Clone)]
pub struct Fnv1a64(u64);

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1a64 {
    /// 偏移基线。
    pub const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    /// 素数乘子。
    pub const PRIME: u64 = 0x0000_0100_0000_01b3;

    /// 新建（未写入任何字节）。
    #[must_use]
    pub const fn new() -> Self {
        Self(Self::OFFSET_BASIS)
    }

    /// 追加字节。
    pub fn update(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(Self::PRIME);
        }
    }

    /// 原始 64 位结果。
    #[must_use]
    pub const fn finish(self) -> u64 {
        self.0
    }

    /// 持久化标签形态：`fnv1a64:<16 位小写十六进制>`（与既有库内值同格式）。
    #[must_use]
    pub fn finish_label(self) -> String {
        format!("fnv1a64:{:016x}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_is_lowercase_and_padded() {
        assert_eq!(hex_lower(&[]), "");
        assert_eq!(hex_lower(&[0, 1, 0xab, 0xff]), "0001abff");
    }

    /// 标准 FNV-1a 64 测试向量：空串为偏移基线，'a' 为已知值。
    #[test]
    fn fnv1a64_matches_reference_vectors() {
        let mut empty = Fnv1a64::new();
        empty.update(b"");
        assert_eq!(empty.finish(), Fnv1a64::OFFSET_BASIS);

        let mut a = Fnv1a64::new();
        a.update(b"a");
        assert_eq!(a.finish(), 0xaf63_dc4c_8601_ec8c);

        let mut hello = Fnv1a64::new();
        hello.update(b"hel");
        hello.update(b"lo");
        let mut whole = Fnv1a64::new();
        whole.update(b"hello");
        let whole_value = whole.finish();
        assert_eq!(hello.finish(), whole_value, "分块写入必须与整体一致");
        assert_eq!(whole_value, 0xa430_d846_80aa_bd0b);
    }

    /// FIPS 180-4 标准向量：`sha256("abc")`。
    #[test]
    fn sha256_matches_reference_vector() {
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(Sha256Hex::digest_hex(b"abc"), expected);
        let mut streaming = Sha256Hex::new();
        streaming.update(b"a");
        streaming.update(b"bc");
        assert_eq!(streaming.finish_hex(), expected, "分块写入必须一致");
    }

    #[test]
    fn finish_label_is_stable_format() {
        let mut hash = Fnv1a64::new();
        hash.update(b"x");
        let label = hash.finish_label();
        assert!(label.starts_with("fnv1a64:"), "{label}");
        assert_eq!(label.len(), "fnv1a64:".len() + 16, "{label}");
    }
}
