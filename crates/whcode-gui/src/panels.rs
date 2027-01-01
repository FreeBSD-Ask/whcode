//! 面板与顶栏（详情／预览／附件／模型表单、git、分享、自动化、插件市场、高级面板）。

use crate::*;

use iced::widget::{button, column, container, mouse_area, pick_list, row, scrollable, text_input};
use iced::{Background, Element, Length, Padding};
use whcode_app::diff_fold::{DiffRenderRow, fold_diff_lines};
use whcode_app::view_source::ViewId;
use whcode_domain::i18n::{I18n, is_rtl_locale};

/// diff 渲染行上限（与数据面 `MAX_CONVERGE_DIFFERENCES=200` 同口径；此处截断只作防御）。
pub(crate) const MAX_RENDERED_DIFF_ROWS: usize = 200;

/// diff 视图（T260／FR-622）：unified 文本行＋3px 内嵌左色条；`+`／`-`／上下文三态
/// 着色，`+`／`-` 前缀始终保留（状态不只靠颜色，ui-design §3）。数据面已按 200 行
/// 截断并显式置 `truncated`，此处不再扩展读取面。
///
/// T446 G3-04：默认折叠长段上下文（可展开），行文本经 `whcode_app::diff_fold::redact_diff_text` 脱敏；
/// 着色与左色条只依赖 marker，折叠行用次级前景色。
pub(crate) fn diff_body(state: &State) -> Element<'_, Message> {
    let rtl = is_rtl_locale(&state.texts.locale);
    let theme = state.theme;
    let capped: Vec<whcode_app::view_source::DiffLine> = state
        .snapshot
        .diff
        .iter()
        .take(MAX_RENDERED_DIFF_ROWS)
        .cloned()
        .collect();
    if capped.is_empty() {
        return rich_line(state.texts.resolve("tui.empty"), true, FONT_LG);
    }
    let rows = fold_diff_lines(&capped, state.diff_expanded);
    let lines: Vec<Element<'_, Message>> = rows
        .into_iter()
        .map(|render_row| match render_row {
            DiffRenderRow::Line { marker, text } => {
                let color = diff_line_color(theme, marker);
                let bar: Element<'_, Message> = container("")
                    .width(Length::Fixed(3.0))
                    .height(Length::Fixed(20.0))
                    .style(move |_| container::Style {
                        background: Some(Background::Color(color)),
                        ..container::Style::default()
                    })
                    .into();
                let body = colored_line(&format!("{marker}{text}"), true, FONT_BASE, color);
                row(mirrored_order(rtl, vec![bar, body]))
                    .spacing(SPF_2)
                    .into()
            }
            DiffRenderRow::Folded(count) => {
                let label = state
                    .texts
                    .resolve_fmt("gui.diff.folded", &[("n", &count.to_string())]);
                colored_line(&label, false, FONT_SM, control_colors(theme).subtle)
            }
        })
        .collect();
    let toggle_key = if state.diff_expanded {
        "gui.diff.collapse"
    } else {
        "gui.diff.expand"
    };
    let toggle = button(colored_line(
        state.texts.resolve(toggle_key),
        false,
        FONT_SM,
        control_colors(theme).subtle,
    ))
    .on_press(Message::ToggleDiffFold)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    column![
        toggle,
        scrollable(column(lines).spacing(SPF_0_5))
            .style(move |_, _| theme.scrollbar())
            .height(Length::Fill)
    ]
    .spacing(SPF_1)
    .into()
}

/// 只读正文（既有渲染路径；Chat 视图不经过这里）。
pub(crate) fn read_body(state: &State, mono: bool) -> Element<'_, Message> {
    let lines = state.snapshot.render_lines_limited(500);
    if lines.is_empty() {
        rich_line(state.texts.resolve("tui.empty"), mono, FONT_LG)
    } else {
        scrollable(
            column(
                lines
                    .into_iter()
                    .map(|line| rich_line(line.as_str(), mono, FONT_LG))
                    .collect::<Vec<_>>(),
            )
            .spacing(SPF_1),
        )
        .style(move |_, _| state.theme.scrollbar())
        .height(Length::Fill)
        .into()
    }
}

/// 事件视图正文（ADR-091／FR-799）：每行可点击选中并取详情；选中态用 `> ` 前缀
/// （与 `ViewSnapshot::render_lines` 同源视觉语法，不依赖颜色）。
pub(crate) fn events_body(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let lines: Vec<Element<'_, Message>> = state
        .snapshot
        .events
        .iter()
        .enumerate()
        .take(200)
        .map(|(index, row)| {
            let marker = if state.event_selected == Some(index) {
                "> "
            } else {
                "  "
            };
            let label = format!("{marker}{} {} {}", row.seq, row.kind, row.summary);
            button(rich_line(&label, false, FONT_BASE))
                .on_press(Message::EventDetail(index))
                .width(Length::Fill)
                .padding([SP_0_5, SP_1_5])
                .style(move |_theme, status| {
                    sidebar_style(theme, state.event_selected == Some(index), status)
                })
                .into()
        })
        .collect();
    if lines.is_empty() {
        rich_line(state.texts.resolve("tui.empty"), false, FONT_LG)
    } else {
        scrollable(column(lines).spacing(SPF_0_5))
            .style(move |_, _| state.theme.scrollbar())
            .height(Length::Fill)
            .into()
    }
}

/// 读面详情区（ADR-091／FR-799）：`events.show` 与 Spec 门禁摘要的 GUI 呈现。/// 数据在准备/按键时按需查询（无定时器、无常驻线程），渲染只读缓存字段。
pub(crate) fn detail_panel(state: &State) -> Element<'_, Message> {
    let label = state.texts.resolve("gui.detail.panel");
    let hint = match state.view {
        ViewId::Events => state.texts.resolve("gui.detail.hint.events"),
        _ => "",
    };
    let text = match state.view {
        ViewId::Events => state.event_detail.as_deref(),
        _ => None,
    };
    let body = match text {
        Some(value) => value.to_string(),
        None => state.texts.resolve("gui.detail.none").to_string(),
    };
    column![
        rich_line(label, false, FONT_BASE),
        rich_line(hint, false, FONT_SM),
        rich_line(body.as_str(), false, FONT_CAPTION),
    ]
    .spacing(3)
    .into()
}

/// 读面正文（ADR-091）：Events 用可点击行＋详情；Spec 用只读正文＋门禁摘要。
pub(crate) fn read_detail_body(state: &State) -> Element<'_, Message> {
    let main = match state.view {
        ViewId::Events => events_body(state),
        _ => read_body(state, false),
    };
    column![main, detail_panel(state)].spacing(SPF_2).into()
}

/// 对话视图（ADR-056）：剖面 + 提示词 + 发送/取消 + 最近结果。
/// 文件候选面板（ADR-102“@ 文件”）：过滤框 + 有界候选列表，点击插入提示词。
pub(crate) fn file_picker_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let (query, hits) = state.file_picker.clone().unwrap_or_default();
    let input = text_input(state.texts.resolve("gui.file.filter"), query.as_str())
        .on_input(Message::FileQueryChanged)
        .padding([SP_1_5, SP_2])
        .width(Length::Fill)
        .style(move |_theme, status| field_style(theme, status));
    let mut list = column![].spacing(SPF_0_5);
    if hits.is_empty() {
        list = list.push(colored_line(
            state.texts.resolve("gui.file.empty"),
            false,
            FONT_SM,
            control_colors(theme).subtle,
        ));
    }
    for hit in hits {
        let label = hit.clone();
        list = list.push(
            button(rich_line(&label, true, FONT_SM))
                .on_press(Message::InsertFile(hit))
                .width(Length::Fill)
                .padding([3, SP_2])
                .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status)),
        );
    }
    let close = button(rich_line(
        state.texts.resolve("gui.op.cancel"),
        false,
        FONT_SM,
    ))
    .on_press(Message::CloseFilePicker)
    .padding([SP_1, SP_2_5])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    container(
        column![
            row![container(input).width(Length::Fill), close]
                .spacing(SPF_1_5)
                .align_y(iced::Alignment::Center),
            scrollable(list).height(Length::Fixed(170.0)),
        ]
        .spacing(SPF_1_5),
    )
    .padding(SP_2_5)
    .width(Length::Fill)
    .style(move |_theme| card_style(theme))
    .into()
}

/// 附件类别的短标签（T463／FR-833）：类别名走文本层，十六套目录同键。
/// 把工作区相对路径加入 Composer 附件（选择面板与拖拽共用，T463／FR-833）。
///
/// 同路径去重、数量上限拒绝（反馈带实际上限）、类别按 `media::classify_attachment`
/// 判定；三者与既有选择面板口径一致，不因入口不同而分叉。
pub(crate) fn push_composer_attachment(state: &mut State, path: String) {
    if state
        .attachments
        .iter()
        .any(|item| item.name.as_str() == path.as_str())
    {
        state.attachment_feedback = None;
        return;
    }
    if state.attachments.len() >= whcode_app::media::MAX_ATTACHMENTS {
        let max = whcode_app::media::MAX_ATTACHMENTS.to_string();
        state.attachment_feedback = Some(
            state
                .texts
                .resolve_fmt("gui.attachment.limit", &[("max", &max)]),
        );
        return;
    }
    let kind = whcode_app::media::classify_attachment(&path, None, &[]);
    state
        .attachments
        .push(ComposerAttachment { name: path, kind });
    state.attachment_feedback = None;
}

pub(crate) fn attachment_kind_label(
    texts: &whcode_domain::i18n::I18n,
    kind: whcode_app::media::AttachmentKind,
) -> &str {
    use whcode_app::media::AttachmentKind;
    let key = match kind {
        AttachmentKind::Image(_) => "gui.attachment.kind_image",
        AttachmentKind::Text => "gui.attachment.kind_text",
        AttachmentKind::Pdf => "gui.attachment.kind_pdf",
        AttachmentKind::Video => "gui.attachment.kind_video",
        AttachmentKind::Office => "gui.attachment.kind_office",
        AttachmentKind::Other => "gui.attachment.kind_other",
    };
    texts.resolve(key)
}

/// 附件选择面板（T463／FR-833）：与 `@ 文件` 同源的 `FileIndex` 候选；选中即加入附件，
/// 分类由 `whcode_app::media::classify_attachment` 判定，数量上限由 `MAX_ATTACHMENTS` 拒绝。
pub(crate) fn attachment_picker_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let (query, hits) = state.attachment_picker.clone().unwrap_or_default();
    let input = text_input(state.texts.resolve("gui.file.filter"), query.as_str())
        .on_input(Message::AttachmentQueryChanged)
        .padding([SP_1_5, SP_2])
        .width(Length::Fill)
        .style(move |_theme, status| field_style(theme, status));
    let mut list = column![].spacing(SPF_0_5);
    if hits.is_empty() {
        list = list.push(colored_line(
            state.texts.resolve("gui.file.empty"),
            false,
            FONT_SM,
            control_colors(theme).subtle,
        ));
    }
    for hit in hits {
        let label = hit.clone();
        list = list.push(
            button(rich_line(&label, true, FONT_SM))
                .on_press(Message::AttachmentAdd(hit))
                .width(Length::Fill)
                .padding([3, SP_2])
                .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status)),
        );
    }
    let close = button(rich_line(
        state.texts.resolve("gui.op.cancel"),
        false,
        FONT_SM,
    ))
    .on_press(Message::CloseAttachmentPicker)
    .padding([SP_1, SP_2_5])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let header: Vec<Element<'_, Message>> = vec![
        colored_line(
            state.texts.resolve("gui.attachment.title"),
            false,
            FONT_SM,
            control_colors(theme).subtle,
        ),
        container(column![]).width(Length::Fill).into(),
        close.into(),
    ];
    let header = row(header)
        .spacing(SPF_1_5)
        .align_y(iced::Alignment::Center);
    container(
        column![header, input, scrollable(list).height(Length::Fixed(170.0))].spacing(SPF_1_5),
    )
    .padding(SP_2_5)
    .width(Length::Fill)
    .style(move |_theme| card_style(theme))
    .into()
}
/// 文件只读预览面板（T446／FR-817）：标题＋路径＋截断／错误行＋有界正文。
///
/// GUI 不读文件系统：内容由装配根 [`FilePreviewer`] 校验后给出；本面板只渲染，
/// 行数封顶 [`PREVIEW_RENDER_LINES`]，超出以省略行标注（不伪造完整内容）。
pub(crate) fn preview_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let close = button(rich_line(
        state.texts.resolve("gui.op.cancel"),
        false,
        FONT_SM,
    ))
    .on_press(Message::ClosePreview)
    .padding([SP_1, SP_2_5])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let mut head: Vec<Element<'_, Message>> = vec![rich_line(
        state.texts.resolve("gui.preview.title"),
        false,
        FONT_LG,
    )];
    if let Some(preview) = &state.preview {
        head.push(colored_line(&preview.path, false, FONT_XS, subtle));
    }
    head.push(container(column![]).width(Length::Fill).into());
    head.push(close.into());
    let mut body =
        column![row(head).spacing(SPF_1_5).align_y(iced::Alignment::Center)].spacing(SPF_1_5);
    if let Some(status) = state.preview_status.as_deref() {
        body = body.push(colored_line(status, false, FONT_SM, theme.colors().1));
    }
    if let Some(preview) = &state.preview {
        if preview.truncated {
            body = body.push(colored_line(
                &state.texts.resolve_fmt(
                    "gui.preview.truncated",
                    &[("limit", &PREVIEW_MAX_BYTES.to_string())],
                ),
                false,
                FONT_XS,
                subtle,
            ));
        }
        match preview.kind {
            PreviewKind::Text => {
                let lines: Vec<Element<'_, Message>> = preview
                    .content
                    .lines()
                    .take(PREVIEW_RENDER_LINES)
                    .map(|line| colored_line(line, true, FONT_SM, theme.colors().1))
                    .collect();
                body = body
                    .push(scrollable(column(lines).spacing(SPF_0_5)).height(Length::Fixed(240.0)));
            }
            // 二进制（图片/文档）：不内嵌渲染（ADR-026），给出提示与“系统打开”入口。
            PreviewKind::Image | PreviewKind::Document => {
                let hint_key = match preview.kind {
                    PreviewKind::Image => "gui.preview.kind_image",
                    PreviewKind::Document => "gui.preview.kind_document",
                    PreviewKind::Text => unreachable!("Text 已单独处理"),
                };
                body = body.push(colored_line(
                    state.texts.resolve(hint_key),
                    false,
                    FONT_SM,
                    theme.colors().1,
                ));
                body = body.push(
                    button(rich_line(
                        state.texts.resolve("gui.preview.open"),
                        false,
                        FONT_SM,
                    ))
                    .on_press(Message::PreviewOpen)
                    .padding([SP_1, SP_2_5])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Secondary, status)
                    }),
                );
            }
        }
    }
    container(body)
        .padding(SP_2_5)
        .width(Length::Fill)
        .style(move |_theme| card_style(theme))
        .into()
}

/// 添加模型表单（ADR-102）：名称／协议／端点／模型标识／密钥变量名，保存写
/// `profiles.json`（由装配根的 [`ModelEditor`] 落盘，GUI 自身不触文件系统）。
pub(crate) fn model_form_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let draft = state.model_form.clone().unwrap_or_default();
    let field = |placeholder: &str, value: &str, kind: ModelField| {
        text_input(placeholder, value)
            .on_input(move |text| Message::ModelFieldChanged(kind, text))
            .padding([SP_1_5, SP_2])
            .width(Length::Fill)
            .style(move |_theme, status| field_style(theme, status))
    };
    let protocol_options: Vec<String> = MODEL_PROTOCOLS
        .iter()
        .map(|item| (*item).to_string())
        .collect();
    let protocol = pick_list(
        protocol_options,
        Some(draft.protocol.clone()),
        Message::ModelProtocolChanged,
    )
    .padding([SP_1, SP_2])
    .text_size(FONT_SM)
    .width(Length::Fixed(130.0));
    let save = button(rich_line(
        state.texts.resolve("gui.model.save"),
        false,
        FONT_CAPTION,
    ))
    .on_press(Message::SaveModel)
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Primary, status));
    let cancel = button(rich_line(
        state.texts.resolve("gui.op.cancel"),
        false,
        FONT_CAPTION,
    ))
    .on_press(Message::CloseModelForm)
    .padding([SP_1_5, SP_3])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let mut body = column![
        rich_line(state.texts.resolve("gui.model.add"), false, FONT_BASE),
        row(mirrored_order(
            is_rtl_locale(&state.texts.locale),
            vec![
                field(
                    state.texts.resolve("gui.model.name"),
                    draft.name.as_str(),
                    ModelField::Name,
                )
                .into(),
                protocol.into(),
            ],
        ))
        .spacing(SPF_1_5),
        row(mirrored_order(
            is_rtl_locale(&state.texts.locale),
            vec![
                field(
                    state.texts.resolve("gui.model.base_url"),
                    draft.base_url.as_str(),
                    ModelField::BaseUrl,
                )
                .into(),
                field(
                    state.texts.resolve("gui.model.model_id"),
                    draft.model.as_str(),
                    ModelField::Model,
                )
                .into(),
            ],
        ))
        .spacing(SPF_1_5),
        field(
            state.texts.resolve("gui.model.credential"),
            draft.credential_env.as_str(),
            ModelField::Credential,
        ),
        row(mirrored_order(
            is_rtl_locale(&state.texts.locale),
            vec![save.into(), cancel.into()],
        ))
        .spacing(SPF_1_5),
    ]
    .spacing(SPF_1_5);
    if let Some(status) = state.model_form_status.as_deref() {
        body = body.push(colored_line(
            status,
            false,
            FONT_SM,
            control_colors(theme).subtle,
        ));
    }
    container(body)
        .padding(SP_3)
        .width(Length::Fill)
        .style(move |_theme| card_style(theme))
        .into()
}

/// 工作区顶栏状态行（T465／FR-835）：路径、分支与变更计数；非 Git 与失败都显式。
///
/// 只消费执行器返回的快照（不触库、不执行命令）；刷新是显式按钮，无定时器。
pub(crate) fn workspace_bar(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let refresh = button(rich_line(
        state.texts.resolve("gui.workspace.refresh"),
        false,
        FONT_XS,
    ))
    .on_press(Message::WorkspaceStatusRefresh)
    .padding([SP_0_5, SP_1_5])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));

    let label = match (
        state.workspace_status.as_ref(),
        state.workspace_status_error.as_deref(),
    ) {
        (Some(view), _) if !view.is_repository => state.texts.resolve_fmt(
            "gui.workspace.not_repo",
            &[("path", &short_path(&view.root))],
        ),
        (Some(view), _) => {
            let branch = view.branch.as_deref().map_or_else(
                || state.texts.resolve("gui.workspace.detached").to_string(),
                str::to_string,
            );
            state.texts.resolve_fmt(
                "gui.workspace.summary",
                &[
                    ("path", &short_path(&view.root)),
                    ("branch", &branch),
                    ("changed", &view.changed().to_string()),
                    ("staged", &view.staged.to_string()),
                    ("unstaged", &view.unstaged.to_string()),
                    ("untracked", &view.untracked.to_string()),
                ],
            )
        }
        (None, Some(error)) => state
            .texts
            .resolve_fmt("gui.workspace.error", &[("error", error)]),
        (None, None) => state.texts.resolve("gui.workspace.unavailable").to_string(),
    };
    let git = button(rich_line(
        state.texts.resolve("gui.git.title"),
        false,
        FONT_XS,
    ))
    .on_press(Message::GitToggle)
    .padding([SP_0_5, SP_1_5])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    row![
        container(colored_line(&label, false, FONT_XS, subtle)).width(Length::Fill),
        refresh,
        git,
    ]
    .spacing(SPF_1)
    .align_y(iced::Alignment::Center)
    .into()
}

/// 顶部 Git 浮层（T465 续）：列 porcelain 变更条目（≤12 行＋其余计数），只读。
///
/// 不执行暂存／提交等写操作（登记为未取得）；条目路径来自有界解析，不在日志或事件中落盘。
pub(crate) fn git_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let close = button(colored_line("×", false, FONT_SM, subtle))
        .on_press(Message::GitClose)
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let mut body = column![
        row![
            rich_line(state.texts.resolve("gui.git.title"), false, FONT_BASE),
            container(close)
                .width(Length::Fill)
                .align_x(iced::alignment::Horizontal::Right),
        ]
        .align_y(iced::Alignment::Center),
    ]
    .spacing(SPF_0_5);

    match (
        state.workspace_status.as_ref(),
        state.workspace_status_error.as_deref(),
    ) {
        (Some(view), _) if !view.is_repository => {
            body = body.push(colored_line(
                state.texts.resolve("gui.git.not_repo"),
                false,
                FONT_XS,
                subtle,
            ));
        }
        (Some(view), _) => {
            if view.entries.is_empty() {
                body = body.push(colored_line(
                    state.texts.resolve("gui.git.empty"),
                    false,
                    FONT_XS,
                    subtle,
                ));
            } else {
                const MAX_GIT_ROWS: usize = 12;
                for entry in view.entries.iter().take(MAX_GIT_ROWS) {
                    let mut line = format!("{}  {}", entry.code(), entry.path);
                    if entry.conflicted {
                        line.push_str(" · ");
                        line.push_str(state.texts.resolve("gui.git.conflicted"));
                    }
                    if let Some(orig) = entry.orig_path.as_deref() {
                        line.push_str(" ← ");
                        line.push_str(orig);
                    }
                    let mut row_items: Vec<Element<'_, Message>> =
                        vec![rich_line(&line, false, FONT_XS)];
                    // 暂存写面（T465／FR-835）：有索引变化给“取消暂存”，否则给“暂存”；
                    // 冲突条目不提供单边动作（需先解决冲突）。
                    if !entry.conflicted {
                        let staged = entry.index != '.' && entry.index != '?';
                        let key = if staged {
                            "gui.git.unstage"
                        } else {
                            "gui.git.stage"
                        };
                        row_items.push(
                            button(rich_line(state.texts.resolve(key), false, FONT_XS))
                                .on_press(Message::GitStageToggle {
                                    path: entry.path.clone(),
                                    stage: !staged,
                                })
                                .padding([SP_0_5, SP_1])
                                .style(move |_theme, status| {
                                    control_button_style(theme, Emphasis::Ghost, status)
                                })
                                .into(),
                        );
                    }
                    body = body.push(
                        row(row_items)
                            .spacing(SPF_1)
                            .align_y(iced::Alignment::Center),
                    );
                }
                let rest = view.entries.len().saturating_sub(MAX_GIT_ROWS);
                if rest > 0 {
                    let count = rest.to_string();
                    body = body.push(colored_line(
                        &state.texts.resolve_fmt("gui.git.more", &[("n", &count)]),
                        false,
                        FONT_XS,
                        subtle,
                    ));
                }
            }
        }
        (None, Some(error)) => {
            body = body.push(colored_line(error, false, FONT_XS, subtle));
        }
        (None, None) => {
            body = body.push(colored_line(
                state.texts.resolve("gui.git.unavailable"),
                false,
                FONT_XS,
                subtle,
            ));
        }
    }
    // 提交写面（T465／FR-835）：输入→校验确认→提交；确认态与输入分离，改输入即撤销确认。
    body = body.push(
        text_input(
            state.texts.resolve("gui.git.commit_placeholder"),
            &state.git_commit_message,
        )
        .on_input(Message::GitCommitInputChanged)
        .padding([SP_1, SP_2])
        .size(scaled_size(FONT_XS)),
    );
    if let Some(message) = state.git_commit_confirm.as_deref() {
        body = body.push(colored_line(
            &state
                .texts
                .resolve_fmt("gui.git.commit_confirm", &[("message", message)]),
            false,
            FONT_XS,
            subtle,
        ));
        let confirm = button(rich_line(
            state.texts.resolve("gui.git.commit"),
            false,
            FONT_XS,
        ))
        .on_press(Message::GitCommitConfirm)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
        let cancel = button(rich_line(
            state.texts.resolve("gui.share.cancel"),
            false,
            FONT_XS,
        ))
        .on_press(Message::GitCommitCancel)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(row![confirm, cancel].spacing(SPF_1));
    } else {
        body = body.push(
            button(rich_line(
                state.texts.resolve("gui.git.commit"),
                false,
                FONT_XS,
            ))
            .on_press(Message::GitCommitPrepare)
            .padding([SP_1, SP_2])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status)),
        );
    }
    if let Some(status) = state.git_write_status.as_deref() {
        body = body.push(colored_line(status, false, FONT_XS, subtle));
    }
    container(body)
        .padding(SP_2)
        .width(Length::Fill)
        .style(move |_theme| card_style(theme))
        .into()
}

/// 自绘窗控三按钮（z.M.074／ADR-146 D1／D3）：最小化、最大化／还原、关闭。
///
/// 与 [`caption_menu_button`] 共用 [`CAPTION_BUTTON_WIDTH`]／[`CAPTION_BUTTON_HEIGHT`] 与同一
/// 消息路径（`WindowMinimize`／`WindowToggleMaximize`／`WindowControlsClose`），位于贴边
/// 窗控条中主菜单按钮右侧；macOS 系统窗控不调用本函数（`Chrome::shows_window_controls`
/// 为假）。
pub(crate) fn window_control_buttons(state: &State) -> Vec<Element<'_, Message>> {
    let theme = state.theme;
    let control = |label: &'static str, message: Message| -> Element<'_, Message> {
        button(
            container(colored_line(
                label,
                false,
                FONT_SM,
                control_colors(theme).text,
            ))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::Alignment::Center),
        )
        .on_press(message)
        .width(Length::Fixed(CAPTION_BUTTON_WIDTH))
        .height(Length::Fixed(CAPTION_BUTTON_HEIGHT))
        .padding(Padding::ZERO)
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
        .into()
    };
    vec![
        control("–", Message::WindowMinimize),
        control("□", Message::WindowToggleMaximize),
        control("×", Message::WindowControlsClose),
    ]
}

/// 无边框窗口顶缘拖动带高度：外层容器内边距（`SP_2`）＋内容面板上内边距（`SP_5`）。
///
/// 与 [`CAPTION_BUTTON_HEIGHT`] 一致：窗口最上方这 32px 是容器与卡片留白，窗控条贴其上缘
/// 且不压住任何工作区内容；不铺拖动带时用户在窗口顶缘按下不会触发拖动（ADR-146 D2）。
pub(crate) const TOP_DRAG_STRIP_HEIGHT: f32 = (SP_2 + SP_5) as f32;

/// 无边框窗口顶缘拖动带（z.M.074／ADR-146 D2）：贴窗口上缘的透明 `mouse_area`。
///
/// 只覆盖顶栏之上的留白高度（[`TOP_DRAG_STRIP_HEIGHT`]），不进入工作区状态行与标题行；
/// 叠在内容之上、窗控条与八向缩放带之下（缩放带优先级更高）。右键呼出系统窗口菜单。
pub(crate) fn window_drag_strip() -> Element<'static, Message> {
    let strip = container(column![])
        .width(Length::Fill)
        .height(Length::Fixed(TOP_DRAG_STRIP_HEIGHT));
    container(
        mouse_area(strip)
            .on_press(Message::WindowDrag)
            .on_right_press(Message::WindowSystemMenu),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_y(iced::Alignment::Start)
    .into()
}

/// 无边框窗口贴边窗控条（z.M.074／ADR-146 D1／D3）：紧贴窗口上缘与右缘，高度
/// [`CAPTION_BUTTON_HEIGHT`]，不压住内容面板（内容面板上内边距为 `SP_2 + SP_5`）。
///
/// 顺序为“主菜单、最小化、最大化／还原、关闭”，主菜单按钮紧贴自绘窗控左侧；透明容器只在
/// 按钮命中区接收事件，其余顶缘留给 [`window_drag_strip`] 拖动（缩放带仍在最上层）。
pub(crate) fn window_caption_bar(state: &State) -> Element<'_, Message> {
    let mut buttons: Vec<Element<'_, Message>> = vec![caption_menu_button(state)];
    buttons.extend(window_control_buttons(state));
    container(row(buttons).spacing(SPF_0_5))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .align_y(iced::alignment::Vertical::Top)
        .into()
}

/// 主视图 48px 顶栏（T479／FR-849）：面包屑在左、按钮区在右；按钮区不参与拖动。
///
/// 与上游一致：自动化与插件市场两个主视图共用这条顶栏，且不渲染工作区顶栏。
/// z.M.074／ADR-146 D1—D5：无边框窗口（`Inline` 窗控）下同一顶栏渲染三按钮与拖动区，
/// 主菜单按钮位于自绘窗控左侧；内容面板外沿圆角按 `content_corner_radius` 取值；
/// 标题栏右键呼出系统窗口菜单（`Message::WindowSystemMenu`）。
pub(crate) fn main_view_header(state: &State, aux: main_window::AuxView) -> Element<'_, Message> {
    let theme = state.theme;
    let chrome = state.main_chrome;
    let subtle = control_colors(theme).subtle;
    let radius = main_window::content_corner_radius(chrome);
    // 侧栏收起时左侧让出左上角浮层；展开时面包屑紧贴内容区左缘。
    let leading = main_window::leading_inset(chrome.sidebar_collapsed);

    let breadcrumb = container(
        button(rich_line(
            state.texts.resolve(aux.title_key()),
            false,
            FONT_SM,
        ))
        .on_press(Message::CloseAux)
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status)),
    )
    .padding(Padding::ZERO.left(leading));

    // 拖动区只在无边框窗口（内联窗控）时需要；按钮区永远在它之外。
    let drag: Element<'_, Message> = if chrome.shows_window_controls() {
        mouse_area(
            container(colored_line("", false, FONT_XS, subtle))
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .on_press(Message::WindowDrag)
        .on_right_press(Message::WindowSystemMenu)
        .into()
    } else {
        container("")
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    };

    let mut buttons: Vec<Element<'_, Message>> = Vec::new();
    if chrome.shows_help() {
        buttons.push(
            button(colored_line(
                "?",
                false,
                FONT_SM,
                control_colors(theme).text,
            ))
            .on_press(Message::AuxHelpToggle)
            .padding([SP_1, SP_2])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
            .into(),
        );
    }
    // z.M.074／ADR-146 D3：无边框窗控与菜单按钮统一在窗口贴边窗控条渲染（window_caption_bar），
    // 本行不重复；macOS 系统窗控下仍在主视图顶栏保留主菜单入口。
    if !chrome.shows_window_controls() {
        buttons.push(caption_menu_button(state));
    }

    let header = container(
        row![
            breadcrumb,
            drag,
            row(buttons)
                .spacing(SPF_0_5)
                .align_y(iced::Alignment::Center),
        ]
        .align_y(iced::Alignment::Center),
    )
    .padding([SP_0_5, SP_1])
    .height(Length::Fixed(main_window::HEADER_HEIGHT))
    .width(Length::Fill)
    .style(move |_theme| card_style_radius(theme, radius));

    let header: Element<'_, Message> = if chrome.shows_window_controls() {
        mouse_area(header)
            .on_right_press(Message::WindowSystemMenu)
            .into()
    } else {
        header.into()
    };

    if state.aux_help {
        column![
            header,
            colored_line(
                state.texts.resolve("gui.main_view.help.hint"),
                false,
                FONT_CAPTION,
                subtle,
            ),
        ]
        .spacing(SPF_1)
        .into()
    } else {
        header
    }
}

/// 新任务草稿态轻量拖拽顶栏（z.M.074／ADR-146 D3）：48px，只含拖动区；无边框窗口的
/// 主菜单与自绘窗控统一在贴边窗控条渲染，macOS 保留主菜单入口，不渲染工作区完整顶栏内容。
pub(crate) fn draft_drag_bar(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let chrome = state.main_chrome;
    let subtle = control_colors(theme).subtle;
    let radius = main_window::content_corner_radius(chrome);
    let leading = main_window::leading_inset(chrome.sidebar_collapsed);
    let drag: Element<'_, Message> = if chrome.shows_window_controls() {
        mouse_area(
            container(colored_line("", false, FONT_XS, subtle))
                .width(Length::Fill)
                .height(Length::Fill),
        )
        .on_press(Message::WindowDrag)
        .on_right_press(Message::WindowSystemMenu)
        .into()
    } else {
        container("")
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    };
    let mut buttons: Vec<Element<'_, Message>> = Vec::new();
    if !chrome.shows_window_controls() {
        buttons.push(caption_menu_button(state));
    }
    container(
        row![
            container("")
                .width(Length::Fixed(leading))
                .height(Length::Fill),
            drag,
            row(buttons)
                .spacing(SPF_0_5)
                .align_y(iced::Alignment::Center),
        ]
        .align_y(iced::Alignment::Center),
    )
    .padding([SP_0_5, SP_1])
    .height(Length::Fixed(main_window::HEADER_HEIGHT))
    .width(Length::Fill)
    .style(move |_theme| card_style_radius(theme, radius))
    .into()
}

/// 无边框窗口缩放带宽度（ADR-146 D2：边缘 4—8 px）。
pub(crate) const RESIZE_BAND: f32 = 6.0;

/// 无边框窗口八向缩放带（z.M.074／ADR-146 D2）。
///
/// 四缘与四角各一条 `mouse_area`：按下发 `Message::WindowResizeStart(Direction)`，
/// 释放发 `Message::WindowResizeEnd`；中间区域不拦截事件（事件透传到底层内容）。
pub(crate) fn resize_bands() -> Element<'static, Message> {
    use iced::mouse::Interaction;
    use iced::window::Direction;

    let band = |direction: Direction,
                interaction: Interaction,
                width: Length,
                height: Length|
     -> Element<'static, Message> {
        mouse_area(container(column![]).width(width).height(height))
            .on_press(Message::WindowResizeStart(direction))
            .on_release(Message::WindowResizeEnd)
            .interaction(interaction)
            .into()
    };
    let edge = Length::Fixed(RESIZE_BAND);
    let fill = Length::Fill;
    let row_of =
        |left: Element<'static, Message>,
         middle: Element<'static, Message>,
         right: Element<'static, Message>,
         height: Length| { row![left, middle, right].width(Length::Fill).height(height) };
    let spacer = || {
        container(column![])
            .width(Length::Fill)
            .height(Length::Fill)
    };
    // 右上角 CAPTION_CLUSTER_WIDTH × CAPTION_BUTTON_HEIGHT 由贴边窗控条占用：
    // 顶边缩放带让出该区域（不画东北角带），右边缩放带从窗控条下方开始，避免抢按钮点击。
    let caption_top = container(column![])
        .width(Length::Fixed(CAPTION_CLUSTER_WIDTH))
        .height(Length::Fixed(RESIZE_BAND));
    let east_below_caption = column![
        container(column![])
            .width(Length::Fill)
            .height(Length::Fixed(CAPTION_BUTTON_HEIGHT - RESIZE_BAND)),
        band(
            Direction::East,
            Interaction::ResizingHorizontally,
            edge,
            fill
        ),
    ]
    .width(edge)
    .height(Length::Fill);
    column![
        row![
            band(
                Direction::NorthWest,
                Interaction::ResizingDiagonallyDown,
                edge,
                edge
            ),
            band(
                Direction::North,
                Interaction::ResizingVertically,
                fill,
                edge
            ),
            caption_top,
        ]
        .width(Length::Fill)
        .height(Length::Fixed(RESIZE_BAND)),
        row![
            band(
                Direction::West,
                Interaction::ResizingHorizontally,
                edge,
                fill
            ),
            spacer(),
            east_below_caption,
        ]
        .width(Length::Fill)
        .height(Length::Fill),
        row_of(
            band(
                Direction::SouthWest,
                Interaction::ResizingDiagonallyUp,
                edge,
                edge
            ),
            band(
                Direction::South,
                Interaction::ResizingVertically,
                fill,
                edge
            ),
            band(
                Direction::SouthEast,
                Interaction::ResizingDiagonallyDown,
                edge,
                edge
            ),
            Length::Fixed(RESIZE_BAND),
        ),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// 辅助主视图正文（T479）：自动化复用既有只读任务快照；插件市场显式未接入。
pub(crate) fn aux_body(state: &State, aux: main_window::AuxView) -> Element<'_, Message> {
    match aux {
        main_window::AuxView::Automations => automation_main_view(state),
        main_window::AuxView::Marketplace => marketplace_main_view(state),
    }
}

/// 自动化主视图：与设置面板同源的只读任务列表（不调度、不 tick、无执行按钮）。
pub(crate) fn automation_main_view(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let refresh = button(rich_line(
        state.texts.resolve("gui.settings.automation.refresh"),
        false,
        FONT_XS,
    ))
    .on_press(Message::AutomationRefresh)
    .padding([SP_1, SP_2])
    .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));

    let mut body = column![
        rich_line(state.texts.resolve("gui.aux.automations"), false, FONT_LG),
        refresh,
    ]
    .spacing(SPF_1_5);
    if let Some(status) = state.automation_status.as_deref() {
        body = body.push(colored_line(status, false, FONT_XS, subtle));
    }
    match state.automation_tasks.as_deref() {
        Some(rows) if !rows.is_empty() => {
            for row in rows.iter().take(MAX_AUTOMATION_ROWS) {
                let state_label = state.texts.resolve(if row.enabled {
                    "gui.settings.automation.enabled"
                } else {
                    "gui.settings.automation.disabled"
                });
                let interval_ms = row.interval_ms.to_string();
                let interval = state
                    .texts
                    .resolve_fmt("gui.settings.automation.interval", &[("ms", &interval_ms)]);
                let mut line = format!("{} · {} · {}", row.id, state_label, interval);
                if row.idle_only {
                    line.push_str(" · ");
                    line.push_str(state.texts.resolve("gui.settings.automation.idle_only"));
                }
                body = body.push(rich_line(&line, false, FONT_XS));
            }
            body = body.push(colored_line(
                state.texts.resolve("gui.settings.automation.hint"),
                false,
                FONT_CAPTION,
                subtle,
            ));
        }
        Some(_) => {
            body = body.push(colored_line(
                state.texts.resolve("gui.settings.automation.empty"),
                false,
                FONT_CAPTION,
                subtle,
            ))
        }
        None => {
            body = body.push(colored_line(
                state.texts.resolve("gui.marketplace.unavailable"),
                false,
                FONT_CAPTION,
                subtle,
            ))
        }
    }
    scrollable(body)
        .style(move |_, _| state.theme.scrollbar())
        .height(Length::Fill)
        .into()
}

/// 插件市场主视图：数据源尚未接入，显式说明而不是伪造列表。
pub(crate) fn marketplace_main_view(state: &State) -> Element<'_, Message> {
    let subtle = control_colors(state.theme).subtle;
    column![
        rich_line(state.texts.resolve("gui.aux.marketplace"), false, FONT_LG),
        colored_line(
            state.texts.resolve("gui.marketplace.unavailable"),
            false,
            FONT_CAPTION,
            subtle,
        ),
    ]
    .spacing(SPF_1_5)
    .into()
}

/// 分享预检与确认面板（T474／FR-844）：先预览材料与降级，再凭令牌导出。
///
/// 取消不生成包；导出路径固定在工作区内，由装配根拒绝越界与覆盖。
pub(crate) fn share_panel(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let close = button(colored_line("×", false, FONT_SM, subtle))
        .on_press(Message::ShareCancel)
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    let mut body = column![
        row![
            rich_line(state.texts.resolve("gui.share.title"), false, FONT_BASE),
            container(close)
                .width(Length::Fill)
                .align_x(iced::alignment::Horizontal::Right),
        ]
        .align_y(iced::Alignment::Center),
    ]
    .spacing(SPF_0_5);

    if let Some(plan) = state.share_plan.as_ref() {
        let events = plan.events.to_string();
        let tasks = plan.tasks.to_string();
        body = body.push(colored_line(
            &state.texts.resolve_fmt(
                "gui.share.materials",
                &[("events", &events), ("tasks", &tasks)],
            ),
            false,
            FONT_XS,
            subtle,
        ));
        if plan.truncated {
            body = body.push(colored_line(
                state.texts.resolve("gui.share.truncated"),
                false,
                FONT_XS,
                subtle,
            ));
        }
        let degraded = plan.degraded.total();
        if degraded > 0 {
            let count = degraded.to_string();
            body = body.push(colored_line(
                &state
                    .texts
                    .resolve_fmt("gui.share.degraded", &[("n", &count)]),
                false,
                FONT_XS,
                subtle,
            ));
        }
        let confirm = button(rich_line(
            state.texts.resolve("gui.share.confirm"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ShareConfirm)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
        let cancel = button(rich_line(
            state.texts.resolve("gui.share.cancel"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ShareCancel)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(row![confirm, cancel].spacing(SPF_1));
    }
    // 撤销（T474）：已导出包可两段式删除；预检显示将删除字节数，确认才删除。
    if let Some(plan) = state.share_revoke.as_ref() {
        let bytes = plan.bytes.to_string();
        body = body.push(colored_line(
            &state
                .texts
                .resolve_fmt("gui.share.revoke_materials", &[("bytes", &bytes)]),
            false,
            FONT_XS,
            subtle,
        ));
        let confirm = button(rich_line(
            state.texts.resolve("gui.share.revoke_confirm"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ShareRevokeConfirm)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Secondary, status));
        let cancel = button(rich_line(
            state.texts.resolve("gui.share.cancel"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ShareRevokeCancel)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(row![confirm, cancel].spacing(SPF_1));
    } else if state.share_plan.is_none() && state.share_last_out.is_some() {
        let revoke = button(rich_line(
            state.texts.resolve("gui.share.revoke"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ShareRevokeStart)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(revoke);
    }
    if let Some(status) = state.share_status.as_deref() {
        body = body.push(colored_line(status, false, FONT_XS, subtle));
    }
    container(body)
        .padding(SP_2)
        .width(Length::Fill)
        .style(move |_theme| card_style(theme))
        .into()
}

/// 任务／项目二级顶栏（T465）：项目名 › 当前视图；点项目名返回会话列表。
/// 二级顶栏三段文本（任务名 · 项目名 · 视图名），与 [`project_subheader`] 同源。
///
/// 上游工作区头规（`docs/ui/workspace-header-structure.md`）：任务名作主标题、
/// 项目名作次级信息。WHCode 把“任务”映射为当前选中会话（`current_session_title`）、
/// “项目”映射为工作区（`workspace_name`）；无选中会话时任务名回落到新会话占位。
pub(crate) fn project_subheader_text(state: &State) -> (String, String, String) {
    (
        state.current_session_title(),
        state.workspace_name.clone(),
        state.texts.resolve(state.view.title_key()).to_string(),
    )
}

///
/// 只在选中会话且设置面板关闭时出现（与诊断标签同一条件），不占未选会话时的空间。
pub(crate) fn project_subheader(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let subtle = control_colors(theme).subtle;
    let (task, project, view) = project_subheader_text(state);
    let project_button = button(colored_line(&project, false, FONT_SM, subtle))
        .on_press(Message::BackToProject)
        .padding([SP_0_5, SP_1])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
    row![
        colored_line(&task, false, FONT_SM, subtle),
        colored_line("·", false, FONT_SM, subtle),
        project_button,
        colored_line("›", false, FONT_SM, subtle),
        colored_line(&view, false, FONT_SM, subtle),
    ]
    .spacing(SPF_0_5)
    .align_y(iced::Alignment::Center)
    .into()
}

/// 路径展示截断（保留尾部；只影响显示，不改变任何判定）。
pub(crate) fn short_path(path: &str) -> String {
    const MAX_CHARS: usize = 80;
    let count = path.chars().count();
    if count <= MAX_CHARS {
        path.to_string()
    } else {
        let tail: String = path.chars().skip(count - MAX_CHARS).collect();
        format!("…{tail}")
    }
}

/// 设置分区搜索匹配（z.M.088／FR-816）：按本地化区块标题做大小写不敏感子串匹配；
/// 空查询不匹配任何分区（调用方以 [`settings_section_visible`] 决定可见性）。
pub(crate) fn settings_section_matches(
    section: SettingsSection,
    query: &str,
    texts: &I18n,
) -> bool {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return false;
    }
    texts
        .resolve(section.heading_key())
        .to_lowercase()
        .contains(&needle)
}

/// 设置分区可见性（z.M.088）：查询非空时按标题匹配（全局搜索，覆盖当前导航选择）；
/// 查询为空时按二级导航选择（`None` = 全部）。
pub(crate) fn settings_section_visible(state: &State, section: SettingsSection) -> bool {
    if state.settings_filter.trim().is_empty() {
        return state.settings_section.is_none() || state.settings_section == Some(section);
    }
    settings_section_matches(section, &state.settings_filter, &state.texts)
}

/// 设置页二级导航与搜索（z.M.088）：药丸选择分区（全部 + 各分区标题），搜索框按标题过滤。
fn settings_nav(state: &State) -> Element<'_, Message> {
    let theme = state.theme;
    let search = text_input(
        state.texts.resolve("gui.settings.search"),
        state.settings_filter.as_str(),
    )
    .on_input(Message::SettingsFilterChanged)
    .padding([SP_1_5, SP_2])
    .width(Length::Fixed(240.0))
    .style(move |_theme, status| field_style(theme, status));
    let searching = !state.settings_filter.trim().is_empty();
    let mut pills: Vec<Element<'_, Message>> = Vec::new();
    let all_selected = state.settings_section.is_none() && !searching;
    pills.push(
        button(rich_line(
            state.texts.resolve("gui.settings.all"),
            false,
            FONT_XS,
        ))
        .on_press(Message::SettingsSectionPick(None))
        .padding([SP_1, SP_2])
        .style(move |_theme, status| {
            control_button_style(
                theme,
                if all_selected {
                    Emphasis::Secondary
                } else {
                    Emphasis::Ghost
                },
                status,
            )
        })
        .into(),
    );
    for section in SettingsSection::ALL {
        if searching && !settings_section_matches(section, &state.settings_filter, &state.texts) {
            continue;
        }
        let selected = state.settings_section == Some(section);
        pills.push(
            button(rich_line(
                state.texts.resolve(section.heading_key()),
                false,
                FONT_XS,
            ))
            .on_press(Message::SettingsSectionPick(Some(section)))
            .padding([SP_1, SP_2])
            .style(move |_theme, status| {
                control_button_style(
                    theme,
                    if selected {
                        Emphasis::Secondary
                    } else {
                        Emphasis::Ghost
                    },
                    status,
                )
            })
            .into(),
        );
    }
    column![search, row(pills).spacing(SPF_1).wrap()]
        .spacing(SPF_1)
        .into()
}

/// 高级面板（T258／FR-749／750／751）：四段只读信息 + 规则撤销。
///
/// 帧路径只消费 [`PanelsSnapshot`]（准备阶段生成）；不查询、不序列化、不 spawn。
pub(crate) fn panels_panel(state: &State) -> Element<'_, Message> {
    let rtl = is_rtl_locale(&state.texts.locale);
    let empty = || {
        rich_line(
            state.texts.resolve("settings.panels.empty"),
            false,
            FONT_CAPTION,
        )
    };
    let heading = |key: &'static str| rich_line(state.texts.resolve(key), false, FONT_LG);
    let mut body = column![].spacing(SPF_1_5);

    body = body.push(
        button(rich_line(
            state.texts.resolve("settings.panels.refresh"),
            false,
            FONT_CAPTION,
        ))
        .padding([SP_0_5, SP_2])
        .on_press(Message::RefreshPanels),
    );
    if let Some(status) = state.panel_status.as_deref() {
        body = body.push(rich_line(status, false, FONT_CAPTION));
    }

    // 二级导航与设置搜索（z.M.088）：分区选择与标题过滤只改本地界面状态。
    body = body.push(settings_nav(state));

    let theme = state.theme;
    if settings_section_visible(state, SettingsSection::Appearance) {
        // 外观（T445／FR-816）：六套主题直接可选，改动立即持久化；恢复默认可撤销。
        body = body.push(heading("gui.settings.appearance"));
        let mut themes: Vec<Element<'_, Message>> = Vec::new();
        for candidate in [
            GuiTheme::WhcodeNight,
            GuiTheme::WhcodeDay,
            GuiTheme::AmoledNight,
            GuiTheme::TerminalGreen,
            GuiTheme::EinkDay,
            GuiTheme::EinkNight,
        ] {
            let selected = candidate == state.theme;
            themes.push(
                button(rich_line(candidate.name(), false, FONT_XS))
                    .on_press(Message::ThemeSet(candidate))
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(
                            theme,
                            if selected {
                                Emphasis::Secondary
                            } else {
                                Emphasis::Ghost
                            },
                            status,
                        )
                    })
                    .into(),
            );
        }
        themes.push(
            button(rich_line(
                state.texts.resolve("gui.settings.reset"),
                false,
                FONT_XS,
            ))
            .on_press(Message::SettingsReset)
            .padding([SP_1, SP_2])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status))
            .into(),
        );
        body = body.push(row(themes).spacing(SPF_1).wrap());
        if let Some(status) = state.settings_status.as_deref() {
            body = body.push(colored_line(
                status,
                false,
                FONT_XS,
                control_colors(state.theme).subtle,
            ));
        }

        // 字号（T445／FR-816）：减／增按钮（步长 10，夹在 80..=160）与恢复默认，改动经
        // 与主题相同的保存路径落盘。当前为“部分应用”：百分比即时作用到本段预览行，
        // 全局字体缩放需改造全部字号常量，另行推进（注释与报告如实标注，不伪造）。
        body = body.push(heading("gui.settings.font_scale.title"));
        let scale = state.font_scale;
        let font_scale_control = |label: &str, message: Message, emphasis: Emphasis| {
            button(rich_line(label, false, FONT_XS))
                .on_press(message)
                .padding([SP_1, SP_2])
                .style(move |_theme, status| control_button_style(theme, emphasis, status))
        };
        let decrease = font_scale_control(
            state.texts.resolve("gui.settings.font_scale.decrease"),
            Message::FontScaleDecrease,
            Emphasis::Ghost,
        );
        let increase = font_scale_control(
            state.texts.resolve("gui.settings.font_scale.increase"),
            Message::FontScaleIncrease,
            Emphasis::Ghost,
        );
        let reset = font_scale_control(
            state.texts.resolve("gui.settings.font_scale.reset"),
            Message::FontScaleReset,
            Emphasis::Ghost,
        );
        let percent = state.texts.resolve_fmt(
            "gui.settings.font_scale.value",
            &[("percent", &scale.to_string())],
        );
        let preview = colored_line(
            &percent,
            false,
            scaled_font(FONT_SM, scale),
            control_colors(state.theme).text,
        );
        let controls: Vec<Element<'_, Message>> =
            vec![decrease.into(), increase.into(), reset.into(), preview];
        body = body.push(
            row(controls)
                .spacing(SPF_1)
                .align_y(iced::Alignment::Center),
        );
    }

    if settings_section_visible(state, SettingsSection::Providers) {
        // 供应商（T445；z.M.089 两栏布局）：左剖面列表、右模型目录（label + id · 能力徽标）；
        // 选中剖面只切换右侧目录（不改 composer 剖面）；空目录显式。
        body = body.push(heading("gui.settings.providers"));
        let refresh_models = button(rich_line(
            state.texts.resolve("gui.settings.models_refresh"),
            false,
            FONT_XS,
        ))
        .on_press(Message::ShowModels)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(refresh_models);
        if let Some(status) = state.model_status.as_deref() {
            body = body.push(rich_line(status, false, FONT_SM));
        }
        let profiles = state.chat_catalogue_profiles();
        if profiles.is_empty() {
            body = body.push(rich_line(
                state.texts.resolve("gui.settings.providers.empty"),
                false,
                FONT_CAPTION,
            ));
        } else {
            let selected = state
                .settings_provider
                .as_deref()
                .filter(|name| profiles.iter().any(|profile| profile.name == *name))
                .map(str::to_string)
                .unwrap_or_else(|| profiles[0].name.clone());
            let mut left: Vec<Element<'_, Message>> = Vec::new();
            for profile in profiles {
                let active = profile.name == selected;
                left.push(
                    button(rich_line(&profile.name, active, FONT_SM))
                        .on_press(Message::SettingsProviderPick(profile.name.clone()))
                        .width(Length::Fill)
                        .padding([SP_1, SP_2])
                        .style(move |_theme, status| {
                            control_button_style(
                                theme,
                                if active {
                                    Emphasis::Secondary
                                } else {
                                    Emphasis::Ghost
                                },
                                status,
                            )
                        })
                        .into(),
                );
            }
            let left_col: Element<'_, Message> = container(column(left).spacing(SPF_0_5))
                .width(Length::Fixed(180.0))
                .into();
            let mut right: Vec<Element<'_, Message>> = Vec::new();
            if let Some(profile) = profiles.iter().find(|profile| profile.name == selected) {
                if profile.models.is_empty() {
                    right.push(empty());
                } else {
                    for model in profile.models.iter().take(32) {
                        right.push(rich_line(&model.label, true, FONT_SM));
                        let caps = model.capabilities.join(" · ");
                        let meta = if caps.is_empty() {
                            model.id.clone()
                        } else {
                            format!("{} · {caps}", model.id)
                        };
                        right.push(colored_line(
                            &meta,
                            false,
                            FONT_XS,
                            control_colors(theme).subtle,
                        ));
                    }
                }
            }
            let right_col: Element<'_, Message> = container(column(right).spacing(SPF_0_5))
                .width(Length::Fill)
                .into();
            body = body.push(row(vec![left_col, right_col]).spacing(SPF_2));
        }
    }

    if settings_section_visible(state, SettingsSection::Fonts) {
        // 字体（T445）：内置字体安装状态；只读查询，不触发安装。
        body = body.push(heading("gui.settings.fonts"));
        let refresh_fonts = button(rich_line(
            state.texts.resolve("gui.settings.fonts_refresh"),
            false,
            FONT_XS,
        ))
        .on_press(Message::FontsRefresh)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(refresh_fonts);
        if let Some(status) = state.fonts_status.as_deref() {
            body = body.push(colored_line(
                status,
                false,
                FONT_XS,
                control_colors(state.theme).subtle,
            ));
        }
        match state.fonts.as_deref() {
            Some(rows) if !rows.is_empty() => {
                let complete = rows.iter().filter(|row| row.complete).count();
                body = body.push(rich_line(
                    &state.texts.resolve_fmt(
                        "gui.settings.fonts_summary",
                        &[
                            ("complete", &complete.to_string()),
                            ("total", &rows.len().to_string()),
                        ],
                    ),
                    false,
                    FONT_SM,
                ));
                for row in rows.iter().take(8) {
                    let state_label = if row.complete {
                        state.texts.resolve("gui.settings.font_ok")
                    } else {
                        state.texts.resolve("gui.settings.font_missing")
                    };
                    body = body.push(rich_line(
                        &format!("{} · {}", row.family, state_label),
                        false,
                        FONT_XS,
                    ));
                }
            }
            Some(_) | None => body = body.push(empty()),
        }
    }

    if settings_section_visible(state, SettingsSection::Hooks) {
        // Hook（T445／FR-816；“插件／Hook 设置面”登记缺口；T449／FR-820 信任审批）。只读列出
        // 工作区 Hook 与信任态；每行给“信任/撤销”按钮，经由 `HooksSource` 写路径持久化并审计，
        // 不执行 Hook、不注入正文。
        body = body.push(heading("gui.settings.hooks.title"));
        let refresh_hooks = button(rich_line(
            state.texts.resolve("gui.settings.hooks.refresh"),
            false,
            FONT_XS,
        ))
        .on_press(Message::HooksRefresh)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(refresh_hooks);
        if let Some(status) = state.hooks_status.as_deref() {
            body = body.push(colored_line(
                status,
                false,
                FONT_XS,
                control_colors(state.theme).subtle,
            ));
        }
        match state.hooks.as_deref() {
            Some(rows) if !rows.is_empty() => {
                for row in rows.iter().take(MAX_HOOK_ROWS) {
                    let trust = if row.trusted {
                        state.texts.resolve("gui.settings.hooks.trusted")
                    } else {
                        state.texts.resolve("gui.settings.hooks.pending")
                    };
                    // 已信任给“撤销”，待审批给“信任”；变更经 HooksSource 写路径，不在本地伪造。
                    let (action_label, action_msg) = if row.trusted {
                        (
                            state.texts.resolve("gui.settings.hooks.revoke"),
                            Message::HookRevoke(row.id.clone()),
                        )
                    } else {
                        (
                            state.texts.resolve("gui.settings.hooks.trust"),
                            Message::HookTrust(row.id.clone()),
                        )
                    };
                    let action = button(rich_line(action_label, false, FONT_XS))
                        .on_press(action_msg)
                        .padding([SP_1, SP_2])
                        .style(move |_theme, status| {
                            control_button_style(theme, Emphasis::Ghost, status)
                        });
                    body = body.push(
                        row![
                            rich_line(
                                &format!("{} · {} · {}", row.id, row.event, trust),
                                false,
                                FONT_XS,
                            ),
                            action,
                        ]
                        .spacing(SPF_1)
                        .align_y(iced::Alignment::Center),
                    );
                    if row.script_unbound {
                        body = body.push(colored_line(
                            state.texts.resolve("gui.settings.hooks.script_unbound"),
                            false,
                            FONT_CAPTION,
                            control_colors(state.theme).subtle,
                        ));
                    }
                }
                body = body.push(colored_line(
                    state.texts.resolve("gui.settings.hooks.hint"),
                    false,
                    FONT_CAPTION,
                    control_colors(state.theme).subtle,
                ));
            }
            Some(_) => {
                body = body.push(colored_line(
                    state.texts.resolve("gui.settings.hooks.empty"),
                    false,
                    FONT_CAPTION,
                    control_colors(state.theme).subtle,
                ))
            }
            None => body = body.push(empty()),
        }
    }

    if settings_section_visible(state, SettingsSection::Capabilities) {
        // 扩展能力（z.J.045；静态只读面）：工作区技能与 Hook 的只读快照。数据来自
        // `whcode_app::capabilities::capability_snapshot`，不加载、不执行、不写文件、
        // 不联网；Hook 行不含命令正文。
        body = body.push(heading("gui.settings.capabilities.title"));
        let refresh_capabilities = button(rich_line(
            state.texts.resolve("gui.settings.capabilities.refresh"),
            false,
            FONT_XS,
        ))
        .on_press(Message::CapabilitiesRefresh)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(refresh_capabilities);
        if let Some(status) = state.capabilities_status.as_deref() {
            body = body.push(colored_line(
                status,
                false,
                FONT_CAPTION,
                control_colors(state.theme).subtle,
            ));
        }
        match state.capabilities.as_ref() {
            Some(snapshot) if snapshot.skills.is_empty() && snapshot.hooks.is_empty() => {
                body = body.push(colored_line(
                    state.texts.resolve("gui.settings.capabilities.empty"),
                    false,
                    FONT_CAPTION,
                    control_colors(state.theme).subtle,
                ));
            }
            Some(snapshot) => {
                for skill in &snapshot.skills {
                    body = body.push(rich_line(
                        &format!("{} · {}", skill.name, skill.description),
                        false,
                        FONT_XS,
                    ));
                }
                for hook in &snapshot.hooks {
                    let binding = if hook.has_script_binding {
                        state
                            .texts
                            .resolve("gui.settings.capabilities.script_bound")
                    } else {
                        state
                            .texts
                            .resolve("gui.settings.capabilities.script_unbound")
                    };
                    body = body.push(rich_line(
                        &format!("{} · {} · {}", hook.id, hook.event, binding),
                        false,
                        FONT_XS,
                    ));
                }
                body = body.push(colored_line(
                    state.texts.resolve("gui.settings.capabilities.hint"),
                    false,
                    FONT_CAPTION,
                    control_colors(state.theme).subtle,
                ));
            }
            None => {}
        }
    }

    if settings_section_visible(state, SettingsSection::Automation) {
        // 自动化任务（T450／FR-821）：只读列出工作区定时任务，与 CUI `automation list`／
        // Web `GET /api/automation` 同口径。不调度、不 tick、不提供执行按钮，行内不含提示正文。
        body = body.push(heading("gui.settings.automation.title"));
        let refresh_automation = button(rich_line(
            state.texts.resolve("gui.settings.automation.refresh"),
            false,
            FONT_XS,
        ))
        .on_press(Message::AutomationRefresh)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(refresh_automation);
        if let Some(status) = state.automation_status.as_deref() {
            body = body.push(colored_line(
                status,
                false,
                FONT_XS,
                control_colors(state.theme).subtle,
            ));
        }
        match state.automation_tasks.as_deref() {
            Some(rows) if !rows.is_empty() => {
                for row in rows.iter().take(MAX_AUTOMATION_ROWS) {
                    let state_label = state.texts.resolve(if row.enabled {
                        "gui.settings.automation.enabled"
                    } else {
                        "gui.settings.automation.disabled"
                    });
                    let interval_ms = row.interval_ms.to_string();
                    let interval = state
                        .texts
                        .resolve_fmt("gui.settings.automation.interval", &[("ms", &interval_ms)]);
                    let max_retries = row.max_retries.to_string();
                    let retries = state.texts.resolve_fmt(
                        "gui.settings.automation.retries",
                        &[("count", &max_retries)],
                    );
                    let prompt = state.texts.resolve(if row.has_prompt {
                        "gui.settings.automation.has_prompt"
                    } else {
                        "gui.settings.automation.no_prompt"
                    });
                    let mut line = format!("{} · {} · {}", row.id, state_label, interval);
                    if row.idle_only {
                        line.push_str(" · ");
                        line.push_str(state.texts.resolve("gui.settings.automation.idle_only"));
                    }
                    line.push_str(" · ");
                    line.push_str(&retries);
                    line.push_str(" · ");
                    line.push_str(prompt);
                    body = body.push(rich_line(&line, false, FONT_XS));
                }
                body = body.push(colored_line(
                    state.texts.resolve("gui.settings.automation.hint"),
                    false,
                    FONT_CAPTION,
                    control_colors(state.theme).subtle,
                ));
            }
            Some(_) => {
                body = body.push(colored_line(
                    state.texts.resolve("gui.settings.automation.empty"),
                    false,
                    FONT_CAPTION,
                    control_colors(state.theme).subtle,
                ))
            }
            None => body = body.push(empty()),
        }
    }

    if settings_section_visible(state, SettingsSection::SubagentModels) {
        // 子代理模型覆盖（T470／FR-840）：用户级配置目录（工作区之外），只读三态；重置写回默认。
        body = body.push(heading("gui.settings.subagent.title"));
        let refresh_subagent = button(rich_line(
            state.texts.resolve("gui.settings.subagent.refresh"),
            false,
            FONT_XS,
        ))
        .on_press(Message::SubagentRefresh)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        let reset_subagent = button(rich_line(
            state.texts.resolve("gui.settings.subagent.reset"),
            false,
            FONT_XS,
        ))
        .on_press_maybe(
            state
                .subagent_source
                .is_some()
                .then_some(Message::SubagentReset),
        )
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(row![refresh_subagent, reset_subagent].spacing(SPF_1));
        if let Some(status) = state.subagent_status.as_deref() {
            body = body.push(colored_line(
                status,
                false,
                FONT_XS,
                control_colors(state.theme).subtle,
            ));
        }
        match state.subagent_rows.as_deref() {
            Some(rows) if !rows.is_empty() => {
                for row in rows
                    .iter()
                    .take(whcode_app::subagent_model::BUILTIN_AGENTS.len())
                {
                    let mut line = format!("{} · ", row.agent);
                    match &row.state {
                        SubagentModelState::Default => {
                            line.push_str(
                                state.texts.resolve("gui.settings.subagent.state_default"),
                            );
                        }
                        SubagentModelState::InheritParent => {
                            line.push_str(
                                state.texts.resolve("gui.settings.subagent.state_inherit"),
                            );
                        }
                        SubagentModelState::Explicit {
                            provider,
                            model,
                            thought,
                        } => {
                            line.push_str(
                                state.texts.resolve("gui.settings.subagent.state_explicit"),
                            );
                            line.push_str(&format!(" {provider}/{model}"));
                            if let Some(thought) = thought.as_deref() {
                                line.push_str(&format!(" @{thought}"));
                            }
                        }
                    }
                    body = body.push(rich_line(&line, false, FONT_XS));
                    let actionable = state.subagent_source.is_some();
                    let set_default = button(rich_line(
                        state.texts.resolve("gui.settings.subagent.act_default"),
                        false,
                        FONT_XS,
                    ))
                    .on_press_maybe(
                        actionable.then_some(Message::SubagentSetDefault(row.agent.clone())),
                    )
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    });
                    let set_inherit = button(rich_line(
                        state.texts.resolve("gui.settings.subagent.act_inherit"),
                        false,
                        FONT_XS,
                    ))
                    .on_press_maybe(
                        actionable.then_some(Message::SubagentSetInherit(row.agent.clone())),
                    )
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    });
                    let set_explicit = button(rich_line(
                        state.texts.resolve("gui.settings.subagent.act_explicit"),
                        false,
                        FONT_XS,
                    ))
                    .on_press_maybe(
                        actionable.then_some(Message::SubagentFormOpen(row.agent.clone())),
                    )
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Secondary, status)
                    });
                    body = body.push(row![set_default, set_inherit, set_explicit].spacing(SPF_1));
                }
            }
            Some(_) => body = body.push(empty()),
            None => body = body.push(empty()),
        }

        // 指定模型表单（T470）：provider／model／thought 三输入＋保存／取消。
        if let Some(form) = state.subagent_form.as_ref() {
            body = body.push(rich_line(
                state.texts.resolve("gui.settings.subagent.form_title"),
                false,
                FONT_XS,
            ));
            let provider = text_input(
                state.texts.resolve("gui.settings.subagent.form_provider"),
                form.provider.as_str(),
            )
            .on_input(|value| Message::SubagentFormField(SubagentFormField::Provider, value))
            .padding([SP_1_5, SP_2])
            .width(Length::Fill)
            .style(move |_theme, status| field_style(theme, status));
            let model = text_input(
                state.texts.resolve("gui.settings.subagent.form_model"),
                form.model.as_str(),
            )
            .on_input(|value| Message::SubagentFormField(SubagentFormField::Model, value))
            .padding([SP_1_5, SP_2])
            .width(Length::Fill)
            .style(move |_theme, status| field_style(theme, status));
            let thought = text_input(
                state.texts.resolve("gui.settings.subagent.form_thought"),
                form.thought.as_str(),
            )
            .on_input(|value| Message::SubagentFormField(SubagentFormField::Thought, value))
            .padding([SP_1_5, SP_2])
            .width(Length::Fill)
            .style(move |_theme, status| field_style(theme, status));
            body = body.push(provider);
            body = body.push(model);
            body = body.push(thought);
            let save = button(rich_line(
                state.texts.resolve("gui.settings.subagent.form_save"),
                false,
                FONT_XS,
            ))
            .on_press(Message::SubagentFormSave)
            .padding([SP_1, SP_2])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Primary, status));
            let cancel = button(rich_line(
                state.texts.resolve("gui.settings.subagent.form_cancel"),
                false,
                FONT_XS,
            ))
            .on_press(Message::SubagentFormCancel)
            .padding([SP_1, SP_2])
            .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
            body = body.push(row![save, cancel].spacing(SPF_1));
        }
    }

    if settings_section_visible(state, SettingsSection::Usage) {
        // 用量锚点（FR-816）：最近一次成功请求的实测校准；无则显“正确的空”。
        // 行内只放数据字段名与数值（不含本地化散文），标题走 i18n。
        body = body.push(heading("settings.panels.usage.title"));
        match state.panels.usage.as_ref() {
            Some(usage) => {
                let ratio = usage
                    .chars_per_token
                    .map(|value| format!("{value:.2}"))
                    .unwrap_or_else(|| "-".to_string());
                // 缓存命中（z.E.023／FR-816）：供应商未报告时显式 `unreported`，不伪造 0%。
                let cache = match (usage.cached_prompt_tokens, usage.cache_hit_rate) {
                    (Some(cached), Some(rate)) => {
                        format!("{:.1}% ({cached}/{})", rate * 100.0, usage.prompt_tokens)
                    }
                    _ => "unreported".to_string(),
                };
                let line = format!(
                    "{}/{} · prompt_tokens {} · completion_tokens {} · prompt_chars {} · chars/token {} · cache_hit {}",
                    usage.provider,
                    usage.model,
                    usage.prompt_tokens,
                    usage.completion_tokens,
                    usage.prompt_chars,
                    ratio,
                    cache
                );
                body = body.push(rich_line(&line, false, FONT_SM));
            }
            None => body = body.push(empty()),
        }
    }

    if settings_section_visible(state, SettingsSection::Shortcuts) {
        // 快捷键清单（FR-815／FR-816）：默认绑定与用户覆盖都可见，冲突同行提示——
        // 设置页是“可发现”的落点，用户不必先记住快捷键才能找到命令。
        body = body.push(heading("settings.panels.shortcuts.title"));
        for (id, shortcut) in &state.bindings.entries {
            if let Some(action) = palette::action(id) {
                body = body.push(rich_line(
                    &format!(
                        "{} — {}",
                        action.display_name(&state.texts),
                        shortcut.display()
                    ),
                    false,
                    FONT_SM,
                ));
            }
        }
        if let Some(conflicts) = state.palette_conflicts_text() {
            body = body.push(colored_line(
                &conflicts,
                false,
                FONT_XS,
                control_colors(state.theme).subtle,
            ));
        }
    }

    if settings_section_visible(state, SettingsSection::Subagents) {
        // 子代理运行（FR-749）：状态 + 产出摘要 + 终止原因/轮数/时长。
        body = body.push(heading("settings.panels.subagents.title"));
        if state.panels.subagents.is_empty() {
            body = body.push(empty());
        } else {
            for run in state.panels.subagents.iter().take(32) {
                let mut line = format!(
                    "{} · {}",
                    run.exec_id,
                    state.texts.resolve(subagent_state_key(run.state))
                );
                if let Some(reason) = run.termination.as_deref() {
                    line.push_str(&format!(" · {reason}"));
                }
                if let Some(iterations) = run.iterations {
                    line.push_str(" · ");
                    line.push_str(&state.texts.resolve_fmt(
                        "settings.panels.subagents.iterations",
                        &[("n", &iterations.to_string())],
                    ));
                }
                if let Some(ms) = run.duration_ms {
                    line.push_str(&format!(" · {ms} ms"));
                }
                if let Some(code) = run.error_code.as_deref() {
                    line.push_str(&format!(" · {code}"));
                }
                body = body.push(rich_line(&line, true, FONT_SM));
                if let Some(summary) = run.output_summary.as_deref() {
                    body = body.push(rich_line(summary, false, FONT_SM));
                }
            }
        }
    }

    if settings_section_visible(state, SettingsSection::Skills) {
        // 技能库（FR-750）：名称 — 描述；可达性问题逐条列出。
        body = body.push(heading("settings.panels.skills.title"));
        if state.panels.skills.is_empty() {
            body = body.push(empty());
        } else {
            for skill in state.panels.skills.iter().take(32) {
                body = body.push(rich_line(
                    &format!("{} — {}", skill.name, skill.description),
                    false,
                    FONT_CAPTION,
                ));
                body = body.push(rich_line(&skill.path, true, FONT_XS));
                if !skill.issues.is_empty() {
                    body = body.push(rich_line(
                        &state.texts.resolve_fmt(
                            "settings.panels.skills.issues",
                            &[("count", &skill.issues.len().to_string())],
                        ),
                        false,
                        FONT_XS,
                    ));
                }
            }
        }
        for warning in state.panels.skill_warnings.iter().take(8) {
            body = body.push(rich_line(warning, false, FONT_XS));
        }
    }

    if settings_section_visible(state, SettingsSection::Mcp) {
        // MCP 服务器（FR-750）：配置态 + 超时/输出上限 + 事件窗口内观测到的工具。
        body = body.push(heading("settings.panels.mcp.title"));
        if let Some(error) = state.panels.mcp_error.as_deref() {
            body = body.push(rich_line(error, false, FONT_SM));
        } else if !state.panels.mcp_configured {
            body = body.push(rich_line(
                state.texts.resolve("settings.panels.mcp.unconfigured"),
                false,
                FONT_CAPTION,
            ));
        } else if state.panels.mcp.is_empty() {
            body = body.push(empty());
        } else {
            for server in state.panels.mcp.iter().take(8) {
                let enabled = if server.enabled { "" } else { " · off" };
                body = body.push(rich_line(
                    &format!(
                        "{} · {}{} · {} · {}",
                        server.name,
                        server.transport,
                        enabled,
                        state.texts.resolve(mcp_state_key(server.status)),
                        state.texts.resolve_fmt(
                            "settings.panels.mcp.timeout",
                            &[
                                ("ms", &server.timeout_ms.to_string()),
                                ("bytes", &server.max_output_bytes.to_string()),
                            ],
                        ),
                    ),
                    true,
                    12.0,
                ));
                if !server.tools.is_empty() {
                    body = body.push(rich_line(
                        &state.texts.resolve_fmt(
                            "settings.panels.mcp.tools",
                            &[("tools", &server.tools.join(", "))],
                        ),
                        false,
                        FONT_XS,
                    ));
                }
            }
        }
    }

    if settings_section_visible(state, SettingsSection::McpTrust) {
        // MCP 服务器信任（z.C.017／CWE-829）：只读写用户级信任清单（工作区之外，绑定
        // mcp.json 内容 SHA-256），不加载配置、不启动服务器；变更经 `McpTrustSource` 持久化，
        // 不在本地伪造。
        body = body.push(heading("gui.settings.mcp.title"));
        let refresh_mcp_trust = button(rich_line(
            state.texts.resolve("gui.settings.mcp.refresh"),
            false,
            FONT_XS,
        ))
        .on_press(Message::McpTrustRefresh)
        .padding([SP_1, SP_2])
        .style(move |_theme, status| control_button_style(theme, Emphasis::Ghost, status));
        body = body.push(refresh_mcp_trust);
        if let Some(status) = state.mcp_trust_status.as_deref() {
            body = body.push(colored_line(
                status,
                false,
                FONT_XS,
                control_colors(state.theme).subtle,
            ));
        }
        match state.mcp_trust {
            Some(trusted) => {
                let (state_label, action_label, action_msg) = if trusted {
                    (
                        state.texts.resolve("gui.settings.mcp.trusted"),
                        state.texts.resolve("gui.settings.mcp.untrust"),
                        Message::McpUntrust,
                    )
                } else {
                    (
                        state.texts.resolve("gui.settings.mcp.untrusted"),
                        state.texts.resolve("gui.settings.mcp.trust"),
                        Message::McpTrust,
                    )
                };
                let action = button(rich_line(action_label, false, FONT_XS))
                    .on_press(action_msg)
                    .padding([SP_1, SP_2])
                    .style(move |_theme, status| {
                        control_button_style(theme, Emphasis::Ghost, status)
                    });
                body = body.push(
                    row![rich_line(state_label, false, FONT_XS), action]
                        .spacing(SPF_1)
                        .align_y(iced::Alignment::Center),
                );
                if let Some(note) = state.mcp_trust_note.as_deref() {
                    body = body.push(colored_line(
                        note,
                        false,
                        FONT_XS,
                        control_colors(state.theme).subtle,
                    ));
                }
                body = body.push(colored_line(
                    state.texts.resolve("gui.settings.mcp.hint"),
                    false,
                    FONT_CAPTION,
                    control_colors(state.theme).subtle,
                ));
            }
            None => {
                if let Some(note) = state.mcp_trust_note.as_deref() {
                    body = body.push(colored_line(
                        note,
                        false,
                        FONT_XS,
                        control_colors(state.theme).subtle,
                    ));
                }
                body = body.push(empty());
            }
        }
    }

    if settings_section_visible(state, SettingsSection::Rules) {
        // 审批规则（FR-751／ADR-092 批 3）：tokens 来自本地表；撤销即写 `permission_change` 审计；
        // 写入经 OpMode::ApprovalRuleWrite（工具名|allow|deny，ask 不支持记住）。
        body = body.push(heading("settings.panels.rules.title"));
        body = body.push(
            button(rich_line(
                state.texts.resolve("settings.approvals.save"),
                false,
                FONT_SM,
            ))
            .on_press(Message::OpStart(OpMode::ApprovalRuleWrite))
            .padding([SP_0_5, SP_1_5]),
        );
        if let Some(error) = state.panels.error.as_deref()
            && state.panels.rules.is_empty()
        {
            body = body.push(rich_line(error, false, FONT_SM));
        } else if state.panels.rules.is_empty() {
            body = body.push(rich_line(
                state.texts.resolve("settings.approvals.empty"),
                false,
                FONT_CAPTION,
            ));
        } else {
            for rule in &state.panels.rules {
                let label = format!("{} · {}", rule.tool, rule.rule.as_str());
                let revoke_theme = state.theme;
                let revoke = button(rich_line(
                    state.texts.resolve("settings.approvals.revoke"),
                    false,
                    FONT_SM,
                ))
                .padding([SP_1, SP_2])
                .on_press(Message::RevokeRule(rule.tool.clone()))
                .style(move |_theme, status| {
                    control_button_style(revoke_theme, Emphasis::Ghost, status)
                });
                body = body.push(
                    row(mirrored_order(
                        rtl,
                        vec![rich_line(label.as_str(), true, FONT_CAPTION), revoke.into()],
                    ))
                    .spacing(SPF_2),
                );
            }
        }
    }

    if settings_section_visible(state, SettingsSection::Cert) {
        // 证书库（ADR-092／FR-800 批 3，ADR-040 决策 4 修订）：按需读状态（不含私钥），
        // 写操作经门面，私钥上传不在 GUI 提供（避免凭据进入输入控件）。
        body = body.push(heading("settings.panels.cert.title"));
        match state.tls_status.as_ref() {
            None => body = body.push(rich_line(state.texts.resolve("tui.empty"), false, FONT_SM)),
            Some(tls) => {
                let summary = format!(
                    "{} / {} · cert={} key={} · restart={}",
                    tls.outbound.mode.as_str(),
                    tls.inbound.mode.as_str(),
                    tls.inbound.cert_present,
                    tls.inbound.key_present,
                    tls.restart_required
                );
                body = body.push(rich_line(summary.as_str(), false, FONT_SM));
            }
        }
        for (label, action) in [
            ("settings.panels.cert.modes", CertWriteUiAction::SetModes),
            (
                "settings.panels.cert.ca.write",
                CertWriteUiAction::WriteExtraCa,
            ),
            (
                "settings.panels.cert.ca.reset",
                CertWriteUiAction::ResetBuiltinCa,
            ),
            (
                "settings.panels.cert.regenerate",
                CertWriteUiAction::RegenerateServer,
            ),
        ] {
            body = body.push(
                button(rich_line(state.texts.resolve(label), false, FONT_SM))
                    .on_press(Message::OpStart(OpMode::CertWrite(action)))
                    .padding([SP_0_5, SP_1_5]),
            );
        }
    }

    scrollable(body)
        .style(move |_, _| state.theme.scrollbar())
        .height(Length::Fill)
        .into()
}
