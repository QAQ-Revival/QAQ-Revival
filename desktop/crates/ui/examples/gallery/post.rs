use std::sync::Arc;

use qaqr_core::api::sites::{Block, Inline, RichText};
use qaqr_ui::prelude::*;

use crate::{samples::drawing, shelf};

const NOTES: &str = "## 1.5.0\n\n- 新增 **画质增强**\n- 修复 `F10` 后贴图丢失\n\n> 更新后需要重启游戏\n\n| 项目 | 版本 |\n| --- | --- |\n| EFMR | 1.1.0.312 |\n\n更多见 [说明](https://example.com)";

struct Post {
    text: Arc<RichText>,
}

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    let run = |text: &str| Inline { text: text.into(), ..Default::default() };
    let text = RichText {
        blocks: vec![
            Block::Heading { level: 1, text: vec![run("围巾与长外套 1.4")] },
            Block::Paragraph {
                text: vec![
                    run("新增两种颜色，"),
                    Inline { bold: true, ..run("需要 EFMR 1.1.0.300 以上") },
                    run("。下载在 "),
                    Inline { link: Some("https://example.com/files".into()), ..run("这个页面") },
                    run("，解压密码是 "),
                    Inline { code: true, ..run("scarf-2026") },
                    run("。旧版本请先删除，否则两个版本会同时生效，领口会出现重影。"),
                ],
            },
            Block::List {
                ordered: true,
                items: ["关闭游戏", "把压缩包拖进窗口", "启用后按 F10"]
                    .map(|line| RichText { blocks: vec![Block::Paragraph { text: vec![run(line)] }] })
                    .to_vec(),
            },
            Block::Quote {
                content: RichText { blocks: vec![Block::Paragraph { text: vec![run("感谢大家的支持，下一个是礼服。")] }] },
            },
            Block::Code { text: "[TextureOverrideCoat]\nhash = 4a1f2b3c\nhandling = skip".into() },
            Block::Image { url: "1".into(), name: "正面".into(), link: None },
            Block::Rule,
            Block::Paragraph { text: vec![Inline { strike: true, ..run("限时开放") }, run(" 已经结束")] },
        ],
    };
    cx.new(|_| Post { text: Arc::new(text) }).into()
}

impl Render for Post {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let post = RichTextView::new("post", self.text.clone()).picture(|_| drawing(false)).on_link(|url, _, cx| {
            Toast::new(url.to_owned()).info().show(cx);
        });
        div()
            .flex()
            .gap(px(40.))
            .child(div().flex_1().min_w_0().child(shelf("帖子", cx).child(post)))
            .child(div().flex_1().min_w_0().child(shelf("Markdown", cx).child(MarkdownView::new("notes", NOTES))))
    }
}
