//! markdown 扩展块测试（z.M.087／FR-817）。

use super::*;

/// z.M.087／FR-817 markdown 扩展集投影：有序列表／引用块／GFM 表格／删除线；
/// 未闭合 `~~` 与单波浪线保持字面，表格不足列按空串补齐。
#[test]
fn md_project_covers_extended_blocks() {
    let plain = |mono: bool, text: &str| MdSeg {
        mono,
        text: text.to_string(),
        link: None,
        strike: false,
    };
    let text = "1. 第一项\n2) 第二项\n> 引用 `code`\n| 名称 | 值 |\n| --- | :---: |\n| a | `b` |\n| 只有一格 |\n~~删除~~ 与 ~单波浪~ 与 ~~未闭合";
    let lines = md_project(text);
    assert_eq!(lines.len(), 7, "表格两行数据与三行正文：{lines:?}");
    assert_eq!(lines[0].kind, MdLineKind::Ordered);
    assert_eq!(
        lines[0].segs,
        vec![plain(false, "1. "), plain(false, "第一项")]
    );
    assert_eq!(lines[1].kind, MdLineKind::Ordered);
    assert_eq!(lines[1].segs[0].text, "2) ");
    assert_eq!(lines[2].kind, MdLineKind::Quote);
    assert_eq!(
        lines[2].segs,
        vec![plain(false, "引用 "), plain(true, "code")]
    );
    assert_eq!(lines[3].kind, MdLineKind::TableHeader);
    assert_eq!(
        lines[3].segs,
        vec![
            plain(false, "名称"),
            plain(false, " │ "),
            plain(false, "值")
        ]
    );
    assert_eq!(lines[4].kind, MdLineKind::TableRow);
    assert_eq!(lines[4].segs[0].text, "a");
    assert!(
        lines[4].segs.iter().any(|seg| seg.mono && seg.text == "b"),
        "单元格内行内码保留"
    );
    assert_eq!(lines[5].kind, MdLineKind::TableRow);
    assert_eq!(lines[5].segs[0].text, "只有一格");
    assert_eq!(
        lines[5].segs.last().map(|seg| seg.text.as_str()),
        Some(""),
        "不足列按空串补齐"
    );
    let strike = &lines[6];
    assert_eq!(strike.kind, MdLineKind::Text);
    let struck: Vec<&str> = strike
        .segs
        .iter()
        .filter(|seg| seg.strike)
        .map(|seg| seg.text.as_str())
        .collect();
    assert_eq!(struck, vec!["删除"]);
    assert!(
        strike.segs.iter().any(|seg| seg.text.contains("~单波浪~")),
        "单波浪线保持字面"
    );
    assert!(
        strike.segs.iter().any(|seg| seg.text.contains("~~未闭合")),
        "未闭合双波浪线保持字面"
    );
    assert_eq!(md_elements(text).len(), 7, "扩展块渲染不丢失行");
}
