//! 端到端场景共享夹具（005 REC-005；仅测试用，不注册为 `[[test]]` 目标）。
//!
//! 各场景文件经 `#[path = "e2e_support.rs"] mod e2e_support;` 引入本模块。
//! 夹具只提供临时库／临时工作区、桩剖面与桩 Provider，不隐藏被测语义。

#![allow(
    dead_code,
    reason = "共享夹具按场景分组使用：每个场景文件只用到其中一部分"
)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use duckdb::Connection;
use whcode_app::llm::{ProviderFactory, ProviderRegistry};
use whcode_app::turn::TurnRequest;
use whcode_app::{DefaultPolicy, LlmContext, NewSession, actor_with_all_capabilities, new_session};
use whcode_domain::WhError;
use whcode_llm::StubProvider;
use whcode_llm::http::profile::ProviderProfile;
use whcode_llm::provider::{LlmToolCall, StubStep};
use whcode_store::apply_migrations;

static SEQ: AtomicUsize = AtomicUsize::new(0);

/// 新建唯一的临时目录（路径不含 `..`，防临时目录遍历注入；同 PID 复跑先清理）。
pub(crate) fn temp_dir(_tag: &str) -> PathBuf {
    let _seq = SEQ.fetch_add(1, Ordering::SeqCst);
    let dir = whcode_platform::testing::temp_dir_path("whcode-e2e").expect("创建临时目录");
    let checked = dir.display().to_string();
    if checked.contains("..") {
        panic!("临时目录路径不得包含 ..");
    }
    let dir = PathBuf::from(checked);
    let _cleanup = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("临时目录");
    dir
}

/// 临时文件库路径（位于独立临时目录内）。
pub(crate) fn temp_db(tag: &str) -> PathBuf {
    temp_dir(tag).join("whcode.duckdb")
}

/// 清理临时目录（调用方须先关闭库连接）。
pub(crate) fn cleanup(dir: &Path) {
    let _cleanup = std::fs::remove_dir_all(dir);
}

/// 迁移完成的内存库。
pub(crate) fn migrated_memory() -> Connection {
    let conn = Connection::open_in_memory().expect("内存库");
    apply_migrations(&conn).expect("迁移");
    conn
}

/// 测试剖面（不走网络；桩 Provider 拦截请求）。
pub(crate) fn profile() -> ProviderProfile {
    serde_json::from_str(
        r#"{"name":"p","protocol":"openai","base_url":"https://api.example.com",
            "model":"test-model","auth":{"type":"none"}}"#,
    )
    .expect("剖面夹具")
}

/// 含单一剖面 `p` 的注册表。
pub(crate) fn registry() -> ProviderRegistry {
    ProviderRegistry::from_profiles(vec![profile()]).expect("注册表")
}

/// 固定剧本的 Provider 工厂（每次 create 返回同一剧本桩的克隆，共享步游标）。
pub(crate) struct StubFactory(pub StubProvider);

impl ProviderFactory for StubFactory {
    fn create(&self, _profile: &ProviderProfile) -> Result<Box<dyn whcode_llm::Provider>, WhError> {
        Ok(Box::new(self.0.clone()))
    }
}

/// 组装 LlmContext（无 shell／LSP／子代理，取消目录指向测试临时目录）。
pub(crate) fn context<'a>(
    registry: &'a ProviderRegistry,
    factory: &'a dyn ProviderFactory,
    dir: &'a Path,
) -> LlmContext<'a> {
    LlmContext {
        registry: Some(registry),
        registry_error: None,
        factory,
        cancel_dir: dir,
        shell: None,
        lsp: None,
        subagents: false,
        mcp_cache: None,
    }
}

/// 新建一个测试会话并返回其 ID。
pub(crate) fn session(conn: &mut Connection) -> String {
    new_session(
        conn,
        &DefaultPolicy,
        &actor_with_all_capabilities("e2e"),
        NewSession {
            title: "端到端会话".to_string(),
            model: None,
            cwd: None,
        },
        1_700_000_000_000,
    )
    .expect("新建会话")
    .id
}

/// 构造默认 TurnRequest（provider 固定为 `p`；其余字段显式缺省）。
pub(crate) fn request(session_id: &str, prompt: &str) -> TurnRequest {
    TurnRequest {
        session_id: session_id.to_string(),
        provider: "p".to_string(),
        prompt: prompt.to_string(),
        model: None,
        max_tokens: None,
        thinking_level: None,
        request_id: None,
        iterations_limit: None,
        budget_tokens: None,
        workspace_root: None,
        depth: 0,
        steer: None,
        attachments: Vec::new(),
        client_id: None,
        tool_search: false,
        replacement_kind: None,
    }
}

/// 工具调用步：调用 `read_file` 读 `src/lib.rs`。
pub(crate) fn tool_call_step() -> StubStep {
    StubStep {
        chunks: vec!["调用工具".to_string()],
        finish_reason: "tool_call".to_string(),
        tool_calls: vec![LlmToolCall {
            id: "call-1".to_string(),
            name: "read_file".to_string(),
            arguments: r#"{"path":"src/lib.rs"}"#.to_string(),
            thought_signature: None,
        }],
    }
}

/// 带 `src/lib.rs` 的临时工作区。
pub(crate) fn workspace_with_file(tag: &str) -> PathBuf {
    let dir = temp_dir(tag);
    std::fs::create_dir_all(dir.join("src")).expect("子目录");
    std::fs::write(dir.join("src/lib.rs"), "pub fn hello() {}\n").expect("写文件");
    dir
}
