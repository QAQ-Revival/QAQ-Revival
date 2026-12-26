//! Timings in milliseconds for an isolated, synthetic two-loader library.
//!
//! Set QAQR_USER_DATA and QAQR_DATA_DIR to the absolute paths of the profile and data
//! children of a new library-timing directory. From desktop, run
//!     cargo run -p qaqr --features driver --example library_perf -- seed
//! once, then repeat with the number of rounds in place of seed. Zero times startup alone.
//! Use the same build options, components and resources for both runs.
//!
//! start is cumulative through profile, services, game list and first character list, without a window.
//! scan reports game list, primary inventory and full character list separately.
//! switch reports the Mod list, one Mod's details and their sum. create reports time and folder count.
#[allow(dead_code)]
#[path = "../src/services.rs"]
mod services;

use qaqr_core::{
    api::{
        characters::get_characters,
        games::game_list,
        mods::{get_mod_details, get_mods},
    },
    characters::{
        directories::{ensure_default_character_folders, read_character_inventory},
        libraries,
    },
    desktop::lifecycle,
    prelude::*,
};
use std::{env, fs, path::Path, time::Instant};

fn ms(now: Instant) -> f64 {
    now.elapsed().as_secs_f64() * 1000.0
}

fn seed(home: &Path) -> Result<()> {
    fs::create_dir(home)?;
    fs::create_dir(home.join("profile"))?;
    let data = home.join("data");
    let parked = data.join("XXMI/EFMI/Mods");
    let primary = data.join("EFMR/Mods");
    for (folder, count) in [(&primary, 8), (&parked, 2)] {
        for tab in ["角色", "NPC", "武器", "_场景与载具_/大世界", "_场景与载具_/滑翔翼", "其他"] {
            fs::create_dir_all(folder.join(tab))?;
        }
        fs::write(folder.join(".qaqr-layout.json"), r#"{"version":3,"moved":{}}"#)?;
        for i in 0..300 {
            let tab = match i {
                0..=239 => "角色",
                240..=259 => "NPC",
                260..=279 => "武器",
                _ => "_场景与载具_/大世界",
            };
            let item = folder.join(tab).join(format!("角色{i:04}"));
            for n in 0..count {
                let prefix = if n == 0 { "" } else { "DISABLED_" };
                let kind = if count == 8 { "Mod" } else { "Alt" };
                let dir = item.join(format!("{prefix}{kind}{n:02}"));
                fs::create_dir_all(&dir)?;
                fs::write(
                    dir.join("mod.ini"),
                    format!(
                        "[TextureOverridePart]\nhash = {:08x}\nhandling = skip\n[KeyStyle]\nkey = K\ntype = cycle\n$style = 0,1\n",
                        i * 16 + n
                    ),
                )?;
                fs::write(dir.join("Mesh.buf"), [0; 64])?;
            }
        }
    }
    fs::write(data.join("XXMI/EFMI/d3d11.dll"), vec![0; 8 << 20])?;
    let config = json!({"activeGameId": "endfield", "randomLaunch": {"manager": false}, "games": [
        {"id":"endfield","primaryLoader":"efmr","loaderPicked":true,"modFolderPath":parked},
        {"id":"neverness-to-everness","pakMigrated":true}
    ],"pinnedMods":{"角色0000":["Mod00"]},"modOrders":{"角色0001":["Mod01","Mod00"]}});
    fs::write(home.join("profile/config.json"), config.to_string())?;
    fs::write(home.join("profile/game-updates.json"), r#"{"games":{"endfield":{"enabled":false}}}"#)?;
    Ok(())
}

fn main() -> Result<()> {
    let profile = env::var_os("QAQR_USER_DATA")
        .map(PathBuf::from)
        .context("Set QAQR_USER_DATA and QAQR_DATA_DIR to the test profile and data directories")?;
    let data = env::var_os("QAQR_DATA_DIR")
        .map(PathBuf::from)
        .context("Set QAQR_USER_DATA and QAQR_DATA_DIR to the test profile and data directories")?;
    let home = profile.parent().context("Missing test directory")?;
    ensure!(
        home.is_absolute()
            && home.ends_with("library-timing")
            && profile == home.join("profile")
            && data == home.join("data"),
        "Expected library-timing/profile and library-timing/data"
    );
    if env::args().nth(1).as_deref() == Some("seed") {
        return seed(home);
    }
    let root = data.join("EFMR/Mods");
    ensure!(root.join("角色/角色0000/Mod00/mod.ini").is_file(), "Run with seed first");
    let start = Instant::now();
    lifecycle::initialize()?;
    let init = ms(start);
    services::prepare();
    let prepare = ms(start);
    let games = game_list(true)?;
    let session = ms(start);
    let list = get_characters()?;
    let first = ms(start);
    let check = |all: &[qaqr_core::api::characters::CharacterSummary]| {
        let count = all.iter().map(|c| c.counts.mod_count).sum::<usize>();
        assert_eq!((all.len(), count), (300, 3000));
    };
    check(&list.characters);
    assert_eq!(games.active_game_id.as_deref(), Some("endfield"));
    println!("start,{init:.5},{prepare:.5},{session:.5},{first:.5}");
    let rounds: usize = env::args().nth(1).map(|n| n.parse()).transpose()?.unwrap_or(5);
    for n in 0..rounds {
        let time = Instant::now();
        let _ = std::hint::black_box(game_list(true)?);
        let game = ms(time);
        let time = Instant::now();
        let inventory = read_character_inventory(&root, "endfield")?;
        let inventory_ms = ms(time);
        assert_eq!(inventory.entries.len(), 300);
        let time = Instant::now();
        let all = get_characters()?;
        let scan = ms(time);
        check(&all.characters);
        println!("scan,{game:.5},{inventory_ms:.5},{scan:.5}");
        for offset in 0..4 {
            let character = format!("角色{:04}", (n * 4 + offset) * 17 % 300);
            let time = Instant::now();
            let found = get_mods(&character)?;
            let mods = ms(time);
            let details = get_mod_details(&character, "Mod00", false, Some("endfield"))?;
            let total = ms(time);
            assert_eq!(found.mods.len(), 10);
            assert_eq!(found.mods.iter().filter(|item| item.enabled).count(), 2);
            std::hint::black_box(details);
            println!("switch,{mods:.5},{:.5},{total:.5}", total - mods);
        }
    }
    if rounds > 0 {
        let empty = home.join(format!("new-{}", std::process::id()));
        fs::create_dir(&empty)?;
        fs::create_dir(empty.join("角色"))?;
        fs::write(empty.join(".qaqr-layout.json"), r#"{"version":3,"moved":{}}"#)?;
        let time = Instant::now();
        let created = ensure_default_character_folders(&empty, "genshin-impact")?;
        println!("create,{:.5},{created}", ms(time));
    }
    libraries::settled();
    lifecycle::finish();
    Ok(())
}
