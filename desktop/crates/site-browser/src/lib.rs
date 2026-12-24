//! The window in which the user signs in to a Mod site or passes its verification.
//!
//! It is a process of its own, `--helper site-browser`: it reads an [`OpenRequest`] and then
//! [`Order`]s from its standard input and writes [`Event`]s to its standard output. Nothing on a
//! page is ever answered for the user; the program only shows it and tells what is there.

mod downloads;
mod view;
mod window;

use std::{
    io::{BufRead as _, Write as _},
    sync::mpsc,
};

use qaqr_core::{
    helpers,
    market::sites::browser::{Event, HELPER, OpenRequest, Order},
    prelude::*,
};

/// Runs the browser when this process was started as one. Call it first in `main`, before
/// [`helpers::run_if_requested`].
pub fn run_if_requested() -> Option<i32> {
    let mut arguments = std::env::args().skip(1);
    let requested = arguments.next().as_deref() == Some(helpers::ARGUMENT) && arguments.next().as_deref() == Some(HELPER);
    requested.then(run)
}

fn run() -> i32 {
    let result = first_line().and_then(|request| view::show(request, orders));
    match result {
        Ok(()) => 0,
        Err(error) => {
            tell(&Event::Failed { message: format!("{error:#}") });
            1
        }
    }
}

fn first_line() -> Result<OpenRequest> {
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line)?;
    Ok(serde_json::from_str(&line)?)
}

/// Passes orders to the thread of the window. `wake` makes it look for them. The channel closes
/// when the manager is gone.
fn orders(wake: Box<dyn Fn() + Send>) -> mpsc::Receiver<Order> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            match serde_json::from_str(&line) {
                Ok(order) => {
                    if sender.send(order).is_err() {
                        return;
                    }
                    wake();
                }
                Err(error) => log::warn!("order: {error}"),
            }
        }
        drop(sender);
        wake();
    });
    receiver
}

fn tell(event: &Event) {
    if let Ok(line) = serde_json::to_string(event) {
        // Without a manager to listen there is nothing left to do; the closed input ends the program.
        let _ = writeln!(std::io::stdout().lock(), "{line}").and_then(|()| std::io::stdout().lock().flush());
    }
}
