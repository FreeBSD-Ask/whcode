// V4 投影的浏览器侧等价 reducer（G1-02／FR-810）：与 `whcode_app::projection::ProjectionStore`
// 同一语义——快照原子替换、增量迟到帧丢弃、gap／epoch 失配要求重同步、schema 版本拒绝。
//
// 纯逻辑模块：不触 DOM、不发请求、不持凭据；`chat.js` 负责把它接到 WS 帧与页面渲染。
// 契约来源：`crates/whcode-app/src/projection.rs`（`ProjectionStore`／`ApplyOutcome`）与
// `crates/whcode-bin/src/serve.rs::projection_resync_payload`（WS 线格式）。
//
// 线格式（与 Rust `Serialize` 一致，字段名 snake_case）：
//   快照：{schema_version, session_id, epoch, seq, rows:[{kind,...}], truncated,
//          latest_file_changes?, completed_activity_count}（v2 起可缺席的轮次文件摘要；
//          v3 起带当前批次已结束活动数；v4 起用户输入行带 can_edit；本 reducer 只透传，不自行推导）
//   增量：{epoch, from_seq, to_seq, ops:[{op:"upsert",row_id,row} | {op:"removed",row_id}]}
//   重同步帧：projection.snapshot（带 snapshot）／projection.resume（epoch,seq,deltas）／
//            projection.delta（epoch,from_seq,to_seq,ops）／projection.error。

export const PROJECTION_SCHEMA_VERSION = 4;

// 应用结论：与 Rust `ApplyOutcome` 一一对应（含 `schema_mismatch`）。
export const ApplyOutcome = Object.freeze({
  Applied: "applied",
  Duplicate: "duplicate",
  Gap: "gap",
  EpochMismatch: "epoch_mismatch",
  SchemaMismatch: "schema_mismatch",
  NoBase: "no_base",
});

// 行身份（增量 upsert／remove 的稳定键）：与 Rust `ProjectionRow::row_id` 完全一致。
export function rowId(row) {
  if (!row) return "";
  switch (row.kind) {
    case "turn_header":
      return `turn:${row.turn_id}`;
    case "user_input":
    case "assistant_text":
      return `msg:${row.message_id}`;
    case "tool_call":
      return `tool:${row.tool_call_id}`;
    case "artifact":
      return `artifact:${row.path}:${row.ts_us}`;
    case "timeline_marker":
      return `marker:${row.marker}:${row.ts_us}`;
    default:
      return "";
  }
}

// turn 头状态 → i18n 键（封闭词表；未知状态一律 unknown，不显示“完成”）。
// G1-03 负极性：只有 `completed_success` 映射到“已完成”，其余（含 running／unknown）
// 绝不显示完成——状态只由投影行裁决，不由 UI 从消息推导。
export function turnStateKey(state) {
  switch (state) {
    case "running":
      return "web.projection.turn_running";
    case "completed_success":
      return "web.projection.turn_completed_success";
    case "completed_interrupted":
      return "web.projection.turn_completed_interrupted";
    case "failed":
      return "web.projection.turn_failed";
    default:
      return "web.projection.turn_unknown";
  }
}

// 结论是否需要向服务端重同步（gap／epoch 失配／无 base）。schema 失配不重同步（避免死循环，
// 由界面显式报错）；duplicate 与 applied 都无需重同步。
export function needsResync(outcome) {
  return (
    outcome === ApplyOutcome.Gap ||
    outcome === ApplyOutcome.EpochMismatch ||
    outcome === ApplyOutcome.NoBase
  );
}

export class ProjectionStore {
  constructor() {
    this.schemaVersion = 0;
    this.epoch = null;
    this.seq = null;
    this.rows = [];
    this.truncated = false;
  }

  // 当前水位 (epoch, seq)；无 base 时为 null。
  base() {
    if (this.epoch === null || this.seq === null) return null;
    return { epoch: this.epoch, seq: this.seq };
  }

  // 应用完整快照：版本不符拒绝且不替换（前向不兼容）；通过则一次性替换（原子替换口径）。
  applySnapshot(snapshot) {
    if (!snapshot || snapshot.schema_version !== PROJECTION_SCHEMA_VERSION) {
      return ApplyOutcome.SchemaMismatch;
    }
    const rows = Array.isArray(snapshot.rows) ? snapshot.rows.slice() : [];
    this.schemaVersion = snapshot.schema_version;
    this.epoch = snapshot.epoch;
    this.seq = snapshot.seq;
    this.rows = rows;
    this.truncated = Boolean(snapshot.truncated);
    return ApplyOutcome.Applied;
  }

  // 应用一帧增量：无 base 拒绝；epoch 失配要求快照；迟到帧丢弃；gap 要求重同步；
  // 任一操作不合法则整帧不应用（不留半帧），与 Rust 一致。
  applyDelta(delta) {
    if (this.epoch === null || this.seq === null) return ApplyOutcome.NoBase;
    if (!delta || delta.epoch !== this.epoch) return ApplyOutcome.EpochMismatch;
    if (delta.to_seq <= this.seq) return ApplyOutcome.Duplicate; // 迟到／重复
    if (delta.from_seq !== this.seq) return ApplyOutcome.Gap;
    const rows = this.rows.slice();
    for (const op of delta.ops || []) {
      if (op.op === "upsert") {
        if (!op.row || rowId(op.row) !== op.row_id) return ApplyOutcome.Gap;
        const index = rows.findIndex((existing) => rowId(existing) === op.row_id);
        if (index >= 0) rows[index] = op.row;
        else rows.push(op.row);
      } else if (op.op === "removed") {
        const index = rows.findIndex((existing) => rowId(existing) === op.row_id);
        if (index >= 0) rows.splice(index, 1);
      } else {
        return ApplyOutcome.Gap; // 未知操作：整帧拒绝
      }
    }
    this.rows = rows;
    this.seq = delta.to_seq;
    return ApplyOutcome.Applied;
  }

  // 应用 projection.resume 回复：逐帧续传；任一帧需重同步即返回该结论。
  // 无 base 时 resume 无意义（服务端只对已知 base 回 resume），返回 NoBase。
  applyResume(frame) {
    if (this.epoch === null || this.seq === null) return ApplyOutcome.NoBase;
    if (frame && frame.epoch !== this.epoch) return ApplyOutcome.EpochMismatch;
    for (const delta of (frame && frame.deltas) || []) {
      const outcome = this.applyDelta(delta);
      if (outcome === ApplyOutcome.Duplicate) continue;
      if (outcome !== ApplyOutcome.Applied) return outcome;
    }
    return ApplyOutcome.Applied;
  }
}