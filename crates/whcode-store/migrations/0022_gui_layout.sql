-- v22（T443／FR-814）：GUI 分屏布局。
-- 单行（scope = 'gui'）：窗格数 1—4、焦点索引、各窗格会话与宽度。
-- 布局是本地界面偏好，不是工作区事实源；会话删除后残留标识由读取层过滤。
CREATE TABLE IF NOT EXISTS ui_layout (
    scope         TEXT PRIMARY KEY CHECK (scope = 'gui'),
    pane_count    INTEGER NOT NULL CHECK (pane_count BETWEEN 1 AND 4),
    focus_index   INTEGER NOT NULL CHECK (focus_index BETWEEN 0 AND 3),
    sessions_json VARIANT NOT NULL,
    widths_json   VARIANT NOT NULL,
    updated_at    TIMESTAMP NOT NULL DEFAULT current_timestamp
);