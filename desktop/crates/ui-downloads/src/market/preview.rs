//! The sheets with made-up data, for `examples/developer.rs`.

use qaqr_core::{
    api::{
        characters::LocalMod,
        developer::{BATCH_CLOUD, BatchUpdate, CloudItem, LogLevel, NamingCandidate, NamingTarget, PUBLISH, PublishLinks, PublishStep, PublishUpdate},
        market::ServerTag,
    },
    view::publish::PublishPreferences,
};
use qaqr_ui::{prelude::*, session::PublishTarget};

use super::publishing::{Tool, publishing};

const NAMES: [(&str, &[&str]); 6] = [
    ("佩丽卡", &["日常", "泳装", "礼服 · 夜航", "旧学院制服"]),
    ("别礼", &["雪原行动", "围巾与长外套 · 完整版本 · 可切换三种颜色和两种发型的长名字"]),
    ("洁尔佩塔", &["海滨假日", "礼服", "工装"]),
    ("庄方宜", &["旗袍", "练功服"]),
    ("艾尔黛拉", &["晚宴", "晚宴（无手套）", "便装", "冬装", "针织衫"]),
    ("莱万汀", &["机车服"]),
];

fn mods() -> Vec<LocalMod> {
    let mut id = 1200;
    let all = NAMES.iter().flat_map(|(character, names)| names.iter().map(move |name| (*character, *name)));
    all.map(|(character, name)| {
        id += 7;
        LocalMod {
            character_name: character.into(),
            mod_name: name.into(),
            folder_name: name.into(),
            mod_id: (id % 3 != 0).then_some(id),
        }
    })
    .collect()
}

fn items() -> Vec<CloudItem> {
    let listed = mods().into_iter().enumerate();
    listed
        .map(|(index, local)| CloudItem {
            id: 1200 + index as u64,
            char: local.character_name,
            name: local.mod_name,
            status: if index % 3 == 0 { "待发布" } else { "已发布" }.into(),
            reason: ["百度失效", "夸克失效", "全部失效"][index % 3].into(),
            baidu_broken: index % 3 != 1,
            quark_broken: index % 3 != 0,
            pinned: index == 2,
            ..Default::default()
        })
        .collect()
}

/// Opens one sheet: `form`, `running`, `done`, `failed`, `cloud`, `compare`, `links`, `ghosts`,
/// `naming` or nothing.
pub fn show(name: &str, window: &mut Window, cx: &mut App) {
    cx.session().update(cx, |session, cx| session.set_developer_mode(true, cx));
    match name {
        "form" | "running" | "done" | "failed" => publish(name, window, cx),
        "cloud" | "compare" => tool(name.to_owned(), Tool::Cloud, window, cx),
        "links" | "ghosts" => tool(name.to_owned(), Tool::Links, window, cx),
        "naming" => tool(name.to_owned(), Tool::Naming, window, cx),
        _ => {}
    }
}

fn publish(name: &str, window: &mut Window, cx: &mut App) {
    let mut preferences = PublishPreferences::load("endfield");
    preferences.remember("1.3", "Aki", "https://gamebanana.com/mods/1");
    preferences.remember("1.3", "Mio", "https://gamebanana.com/mods/2");
    preferences.save("endfield");
    let publishing = publishing(cx);
    let target = PublishTarget {
        game_id: "endfield".into(),
        character_name: "洁尔佩塔".into(),
        mod_name: "海滨假日".into(),
        ..Default::default()
    };
    let name = name.to_owned();
    publishing.update(cx, |publishing, cx| publishing.open(target, window, cx));
    later(cx, move |cx| {
        publishing.update(cx, |publishing, cx| publishing.preview(&name, cx));
    });
}

fn tool(name: String, tool: Tool, window: &mut Window, cx: &mut App) {
    let publishing = publishing(cx);
    publishing.update(cx, |publishing, cx| publishing.show_tool(tool, window, cx));
    later(cx, move |cx| publishing.update(cx, |publishing, cx| publishing.preview_tool(&name, cx)));
}

/// After the calls to core have failed, since the kit is locked.
fn later(cx: &mut App, work: impl FnOnce(&mut App) + 'static) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_millis(600)).await;
        cx.update(work);
    })
    .detach();
}

impl super::Publishing {
    fn preview(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(id) = self.tasks().first().map(|task| task.id) else { return };
        let tags = ["泳装", "日常", "礼服", "长裙", "制服", "眼镜", "帽子", "发型", "黑色", "白色", "可切换", "配饰"];
        let tags = tags.map(|name| ServerTag { id: name.into(), name: name.into(), ..Default::default() });
        self.with_sheet(id, cx, |sheet, cx| sheet.preview(tags.to_vec(), cx));
        if name == "form" {
            return;
        }
        let run = self.begin(id, "正在启动".into(), PublishLinks::default(), t!("market.publish.success"), false, cx);
        let emit = |step| PUBLISH.emit(PublishUpdate { task_id: run.clone(), step });
        emit(PublishStep::Progress { step: 1, total: 5, message: "正在打包 Mod".into() });
        for index in 0..40 {
            let level = [LogLevel::Info, LogLevel::Info, LogLevel::Warn, LogLevel::Success][index % 4];
            emit(PublishStep::Log { message: format!("[{index}] 压缩 textures/{index:03}.dds，跳过已经存在的文件"), level });
        }
        emit(PublishStep::Log { message: "市场 ID: 4821".into(), level: LogLevel::Info });
        emit(PublishStep::Progress { step: 4, total: 5, message: "正在上传直接下载文件".into() });
        emit(PublishStep::Log { message: "R2 45% 12.3 MB/27.1 MB 3.1 MB/s".into(), level: LogLevel::Info });
        match name {
            "done" => {
                let links = PublishLinks { quark: "https://pan.quark.cn/s/0".into(), baidu: "https://pan.baidu.com/s/0".into(), ..Default::default() };
                emit(PublishStep::Success { message: String::new(), links });
            }
            "failed" => emit(PublishStep::Failure { message: "夸克网盘登录已经失效，请重新登录后再试".into() }),
            _ => {}
        }
    }

    fn preview_tool(&mut self, name: &str, cx: &mut Context<Self>) {
        let log = |message: &str, level| BATCH_CLOUD.emit(BatchUpdate::Log { message: message.into(), level });
        match name {
            "naming" => self.with_naming(cx, |sheet, cx| {
                let candidates = mods().into_iter().enumerate().map(|(index, local)| NamingCandidate {
                    target: NamingTarget {
                        game_id: "endfield".into(),
                        character_name: local.character_name.clone(),
                        mod_name: local.mod_name.clone(),
                        path: format!("{}/{}", local.character_name, local.mod_name).into(),
                    },
                    done: index % 5 == 0,
                });
                sheet.preview(candidates.collect(), cx);
            }),
            "cloud" | "compare" => {
                self.with_cloud(cx, |sheet, cx| sheet.preview(mods(), name == "compare", cx));
                self.take_batch(Tool::Cloud);
                if name == "compare" {
                    BATCH_CLOUD.emit(BatchUpdate::Items { ghosts: false, items: items() });
                    BATCH_CLOUD.emit(BatchUpdate::Finished { exit_code: 0 });
                } else {
                    log("正在登录夸克网盘", LogLevel::Info);
                    log("[佩丽卡] 日常 已经在云盘里，跳过", LogLevel::Warn);
                    BATCH_CLOUD.emit(BatchUpdate::Progress { current: 6, total: 17, message: "正在上传 [别礼] 雪原行动".into() });
                }
            }
            _ => {
                self.with_links(cx, |sheet, cx| sheet.preview(name == "ghosts", cx));
                self.take_batch(Tool::Links);
                log("检查了 17 个 Mod", LogLevel::Info);
                BATCH_CLOUD.emit(BatchUpdate::Items { ghosts: name == "ghosts", items: items() });
                BATCH_CLOUD.emit(BatchUpdate::Finished { exit_code: 0 });
            }
        }
    }
}
