//! 数据目录迁移计划（T476／FR-846）。
//!
//! 只做路径与版本的**纯裁决**：源与目标不得相同、不得互相包含、版本必须匹配，并给出
//! 执行失败时的回滚顺序。真正的备份、复制、校验、切换与回滚由装配根执行（当前未取得，
//! 登记在 T476）；本模块不读写文件系统，保证判定可在无副作用的测试中穷举。
//!
//! 路径比较是**词法**的（按组件）：目标可能尚不存在，无法 `canonicalize`；执行方在动手前
//! 必须对两侧做规范化并再次确认，防止符号链接绕过本裁决。

use std::path::{Path, PathBuf};

use whcode_domain::WhError;

/// 支持的迁移计划版本（源数据目录的 schema 版本）。
pub const MIGRATION_SCHEMA_VERSION: u32 = 1;

/// 迁移步骤（按顺序执行；任一失败即进入回滚）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigrationStep {
    /// 校验源目录存在且版本匹配。
    VerifySource,
    /// 备份源目录到备份路径。
    BackupSource,
    /// 复制到目标目录。
    CopyToTarget,
    /// 校验目标内容完整。
    VerifyTarget,
    /// 切换配置指向目标。
    Swap,
}

/// 迁移计划（全部为绝对或相对路径的原样组合，不做规范化）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationPlan {
    /// 源数据目录。
    pub source: PathBuf,
    /// 目标数据目录。
    pub target: PathBuf,
    /// 备份目录（与目标同级；失败时从这里恢复）。
    pub backup: PathBuf,
    /// 按序执行的步骤。
    pub steps: Vec<MigrationStep>,
}

/// 回滚计划：恢复备份到源，并清理半成品目标。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackPlan {
    /// 备份目录。
    pub restore_backup: PathBuf,
    /// 恢复到的位置（源目录）。
    pub restore_to: PathBuf,
    /// 需要清理的半成品目标。
    pub remove_partial: PathBuf,
}

impl MigrationPlan {
    /// 回滚计划（迁移在 `Swap` 前失败时使用；`Swap` 之后失败需人工判定）。
    #[must_use]
    pub fn rollback(&self) -> RollbackPlan {
        RollbackPlan {
            restore_backup: self.backup.clone(),
            restore_to: self.source.clone(),
            remove_partial: self.target.clone(),
        }
    }
}

fn migration_err(message: impl Into<String>) -> WhError {
    WhError::invalid_state(message.into())
}

/// 生成迁移计划。
///
/// # Errors
///
/// 路径为空、源与目标相同、两者互相包含（会递归复制或覆盖源）、或源版本不是
/// [`MIGRATION_SCHEMA_VERSION`] 时返回 [`WhError`]。
pub fn plan_migration(
    source: &Path,
    target: &Path,
    source_version: u32,
) -> Result<MigrationPlan, WhError> {
    if source.as_os_str().is_empty() || target.as_os_str().is_empty() {
        return Err(migration_err("迁移的源与目标目录不得为空"));
    }
    if source == target {
        return Err(migration_err(
            "迁移目标与源相同：换一个目录（不会原地迁移）",
        ));
    }
    if target.starts_with(source) {
        return Err(migration_err("迁移目标位于源目录内：会递归复制自身，拒绝"));
    }
    if source.starts_with(target) {
        return Err(migration_err("源目录位于目标目录内：切换会覆盖源，拒绝"));
    }
    if source_version != MIGRATION_SCHEMA_VERSION {
        return Err(migration_err(format!(
            "源数据目录版本不受支持：{source_version}（期望 {MIGRATION_SCHEMA_VERSION}）；请升级或使用匹配的 whcode 版本"
        )));
    }
    let name = target.file_name().map_or_else(
        || "whcode-data".to_string(),
        |value| value.to_string_lossy().into_owned(),
    );
    let backup = target.with_file_name(format!("{name}.backup"));
    Ok(MigrationPlan {
        source: source.to_path_buf(),
        target: target.to_path_buf(),
        backup,
        steps: vec![
            MigrationStep::VerifySource,
            MigrationStep::BackupSource,
            MigrationStep::CopyToTarget,
            MigrationStep::VerifyTarget,
            MigrationStep::Swap,
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 正常计划：步骤有序、备份在目标旁、回滚字段与计划同源。
    #[test]
    fn plan_orders_steps_and_derives_rollback() {
        let plan = plan_migration(Path::new("/data/whcode"), Path::new("/data/whcode-new"), 1)
            .expect("计划");
        assert_eq!(
            plan.steps,
            vec![
                MigrationStep::VerifySource,
                MigrationStep::BackupSource,
                MigrationStep::CopyToTarget,
                MigrationStep::VerifyTarget,
                MigrationStep::Swap,
            ]
        );
        assert_eq!(plan.backup, PathBuf::from("/data/whcode-new.backup"));
        let rollback = plan.rollback();
        assert_eq!(rollback.restore_backup, plan.backup);
        assert_eq!(rollback.restore_to, plan.source);
        assert_eq!(rollback.remove_partial, plan.target);
    }

    /// 同目录与互相包含都拒绝（否则会原地覆盖或递归复制）。
    #[test]
    fn same_or_nested_paths_are_rejected() {
        let source = Path::new("/data/whcode");
        let err = plan_migration(source, source, 1).expect_err("同目录拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
        assert!(err.message.contains("相同"), "{}", err.message);
        let err =
            plan_migration(source, Path::new("/data/whcode/inner"), 1).expect_err("目标在源内拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
        assert!(err.message.contains("源目录内"), "{}", err.message);
        let err = plan_migration(source, Path::new("/data"), 1).expect_err("源在目标内拒绝");
        assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
        assert!(err.message.contains("目标目录内"), "{}", err.message);
        // 前缀相似但不是组件包含，必须允许。
        assert!(plan_migration(source, Path::new("/data/whcode2"), 1).is_ok());
    }

    /// 版本不符与空路径显式拒绝，不猜测。
    #[test]
    fn version_and_empty_paths_are_rejected() {
        let err = plan_migration(Path::new("/a"), Path::new("/b"), 2).expect_err("版本不符");
        assert!(err.message.contains("版本"), "{}", err.message);
        for (source, target) in [
            (Path::new(""), Path::new("/b")),
            (Path::new("/a"), Path::new("")),
        ] {
            let err = plan_migration(source, target, 1).expect_err("空路径必须拒绝");
            assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
            assert!(err.message.contains("不得为空"), "{}", err.message);
        }
    }
}
