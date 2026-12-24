use qaqr_ui::prelude::*;

use crate::shelf;

struct Fields {
    name: SharedString,
    query: SharedString,
    author: SharedString,
    note: Entity<TextareaState>,
}

pub fn view(window: &mut Window, cx: &mut App) -> AnyView {
    let note = cx.new(|cx| TextareaState::new(window, cx).default_value("进游戏后按 F6 换发型。"));
    cx.new(|_| Fields { name: "围巾与长外套".into(), query: "".into(), author: "".into(), note }).into()
}

fn grid() -> Div {
    div().w_full().grid().grid_cols(2).gap(px(14.))
}

impl Render for Fields {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.name.is_empty();
        let name = TextField::new("name", self.name.clone())
            .clearable()
            .max_length(24)
            .error(empty.then(|| "名称不能为空".into()))
            .hint("只在管理器里显示")
            .on_change(cx.listener(|this, text: &SharedString, _, cx| {
                this.name = text.clone();
                cx.notify();
            }));
        let search = SearchField::new("search", self.query.clone()).on_change(cx.listener(
            |this, text: &SharedString, _, cx| {
                this.query = text.clone();
                cx.notify();
            },
        ));
        let author = SuggestField::new("author", self.author.clone())
            .placeholder("作者")
            .suggestions(vec![
                Suggestion::new("caver").detail("12 个"),
                Suggestion::new("Mihari").detail("5 个"),
                Suggestion::new("夜航工作室").detail("3 个"),
            ])
            .on_change(cx.listener(|this, text: &SharedString, _, cx| {
                this.author = text.clone();
                cx.notify();
            }));
        let folder = "D:\\QAQ-Revival\\data\\EFMR\\Mods";
        div()
            .child(
                shelf("文字", cx).child(
                    grid()
                        .child(Labeled::new("名称", name))
                        .child(Labeled::new("来源", TextField::new("source", "").placeholder("https://").icon(Lucide::Link)))
                        .child(Labeled::new("密码", TextField::new("password", "secret").password()))
                        .child(Labeled::new("只读", TextField::new("readonly", folder).readonly().mono()))
                        .child(Labeled::new("不可用", TextField::new("off", "不能改").disabled(true)))
                        .child(Labeled::new("正在检查", TextField::new("busy", "AB12-CD34").busy(true))),
                ),
            )
            .child(
                shelf("搜索（Ctrl+F）", cx).child(
                    grid()
                        .child(search)
                        .child(TextField::new("small", "").small().placeholder("小号").icon(Lucide::Tag)),
                ),
            )
            .child(shelf("带建议", cx).child(grid().child(author)))
            .child(shelf("多行", cx).child(TextArea::new(&self.note).rows(4).limit(500).hint("写给自己看的备注")))
    }
}
