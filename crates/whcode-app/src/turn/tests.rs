//! turn 单元测试（006 SA-002 从 `turn.rs` 的 `mod tests` 拆出）。

use super::*;

use serde_json::json;
use whcode_domain::{ErrorCode, EventKind, WhError};
use whcode_llm::provider::{LlmMessage, LlmToolCall, Role};
use whcode_store::{TurnEventDraft, append_turn};

use crate::llm::LlmContext;
use crate::llm::ProviderFactory;
use crate::{DefaultPolicy, NewSession, actor_with_all_capabilities, new_session};
use whcode_domain::sync::MutexExt as _;
use whcode_llm::StubProvider;
use whcode_llm::http::profile::ProviderProfile;
use whcode_llm::provider::StubStep;
use whcode_store::apply_migrations;

struct StubFactory(StubProvider);

impl ProviderFactory for StubFactory {
    fn create(&self, _profile: &ProviderProfile) -> Result<Box<dyn whcode_llm::Provider>, WhError> {
        Ok(Box::new(self.0.clone()))
    }
}

/// 失败桩：`execute` 直接返回错误（T266 的“请求未发出”路径）。
struct FailingProvider;

impl whcode_llm::Provider for FailingProvider {
    fn name(&self) -> &str {
        "failing"
    }

    fn capabilities(&self) -> whcode_llm::ProviderCapabilities {
        whcode_llm::ProviderCapabilities {
            streaming: true,
            cancel: true,
            usage_reporting: false,
        }
    }

    fn is_available(&self) -> bool {
        true
    }

    fn execute(
        &self,
        _request: &whcode_llm::LlmRequest,
        _cancel: &whcode_llm::CancelToken,
    ) -> Result<whcode_llm::ChunkStream, WhError> {
        Err(WhError::new(
            whcode_domain::ErrorCode::RuntimeUnavailable,
            "上游不可用（测试桩）",
        ))
    }
}

struct FailingFactory;

impl ProviderFactory for FailingFactory {
    fn create(&self, _profile: &ProviderProfile) -> Result<Box<dyn whcode_llm::Provider>, WhError> {
        Ok(Box::new(FailingProvider))
    }
}

/// 透传桩＋记录每次请求的消息数组（校验“提醒确实进入了模型输入”）。
struct RecordingProvider {
    inner: StubProvider,
    requests: std::sync::Arc<std::sync::Mutex<Vec<Vec<LlmMessage>>>>,
}

impl whcode_llm::Provider for RecordingProvider {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn capabilities(&self) -> whcode_llm::ProviderCapabilities {
        self.inner.capabilities()
    }

    fn is_available(&self) -> bool {
        true
    }

    fn execute(
        &self,
        request: &whcode_llm::LlmRequest,
        cancel: &whcode_llm::CancelToken,
    ) -> Result<whcode_llm::ChunkStream, WhError> {
        self.requests
            .lock_or_recover()
            .push(request.messages.clone());
        self.inner.execute(request, cancel)
    }
}

struct RecordingFactory {
    provider: RecordingProvider,
}

impl ProviderFactory for RecordingFactory {
    fn create(&self, _profile: &ProviderProfile) -> Result<Box<dyn whcode_llm::Provider>, WhError> {
        Ok(Box::new(RecordingProvider {
            inner: self.provider.inner.clone(),
            requests: std::sync::Arc::clone(&self.provider.requests),
        }))
    }
}

fn migrated() -> duckdb::Connection {
    let conn = duckdb::Connection::open_in_memory().expect("内存库");
    apply_migrations(&conn).expect("迁移");
    conn
}

fn profile() -> ProviderProfile {
    serde_json::from_str(
        r#"{"name":"p","protocol":"openai","base_url":"https://api.example.com",
                "model":"test-model","auth":{"type":"none"}}"#,
    )
    .expect("剖面夹具")
}

fn registry() -> crate::llm::ProviderRegistry {
    crate::llm::ProviderRegistry::from_profiles(vec![profile()]).expect("注册表")
}

static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "whcode-turn-test-{}-{tag}-{seq}",
        std::process::id()
    ));
    // 路径字符串不含 ".." 才使用（Code Scanning 收口：防临时目录遍历注入）。
    let dir_str = dir.display().to_string();
    if dir_str.contains("..") {
        panic!("临时目录路径不得包含 ..");
    }
    let dir = std::path::PathBuf::from(dir_str);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("临时目录");
    dir
}

fn session(conn: &mut duckdb::Connection) -> String {
    new_session(
        conn,
        &DefaultPolicy,
        &actor_with_all_capabilities("turn-test"),
        NewSession {
            title: "turn 测试会话".to_string(),
            model: None,
            cwd: None,
        },
        1_700_000_000_000,
    )
    .expect("新建会话")
    .id
}

fn request(session_id: &str, prompt: &str) -> TurnRequest {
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

fn context<'a>(
    registry: &'a crate::llm::ProviderRegistry,
    factory: &'a dyn ProviderFactory,
    dir: &'a std::path::Path,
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

fn tool_call_step() -> StubStep {
    StubStep {
        chunks: vec!["调用工具".to_string()],
        finish_reason: "tool_call".to_string(),
        tool_calls: vec![whcode_llm::provider::LlmToolCall {
            id: "call-1".to_string(),
            name: "read_file".to_string(),
            arguments: r#"{"path":"src/lib.rs"}"#.to_string(),
            thought_signature: None,
        }],
    }
}

/// T286／FR-773：目录非空时模型覆盖必须以目录为准——目录外模型在任何请求发出之前被拒，
/// 目录内模型正常使用（选择器与请求不得分叉）。
#[test]
fn model_outside_declared_catalogue_is_rejected_before_any_request() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let profile: ProviderProfile = serde_json::from_str(
        r#"{"name":"p","protocol":"openai","base_url":"https://api.example.com",
                "model":"m-large","models":[{"id":"m-large","label":"大模型"},
                {"id":"m-fast"}],"auth":{"type":"none"}}"#,
    )
    .expect("剖面夹具");
    let registry = crate::llm::ProviderRegistry::from_profiles(vec![profile]).expect("注册表");
    let factory = StubFactory(StubProvider::new());
    let dir = temp_dir("model-catalogue");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);

    let mut outside = request(&id, "你好");
    outside.model = Some("m-unknown".to_string());
    let err =
        run_turn(&mut conn, &policy, &actor, &ctx, &outside, 7).expect_err("目录外模型必须拒绝");
    assert_eq!(err.code, whcode_domain::ErrorCode::InvalidState);
    assert!(err.message.contains("模型目录"), "错误须可操作：{err}");

    let mut inside = request(&id, "你好");
    inside.model = Some("m-fast".to_string());
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &inside, 8).expect("目录内可用");
    assert_eq!(outcome.model, "m-fast", "实际请求使用的模型即所选目录项");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn provider_failure_records_attempt_without_polluting_history() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = FailingFactory;
    let dir = temp_dir("attempt");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let err = run_turn(&mut conn, &policy, &actor, &ctx, &request(&id, "你好"), 42)
        .expect_err("供应商错误必须上抛");
    assert_eq!(err.code, whcode_domain::ErrorCode::RuntimeUnavailable);

    // 失败尝试 = 一条 AssistantAttempt，且 emitted=false（请求未发出）。
    let (attempts, emitted, reason, code): (i64, bool, String, String) = conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM events WHERE session_id=? AND kind='AssistantAttempt'),
                        CAST((SELECT CAST(CAST(payload_json AS JSON)->>'$.emitted' AS BOOLEAN)
                              FROM events WHERE session_id=? AND kind='AssistantAttempt' LIMIT 1) AS BOOLEAN),
                        (SELECT CAST(CAST(payload_json AS JSON)->>'$.reason' AS VARCHAR)
                         FROM events WHERE session_id=? AND kind='AssistantAttempt' LIMIT 1),
                        (SELECT CAST(CAST(payload_json AS JSON)->>'$.failure_code' AS VARCHAR)
                         FROM events WHERE session_id=? AND kind='AssistantAttempt' LIMIT 1)",
                [&id, &id, &id, &id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("失败尝试事件");
    assert_eq!(attempts, 1);
    assert!(!emitted, "请求未发出时 emitted 必须为 false");
    assert_eq!(reason, "provider_error");
    assert_eq!(code, "runtime_unavailable");

    // 失败尝试不进入模型历史：assistant 消息为 0，且边界仍成对闭合。
    let (assistant_msgs, started, finished): (i64, i64, i64) = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM messages WHERE session_id=? AND role='assistant'),
                        (SELECT COUNT(*) FROM events WHERE session_id=? AND kind='TurnStarted'),
                        (SELECT COUNT(*) FROM events WHERE session_id=? AND kind='TurnFinished')",
            [&id, &id, &id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("计数");
    assert_eq!(assistant_msgs, 0, "失败尝试不得进入模型历史");
    assert_eq!((started, finished), (1, 1), "边界仍须成对");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn single_round_without_tools_finishes_with_model_finished() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::new());
    let dir = temp_dir("finished");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let outcome =
        run_turn(&mut conn, &policy, &actor, &ctx, &request(&id, "你好"), 42).expect("单轮完成");
    assert_eq!(outcome.termination_reason, "model_finished");
    assert_eq!(outcome.iterations, 1);
    assert_eq!(outcome.text, "你好", "桩回显");
    assert!(outcome.completed);
    assert!(outcome.turn_id.starts_with(&format!("turn-{id}-")));
    // FR-722：事件与消息轮次落表（user + assistant + 终止事件）。
    let (events, msgs): (i64, i64) = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM events WHERE session_id=?),
                        (SELECT COUNT(*) FROM messages WHERE session_id=?)",
            [&id, &id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("计数");
    assert!(
        events >= 4,
        "至少 started+chunk+completed+terminated：{events}"
    );
    assert!(msgs >= 2, "user+assistant 落表：{msgs}");
    let reason: String = conn
        .query_row(
            "SELECT CAST(CAST(payload_json AS JSON)->>'$.termination_reason' AS VARCHAR)
                 FROM events WHERE session_id=? AND kind='RuntimeTerminated'",
            [&id],
            |row| row.get(0),
        )
        .expect("终止事件");
    assert_eq!(reason, "model_finished");
    // T270／FR-760：turn 边界成对落表；成对缺失即未闭合（interrupted 判定依据）。
    let (started, finished): (i64, i64) = conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM events WHERE session_id=? AND kind='TurnStarted'),
                        (SELECT COUNT(*) FROM events WHERE session_id=? AND kind='TurnFinished')",
            [&id, &id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("边界事件计数");
    assert_eq!((started, finished), (1, 1), "turn 边界必须成对");
    assert!(
        whcode_store::turn::unclosed_turns(&conn, &id)
            .expect("未闭合扫描")
            .is_empty(),
        "正常结束的 turn 不得被判为未闭合"
    );
    // FR-203：事件载荷不含提示词正文。
    let payload_all: String = conn
        .query_row(
            "SELECT string_agg(CAST(CAST(payload_json AS JSON) AS VARCHAR), '')
                 FROM events WHERE session_id=?",
            [&id],
            |row| row.get(0),
        )
        .expect("载荷聚合");
    assert!(!payload_all.contains("你好"), "事件不得复制提示词正文");
    assert!(
        !dir.join(format!("turn-{id}.live")).exists(),
        "活跃 turn 标记必须随 turn 结束清理（RAII）"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn tool_call_executes_via_registry_and_returns_result() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        tool_call_step(),
        StubStep::simple("工具结果已回填", "stop"),
    ]));
    let dir = temp_dir("wired");
    // 工作区绑定（T216）：真实执行 read_file（T213/T214 六件套）。
    std::fs::create_dir_all(dir.join("src")).expect("工作区子目录");
    std::fs::write(dir.join("src/lib.rs"), "fn wired() {}\n").expect("工作区文件");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "读文件");
    req.workspace_root = Some(dir.clone());
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 7).expect("完成");
    // FR-724 过渡行为已替换：工具真实执行后 turn 继续至第二轮完成。
    assert_eq!(outcome.termination_reason, "model_finished");
    assert_eq!(outcome.iterations, 2);
    let succeeded: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id=? AND kind='ToolCallFinished'
                 AND CAST(CAST(payload_json AS JSON)->>'$.state' AS VARCHAR)='completed'",
            [&id],
            |row| row.get(0),
        )
        .expect("工具终态");
    assert_eq!(succeeded, 1, "工具执行成功落表（三步登记终态）");
    let tool_msg: String = conn
        .query_row(
            "SELECT content_ref FROM messages WHERE session_id=? AND role='tool'",
            [&id],
            |row| row.get(0),
        )
        .expect("tool 消息");
    assert!(
        tool_msg.contains("fn wired()"),
        "工具结果以 role:tool 回填：{tool_msg}"
    );
    // 三步登记（T215）：tool_executions 行存在且终态。
    let exec_state: String = conn
        .query_row(
            "SELECT state FROM tool_executions WHERE tool_call_id='call-1'",
            [],
            |row| row.get(0),
        )
        .expect("登记行");
    assert_eq!(exec_state, "completed");
    let _ = std::fs::remove_dir_all(&dir);
}

/// ADR-120：turn 内 `pre_tool`／`post_tool` 自动分派——已信任的 Hook 在工具调用前后运行并写
/// 执行审计（`hook:<id>`）。未信任不执行由 `hooks` 模块用例覆盖。
#[test]
fn trusted_pre_and_post_tool_hooks_run_and_audit() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-hook-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        tool_call_step(),
        StubStep::simple("完成", "stop"),
    ]));
    let dir = temp_dir("turn-hook");
    std::fs::create_dir_all(dir.join("src")).expect("子目录");
    std::fs::write(dir.join("src/lib.rs"), "fn wired() {}\n").expect("文件");
    std::fs::create_dir_all(dir.join(".whcode")).expect("建 .whcode");
    std::fs::write(
            dir.join(".whcode/hooks.json"),
            r#"{"hooks":[{"id":"audit","event":"pre_tool","command":"exit 0"},{"id":"post","event":"post_tool","command":"exit 0"}]}"#,
        )
        .expect("写配置");
    // 信任两条 Hook（授权在用户级清单，ADR-135：工作区库行不产生信任）。
    let hooks_registry = crate::hooks::load_workspace_hooks(&dir).expect("加载");
    let auth_store =
        crate::workspace_auth::WorkspaceAuthStore::for_connection(&conn).expect("授权句柄");
    for hook in hooks_registry.hooks() {
        auth_store
            .update(|auth| {
                auth.hook_trust.push(crate::workspace_auth::HookTrustEntry {
                    hook_id: hook.id.clone(),
                    fingerprint: hook.fingerprint(),
                });
            })
            .expect("写信任");
    }
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "读文件");
    req.workspace_root = Some(dir.clone());
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 7).expect("完成");
    assert_eq!(outcome.termination_reason, "model_finished");
    // pre_tool（audit）与 post_tool（post）各执行一次并写执行审计。
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM audit WHERE target IN ('hook:audit','hook:post')",
            [],
            |row| row.get(0),
        )
        .expect("审计计数");
    assert_eq!(count, 2, "pre_tool 与 post_tool 各写一条执行审计");
    let _ = std::fs::remove_dir_all(&dir);
}

/// T463／FR-833／ADR-128：附件进请求——图片编码进 user 消息（事件只记数量与字节数，
/// 图片内容不得进入事件），PDF 只取页数转引用文字（不可读时显式标注，不猜页数）。
#[test]
fn attachments_reach_request_and_events_record_only_counts() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-attach-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![StubStep::simple(
        "完成", "stop",
    )]));
    let dir = temp_dir("turn-attach");
    std::fs::create_dir_all(&dir).expect("工作区");
    // PNG 魔数即可（分类只看魔数；编码不需要真实图像）。
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    png.extend_from_slice(&[0u8; 16]);
    std::fs::write(dir.join("shot.png"), &png).expect("写图片");
    // 坏 PDF：分类按扩展名，页数不可读必须显式标注。
    std::fs::write(dir.join("doc.pdf"), b"not a pdf").expect("写 PDF");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "看图");
    req.workspace_root = Some(dir.clone());
    req.attachments = vec![
        crate::attachments::AttachmentSpec::WorkspaceFile("shot.png".to_string()),
        crate::attachments::AttachmentSpec::WorkspaceFile("doc.pdf".to_string()),
    ];
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 7).expect("完成");
    assert_eq!(outcome.termination_reason, "model_finished");
    // 事件只记数量与原始字节数（ADR-128 §2.4）。
    let payload: String = conn
        .query_row(
            "SELECT CAST(CAST(payload_json AS JSON) AS VARCHAR) FROM events
                 WHERE session_id = ? AND kind = 'TurnStarted'",
            [&id],
            |row| row.get(0),
        )
        .expect("TurnStarted payload");
    assert!(payload.contains("\"attachments\":1"), "附件数量：{payload}");
    assert!(
        payload.contains(&format!("\"attachment_bytes\":{}", png.len())),
        "附件字节数：{payload}"
    );
    assert!(!payload.contains("iVBOR"), "图片内容不得进入事件");
    // 引用文字进 user 消息；PDF 不可读显式标注（不猜页数）。
    let content: String = conn
        .query_row(
            "SELECT content_ref FROM messages WHERE session_id = ? AND role = 'user'
                 ORDER BY ts DESC LIMIT 1",
            [&id],
            |row| row.get(0),
        )
        .expect("user 消息");
    assert!(content.contains("看图"));
    assert!(content.contains("页数不可读"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// T355／FR-790：跟踪器只提醒一次、输出变化即新指纹、条目有界。
#[test]
fn repeat_tracker_hints_once_and_stays_bounded() {
    let mut tracker = RepeatTracker::default();
    let args = r#"{"path":"src/lib.rs"}"#;
    assert_eq!(tracker.observe("read_file", args, "same"), None);
    assert_eq!(tracker.observe("read_file", args, "same"), None);
    assert_eq!(
        tracker.observe("read_file", args, "same"),
        Some(REPEAT_HINT_THRESHOLD)
    );
    assert_eq!(
        tracker.observe("read_file", args, "same"),
        None,
        "同一指纹每 turn 只提醒一次"
    );
    // 输出变化＝新指纹：轮询型调用（等构建、等日志）不会被误判为重复。
    assert_eq!(tracker.observe("read_file", args, "changed"), None);
    // 参数变化＝新指纹。
    assert_eq!(
        tracker.observe("read_file", r#"{"path":"src/main.rs"}"#, "same"),
        None
    );
    // 有界：超过上限丢弃最旧，条目数不随调用次数增长。
    for index in 0..(MAX_TRACKED_REPEATS * 2) {
        let _ = tracker.observe("glob", &format!("{{\"pattern\":\"{index}\"}}"), "out");
    }
    assert!(
        tracker.entries.len() <= MAX_TRACKED_REPEATS,
        "跟踪表必须有界：{}",
        tracker.entries.len()
    );
}

/// T355／FR-790：三次相同调用（同参数同输出）只注入一条 system 提醒、只落一条事件，
/// 事件载荷不含工具参数。
#[test]
fn repeated_identical_tool_calls_emit_one_reminder() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let mut steps: Vec<StubStep> = (0..REPEAT_HINT_THRESHOLD)
        .map(|index| StubStep {
            chunks: vec![format!("第 {index} 次读取")],
            finish_reason: "tool_call".to_string(),
            tool_calls: vec![whcode_llm::provider::LlmToolCall {
                id: format!("call-{index}"),
                name: "read_file".to_string(),
                arguments: r#"{"path":"src/lib.rs"}"#.to_string(),
                thought_signature: None,
            }],
        })
        .collect();
    steps.push(StubStep::simple("完成", "stop"));
    let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let factory = RecordingFactory {
        provider: RecordingProvider {
            inner: StubProvider::with_script(steps),
            requests: std::sync::Arc::clone(&requests),
        },
    };
    let dir = temp_dir("repeat-reminder");
    std::fs::create_dir_all(dir.join("src")).expect("工作区子目录");
    std::fs::write(
        dir.join("src/lib.rs"),
        "fn repeated() {}
",
    )
    .expect("工作区文件");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "重复读取");
    req.workspace_root = Some(dir.clone());
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 7).expect("完成");
    assert_eq!(outcome.termination_reason, "model_finished");

    let reminders: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id=? AND kind='ToolCallRepeated'",
            [&id],
            |row| row.get(0),
        )
        .expect("提醒事件计数");
    assert_eq!(reminders, 1, "只落一条提醒事件");
    let payload: String = conn
        .query_row(
            "SELECT CAST(CAST(payload_json AS JSON) AS VARCHAR) FROM events
                  WHERE session_id=? AND kind='ToolCallRepeated'",
            [&id],
            |row| row.get(0),
        )
        .expect("提醒载荷");
    assert!(payload.contains("\"repeats\":3"), "载荷记录次数：{payload}");
    assert!(
        !payload.contains("src/lib.rs"),
        "事件不得携带工具参数：{payload}"
    );
    // 提醒是每轮派生的 system 消息（不落 messages）：断言它确实进入了模型输入，
    // 且只出现一次（第 4 次请求可见）。
    let requests = requests.lock_or_recover();
    let hint_count: usize = requests
        .iter()
        .flat_map(|messages| messages.iter())
        .filter(|message| message.role == Role::System && message.content.contains("工具重复调用"))
        .count();
    assert_eq!(hint_count, 1, "提醒消息只注入一次");
    assert!(
        requests[3]
            .iter()
            .any(|m| m.role == Role::System && m.content.contains("工具重复调用")),
        "第 4 次模型请求必须看到提醒"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// P1.9／FR-791：绑定工作区时模型可调用 `skill` 工具读技能正文（外部内容标注随文）。
#[test]
fn skill_tool_reads_workspace_skill_document() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        StubStep {
            chunks: vec!["读技能".to_string()],
            finish_reason: "tool_call".to_string(),
            tool_calls: vec![whcode_llm::provider::LlmToolCall {
                id: "call-1".to_string(),
                name: "skill".to_string(),
                arguments: r#"{"name":"guide"}"#.to_string(),
                thought_signature: None,
            }],
        },
        StubStep::simple("完成", "stop"),
    ]));
    let dir = temp_dir("skill-tool");
    let skill_dir = dir.join(".whcode/skills/guide");
    std::fs::create_dir_all(&skill_dir).expect("技能目录");
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---
name: guide
description: 指南
---
步骤一：先读清单。
",
    )
    .expect("写技能");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "用技能");
    req.workspace_root = Some(dir.clone());
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 7).expect("完成");
    assert_eq!(outcome.termination_reason, "model_finished");
    let tool_msg: String = conn
        .query_row(
            "SELECT content_ref FROM messages WHERE session_id=? AND role='tool'",
            [&id],
            |row| row.get(0),
        )
        .expect("工具回填");
    assert!(tool_msg.contains("外部内容"), "{}", tool_msg);
    assert!(tool_msg.contains("步骤一"), "{}", tool_msg);
    assert!(
        !tool_msg.contains("description:"),
        "frontmatter 不应进入正文：{tool_msg}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn todo_write_step(id: &str, arguments: &str) -> StubStep {
    StubStep {
        chunks: vec!["更新待办".to_string()],
        finish_reason: "tool_call".to_string(),
        tool_calls: vec![LlmToolCall {
            id: id.to_string(),
            name: whcode_tools::TODO_WRITE_TOOL.to_string(),
            arguments: arguments.to_string(),
            thought_signature: None,
        }],
    }
}

/// T284／FR-771：成功调用把整表快照落为 `TodoUpdated`（log-only）；被拒/失败调用
/// 不落快照（状态未变，写空清单即伪造）；读取面看到的是**最新**一次快照。
#[test]
fn todo_write_persists_whole_table_snapshot_and_never_on_failure() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let dir = temp_dir("todo-write");
    std::fs::create_dir_all(&dir).expect("工作区");
    let too_many = serde_json::json!({
        "pending": (0..=whcode_tools::MAX_TODO_ITEMS).map(|i| format!("项{i}")).collect::<Vec<_>>(),
    })
    .to_string();
    let factory = StubFactory(StubProvider::with_script(vec![
        todo_write_step(
            "call-todo-1",
            r#"{"pending":["写 ADR"],"in_progress":["补测试"]}"#,
        ),
        todo_write_step("call-todo-bad", &too_many),
        StubStep::simple("完成", "stop"),
    ]));
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "更新待办");
    req.workspace_root = Some(dir.clone());
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 9).expect("完成");
    assert_eq!(outcome.termination_reason, "model_finished");

    let snapshots: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id=? AND kind='TodoUpdated'",
            [&id],
            |row| row.get(0),
        )
        .expect("快照计数");
    assert_eq!(snapshots, 1, "只有成功调用落快照，失败调用不落");
    let payload: String = conn
        .query_row(
            "SELECT CAST(CAST(payload_json AS JSON) AS VARCHAR) FROM events
                 WHERE session_id=? AND kind='TodoUpdated' ORDER BY seq DESC LIMIT 1",
            [&id],
            |row| row.get(0),
        )
        .expect("快照载荷");
    let value: serde_json::Value = serde_json::from_str(&payload).expect("载荷 JSON");
    assert_eq!(value["pending"], 1);
    assert_eq!(value["in_progress"], 1);
    assert_eq!(value["completed"], 0);
    assert_eq!(
        value["items"].as_array().map(Vec::len),
        Some(2),
        "整表快照含全部条目"
    );
    assert_eq!(
        value["tool_call_id"], "call-todo-1",
        "快照可追溯到产生它的调用"
    );
    let failed_state: String = conn
            .query_row(
                "SELECT CAST(CAST(payload_json AS JSON)->>'$.state' AS VARCHAR) FROM events
                 WHERE session_id=? AND kind='ToolCallFinished'
                   AND CAST(CAST(payload_json AS JSON)->>'$.tool_call_id' AS VARCHAR)='call-todo-bad'",
                [&id],
                |row| row.get(0),
            )
            .expect("失败调用终态");
    assert_eq!(failed_state, "failed", "超限调用失败且 turn 继续");

    // 整表替换：第二次成功调用覆盖第一次，读取面只看到最新清单。
    let factory = StubFactory(StubProvider::with_script(vec![
        todo_write_step("call-todo-2", r#"{"completed":["写 ADR","补测试"]}"#),
        StubStep::simple("完成", "stop"),
    ]));
    let ctx = context(&registry, &factory, &dir);
    run_turn(&mut conn, &policy, &actor, &ctx, &req, 10).expect("第二轮");
    let view = crate::todo::current(&conn, &policy, &actor, &id).expect("读取待办");
    assert_eq!(view.items.len(), 2);
    assert!(view.items.iter().all(|item| item.status == "completed"));
    assert!(!view.truncated);
    let _ = std::fs::remove_dir_all(&dir);
}

/// T285／FR-772：成功登记落 `DeliverablePresented`（含规范化路径与 `tool_call_id`）；
/// 指向不存在文件的调用失败且不落事件（登记即事实，无文件不得登记）。
#[test]
fn present_deliverables_records_facts_only_on_success() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let dir = temp_dir("present");
    std::fs::create_dir_all(dir.join("out")).expect("工作区");
    std::fs::write(
        dir.join("out/report.md"),
        "报告
",
    )
    .expect("交付物文件");
    let ok_step = |id: &str, paths: &str| StubStep {
        chunks: vec!["登记交付物".to_string()],
        finish_reason: "tool_call".to_string(),
        tool_calls: vec![LlmToolCall {
            id: id.to_string(),
            name: whcode_tools::PRESENT_DELIVERABLES_TOOL.to_string(),
            arguments: format!(r#"{{"paths":{paths}}}"#),
            thought_signature: None,
        }],
    };
    let factory = StubFactory(StubProvider::with_script(vec![
        ok_step("call-p-1", r#"["out/report.md"]"#),
        ok_step("call-p-bad", r#"["out/missing.md"]"#),
        StubStep::simple("完成", "stop"),
    ]));
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "登记交付物");
    req.workspace_root = Some(dir.clone());
    run_turn(&mut conn, &policy, &actor, &ctx, &req, 11).expect("完成");

    let events: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id=? AND kind='DeliverablePresented'",
            [&id],
            |row| row.get(0),
        )
        .expect("事件计数");
    assert_eq!(events, 1, "只有成功登记落事件");
    let payload: String = conn
        .query_row(
            "SELECT CAST(CAST(payload_json AS JSON) AS VARCHAR) FROM events
                 WHERE session_id=? AND kind='DeliverablePresented' ORDER BY seq DESC LIMIT 1",
            [&id],
            |row| row.get(0),
        )
        .expect("载荷");
    let value: serde_json::Value = serde_json::from_str(&payload).expect("JSON");
    assert_eq!(value["paths"], serde_json::json!(["out/report.md"]));
    assert_eq!(value["count"], 1);
    assert_eq!(value["tool_call_id"], "call-p-1");

    let view = crate::deliverables::list(&conn, &policy, &actor, &id).expect("读取交付物");
    assert_eq!(view.items.len(), 1);
    assert_eq!(view.items[0].path, "out/report.md");
    assert!(!view.truncated);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unwired_workspace_fails_tools_structurally_and_continues() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        tool_call_step(),
        StubStep::simple("失败已回填", "stop"),
    ]));
    let dir = temp_dir("unwired");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "读文件");
    req.workspace_root = None; // 装配缺口显式暴露：工具结构化失败，turn 继续
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 7).expect("完成");
    assert_eq!(outcome.termination_reason, "model_finished");
    let tool_msg: String = conn
        .query_row(
            "SELECT content_ref FROM messages WHERE session_id=? AND role='tool'",
            [&id],
            |row| row.get(0),
        )
        .expect("tool 消息");
    assert!(tool_msg.contains("未绑定工作区"), "{tool_msg}");
    // 登记边界（ADR-048 §2.4）：登记覆盖"已受理执行"；受理前拒绝
    // （权限/参数校验/工作区绑定）不产生登记行——无执行即无终态可记。
    let registered: i64 = conn
        .query_row("SELECT COUNT(*) FROM tool_executions", [], |row| row.get(0))
        .expect("登记");
    assert_eq!(registered, 0, "受理前拒绝不登记");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn iteration_limit_terminates_when_tools_keep_looping() {
    // T216 接线后循环生效：每步声明工具调用 → 真实执行（失败也回填继续）
    // → 达上限显式终止（FR-719/Check 303 收口）。
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::new());
    let dir = temp_dir("limit");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "上限");
    req.iterations_limit = Some(0);
    let err = run_turn(&mut conn, &policy, &actor, &ctx, &req, 1).expect_err("limit=0 必须拒绝");
    assert!(err.message.contains("不得为 0"), "{err}");
    // clamp：超过 MAX_TURN_ITERATIONS 的请求被压回上限（行为不受超大值影响）。
    let mut req = request(&id, "上限");
    req.iterations_limit = Some(u32::MAX);
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 2).expect("完成");
    assert_eq!(outcome.termination_reason, "model_finished");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cancellation_takes_effect_before_first_chunk() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        StubStep::simple("第一轮", "stop"),
        StubStep::simple("第二轮", "stop"),
    ]));
    let dir = temp_dir("cancelled");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    // 预置请求 ID + 预先写入 .cancel：CancelMarker::begin 只写 .live 不清 .cancel，
    // 首 chunk 前的取消检查读到它（FR-723：下一 chunk 边界生效）。
    std::fs::write(dir.join("req-cancel-me.cancel"), b"cancel").expect("取消标记");
    let mut req = request(&id, "取消我");
    req.request_id = Some("req-cancel-me".to_string());
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 3).expect("取消终止");
    assert_eq!(outcome.termination_reason, "cancelled");
    assert_eq!(outcome.iterations, 0, "取消在首个 chunk 之前生效");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn table_pressure_with_small_request_observed_but_not_terminated() {
    // 表口径截断（种子大消息）≠ 请求超预算：内存请求可执行时继续（ADR-051
    // 把 load_context 从"终止判定"降为"观察事件"，压力信号改内存估算）。
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::new());
    let dir = temp_dir("budget-obs");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    conn.execute(
        "INSERT INTO messages (id, session_id, role, content_ref, token_count, ts, parent_id)
             VALUES ('M-seed', ?, 'user', 'seed', 999999, current_timestamp, NULL)",
        [&id],
    )
    .expect("预置消息");
    let mut req = request(&id, "预算测试");
    req.budget_tokens = Some(1_000);
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 5).expect("完成");
    assert_eq!(outcome.termination_reason, "model_finished");
    let observed: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id=? AND kind='ContextState'
                 AND CAST(CAST(payload_json AS JSON)->>'$.observed_only' AS VARCHAR)='true'",
            [&id],
            |row| row.get(0),
        )
        .expect("观察事件");
    assert!(observed >= 1, "表口径截断必须留观察事件");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 工具调用步骤（助手正文可配大小）：工具执行失败回填 → 循环继续 → 请求增长。
fn huge_tool_call_step(text_chars: usize) -> StubStep {
    StubStep {
        chunks: vec!["x".repeat(text_chars)],
        finish_reason: "tool_call".to_string(),
        tool_calls: vec![whcode_llm::provider::LlmToolCall {
            id: "call-1".to_string(),
            name: "read_file".to_string(),
            arguments: r#"{"path":"no-such-file"}"#.to_string(),
            thought_signature: None,
        }],
    }
}

/// 空剧本步：流里没有终结块 → 摘要调用失败（回退结构折叠的确定入口）。
fn empty_step() -> StubStep {
    StubStep {
        chunks: Vec::new(),
        finish_reason: "stop".to_string(),
        tool_calls: Vec::new(),
    }
}

/// 读取某类事件最近一条载荷的文本字段（JSON 路径；测试只为可判定的字段）。
fn last_payload_text(
    conn: &duckdb::Connection,
    session: &str,
    kind: &str,
    field: &str,
) -> Option<String> {
    let sql = format!(
        "SELECT CAST(CAST(payload_json AS JSON)->>'$.{field}' AS VARCHAR)
             FROM events WHERE session_id = ? AND kind = ?
             ORDER BY seq DESC LIMIT 1"
    );
    conn.query_row(&sql, duckdb::params![session, kind], |row| {
        row.get::<_, Option<String>>(0)
    })
    .ok()
    .flatten()
}

fn event_count(conn: &duckdb::Connection, session: &str, kind: &str) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM events WHERE session_id = ? AND kind = ?",
        duckdb::params![session, kind],
        |row| row.get(0),
    )
    .expect("事件计数")
}

/// 按 `strategy` 统计压缩观察事件（区分摘要路径与结构折叠路径）。
fn context_state_count(conn: &duckdb::Connection, session: &str, strategy: &str) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM events WHERE session_id = ? AND kind = 'ContextState'
               AND CAST(CAST(payload_json AS JSON)->>'$.strategy' AS VARCHAR) = ?",
        duckdb::params![session, strategy],
        |row| row.get(0),
    )
    .expect("上下文事件计数")
}

#[test]
fn request_growth_over_budget_folds_once_then_terminates() {
    // 内存请求增长超预算 → 摘要不可用即回退结构折叠（compressed 事件 + 指针落表）→
    // 再超 → 显式 budget_exceeded（每 turn 至多压缩一次，ADR-051 §2.5）。
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        huge_tool_call_step(1200), // 300 token：首轮后即超预算
        empty_step(),              // 摘要调用拿不到终结块 → 回退结构折叠
        huge_tool_call_step(1200),
    ]));
    let dir = temp_dir("fold");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "折叠锚点");
    req.budget_tokens = Some(300);
    req.workspace_root = Some(dir.clone());
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 6).expect("显式终止");
    assert_eq!(outcome.termination_reason, "budget_exceeded");
    let compressed: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id=? AND kind='ContextState'
                 AND CAST(CAST(payload_json AS JSON)->>'$.compressed' AS VARCHAR)='true'",
            [&id],
            |row| row.get(0),
        )
        .expect("压缩事件");
    assert_eq!(compressed, 1, "折叠事件恰好一次");
    let pointer: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM context_windows WHERE session_id=?",
            [&id],
            |row| row.get(0),
        )
        .expect("压缩指针");
    assert_eq!(pointer, 1, "compress_context 指针落表（既有表获得消费者）");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fold_keeps_turn_alive_across_subsequent_rounds() {
    // 折叠后小请求继续多轮：turn 存活性证明（折叠不是一次性的缓刑）。
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        huge_tool_call_step(1200), // 首轮即超预算
        empty_step(),              // 摘要不可用 → 回退结构折叠
        huge_tool_call_step(4),    // 之后小步 → 折叠后可继续多轮
        huge_tool_call_step(4),
    ]));
    let dir = temp_dir("fold-alive");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "折叠锚点");
    req.budget_tokens = Some(300);
    req.iterations_limit = Some(4);
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 9).expect("上限终止");
    assert_eq!(outcome.termination_reason, "iteration_limit");
    assert!(
        outcome.iterations >= 3,
        "折叠后至少再执行两轮：{}",
        outcome.iterations
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn budget_pressure_uses_model_summary_before_folding() {
    // 超预算 → 先模型摘要（三事件成对、载荷可查）→ 摘要装配后进预算 → turn 存活。
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        huge_tool_call_step(1200), // 首轮后即超预算
        StubStep::simple("摘要：依赖缺失已定位，下一步修复清单", "stop"),
        huge_tool_call_step(4),
    ]));
    let dir = temp_dir("summary");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "折叠锚点");
    req.budget_tokens = Some(300);
    req.iterations_limit = Some(3);
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 11).expect("turn 完成");

    // 压缩后 turn 仍存活：不是以 budget_exceeded 收场。
    assert_eq!(outcome.termination_reason, "iteration_limit");
    assert_eq!(event_count(&conn, &id, "CompactionStarted"), 1);
    assert_eq!(event_count(&conn, &id, "CompactionSummary"), 1);
    assert_eq!(event_count(&conn, &id, "CompactionFinished"), 1);
    assert_eq!(
        last_payload_text(&conn, &id, "CompactionStarted", "purpose").as_deref(),
        Some("compaction")
    );
    assert_eq!(
        last_payload_text(&conn, &id, "CompactionStarted", "max_tokens").as_deref(),
        Some("1024"),
        "摘要调用必须有显式 max_tokens"
    );
    let compaction_id =
        last_payload_text(&conn, &id, "CompactionStarted", "request_id").expect("摘要请求 ID");
    assert!(
        compaction_id.contains("-cmp-"),
        "摘要请求 ID 必须独立：{compaction_id}"
    );
    assert_ne!(
        compaction_id, outcome.request_id,
        "摘要请求身份不得复用 turn 的 request_id"
    );
    assert_eq!(
        last_payload_text(&conn, &id, "CompactionFinished", "request_id").as_deref(),
        Some(compaction_id.as_str()),
        "开/关必须按同一 request_id 成对"
    );
    assert_eq!(
        last_payload_text(&conn, &id, "CompactionSummary", "provider").as_deref(),
        Some("p")
    );
    assert_eq!(
        last_payload_text(&conn, &id, "CompactionSummary", "model").as_deref(),
        Some("test-model")
    );
    assert!(
        last_payload_text(&conn, &id, "CompactionSummary", "usage.completion_tokens").is_some(),
        "summary 必须带 usage（FR-755）"
    );
    let summary_text =
        last_payload_text(&conn, &id, "CompactionSummary", "summary").expect("摘要正文可查");
    assert!(summary_text.contains("依赖缺失已定位"));
    assert_eq!(
        last_payload_text(&conn, &id, "CompactionFinished", "applied").as_deref(),
        Some("model_summary")
    );
    assert_eq!(context_state_count(&conn, &id, "model_summary"), 1);
    assert_eq!(context_state_count(&conn, &id, "structural_fold"), 0);
    // 摘要进入模型历史（后续请求可见），且只有一条。
    let summarized_messages: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM messages WHERE session_id = ?
                   AND content_ref LIKE '%上下文摘要｜模型生成%'",
            [&id],
            |row| row.get(0),
        )
        .expect("消息计数");
    assert_eq!(summarized_messages, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn summary_failure_falls_back_to_structural_fold() {
    // 摘要拿不到终结块 → 回退结构折叠（不阻塞 turn，三事件仍成对关闭）。
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        huge_tool_call_step(1200),
        empty_step(),
        huge_tool_call_step(4),
    ]));
    let dir = temp_dir("summary-fallback");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "折叠锚点");
    req.budget_tokens = Some(300);
    req.iterations_limit = Some(3);
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 13).expect("turn 完成");

    assert_eq!(outcome.termination_reason, "iteration_limit");
    assert_eq!(event_count(&conn, &id, "CompactionStarted"), 1);
    assert_eq!(
        event_count(&conn, &id, "CompactionSummary"),
        0,
        "失败路径不得伪造摘要事件"
    );
    assert_eq!(event_count(&conn, &id, "CompactionFinished"), 1);
    assert_eq!(
        last_payload_text(&conn, &id, "CompactionFinished", "applied").as_deref(),
        Some("structural_fold")
    );
    assert_eq!(
        last_payload_text(&conn, &id, "CompactionFinished", "failure_code").as_deref(),
        Some("internal"),
        "失败码必须可查（不得静默吞掉）"
    );
    assert_eq!(context_state_count(&conn, &id, "structural_fold"), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn summary_over_budget_is_skipped_and_folded() {
    // 摘要成功但装配后仍超预算 → 不采用（摘要长度不是构造性保证），回退结构折叠，
    // 摘要正文仍可查（检查点 360 的“摘要内容可查”不与“被采用”混为一谈）。
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        huge_tool_call_step(1200),
        StubStep::simple("摘要".repeat(2000), "stop"),
        huge_tool_call_step(4),
    ]));
    let dir = temp_dir("summary-too-big");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "折叠锚点");
    req.budget_tokens = Some(300);
    req.iterations_limit = Some(3);
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 17).expect("turn 完成");

    assert_eq!(outcome.termination_reason, "iteration_limit");
    assert_eq!(event_count(&conn, &id, "CompactionSummary"), 1);
    assert_eq!(
        last_payload_text(&conn, &id, "CompactionFinished", "applied").as_deref(),
        Some("structural_fold")
    );
    assert_eq!(
        last_payload_text(&conn, &id, "CompactionFinished", "summary_skipped").as_deref(),
        Some("summary_over_budget")
    );
    assert_eq!(context_state_count(&conn, &id, "structural_fold"), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn interrupted_compaction_is_visible_on_next_turn() {
    // 上次崩溃留下的孤儿锁（只有 CompactionStarted）在下次打开会话时可见。
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::new());
    let dir = temp_dir("orphan");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    append_turn(
        &mut conn,
        &id,
        &[TurnEventDraft {
            kind: EventKind::CompactionStarted,
            request_id: Some("R-prev-cmp-0".to_string()),
            tool_call_id: None,
            client_id: None,
            payload: json!({ "request_id": "R-prev-cmp-0", "purpose": "compaction" }),
        }],
        &[],
    )
    .expect("预置孤儿锁");
    let req = request(&id, "孤儿锁可见性");
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req, 19).expect("turn 完成");
    assert_eq!(outcome.termination_reason, "model_finished");
    let observed: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id = ? AND kind = 'ContextState'
                   AND CAST(CAST(payload_json AS JSON)->>'$.orphan_compactions' AS VARCHAR) = '1'",
            [&id],
            |row| row.get(0),
        )
        .expect("观察事件");
    assert_eq!(observed, 1, "孤儿压缩必须在下一个 turn 显式可见");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn active_turn_conflict_and_validation_errors() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::new());
    let dir = temp_dir("conflict");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);

    let err = run_turn(
        &mut conn,
        &policy,
        &actor,
        &ctx,
        &request("S-不存在", "hi"),
        1,
    )
    .expect_err("未知会话必须拒绝");
    assert_eq!(err.code, ErrorCode::NotFound);

    let err = run_turn(&mut conn, &policy, &actor, &ctx, &request(&id, "  "), 1)
        .expect_err("空提示词必须拒绝");
    assert_eq!(err.code, ErrorCode::InvalidState);

    // FR-723：残留活跃标记 → 第二个 turn 被拒绝。
    std::fs::write(dir.join(format!("turn-{id}.live")), b"turn").expect("残留标记");
    let err = run_turn(&mut conn, &policy, &actor, &ctx, &request(&id, "hi"), 1)
        .expect_err("活跃冲突必须拒绝");
    assert!(err.message.contains("FR-723"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn envelope_events_do_not_contain_prompt_text() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::new());
    let dir = temp_dir("privacy");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let prompt = "机密提示词正文-不得进事件";
    let outcome =
        run_turn(&mut conn, &policy, &actor, &ctx, &request(&id, prompt), 1).expect("完成");
    let serialized = serde_json::to_string(&outcome.events).expect("序列化");
    assert!(
        !serialized.contains(prompt),
        "FR-203：事件不得复制提示词正文"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ── 工具审批接线（T255／FR-744、ADR-064）────────────────────────────

use crate::approval::{ApprovalAnswerer, ApprovalGate, ApprovalPolicy, DEFAULT_APPROVAL_WAIT_MS};
use whcode_domain::CollectingAuditSink;
use whcode_domain::approval::{ApprovalAnswer, ApprovalRequest, ApprovalRule};

/// 固定应答者（turn 级：由调用线程同步驱动，无内建线程）。
struct FixedAnswerer(ApprovalAnswer);

impl ApprovalAnswerer for FixedAnswerer {
    fn answer(
        &self,
        _request: &ApprovalRequest,
        _budget_ms: u64,
    ) -> Result<Option<ApprovalAnswer>, WhError> {
        Ok(Some(self.0))
    }
}

/// 准备一个含 `src/lib.rs` 的工作区（read_file 可成功读取）。
fn workspace_with_file(tag: &str) -> std::path::PathBuf {
    let dir = temp_dir(tag);
    std::fs::create_dir_all(dir.join("src")).expect("子目录");
    std::fs::write(dir.join("src/lib.rs"), "pub fn hello() {}\n").expect("写文件");
    dir
}

fn policy_for(tool: &str, rule: ApprovalRule) -> ApprovalPolicy {
    ApprovalPolicy::default()
        .with_tool_rule(tool, rule)
        .expect("规则合法")
}

/// 计划模式（T287／FR-774／ADR-067）测试用的记录型 Provider：把“本轮是否收到计划引导段”
/// 记到共享标志，然后委托给桩 Provider 执行（不改变剧本语义）。
#[derive(Clone)]
struct GuidanceProbe {
    inner: StubProvider,
    saw_guidance: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl whcode_llm::Provider for GuidanceProbe {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn capabilities(&self) -> whcode_llm::ProviderCapabilities {
        self.inner.capabilities()
    }

    fn is_available(&self) -> bool {
        self.inner.is_available()
    }

    fn execute(
        &self,
        request: &whcode_llm::LlmRequest,
        cancel: &whcode_llm::CancelToken,
    ) -> Result<whcode_llm::ChunkStream, whcode_domain::WhError> {
        let saw = request
            .messages
            .iter()
            .any(|message| message.role == Role::System && message.content.contains("计划模式"));
        self.saw_guidance
            .store(saw, std::sync::atomic::Ordering::SeqCst);
        self.inner.execute(request, cancel)
    }
}

struct GuidanceFactory(GuidanceProbe);

impl ProviderFactory for GuidanceFactory {
    fn create(
        &self,
        _profile: &ProviderProfile,
    ) -> Result<Box<dyn whcode_llm::Provider>, whcode_domain::WhError> {
        Ok(Box::new(self.0.clone()))
    }
}

fn plan_tool_step(id: &str, active: bool) -> StubStep {
    StubStep {
        chunks: vec!["切换计划模式".to_string()],
        finish_reason: "tool_call".to_string(),
        tool_calls: vec![LlmToolCall {
            id: id.to_string(),
            name: whcode_tools::PLAN_MODE_TOOL.to_string(),
            arguments: format!(r#"{{"active":{active}}}"#),
            thought_signature: None,
        }],
    }
}

/// REC-003 增量二：apply_patch 的前像目标是 patch 里的每个文件（规范化后）；
/// 解析失败零目标（工具会显式失败且不写盘）；非写工具不受影响。
#[test]
fn preimage_targets_cover_apply_patch_files() {
    let patch = "--- a/x.txt\n+++ b/x.txt\n@@ -1 +1 @@\n-a\n+b\n\
                     --- a/dir/y.txt\n+++ b/dir/y.txt\n@@ -1 +1 @@\n-c\n+d\n";
    assert_eq!(
        preimage_targets_for(
            whcode_tools::APPLY_PATCH_TOOL,
            &serde_json::json!({"patch": patch})
        ),
        vec!["x.txt".to_string(), "dir/y.txt".to_string()]
    );
    assert!(
        preimage_targets_for(
            whcode_tools::APPLY_PATCH_TOOL,
            &serde_json::json!({"patch": "garbage"})
        )
        .is_empty(),
        "解析失败不得给出前像目标（工具随后显式失败且不写盘）"
    );
    assert_eq!(
        preimage_targets_for(
            whcode_tools::WRITE_FILE_TOOL,
            &serde_json::json!({"path": " a.txt "})
        ),
        vec!["a.txt".to_string()]
    );
    assert!(
        preimage_targets_for("shell", &serde_json::json!({"script": "ls"})).is_empty(),
        "非写工具不得抓前像"
    );
}

/// T289／FR-776／ADR-068：写工具执行前抓前像、成功才登记；非法调用不登记且不留
/// “运行中”孤儿；恢复后文件回到改前内容。
#[test]
fn write_tool_captures_preimage_only_on_success_and_restores() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let dir = temp_dir("preimage");
    std::fs::write(dir.join("notes.md"), "v1").expect("初始文件");
    let write_step = |id: &str, path: &str, content: &str| StubStep {
        chunks: vec!["写文件".to_string()],
        finish_reason: "tool_call".to_string(),
        tool_calls: vec![LlmToolCall {
            id: id.to_string(),
            name: whcode_tools::WRITE_FILE_TOOL.to_string(),
            arguments: format!(r#"{{"path":"{path}","content":"{content}"}}"#),
            thought_signature: None,
        }],
    };
    let factory = StubFactory(StubProvider::with_script(vec![
        write_step("call-w-1", "notes.md", "v2"),
        write_step("call-w-2", "../escape.md", "x"),
        StubStep::simple("完成", "stop"),
    ]));
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "写两次");
    req.workspace_root = Some(dir.clone());
    run_turn(&mut conn, &policy, &actor, &ctx, &req, 41).expect("完成");

    let rows = whcode_store::preimage::list(&conn, &id, 10).expect("前像清单");
    assert_eq!(rows.len(), 1, "只有成功调用登记前像（逃逸路径不登记）");
    assert_eq!(rows[0].path, "notes.md");
    assert_eq!(rows[0].content.as_deref(), Some("v1"));
    assert_eq!(
        std::fs::read_to_string(dir.join("notes.md")).expect("当前内容"),
        "v2",
        "成功写入已生效"
    );
    let states: String = conn
        .query_row(
            "SELECT COALESCE(STRING_AGG(state, ','), '') FROM tool_executions",
            [],
            |row| row.get(0),
        )
        .expect("终态");
    assert!(
        !states.contains("running"),
        "失败路径必须落终态，不得留运行中孤儿：{states}"
    );

    // 用前像恢复：文件回到 v1（执行 ID 取该次成功调用）。
    let exec_id: String = conn
        .query_row(
            "SELECT id FROM tool_executions WHERE state='completed' LIMIT 1",
            [],
            |row| row.get(0),
        )
        .expect("执行 ID");
    let results =
        crate::preimage::restore(&conn, &policy, &actor, &id, &dir, &exec_id).expect("恢复");
    assert_eq!(
        results,
        vec![("notes.md".to_string(), "restored".to_string())]
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("notes.md")).expect("已恢复"),
        "v1"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// T389／FR-797／ADR-088：第二轮请求必须注入第一轮历史（含工具链路成对）——
/// assistant 声明调用、tool 结果带关联 ID、两轮 user 俱全（多轮工具记忆）。
#[test]
fn second_turn_seeds_history_with_tool_linkage() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let dir = temp_dir("history-seed");
    let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let factory1 = RecordingFactory {
        provider: RecordingProvider {
            inner: StubProvider::with_script(vec![
                StubStep {
                    chunks: vec!["读取文件".to_string()],
                    finish_reason: "tool_call".to_string(),
                    tool_calls: vec![LlmToolCall {
                        id: "call-1".to_string(),
                        name: "read_file".to_string(),
                        arguments: r#"{"path":"src/lib.rs"}"#.to_string(),
                        thought_signature: None,
                    }],
                },
                StubStep::simple("读完了", "stop"),
            ]),
            requests: std::sync::Arc::clone(&requests),
        },
    };
    let ctx1 = context(&registry, &factory1, &dir);
    let id = session(&mut conn);
    let mut req1 = request(&id, "读一下文件");
    req1.workspace_root = Some(dir.clone());
    run_turn(&mut conn, &policy, &actor, &ctx1, &req1, 41).expect("第一轮");

    // 第二轮：纯文本步；其请求消息必须包含第一轮的 user/assistant/tool 链路。
    let factory2 = RecordingFactory {
        provider: RecordingProvider {
            inner: StubProvider::with_script(vec![StubStep::simple("记住了", "stop")]),
            requests: std::sync::Arc::clone(&requests),
        },
    };
    let ctx2 = context(&registry, &factory2, &dir);
    let req2 = request(&id, "刚才读了什么");
    run_turn(&mut conn, &policy, &actor, &ctx2, &req2, 42).expect("第二轮");

    let captured = requests.lock_or_recover();
    // 第一轮 2 次模型步（工具步＋续答步）＋第二轮 1 次＝3 条请求记录。
    assert!(captured.len() >= 3, "记录数：{}", captured.len());
    let second_run = &captured[2];
    let has_user1 = second_run
        .iter()
        .any(|m| m.role == Role::User && m.content == "读一下文件");
    let has_assistant_call = second_run
        .iter()
        .any(|m| m.role == Role::Assistant && m.tool_calls.iter().any(|call| call.id == "call-1"));
    let has_tool_result = second_run
        .iter()
        .any(|m| m.role == Role::Tool && m.tool_call_id.as_deref() == Some("call-1"));
    let has_user2 = second_run
        .iter()
        .any(|m| m.role == Role::User && m.content == "刚才读了什么");
    assert!(has_user1, "第一轮 user 必须在第二轮请求中");
    assert!(has_assistant_call, "assistant 工具调用必须成对重载");
    assert!(has_tool_result, "tool 结果必须携带关联 ID 重载");
    assert!(has_user2, "新 prompt 必须在历史之后");
    let _ = std::fs::remove_dir_all(&dir);
}

/// T287／FR-774：模型进入计划模式 → 落一条 `PlanModeChanged`（source=model）；
/// 下一 turn 收到引导段（软引导，不阻止工具）。
#[test]
fn plan_mode_activation_records_state_and_injects_guidance_next_turn() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let dir = temp_dir("plan-on");
    let saw = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let probe = GuidanceProbe {
        inner: StubProvider::with_script(vec![
            plan_tool_step("call-plan-1", true),
            StubStep::simple("已进入计划模式", "stop"),
        ]),
        saw_guidance: saw.clone(),
    };
    let factory = GuidanceFactory(probe);
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "先出计划");
    req.workspace_root = Some(dir.clone());
    run_turn(&mut conn, &policy, &actor, &ctx, &req, 31).expect("第一轮");
    assert!(
        !saw.load(std::sync::atomic::Ordering::SeqCst),
        "激活前不应有引导段"
    );

    let (active, source): (bool, String) = conn
        .query_row(
            "SELECT CAST(CAST(payload_json AS JSON)->>'$.active' AS BOOLEAN),
                        CAST(CAST(payload_json AS JSON)->>'$.source' AS VARCHAR)
                 FROM events WHERE session_id=? AND kind='PlanModeChanged' LIMIT 1",
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("状态事件");
    assert!(active);
    assert_eq!(source, "model");
    assert!(crate::plan::is_active(&conn, &id).expect("状态可读"));

    // 第二轮：同一会话，纯文本步；引导段必须随消息装配注入。
    let probe2 = GuidanceProbe {
        inner: StubProvider::new(),
        saw_guidance: saw.clone(),
    };
    let factory2 = GuidanceFactory(probe2);
    let ctx2 = context(&registry, &factory2, &dir);
    run_turn(&mut conn, &policy, &actor, &ctx2, &req, 32).expect("第二轮");
    assert!(
        saw.load(std::sync::atomic::Ordering::SeqCst),
        "激活后下一 turn 必须注入计划引导段"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// T287／FR-774：非交互装配（无审批应答面）下模型退出计划模式必须 fail-closed，
/// 状态不变（不得把“没人可问”当成“已允许”）。
#[test]
fn plan_mode_exit_without_answerer_fails_closed_and_keeps_state() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let dir = temp_dir("plan-exit-none");
    let factory = StubFactory(StubProvider::with_script(vec![
        plan_tool_step("call-plan-exit", false),
        StubStep::simple("无法退出", "stop"),
    ]));
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    whcode_store::plan::record_mode(&conn, &id, true, "user", None).expect("先进入计划模式");
    let mut req = request(&id, "退出计划模式");
    req.workspace_root = Some(dir.clone());
    run_turn(&mut conn, &policy, &actor, &ctx, &req, 33).expect("turn 继续（工具失败不中断）");

    let code: String = conn
        .query_row(
            "SELECT CAST(CAST(payload_json AS JSON)->>'$.error_code' AS VARCHAR)
                 FROM events WHERE session_id=? AND kind='ToolCallFinished' LIMIT 1",
            [&id],
            |row| row.get(0),
        )
        .expect("工具终态");
    assert_eq!(code, "approval_unavailable", "无应答者必须 fail-closed");
    let states: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM events WHERE session_id=? AND kind='PlanModeChanged'",
            [&id],
            |row| row.get(0),
        )
        .expect("状态计数");
    assert_eq!(states, 1, "被拒不落新状态");
    assert!(crate::plan::is_active(&conn, &id).expect("状态可读"));
    let tool_msg: String = conn
        .query_row(
            "SELECT content_ref FROM messages WHERE session_id=? AND role='tool' LIMIT 1",
            [&id],
            |row| row.get(0),
        )
        .expect("tool 消息");
    assert!(tool_msg.contains("需要人工确认"), "{tool_msg}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// T287／FR-774：交互装配下退出计划模式走 `plan_mode_exit` 审批；批准后落状态事件。
#[test]
fn plan_mode_exit_requires_approval_and_records_state_when_approved() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let dir = temp_dir("plan-exit-ok");
    let factory = StubFactory(StubProvider::with_script(vec![
        plan_tool_step("call-plan-exit-ok", false),
        StubStep::simple("已退出", "stop"),
    ]));
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    whcode_store::plan::record_mode(&conn, &id, true, "user", None).expect("先进入计划模式");
    let mut req = request(&id, "退出计划模式");
    req.workspace_root = Some(dir.clone());

    let sink = CollectingAuditSink::new();
    let answerer = FixedAnswerer(ApprovalAnswer::Approve);
    let mut gate = ApprovalGate::new(
        "turn-test",
        policy_for(whcode_tools::PLAN_MODE_EXIT_RULE, ApprovalRule::Ask),
        &sink,
        Some(&answerer),
        DEFAULT_APPROVAL_WAIT_MS,
    );
    run_turn_with_approval(
        &mut conn, &policy, &actor, &ctx, &req, None, None, &mut gate, 34,
    )
    .expect("批准后退出");
    assert!(!crate::plan::is_active(&conn, &id).expect("状态可读"));
    let (active, source): (bool, String) = conn
        .query_row(
            "SELECT CAST(CAST(payload_json AS JSON)->>'$.active' AS BOOLEAN),
                        CAST(CAST(payload_json AS JSON)->>'$.source' AS VARCHAR)
                 FROM events WHERE session_id=? AND kind='PlanModeChanged'
                 ORDER BY seq DESC LIMIT 1",
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("最新状态");
    assert!(!active);
    assert_eq!(source, "model");
    assert_eq!(gate.pending_len(), 0, "判定后不得残留待审批");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn plan_mode_exit_is_blocked_when_task_has_no_acceptance() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let dir = temp_dir("plan-exit-sufficiency");
    let factory = StubFactory(StubProvider::with_script(vec![
        plan_tool_step("call-plan-exit-blocked", false),
        StubStep::simple("已按反馈补充检查点", "stop"),
    ]));
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    whcode_store::plan::record_mode(&conn, &id, true, "user", None).expect("先进入计划模式");
    let task_id = format!("T-{id}");
    whcode_store::tasks::insert_task(
        &conn,
        &whcode_store::tasks::NewTask {
            id: &task_id,
            session_id: &id,
            title: "补齐导出",
            stage: "specify",
            parent_id: None,
            acceptance_json: "[]",
        },
        1,
    )
    .expect("建任务");
    let mut req = request(&id, "退出计划模式");
    req.workspace_root = Some(dir.clone());

    let sink = CollectingAuditSink::new();
    let answerer = FixedAnswerer(ApprovalAnswer::Approve);
    let mut gate = ApprovalGate::new(
        "turn-test",
        policy_for(whcode_tools::PLAN_MODE_EXIT_RULE, ApprovalRule::Ask),
        &sink,
        Some(&answerer),
        DEFAULT_APPROVAL_WAIT_MS,
    );
    run_turn_with_approval(
        &mut conn, &policy, &actor, &ctx, &req, None, None, &mut gate, 34,
    )
    .expect("turn 正常结束（工具失败回填，不中断循环）");

    assert!(
        crate::plan::is_active(&conn, &id).expect("状态可读"),
        "充分性未通过时不得退出计划模式"
    );
    let code: String = conn
        .query_row(
            "SELECT CAST(CAST(payload_json AS JSON)->>'$.error_code' AS VARCHAR) \
                 FROM events WHERE session_id=? AND kind='ToolCallFinished' \
                 ORDER BY seq DESC LIMIT 1",
            [&id],
            |row| row.get(0),
        )
        .expect("读取错误码");
    assert_eq!(code, "sufficiency_incomplete");
    let runs: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM coherence_runs WHERE session_id=? AND phase='pre'",
            [&id],
            |row| row.get(0),
        )
        .expect("统计 pre 报告");
    assert_eq!(runs, 1, "阻断同时必须留下可查的报告");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn turn_finish_records_end_audit_for_active_task() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let dir = temp_dir("coherence-end");
    let factory = StubFactory(StubProvider::with_script(vec![StubStep::simple(
        "完成", "stop",
    )]));
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let task_id = format!("T-{id}");
    whcode_store::tasks::insert_task(
        &conn,
        &whcode_store::tasks::NewTask {
            id: &task_id,
            session_id: &id,
            title: "补齐导出",
            stage: "specify",
            parent_id: None,
            acceptance_json: r#"["导出含 schema_version"]"#,
        },
        1,
    )
    .expect("建任务");
    let mut req = request(&id, "继续");
    req.workspace_root = Some(dir.clone());
    run_turn(&mut conn, &policy, &actor, &ctx, &req, 40).expect("turn 完成");
    let (phase, verdict): (String, String) = conn
        .query_row(
            "SELECT phase, verdict FROM coherence_runs WHERE session_id=? \
                 ORDER BY created_at DESC LIMIT 1",
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("收口报告");
    assert_eq!(phase, "end");
    assert_eq!(verdict, "satisfied");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn approval_deny_fails_tool_with_permission_denied_and_turn_continues() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        tool_call_step(),
        StubStep::simple("拒绝已回填", "stop"),
    ]));
    let dir = workspace_with_file("approve-deny");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "读文件");
    req.workspace_root = Some(dir.clone());

    let sink = CollectingAuditSink::new();
    let mut gate = ApprovalGate::new(
        "turn-test",
        policy_for("read_file", ApprovalRule::Deny),
        &sink,
        None,
        DEFAULT_APPROVAL_WAIT_MS,
    );
    let outcome = run_turn_with_approval(
        &mut conn, &policy, &actor, &ctx, &req, None, None, &mut gate, 17,
    )
    .expect("审批拒绝不得中断 turn");

    assert_eq!(outcome.termination_reason, "model_finished");
    assert_eq!(outcome.iterations, 2, "工具失败后必须继续下一轮");
    let tool_msg: String = conn
        .query_row(
            "SELECT content_ref FROM messages WHERE session_id=? AND role='tool'",
            [&id],
            |row| row.get(0),
        )
        .expect("tool 消息");
    assert!(tool_msg.contains("被审批规则拒绝"), "{tool_msg}");
    assert!(tool_msg.contains("不可重试"), "{tool_msg}");
    assert_eq!(
        last_payload_text(&conn, &id, "ToolCallFinished", "error_code").as_deref(),
        Some("permission_denied"),
        "结构化错误码必须进事件（不给模型留‘重试’歧义）"
    );
    // 受理前拒绝不登记（ADR-048 §2.4）：无执行行、无输出。
    let registered: i64 = conn
        .query_row("SELECT COUNT(*) FROM tool_executions", [], |row| row.get(0))
        .expect("登记计数");
    assert_eq!(registered, 0, "审批拒绝不得产生登记行");
    // asked/decided 成对留痕，且审计不含工具参数正文。
    let records = sink.records();
    assert_eq!(records.len(), 2, "approve 拒绝也须 asked+decided 成对");
    assert!(!records[1].detail.to_string().contains("src/lib.rs"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn approval_ask_without_answerer_is_unavailable_and_turn_continues() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        tool_call_step(),
        StubStep::simple("继续", "stop"),
    ]));
    let dir = workspace_with_file("approve-unavailable");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "读文件");
    req.workspace_root = Some(dir.clone());

    let sink = CollectingAuditSink::new();
    // 无应答者：不得降级为 allow 或 deny。
    let mut gate = ApprovalGate::new(
        "turn-test",
        policy_for("read_file", ApprovalRule::Ask),
        &sink,
        None,
        DEFAULT_APPROVAL_WAIT_MS,
    );
    let outcome = run_turn_with_approval(
        &mut conn, &policy, &actor, &ctx, &req, None, None, &mut gate, 19,
    )
    .expect("unavailable 不得中断 turn");
    assert_eq!(outcome.termination_reason, "model_finished");
    assert_eq!(
        last_payload_text(&conn, &id, "ToolCallFinished", "error_code").as_deref(),
        Some("approval_unavailable")
    );
    let tool_msg: String = conn
        .query_row(
            "SELECT content_ref FROM messages WHERE session_id=? AND role='tool'",
            [&id],
            |row| row.get(0),
        )
        .expect("tool 消息");
    assert!(tool_msg.contains("无可用应答者"), "{tool_msg}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn approval_ask_with_approve_executes_tool() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        tool_call_step(),
        StubStep::simple("已批准", "stop"),
    ]));
    let dir = workspace_with_file("approve-ok");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "读文件");
    req.workspace_root = Some(dir.clone());

    let sink = CollectingAuditSink::new();
    let answerer = FixedAnswerer(ApprovalAnswer::Approve);
    let mut gate = ApprovalGate::new(
        "turn-test",
        policy_for("read_file", ApprovalRule::Ask),
        &sink,
        Some(&answerer),
        DEFAULT_APPROVAL_WAIT_MS,
    );
    let outcome = run_turn_with_approval(
        &mut conn, &policy, &actor, &ctx, &req, None, None, &mut gate, 23,
    )
    .expect("批准后执行");
    assert_eq!(outcome.termination_reason, "model_finished");
    let (status, finished_code): (String, Option<String>) = conn
        .query_row(
            "SELECT CAST(CAST(payload_json AS JSON)->>'$.state' AS VARCHAR),
                        CAST(CAST(payload_json AS JSON)->>'$.error_code' AS VARCHAR)
                 FROM events WHERE session_id=? AND kind='ToolCallFinished' LIMIT 1",
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("工具终态事件");
    assert_eq!(status, "completed");
    assert_eq!(finished_code, None, "成功调用不得带错误码");
    let registered: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM tool_executions WHERE state='completed'",
            [],
            |row| row.get(0),
        )
        .expect("登记计数");
    assert_eq!(registered, 1, "批准后必须走完三步登记");
    assert_eq!(gate.pending_len(), 0, "判定后不得残留待审批");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn approval_default_policy_keeps_existing_tool_behavior() {
    // 中性性断言：默认策略（全 allow）下工具照常执行——无 UI 时不得全部变不可用。
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        tool_call_step(),
        StubStep::simple("读到了", "stop"),
    ]));
    let dir = workspace_with_file("approve-default");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "读文件");
    req.workspace_root = Some(dir.clone());

    let sink = CollectingAuditSink::new();
    let mut gate = ApprovalGate::new(
        "turn-test",
        ApprovalPolicy::default(),
        &sink,
        None,
        DEFAULT_APPROVAL_WAIT_MS,
    );
    let outcome = run_turn_with_approval(
        &mut conn, &policy, &actor, &ctx, &req, None, None, &mut gate, 29,
    )
    .expect("默认策略放行");
    assert_eq!(outcome.termination_reason, "model_finished");
    let tool_msg: String = conn
        .query_row(
            "SELECT content_ref FROM messages WHERE session_id=? AND role='tool'",
            [&id],
            |row| row.get(0),
        )
        .expect("tool 消息");
    assert!(tool_msg.contains("执行成功"), "{tool_msg}");
    assert!(sink.is_empty(), "allow 不产生审批审计噪声");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 观察信号（T256／FR-743）：Started 在调用前、Finished 在后，字段与事件同源；
/// `duration_ms` 同时写入 `ToolCallFinished` payload（四端可显示时长）。
#[test]
fn observer_receives_tool_signals_and_finished_event_carries_duration() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        tool_call_step(),
        StubStep::simple("读完了", "stop"),
    ]));
    let dir = workspace_with_file("observe-signal");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);
    let mut req = request(&id, "读文件");
    req.workspace_root = Some(dir.clone());

    let sink = CollectingAuditSink::new();
    let captured = std::sync::Mutex::new(Vec::new());
    let observer = |signal: TurnSignal| {
        captured.lock_or_recover().push(signal);
    };
    let mut gate = ApprovalGate::new(
        "turn-test",
        ApprovalPolicy::default(),
        &sink,
        None,
        DEFAULT_APPROVAL_WAIT_MS,
    );
    let outcome = run_turn_with_approval(
        &mut conn,
        &policy,
        &actor,
        &ctx,
        &req,
        None,
        Some(&observer),
        &mut gate,
        31,
    )
    .expect("turn 完成");
    assert_eq!(outcome.termination_reason, "model_finished");

    let signals = captured.into_inner().expect("观察锁");
    assert_eq!(signals.len(), 2, "一次工具调用恰好一对信号：{signals:?}");
    match &signals[0] {
        TurnSignal::ToolStarted {
            tool_call_id,
            tool_name,
            exec_id,
            iteration,
        } => {
            assert_eq!(tool_call_id, "call-1");
            assert_eq!(tool_name, "read_file");
            assert!(exec_id.starts_with("TX-"), "{exec_id}");
            assert_eq!(*iteration, 0, "首个工具调用位于第 0 迭代（0 基）");
        }
        other => panic!("首个信号必须是 ToolStarted：{other:?}"),
    }
    match &signals[1] {
        TurnSignal::ToolFinished {
            tool_call_id,
            state,
            error_code,
            output_value,
            output_text,
            ..
        } => {
            assert_eq!(tool_call_id, "call-1");
            assert_eq!(state, "completed");
            assert_eq!(error_code, &None);
            // read_file 是纯文本工具：`display_value()` 为 None（与事件 payload
            // 的 `output_value` 一致），不得为了卡片好看伪造展示值。
            assert_eq!(output_value, &None);
            // z.B.011／FR-727：文本工具有展示正文（有界），结构化工具才为 None。
            assert!(
                output_text.is_some(),
                "文本工具应有展示正文：{output_text:?}"
            );
        }
        other => panic!("第二个信号必须是 ToolFinished：{other:?}"),
    }

    // 事件与信号同口径：payload 带 duration_ms。
    let duration: Option<i64> = conn
        .query_row(
            "SELECT CAST(CAST(payload_json AS JSON)->>'$.duration_ms' AS BIGINT)
                 FROM events WHERE session_id=? AND kind='ToolCallFinished' LIMIT 1",
            [&id],
            |row| row.get(0),
        )
        .expect("时长字段");
    assert!(
        duration.is_some_and(|value| value >= 0),
        "ToolCallFinished 必须带 duration_ms：{duration:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ── Prompt Snapshot（z.A.005／FR-810）────────────────────────────────
//
// 信号来源：`RecordingProvider` 记录每次模型请求的 messages。快照是否生效，
// 只能由“下一轮请求实际发出的 system 字节”判定——查库里的行数不足以证明
// 快照被应用（行存在但未被采用同样是缺陷）。

/// 造一个带技能目录的工作区，使静态 system 前缀非空。
fn workspace_with_skill(tag: &str, skill_name: &str) -> std::path::PathBuf {
    let dir = temp_dir(tag);
    let skill_dir = dir.join(".whcode").join("skills").join(skill_name);
    std::fs::create_dir_all(&skill_dir).expect("技能目录");
    std::fs::write(
        skill_dir.join("SKILL.md"),
        format!("---\nname: {skill_name}\ndescription: 测试技能\n---\n\n正文\n"),
    )
    .expect("技能文件");
    dir
}

#[test]
fn prompt_snapshot_is_recorded_then_reused_verbatim() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let dir = workspace_with_skill("snapshot-reuse", "alpha");
    let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let factory = RecordingFactory {
        provider: RecordingProvider {
            inner: StubProvider::new(),
            requests: std::sync::Arc::clone(&requests),
        },
    };
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);

    // 第一轮：无快照 → 记录本轮静态前缀。
    let mut req1 = request(&id, "第一轮");
    req1.workspace_root = Some(dir.clone());
    run_turn(&mut conn, &policy, &actor, &ctx, &req1, 1).expect("第一轮");
    let stored = crate::prompt_snapshot::load_prompt_snapshot(&conn, &id)
        .expect("读取")
        .expect("第一轮后必须已有快照");
    assert!(!stored.system.is_empty(), "静态前缀非空才记录");
    assert_eq!(stored.provider, "p");
    assert_eq!(stored.model, "test-model");

    // 人为改写快照，模拟“旧版本 CLI 记录的 system”。
    // 第二轮必须原样发出这份字节，而不是当前代码重新组装的结果。
    let tampered_system = vec![LlmMessage {
        role: Role::System,
        content: "FROZEN-FROM-OLDER-VERSION".to_string(),
        images: Vec::new(),
        tool_calls: Vec::new(),
        tool_call_id: None,
    }];
    crate::prompt_snapshot::save_prompt_snapshot(
        &mut conn,
        &id,
        &stored.provider,
        &stored.model,
        &tampered_system,
    )
    .expect("改写快照");

    let mut req2 = request(&id, "第二轮");
    req2.workspace_root = Some(dir.clone());
    run_turn(&mut conn, &policy, &actor, &ctx, &req2, 2).expect("第二轮");

    let captured = requests.lock_or_recover();
    assert_eq!(captured.len(), 2, "两轮各一次模型请求");
    let system_texts: Vec<&str> = captured[1]
        .iter()
        .filter(|m| m.role == Role::System)
        .map(|m| m.content.as_str())
        .collect();
    assert!(
        system_texts.contains(&"FROZEN-FROM-OLDER-VERSION"),
        "适用时必须发出冻结字节，实际：{system_texts:?}"
    );
    assert!(
        !system_texts.iter().any(|text| text.contains("可用技能")),
        "冻结后不得再插入当前代码组装的静态前缀：{system_texts:?}"
    );
}

#[test]
fn prompt_snapshot_is_not_recorded_for_subagent_turns() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let dir = workspace_with_skill("snapshot-sub", "beta");
    let factory = StubFactory(StubProvider::new());
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);

    // depth = 1（子代理）：不记录快照（上游“子代理不用快照”）。
    let mut req = request(&id, "子代理轮");
    req.workspace_root = Some(dir.clone());
    req.depth = 1;
    run_turn(&mut conn, &policy, &actor, &ctx, &req, 3).expect("子代理轮");

    assert!(
        crate::prompt_snapshot::load_prompt_snapshot(&conn, &id)
            .expect("读取")
            .is_none(),
        "子代理轮不得写快照"
    );
}

#[test]
fn prompt_snapshot_is_not_reused_for_a_different_model() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    // 双模型剖面：快照记录在 test-model 上，改用 fast-model 时必须重新组装。
    let two_model = crate::llm::ProviderRegistry::from_profiles(vec![
        serde_json::from_str(
            r#"{"name":"p","protocol":"openai","base_url":"https://api.example.com",
                    "model":"test-model",
                    "models":[{"id":"test-model","label":"主"},{"id":"fast-model","label":"快"}],
                    "auth":{"type":"none"}}"#,
        )
        .expect("剖面夹具"),
    ])
    .expect("注册表");
    let dir = workspace_with_skill("snapshot-model", "gamma");
    let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let factory = RecordingFactory {
        provider: RecordingProvider {
            inner: StubProvider::new(),
            requests: std::sync::Arc::clone(&requests),
        },
    };
    let ctx = context(&two_model, &factory, &dir);
    let id = session(&mut conn);

    let mut req1 = request(&id, "第一轮");
    req1.workspace_root = Some(dir.clone());
    run_turn(&mut conn, &policy, &actor, &ctx, &req1, 4).expect("第一轮");
    let stored = crate::prompt_snapshot::load_prompt_snapshot(&conn, &id)
        .expect("读取")
        .expect("已记录");
    assert_eq!(stored.model, "test-model");

    // 第二轮换到同剖面内的另一模型：快照不适用，必须用当前组装结果。
    let mut req2 = request(&id, "换模型");
    req2.workspace_root = Some(dir.clone());
    req2.model = Some("fast-model".to_string());
    run_turn(&mut conn, &policy, &actor, &ctx, &req2, 5).expect("第二轮");

    let captured = requests.lock_or_recover();
    let system_texts: Vec<&str> = captured[1]
        .iter()
        .filter(|m| m.role == Role::System)
        .map(|m| m.content.as_str())
        .collect();
    assert!(
        system_texts.iter().any(|text| text.contains("可用技能")),
        "换模型后必须重新组装静态前缀（快照不适用）：{system_texts:?}"
    );

    // 不适用时按新模型重新记录：快照跟随会话模型选择更新。
    let after = crate::prompt_snapshot::load_prompt_snapshot(&conn, &id)
        .expect("读取")
        .expect("换模型后应重新记录");
    assert_eq!(after.model, "fast-model", "快照跟随会话模型选择更新");
}

/// 压缩成功后清除快照；压缩**未应用**（`applied = "none"`，如摘要超预算而折叠
/// 也无法生效）时保留。两种结果都必须与上游口径一致：跳过的压缩不动快照。
///
/// 本测试以“进入压缩路径后 applied 的实际取值”为分支依据，避免把
/// “进入压缩”误当成“压缩成功”——这正是 2026-12-25 首次运行本测试时
/// 暴露的判定错误（断言把 none 当成成功）。
#[test]
fn prompt_snapshot_follows_compaction_outcome() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let dir = workspace_with_skill("snapshot-compact", "delta");
    let factory = StubFactory(StubProvider::new());
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);

    let mut req = request(&id, "第一轮");
    req.workspace_root = Some(dir.clone());
    run_turn(&mut conn, &policy, &actor, &ctx, &req, 6).expect("第一轮");
    assert!(
        crate::prompt_snapshot::load_prompt_snapshot(&conn, &id)
            .expect("读取")
            .is_some(),
        "前置：第一轮后应有快照"
    );

    // 第二轮积累历史，第三轮把预算压到极小以进入压缩路径。
    let mut req2 = request(&id, "第二轮");
    req2.workspace_root = Some(dir.clone());
    run_turn(&mut conn, &policy, &actor, &ctx, &req2, 7).expect("第二轮");

    let mut req3 = request(&id, "触发压缩");
    req3.workspace_root = Some(dir.clone());
    req3.budget_tokens = Some(1);
    let outcome = run_turn(&mut conn, &policy, &actor, &ctx, &req3, 8).expect("第三轮");

    // 前置一：确实进入了压缩路径。
    let compactions: i64 = conn
        .query_row(
            "SELECT count(*) FROM events WHERE session_id = ? AND kind = 'CompactionStarted'",
            [&id],
            |row| row.get(0),
        )
        .expect("统计压缩事件");
    assert!(
        compactions >= 1,
        "前置：本轮必须真的进入 compaction 路径（终止原因：{}）",
        outcome.termination_reason
    );

    // 前置二：读出 applied 的实际取值，据此判定期望。
    let applied: Vec<String> = {
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT CAST(CAST(payload_json AS JSON)->>'$.applied' AS VARCHAR)
                     FROM events WHERE session_id = ? AND kind = 'CompactionFinished'",
            )
            .expect("准备");
        stmt.query_map([&id], |row| row.get::<_, Option<String>>(0))
            .expect("查询")
            .filter_map(Result::ok)
            .flatten()
            .collect()
    };
    let applied_some = applied.iter().any(|value| value != "none");
    let snapshot = crate::prompt_snapshot::load_prompt_snapshot(&conn, &id).expect("读取");
    if applied_some {
        assert!(
            snapshot.is_none(),
            "压缩已应用（applied={applied:?}）时快照必须清除，否则窗口后的 system 仍是旧字节"
        );
    } else {
        assert!(
            snapshot.is_some(),
            "压缩未应用（applied={applied:?}）时快照必须保留（上游：跳过的压缩不动快照）"
        );
    }
}

/// 压缩**成功**（结构折叠路径）时快照必须清除。与上一条测试互补：上一条覆盖
/// “进入压缩但未应用”，本条覆盖“应用成功”，两者合起来才能判定清除条件正确。
#[test]
fn successful_structural_fold_clears_prompt_snapshot() {
    let mut conn = migrated();
    let actor = actor_with_all_capabilities("turn-test");
    let policy = DefaultPolicy;
    let registry = registry();
    let factory = StubFactory(StubProvider::with_script(vec![
        huge_tool_call_step(1200), // 首轮后即超预算 → 进入压缩
        empty_step(),              // 摘要拿不到终结块 → 回退结构折叠（应用成功）
        huge_tool_call_step(1200),
    ]));
    let dir = workspace_with_skill("snapshot-fold", "epsilon");
    let ctx = context(&registry, &factory, &dir);
    let id = session(&mut conn);

    let mut req = request(&id, "折叠锚点");
    req.budget_tokens = Some(300);
    req.workspace_root = Some(dir.clone());
    run_turn(&mut conn, &policy, &actor, &ctx, &req, 6).expect("显式终止");

    // 前置：结构折叠确实被应用（否则下面的断言没有判别力）。
    assert_eq!(
        context_state_count(&conn, &id, "structural_fold"),
        1,
        "前置：本轮必须走结构折叠成功路径"
    );
    assert_eq!(
        last_payload_text(&conn, &id, "CompactionFinished", "applied").as_deref(),
        Some("structural_fold")
    );
    assert!(
        crate::prompt_snapshot::load_prompt_snapshot(&conn, &id)
            .expect("读取")
            .is_none(),
        "压缩应用成功后快照必须清除"
    );
}
