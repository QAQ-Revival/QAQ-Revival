use qaqr_ui::prelude::*;

use crate::shelf;

struct Navigation {
    tab: usize,
}

pub fn view(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Navigation { tab: 0 }).into()
}

impl Render for Navigation {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tabs = Tabs::new("tabs", self.tab)
            .tab(0, "概览")
            .tab(1, "文件")
            .count("24")
            .tab(2, "热键")
            .icon(Lucide::Keyboard)
            .tab(3, "不可用")
            .disabled(true)
            .on_change(cx.listener(|this, tab, _, cx| {
                this.tab = *tab;
                cx.notify();
            }));
        let path = Breadcrumb::new("path").step("干员", |_, _| {}).step("缪尔赛思", |_, _| {}).here("漫步于黄金之梦");
        div()
            .child(shelf("标签页", cx).child(tabs))
            .child(shelf("路径", cx).child(path))
            .child(
                shelf("带菜单的标题", cx).child(div().flex().child(
                    TitleMenu::new("title", "全部角色").menu(|_, _| {
                        Menu::new().item(MenuItem::choice("全部角色", true)).item(MenuItem::choice("有 Mod 的角色", false))
                    }),
                )),
            )
            .child(
                shelf("展开", cx)
                    .child(Disclosure::new("more", "被跳过的 Mod").detail("3").child("于万千宇宙之中、漫步于黄金之梦、晓歌")),
            )
    }
}
