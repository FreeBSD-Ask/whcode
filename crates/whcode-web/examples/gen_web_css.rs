//! 再生 `frontend/styles.css` 的 token 生成区（REC-001／005：Web CSS 由 token 生成）。
//!
//! 运行：`cargo run -p whcode-web --example gen_web_css`
//!
//! 幂等：把 `styles.css` 的 BEGIN／END 哨兵之间的内容替换为
//! [`whcode_web::web_css::render_tokens_css`] 的输出。规则体（哨兵区之外）不受影响。

use std::fs;
use std::path::PathBuf;

use whcode_web::web_css::{BEGIN_SENTINEL, END_SENTINEL, render_tokens_css};

fn main() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("frontend/styles.css");
    let css = fs::read_to_string(&path).expect("读取 styles.css 失败");
    let begin = css.find(BEGIN_SENTINEL).expect("styles.css 缺 BEGIN 哨兵");
    let body_start = begin
        + css[begin..]
            .find('\n')
            .map(|i| i + 1)
            .expect("BEGIN 哨兵后缺换行");
    let end = css.find(END_SENTINEL).expect("styles.css 缺 END 哨兵");
    assert!(body_start <= end, "styles.css 的 BEGIN/END 哨兵次序错误");

    let mut out = String::with_capacity(css.len());
    out.push_str(&css[..body_start]);
    out.push_str(&render_tokens_css());
    out.push_str(&css[end..]);

    if out == css {
        println!("styles.css 生成区已是最新（{} 字节）", out.len());
    } else {
        fs::write(&path, &out).expect("写入 styles.css 失败");
        println!("styles.css 生成区已更新（{} 字节）", out.len());
    }
}
