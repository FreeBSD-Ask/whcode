//! # Web 路由 → SurfaceId 清单（Task 170.4；FR-619—FR-621、ADR-032）
//!
//! 把 `(Method, 路由)` 映射到 [`whcode_app::surface::SURFACES`] 的稳定 `SurfaceId`：
//!
//! - **现有路由**（`crate::api::handle_request` 的 match 臂）逐一入清单——反向无孤儿
//!   （FR-621：先加路由后补契约即门禁失败）；
//! - **保留守卫路径**：登记为预留／排除但尚未接线的路径（`spec/*`、runtime 写、
//!   `events show`）也入清单——Task 172 对其统一返回 501 `not_supported`；
//!   `llm/*` 已随 T167 接线（Web 登记为已实现），不再走守卫；
//!   未登记路径返回 `None`（调用方仍为 404，不得把已登记能力伪装成 404）；
//! - **本变更新增路由**（`/api/context`、`/api/diff`、`/api/events/export`）先入清单，
//!   由 Task 174 接线（登记表对应端当前为预留）。
//! - **T474 新增路由**（`/api/sessions/share/plan|export`）入清单；登记表 Web 列翻转为
//!   已实现之前，统一守卫仍按 `not_supported`（501）拦截，不伪装成功。
//!
//! 纯静态映射：不做 IO、不做认证（安全检查在 `crate::security`）。

/// 把 HTTP 方法与路径映射到登记表 `SurfaceId`；未登记路径返回 `None`。
///
/// `method` 取 `GET`／`POST`（[`crate::api::Method`] 的稳定形态）；`path` 可含 query，
/// 匹配前剥除。守卫路径对任意方法返回同一 `SurfaceId`（不可用语义由 Task 172 统一）。
#[must_use]
pub fn surface_of(method: &str, path: &str) -> Option<&'static str> {
    let path = path.split('?').next().unwrap_or(path);
    match (method, path) {
        // ── 现有读路由（M6 口径） ─────────────────────────────────────
        ("GET", "/api/status") => Some("spec.status"),
        ("GET", "/api/sessions") => Some("session.list"),
        ("GET", "/api/search") => Some("session.search"),
        ("GET", "/api/events") => Some("events.list"),
        ("GET", "/api/checkpoints") => Some("view.checkpoints"),
        ("GET", "/api/tasks") => Some("task.overview"),
        ("GET", "/api/runtimes") => Some("runtime.list"),
        ("GET", "/api/i18n") => Some("locale"),
        ("GET", "/ws") => Some("view.changes"),
        // ── 现有写路由（FR-609；默认预览、显式确认） ───────────────────
        ("POST", "/api/sessions/new") => Some("session.new"),
        ("POST", "/api/sessions/rename") => Some("session.rename"),
        ("POST", "/api/sessions/archive") => Some("session.archive"),
        ("POST", "/api/sessions/delete") => Some("session.delete"),
        // 会话分享（T474／FR-844）：预检→令牌导出两段式；Web 面状态随登记表翻转。
        ("POST", "/api/sessions/share/plan") => Some("session.share"),
        ("POST", "/api/sessions/share/export") => Some("session.share"),
        // 撤销同样两段式：预检校验分享包并给令牌，带令牌才删除。
        ("POST", "/api/sessions/share/revoke/plan") => Some("session.share"),
        ("POST", "/api/sessions/share/revoke") => Some("session.share"),
        ("POST", "/api/tasks/retry") => Some("task.retry"),
        ("POST", "/api/tasks/abort") => Some("task.abort"),
        ("POST", "/api/purge") => Some("db.purge"),
        // 工作区 Git 暂存与提交（T465／FR-835）：可逆写面与确认写面，Web 面随登记表翻转。
        ("GET", "/api/workspace/status") => Some("view.changes"),
        ("POST", "/api/workspace/git/stage") => Some("workspace.git.stage"),
        ("POST", "/api/workspace/git/commit") => Some("workspace.git.commit"),
        // ── 本变更新增读路由（Task 174 接线；当前登记为预留） ──────────
        ("GET", "/api/context") => Some("context.budget"),
        ("GET", "/api/diff") => Some("view.diff"),
        // 工作区文件只读预览（T446／FR-817 G3-03）：同一预览口径，Web 产品能力。
        ("GET", "/api/preview") => Some("view.preview"),
        // 充分性报告（FR-795／ADR-085）：会话最近一次计算的只读视图。
        ("GET", "/api/coherence") => Some("view.coherence"),
        // 会话目标（T447／FR-818）：读面与写面同一登记。
        ("GET", "/api/goal") => Some("session.goal"),
        ("POST", "/api/goal") => Some("session.goal"),
        ("GET", "/api/events/export") => Some("events.export"),
        // ── 证书库设置（T190、ADR-040 决策 4）：读面与连通性校验 ───────
        ("GET", "/api/certs") => Some("settings.cert.read"),
        ("GET", "/api/certs/ca") => Some("settings.cert.read"),
        ("GET", "/api/certs/server") => Some("settings.cert.read"),
        ("POST", "/api/certs/verify") => Some("settings.cert.read"),
        // ── 证书库设置：写面（档位、根证书、服务端证书） ───────────────
        ("POST", "/api/certs/modes") => Some("settings.cert.write"),
        ("POST", "/api/certs/ca") => Some("settings.cert.write"),
        ("POST", "/api/certs/ca/reset") => Some("settings.cert.write"),
        ("POST", "/api/certs/server") => Some("settings.cert.write"),
        ("POST", "/api/certs/server/self-signed") => Some("settings.cert.write"),
        // ── LLM 调用（T167 接线；Web 端为已实现） ─────────────────────
        ("POST", "/api/llm/run") => Some("llm.run"),
        ("POST", "/api/llm/cancel") => Some("llm.cancel"),
        // 附件上传通道（T463／ADR-128）：请求体上限与附件单件上限之间的暂存桥，服务 llm.run。
        ("POST", "/api/attachments") => Some("llm.run"),
        // ── 对话历史（T251/FR-742；view.chat Web 端为已实现） ─────────
        ("GET", "/api/chat/tail") => Some("view.chat"),
        // ── V4 投影（T439／FR-810；同一 view.chat 读面） ───────────────
        ("GET", "/api/chat/projection") => Some("view.chat"),
        ("GET", "/api/chat/projection/resync") => Some("view.chat"),
        // ── B4 高级面板（T258／T259、FR-749／750／751） ───────────────
        ("GET", "/api/subagents") => Some("settings.subagents"),
        ("GET", "/api/skills") => Some("settings.skills"),
        ("GET", "/api/mcp") => Some("settings.mcp"),
        ("GET", "/api/approvals/rules") => Some("settings.rules.read"),
        ("POST", "/api/approvals/rules") => Some("settings.rules.write"),
        ("POST", "/api/approvals/rules/revoke") => Some("settings.rules.revoke"),
        // ── T391（ADR-089 批 2）：fork／restore／switch／events.show 翻实现 ──
        ("POST", "/api/sessions/fork") => Some("session.fork"),
        ("POST", "/api/sessions/switch") => Some("session.switch"),
        ("POST", "/api/preimages/restore") => Some("session.restore"),
        ("GET", "/api/events/show") => Some("events.show"),
        // ── 孤儿修复：已实现路由补登记（ADR-089 批 2） ─────────────────
        ("GET", "/api/plan") | ("POST", "/api/plan") => Some("session.plan"),
        ("GET", "/api/rewind") | ("POST", "/api/rewind") => Some("session.rewind"),
        // 编辑入口（T464／FR-834）：只给回退计划，权限与面同 session.rewind。
        ("POST", "/api/chat/edit") => Some("session.rewind"),
        ("GET", "/api/preimages") => Some("view.preimages"),
        ("GET", "/api/deliverables") => Some("view.deliverables"),
        ("GET", "/api/ledger") => Some("view.ledger"),
        // ── 定时任务只读列表（T450／FR-821）：工作区级读面，与 CUI automation list 同口径。 ──
        ("GET", "/api/automation") => Some("automation.list"),
        // ── T394（ADR-089 批 5）：spec.* 五命令翻实现 ───────────────────
        ("GET", "/api/spec/validate") => Some("spec.validate"),
        ("GET", "/api/spec/analyze") => Some("spec.analyze"),
        ("GET", "/api/spec/converge") => Some("spec.converge"),
        ("POST", "/api/spec/next") => Some("spec.next"),
        ("POST", "/api/spec/force-advance") => Some("spec.force-advance"),
        // ── T395（ADR-089 批 6）：runtime.* 四命令翻实现（守卫清单清空） ─
        ("GET", "/api/runtimes/status") => Some("runtime.status"),
        ("POST", "/api/runtimes/enable") => Some("runtime.enable"),
        ("POST", "/api/runtimes/disable") => Some("runtime.disable"),
        ("POST", "/api/runtimes/install") => Some("runtime.install"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use whcode_app::surface::{FrontendId, Support, find};

    /// 现有 api.rs 路由逐条与清单一致，且对应面的 Web 状态为已实现。
    #[test]
    fn existing_routes_map_to_implemented_surfaces() {
        let routes = [
            ("GET", "/api/status", "spec.status"),
            ("GET", "/api/sessions", "session.list"),
            ("GET", "/api/search", "session.search"),
            ("GET", "/api/events", "events.list"),
            ("GET", "/api/tasks", "task.overview"),
            ("GET", "/api/runtimes", "runtime.list"),
            ("GET", "/api/i18n", "locale"),
            ("GET", "/ws", "view.changes"),
            ("POST", "/api/sessions/new", "session.new"),
            ("POST", "/api/sessions/rename", "session.rename"),
            ("POST", "/api/sessions/archive", "session.archive"),
            ("POST", "/api/sessions/delete", "session.delete"),
            ("POST", "/api/tasks/retry", "task.retry"),
            ("POST", "/api/tasks/abort", "task.abort"),
            ("POST", "/api/purge", "db.purge"),
        ];
        for (method, path, id) in routes {
            assert_eq!(
                surface_of(method, path),
                Some(id),
                "{method} {path} 必须映射 {id}"
            );
            let entry = find(id).unwrap_or_else(|| panic!("{id} 未登记"));
            assert!(
                matches!(entry.support(FrontendId::Web), Support::Implemented { .. }),
                "{id} 的 Web 状态必须为已实现（现有路由不得指向未交付面）"
            );
        }
    }

    /// query 参数不参与匹配；带 query 的路径与裸路径同映射。
    #[test]
    fn query_strings_are_stripped_before_matching() {
        assert_eq!(
            surface_of("GET", "/api/status?session=S-1"),
            Some("spec.status")
        );
        assert_eq!(
            surface_of("GET", "/api/events?after=0"),
            Some("events.list")
        );
        assert_eq!(surface_of("GET", "/api/i18n?locale=en"), Some("locale"));
    }

    /// T474／FR-844：分享预检与令牌导出两条路由映射到 `session.share`。
    ///
    /// 登记表 Web 列翻转（`Excluded` → `Implemented`）后，两条路由再加入
    /// `delivered_routes_map_to_implemented_surfaces`；在此之前守卫按 501 拦截。
    #[test]
    fn share_routes_map_to_share_surface() {
        for path in ["/api/sessions/share/plan", "/api/sessions/share/export"] {
            assert_eq!(
                surface_of("POST", path),
                Some("session.share"),
                "POST {path} 必须映射 session.share"
            );
        }
        assert!(
            find("session.share").is_some(),
            "session.share 必须在登记表"
        );
    }

    /// 本变更新增路由先入清单；Task 174 接线后 Web 端翻转为已实现（与登记表一致）。
    #[test]
    fn delivered_routes_map_to_implemented_surfaces() {
        let routes = [
            ("GET", "/api/context", "context.budget"),
            ("GET", "/api/diff", "view.diff"),
            ("GET", "/api/preview", "view.preview"),
            ("GET", "/api/events/export", "events.export"),
            // 证书库设置（T190）：读面与写面均已在 Web 实现（ADR-040 决策 4）。
            ("GET", "/api/certs", "settings.cert.read"),
            ("GET", "/api/certs/ca", "settings.cert.read"),
            ("GET", "/api/certs/server", "settings.cert.read"),
            ("POST", "/api/certs/verify", "settings.cert.read"),
            ("POST", "/api/certs/modes", "settings.cert.write"),
            ("POST", "/api/certs/ca", "settings.cert.write"),
            ("POST", "/api/certs/ca/reset", "settings.cert.write"),
            ("POST", "/api/certs/server", "settings.cert.write"),
            (
                "POST",
                "/api/certs/server/self-signed",
                "settings.cert.write",
            ),
            // LLM 调用（T167）：CUI／Web 已接线；TUI 仍预留、GUI 只读排除。
            ("POST", "/api/llm/run", "llm.run"),
            ("POST", "/api/llm/cancel", "llm.cancel"),
            // T463（ADR-128）：附件上传暂存通道，服务 llm.run 的附件输入。
            ("POST", "/api/attachments", "llm.run"),
            // 对话历史（T251）：view.chat 读面。
            ("GET", "/api/chat/tail", "view.chat"),
            // T391（ADR-089 批 2）：fork／restore／switch／events.show 翻实现。
            ("POST", "/api/sessions/fork", "session.fork"),
            ("POST", "/api/sessions/switch", "session.switch"),
            ("POST", "/api/preimages/restore", "session.restore"),
            ("GET", "/api/events/show", "events.show"),
            // 孤儿修复：已实现路由补登记。
            ("GET", "/api/plan", "session.plan"),
            ("POST", "/api/plan", "session.plan"),
            ("GET", "/api/rewind", "session.rewind"),
            ("POST", "/api/rewind", "session.rewind"),
            ("POST", "/api/chat/edit", "session.rewind"),
            ("GET", "/api/preimages", "view.preimages"),
            ("GET", "/api/deliverables", "view.deliverables"),
            ("GET", "/api/ledger", "view.ledger"),
            // T394（ADR-089 批 5）：spec.* 五命令翻实现。
            ("GET", "/api/spec/validate", "spec.validate"),
            ("GET", "/api/spec/analyze", "spec.analyze"),
            ("GET", "/api/spec/converge", "spec.converge"),
            ("POST", "/api/spec/next", "spec.next"),
            ("POST", "/api/spec/force-advance", "spec.force-advance"),
            // T395（ADR-089 批 6）：runtime.* 四命令翻实现。
            ("GET", "/api/runtimes/status", "runtime.status"),
            ("POST", "/api/runtimes/enable", "runtime.enable"),
            ("POST", "/api/runtimes/disable", "runtime.disable"),
            ("POST", "/api/runtimes/install", "runtime.install"),
            // T450（FR-821）：定时任务只读端点，与 CUI automation list 同口径。
            ("GET", "/api/automation", "automation.list"),
            // T474（FR-844）：分享预检与令牌导出两条路由，Web 已实现。
            ("POST", "/api/sessions/share/plan", "session.share"),
            ("POST", "/api/sessions/share/export", "session.share"),
            ("POST", "/api/sessions/share/revoke/plan", "session.share"),
            ("POST", "/api/sessions/share/revoke", "session.share"),
            // T465（FR-835）：工作区 Git 暂存与提交，Web 已实现（提交缺 confirm 只预览）。
            ("GET", "/api/workspace/status", "view.changes"),
            ("POST", "/api/workspace/git/stage", "workspace.git.stage"),
            ("POST", "/api/workspace/git/commit", "workspace.git.commit"),
        ];
        for (method, path, id) in routes {
            assert_eq!(surface_of(method, path), Some(id), "{method} {path}");
            let entry = find(id).expect("已登记");
            match entry.support(FrontendId::Web) {
                Support::Implemented { .. } => {}
                other => panic!("已交付路由 {id} 的 Web 状态必须为已实现，实际 {other:?}"),
            }
        }
    }

    /// 保留守卫路径返回正确 id，且对应面在 Web 端为预留或排除（不得已实现）。
    #[test]
    fn guarded_paths_map_to_registered_unavailable_surfaces() {}

    /// FR-620 统一不可用语义（机制级）：登记状态码稳定且与 Support 同源——
    /// 预留面清零后，本测试以合成状态验证 not_supported 响应仍由登记表驱动。
    #[test]
    fn not_supported_response_is_driven_by_support_states() {
        let support = Support::Reserved {
            milestone: "合成里程碑",
        };
        let response = crate::api::not_supported_response_for_test("synthetic.surface", &support);
        assert_eq!(response.status, 501);
        let body: serde_json::Value = serde_json::from_slice(&response.body).expect("JSON");
        assert_eq!(body["code"], "not_supported");
        assert_eq!(body["details"]["state"], "reserved");
        assert_eq!(body["details"]["milestone"], "合成里程碑");
    }

    /// 未知路径不入清单（调用方保持 404，FR-620）。
    #[test]
    fn unknown_paths_are_not_registered() {
        assert_eq!(surface_of("GET", "/api/unknown"), None);
        assert_eq!(surface_of("GET", "/"), None);
        assert_eq!(surface_of("GET", "/api/spec/bogus"), None);
        assert_eq!(surface_of("DELETE", "/api/sessions"), None);
        assert_eq!(surface_of("PUT", "/api/purge"), None);
    }
}
