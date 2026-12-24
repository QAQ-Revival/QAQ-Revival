//! Opens a Mod site the way the manager does, to try the browser window without it:
//! `cargo run -p qaqr-site-browser --example visit -- gamebanana endfield`. Set `QAQR_USER_DATA` to a
//! temporary folder first.

use qaqr_core::{api::sites::*, prelude::*};

fn main() -> Result<()> {
    if let Some(code) = qaqr_site_browser::run_if_requested() {
        std::process::exit(code);
    }
    ensure!(std::env::var_os("QAQR_USER_DATA").is_some(), "set QAQR_USER_DATA to a temporary folder");
    let mut arguments = std::env::args().skip(1);
    let source = arguments.next().and_then(|id| Source::from_id(&id)).context("a source")?;
    let game_id = arguments.next().context("a game")?;
    let request = VisitRequest {
        source,
        game_id: game_id.clone(),
        target: arguments.next().unwrap_or_default(),
        reason: if arguments.next().is_some() { VisitReason::Verify } else { VisitReason::Browse },
    };
    println!("{:?}", mod_site_visit(&request, &task::CancelToken::new())?);
    println!("{:?}", mod_site_describe(source, &game_id)?);
    Ok(())
}
