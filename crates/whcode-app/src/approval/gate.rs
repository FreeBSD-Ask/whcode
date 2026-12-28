//! `ApprovalGate` 的判定实现（从 `approval.rs` 拆出，SA-002 第四批）。

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use whcode_domain::approval::{ApprovalAnswer, ApprovalRequest, ApprovalRule};
use whcode_domain::{AuditSink, WhError};

use super::{
    ApprovalAnswerer, ApprovalBroker, ApprovalDecision, ApprovalGate, ApprovalOutcome,
    ApprovalPolicy, ApprovalRuleWriter, MAX_APPROVAL_WAIT_MS, SideEffectScope, StoreAuditSink,
    StoreRuleWriter,
};

impl<'a> ApprovalGate<'a> {
    /// shell 有效规则的闸门视图（T290／ADR-070：turn 在闸门分支预解析白名单降级
    /// 规则，再经 [`Self::authorize_shell_with_conn`] 显式传入）。
    #[must_use]
    pub fn shell_rule(&self, whitelist_ok: bool) -> ApprovalRule {
        self.policy.shell_rule(whitelist_ok)
    }

    /// 构造闸门；`answerer = None` 表示“无人可问”（`ask` 一律 `unavailable`）。
    ///
    /// `wait_ms` 被收口到 `[1, MAX_APPROVAL_WAIT_MS]`（有界等待，配置笔误不得放大成无界）。
    #[must_use]
    pub fn new(
        actor: impl Into<String>,
        policy: ApprovalPolicy,
        sink: &'a dyn AuditSink,
        answerer: Option<&'a dyn ApprovalAnswerer>,
        wait_ms: u64,
    ) -> Self {
        Self {
            policy,
            sink: Some(sink),
            answerer,
            rule_writer: None,
            store_backed: false,
            broker: ApprovalBroker::new(actor),
            wait_ms: wait_ms.clamp(1, MAX_APPROVAL_WAIT_MS),
            turn_allowed: BTreeSet::new(),
            yolo: false,
        }
    }

    /// 生产装配：审计与规则写入直接用 turn 自身的连接（`authorize_with_conn`）。
    ///
    /// 原因：DuckDB 连接不可跨线程共享，而 turn 在整段执行期持有 `&mut Connection`；
    /// 若另建连接写审计会破坏单写者纪律。故生产路径把连接按次传入，测试路径仍用端口。
    #[must_use]
    pub fn for_store(
        actor: impl Into<String>,
        policy: ApprovalPolicy,
        answerer: Option<&'a dyn ApprovalAnswerer>,
        wait_ms: u64,
    ) -> Self {
        Self {
            policy,
            sink: None,
            answerer,
            rule_writer: None,
            store_backed: true,
            broker: ApprovalBroker::new(actor),
            wait_ms: wait_ms.clamp(1, MAX_APPROVAL_WAIT_MS),
            turn_allowed: BTreeSet::new(),
            yolo: false,
        }
    }

    /// 开启／关闭 yolo 权限模式（T442／FR-813／ADR-064 修订）。
    ///
    /// 模式由装配根从会话状态（`PermissionModeChanged`）读出后注入；`deny` 规则与
    /// “无应答者＝unavailable”的失败语义不因 yolo 改变。
    #[must_use]
    pub fn with_yolo(mut self, yolo: bool) -> Self {
        self.yolo = yolo;
        self
    }

    /// 注入“记住规则”的持久化端口（T256／T257）；未注入时记住类应答按不可用处理。
    #[must_use]
    pub fn with_rule_writer(mut self, writer: &'a dyn ApprovalRuleWriter) -> Self {
        self.rule_writer = Some(writer);
        self
    }

    /// 生效规则表（回显/断言用）。
    #[must_use]
    pub fn policy(&self) -> &ApprovalPolicy {
        &self.policy
    }

    /// 待审批数量（正常情况下每次判定都立即结算，故应恒为 0）。
    #[must_use]
    pub fn pending_len(&self) -> usize {
        self.broker.pending_len()
    }

    /// 生效等待预算（毫秒）。
    #[must_use]
    pub fn wait_ms(&self) -> u64 {
        self.wait_ms
    }

    /// 判定一次工具调用是否可执行。
    ///
    /// - `allow`：直接放行，**不**写审计（无人工参与；避免为每次工具调用留两份噪声记录）；
    /// - `deny`：落 `approval_asked` + `approval_decided(rejected)` 后返回 `rejected`；
    /// - `ask`：落 `approval_asked`，同步询问应答者，再落 `approval_decided`。
    ///   无应答者／应答者异常／超预算一律 `unavailable`（fail-closed，不与拒绝混同）。
    ///
    /// # Errors
    ///
    /// - 审计写入失败：原文错误（调用方**不得**继续执行工具）；
    /// - 待审批队列已满：`backpressure`（有界，不静默丢弃）；
    /// - 请求构造失败：`invalid_state`。
    pub fn authorize(
        &mut self,
        exec_id: &str,
        tool: &str,
        scope: SideEffectScope,
        now_ms: u64,
    ) -> Result<ApprovalDecision, WhError> {
        self.authorize_impl(None, exec_id, tool, scope, now_ms, None, None)
    }

    /// 生产路径：审计与规则写入使用 turn 自身的工作区连接（见 [`Self::for_store`]）。
    ///
    /// # Errors
    ///
    /// 同 [`Self::authorize`]；`for_store` 闸门未传连接时返回 `invalid_state`。
    pub fn authorize_with_conn(
        &mut self,
        conn: &duckdb::Connection,
        exec_id: &str,
        tool: &str,
        scope: SideEffectScope,
        now_ms: u64,
    ) -> Result<ApprovalDecision, WhError> {
        self.authorize_impl(Some(conn), exec_id, tool, scope, now_ms, None, None)
    }

    /// shell 工具的显式规则授权（测试路径，无存储连接）。
    ///
    /// # Errors
    ///
    /// 同 [`Self::authorize`]。
    pub fn authorize_shell(
        &mut self,
        exec_id: &str,
        rule: ApprovalRule,
        now_ms: u64,
    ) -> Result<ApprovalDecision, WhError> {
        self.authorize_impl(
            None,
            exec_id,
            whcode_tools::SHELL_TOOL,
            SideEffectScope::ProcessSpawn,
            now_ms,
            Some(rule),
            None,
        )
    }

    /// shell 工具的显式规则授权（T290／FR-777／ADR-070 决策 4）：规则由调用方经
    /// [`ApprovalPolicy::shell_rule`] 预先解析（白名单降级发生在规则层，不在闸门内
    /// 重复实现），闸门只负责请求、应答与成对审计。
    ///
    /// `display_hint`：REC-003 命令只读分级说明（`whcode_tools::command_risk::describe`），
    /// 只拼进 `display_reason` 供人阅读，**不参与**规则判定与应答解析。
    ///
    /// # Errors
    ///
    /// 同 [`Self::authorize_with_conn`]。
    pub fn authorize_shell_with_conn(
        &mut self,
        conn: &duckdb::Connection,
        exec_id: &str,
        rule: ApprovalRule,
        now_ms: u64,
        display_hint: Option<String>,
    ) -> Result<ApprovalDecision, WhError> {
        self.authorize_impl(
            Some(conn),
            exec_id,
            whcode_tools::SHELL_TOOL,
            SideEffectScope::ProcessSpawn,
            now_ms,
            Some(rule),
            display_hint,
        )
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "闸门入口按（连接、执行、工具、范围、时钟、规则、展示提示）平铺；拆结构体只增加调用点噪声"
    )]
    fn authorize_impl(
        &mut self,
        conn: Option<&duckdb::Connection>,
        exec_id: &str,
        tool: &str,
        scope: SideEffectScope,
        now_ms: u64,
        rule_override: Option<ApprovalRule>,
        display_hint: Option<String>,
    ) -> Result<ApprovalDecision, WhError> {
        let store_sink = if self.store_backed {
            Some(StoreAuditSink::new(conn.ok_or_else(|| {
                WhError::invalid_state("生产审批闸门必须传入工作区连接（审计不得旁路）")
            })?))
        } else {
            None
        };
        let sink: &dyn AuditSink = match (&store_sink, self.sink) {
            (Some(store), _) => store,
            (None, Some(injected)) => injected,
            (None, None) => {
                return Err(WhError::invalid_state(
                    "审批闸门未注入审计端口（测试路径）也未启用工作区连接（生产路径）",
                ));
            }
        };
        let store_writer = conn.filter(|_| self.store_backed).map(StoreRuleWriter::new);
        let writer: Option<&dyn ApprovalRuleWriter> = match (&store_writer, self.rule_writer) {
            (Some(store), _) => Some(store),
            (None, injected) => injected,
        };
        // 规则解析：显式覆盖优先（shell 白名单降级经 `authorize_shell_with_conn` 传入），
        // 其余按 per-tool 覆盖 → 副作用范围默认（T290／ADR-070）。
        let rule = rule_override.unwrap_or_else(|| self.policy.rule_for(tool, scope));
        // “回合批准”只影响本回合的同一工具：不再询问，也不重复落审批审计
        // （真正的人工决定已在第一次请求里成对留痕）。
        if rule == ApprovalRule::Allow
            || (rule == ApprovalRule::Ask && self.turn_allowed.contains(tool))
        {
            return Ok(ApprovalDecision {
                rule,
                outcome: ApprovalOutcome::AllowedOnce,
                request_id: None,
            });
        }
        let base = match rule {
            ApprovalRule::Deny => "规则 deny：该工具调用直接拒绝（不询问）".to_string(),
            _ => "规则 ask：该工具调用需要人工确认".to_string(),
        };
        // REC-003：调用方给出的展示提示（shell 命令只读分级）只拼接给用户看，
        // 不参与规则判定——分级是情报，不是授权。
        let display_reason = Some(match display_hint {
            Some(hint) if !hint.trim().is_empty() => format!("{base}；{hint}"),
            _ => base,
        });
        let request = self
            .broker
            .request(sink, exec_id, tool, rule, display_reason, now_ms)?;
        let (answer, note) = match rule {
            ApprovalRule::Deny => (None, Some("rule_deny".to_string())),
            // yolo 权限模式（ADR-064 修订）：ask 规则自动批准，但仍成对落审计
            // （approval_asked／approval_decided），备注是静态标记，便于事后追责。
            _ if self.yolo => (Some(ApprovalAnswer::Approve), Some("auto_yolo".to_string())),
            _ => self.ask(&request),
        };
        // 记住规则：在**执行线程**、登记与执行之前落库；失败阻断执行（无法留痕的授权
        // 不得发生，ADR-064 审计口径）。未注入存储端口时，记住类应答按不可用处理。
        if let Some(remembered) = answer.and_then(ApprovalAnswer::remembered_rule) {
            let writer = writer.ok_or_else(|| {
                WhError::invalid_state(
                    "规则存储未接线：记住规则不可用（本次调用未执行，不得视为已允许）",
                )
            })?;
            writer.remember(tool, remembered, now_ms)?;
        }
        let outcome = self
            .broker
            .decide(sink, &request.id, answer, note, now_ms)?;
        if outcome.is_allowed() && answer.is_some_and(ApprovalAnswer::is_turn_scope) {
            self.turn_allowed.insert(tool.to_string());
        }
        Ok(ApprovalDecision {
            rule,
            outcome,
            request_id: Some(request.id),
        })
    }

    /// 同步询问应答者；返回（应答, 审计备注）。备注只取静态标签，不携带异常正文。
    fn ask(&self, request: &ApprovalRequest) -> (Option<ApprovalAnswer>, Option<String>) {
        let Some(answerer) = self.answerer else {
            return (None, Some("no_answerer".to_string()));
        };
        let started = Instant::now();
        let reply = answerer.answer(request, self.wait_ms);
        let over_budget = started.elapsed() > Duration::from_millis(self.wait_ms);
        match reply {
            Ok(_) if over_budget => (None, Some("timed_out".to_string())),
            Ok(Some(answer)) => (Some(answer), Some("answered".to_string())),
            Ok(None) => (None, Some("no_answerer".to_string())),
            Err(_) => (None, Some("answerer_failed".to_string())),
        }
    }
}
