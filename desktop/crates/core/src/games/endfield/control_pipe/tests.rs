use std::{
    sync::mpsc::{Receiver, Sender, channel},
    thread::JoinHandle,
};

use windows::{
    Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        Storage::FileSystem::{FlushFileBuffers, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile},
        System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_MESSAGE, PIPE_TYPE_MESSAGE, PIPE_WAIT},
    },
    core::HSTRING,
};

use super::*;
use crate::games::endfield::{controls::*, eff_control, eff_control_list, efmr_control, efmr_control_list};

/// A request as a runtime sees it.
pub(in crate::games::endfield) struct Request {
    pub line: String,
    pub id: String,
    pub command: String,
    pub arguments: Vec<String>,
}

pub(in crate::games::endfield) enum Answer {
    /// Sent with the protocol number and the request's id, unless it has its own.
    Json(Value),
    /// Pieces as they are, with a pause between them.
    Raw(Vec<String>),
    Close,
    Silence,
}

/// A stand-in for a runtime's pipe in this process, so the server check sees our own process id.
pub(in crate::games::endfield) struct FakePipe {
    pub name: String,
    lines: Receiver<String>,
    stop: Sender<()>,
    thread: Option<JoinHandle<()>>,
}

impl FakePipe {
    pub fn serve(mut answer: impl FnMut(&Request) -> Answer + Send + 'static) -> Self {
        let name = format!(r"\\.\pipe\qaqr-control-test-{}", uuid::Uuid::new_v4());
        let (sender, lines) = channel();
        let (stop, stopped) = channel();
        let (ready, is_ready) = channel();
        let pipe_name = name.clone();
        let thread = std::thread::spawn(move || {
            // SAFETY: the handle is used by this thread only and every buffer outlives its call.
            unsafe {
                let mode = PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT;
                let pipe = CreateNamedPipeW(&HSTRING::from(&pipe_name), PIPE_ACCESS_DUPLEX, mode, 1, 1 << 16, 1 << 16, 0, None);
                assert_ne!(pipe, INVALID_HANDLE_VALUE);
                ready.send(()).unwrap();
                while stopped.try_recv().is_err() {
                    // Fails when a client was faster, which is as good.
                    let _ = ConnectNamedPipe(pipe, None);
                    let mut buffer = [0; 4096];
                    let mut length = 0;
                    while ReadFile(pipe, Some(&mut buffer), Some(&mut length), None).is_ok() {
                        let line = String::from_utf8_lossy(&buffer[..length as usize]).into_owned();
                        let mut words = line.split(' ').skip(1).map(str::to_owned);
                        let request = Request {
                            id: words.next().unwrap_or_default(),
                            command: words.next().unwrap_or_default(),
                            arguments: words.collect(),
                            line: line.clone(),
                        };
                        let _ = sender.send(line);
                        let pieces = match answer(&request) {
                            Answer::Json(mut value) => {
                                let fields = value.as_object_mut().unwrap();
                                fields.entry("protocol").or_insert(json!(1));
                                fields.entry("id").or_insert(json!(request.id));
                                vec![value.to_string()]
                            }
                            Answer::Raw(pieces) => pieces,
                            Answer::Close => break,
                            Answer::Silence => Vec::new(),
                        };
                        for piece in pieces {
                            if WriteFile(pipe, Some(piece.as_bytes()), None, None).is_err() {
                                break;
                            }
                            let _ = FlushFileBuffers(pipe);
                            std::thread::sleep(Duration::from_millis(10));
                        }
                    }
                    let _ = DisconnectNamedPipe(pipe);
                }
                let _ = CloseHandle(pipe);
            }
        });
        is_ready.recv().unwrap();
        Self { name, lines, stop, thread: Some(thread) }
    }

    /// The requests since the last call, without protocol and id.
    pub fn requests(&self) -> Vec<String> {
        self.lines.try_iter().map(|line| line.splitn(3, ' ').nth(2).unwrap_or_default().to_owned()).collect()
    }

    pub fn overrides(&self) -> Overrides {
        Overrides { pipe_name: Some(self.name.clone()), process: Some(Some(std::process::id())), timeouts: quick(), ..Default::default() }
    }

    pub fn control(&self, spec: &'static Spec) -> Control {
        // Sessions of one folder take turns; every test has its own.
        Control::with(spec, format!(r"C:\{}", uuid::Uuid::new_v4()), self.overrides())
    }
}

impl Drop for FakePipe {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        // Wakes a server that waits for a client.
        let _ = File::options().read(true).write(true).open(&self.name);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn quick() -> Timeouts {
    Timeouts { connect: Duration::from_secs(2), reply: Duration::from_millis(400), reload: Duration::from_millis(1500) }
}

fn missing() -> Overrides {
    let pipe_name = Some(format!(r"\\.\pipe\qaqr-control-test-{}", uuid::Uuid::new_v4()));
    Overrides { pipe_name, process: Some(Some(std::process::id())), timeouts: quick(), ..Default::default() }
}

fn code<T: std::fmt::Debug>(result: ControlResult<T>) -> &'static str {
    result.unwrap_err().failure.code()
}

#[test]
fn a_reply_is_one_object_in_any_number_of_pieces() {
    let push = |pieces: &[&str], limit| {
        let mut reader = ReplyReader::default();
        let mut last = None;
        for piece in pieces {
            last = reader.push(piece.as_bytes(), limit).map_err(|Malformed| "malformed")?;
        }
        Ok::<_, &str>(last.map(|reply| String::from_utf8(reply).unwrap()))
    };
    let whole = r#"{"a":"}{\"","b":[{"c":1}]}"#;
    assert_eq!(push(&[r#" {"a":"}{\"","#, r#""b":[{"c":1}]"#, "}"], 64), Ok(Some(whole.into())));
    assert_eq!(push(&["{\"next\":true}\r\n"], 64), Ok(Some("{\"next\":true}".into())));
    assert_eq!(push(&["{\"a\":"], 64), Ok(None));
    for refused in ["{\"a\":1}{", "[1]", "x"] {
        assert_eq!(push(&[refused], 64), Err("malformed"), "{refused}");
    }
    assert_eq!(push(&[r#"{"a":"xxxxxxxxxxxxxxxx"}"#], 16), Err("malformed"));
}

#[test]
fn requests_have_the_documented_form_and_refusals_say_why() {
    let pipe = FakePipe::serve(|request| match request.command.as_str() {
        "status" => Answer::Json(json!({ "ok": true, "version": "1.1.0.250 abc", "ready": true, "generation": 4, "unknown": [1] })),
        "reload" => Answer::Json(json!({ "ok": false, "error": "reload_failed", "reason": "loading" })),
        _ => Answer::Json(json!({ "ok": false, "error": "brand_new" })),
    });
    let control = pipe.control(&efmr_control::SPEC);
    let status = control.status().unwrap();
    assert_eq!((status.generation, status.ready, status.menu_only), (Some(4), true, None));
    let line = pipe.lines.recv().unwrap();
    let words: Vec<&str> = line.split(' ').collect();
    assert_eq!((words.len(), words[0], words[2]), (3, "efmr/1", "status"));
    let error = control.reload().unwrap_err();
    assert!(!error.is_unreachable() && error.to_string().contains("读取或编译出错"), "{error}");
    let error = control.set_hidden(true).unwrap_err();
    assert_eq!((error.remote(), error.to_string().contains("brand_new")), (Some("brand_new"), true));
    // What does not fit the protocol never leaves the client.
    let invalid = control.session(|connection| connection.request("key", &["two words"]));
    assert_eq!(code(invalid), "invalid");
    assert_eq!(pipe.requests(), ["reload", "mods hide"]);
}

#[test]
fn a_connection_that_breaks_the_protocol_is_given_up() {
    let pipe = FakePipe::serve(|request| {
        let reply = json!({ "protocol": 1, "id": request.id, "ok": true, "generation": 1 }).to_string();
        match request.command.as_str() {
            "list" => Answer::Raw(vec![reply[..7].into(), reply[7..30].into(), reply[30..].into()]),
            "other-id" => Answer::Json(json!({ "id": "x", "ok": true })),
            "blank-id" => Answer::Json(json!({ "id": "", "ok": false, "error": "malformed" })),
            "protocol" => Answer::Json(json!({ "protocol": 2, "ok": true })),
            "huge" => Answer::Raw(vec![format!("{{\"pad\":\"{}\"}}", "x".repeat(MAX_REPLY))]),
            "close" => Answer::Close,
            _ => Answer::Silence,
        }
    });
    let ask = |command: &'static str| pipe.control(&efmr_control::SPEC).session(|connection| connection.request(command, &[]));
    assert_eq!(ask("list").unwrap().0["generation"], json!(1));
    assert_eq!(ask("blank-id").unwrap().accepted(&efmr_control::SPEC).unwrap_err().remote(), Some("malformed"));
    for (command, expected) in
        [("other-id", "protocol"), ("protocol", "protocol"), ("huge", "protocol"), ("close", "disconnected"), ("silent", "timeout")]
    {
        assert_eq!(code(ask(command)), expected, "{command}");
    }
    // The failure also stands for what follows in the same connection.
    let after = pipe.control(&efmr_control::SPEC).session(|connection| {
        assert_eq!(code(connection.request("silent", &[])), "timeout");
        connection.request("list", &[])
    });
    assert_eq!(code(after), "timeout");
}

#[test]
fn a_pipe_that_cannot_be_used_says_which_way() {
    let pipe = FakePipe::serve(|_| Answer::Json(json!({ "ok": true })));
    let with = |overrides: Overrides| Control::with(&efmr_control::SPEC, r"C:\none", overrides).status();
    assert_eq!(code(with(Overrides { process: Some(Some(std::process::id() + 1)), ..pipe.overrides() })), "foreign");
    assert_eq!(code(with(Overrides { process: Some(None), ..pipe.overrides() })), "notRunning");
    assert!(pipe.requests().is_empty());
    let version = |version: Option<&str>| with(Overrides { version: Some(version.map(str::to_owned)), ..missing() });
    assert_eq!(code(version(Some("1.1.0.247"))), "tooOld");
    assert_eq!(code(version(Some("1.1.0.248"))), "unavailable");
    assert_eq!(code(version(None)), "unavailable");
    // Someone else holds the only instance for longer than the wait.
    let _held = File::options().read(true).write(true).open(&pipe.name).unwrap();
    let timeouts = Timeouts { connect: Duration::from_millis(120), ..quick() };
    assert_eq!(code(with(Overrides { timeouts, ..pipe.overrides() })), "busy");
}

#[test]
fn the_loader_names_the_process() {
    let folder = tempfile::tempdir().unwrap();
    let write = |text: String| std::fs::write(folder.path().join("loader-status.json"), text).unwrap();
    let process = || efmr_control::SPEC.game_process(folder.path());
    assert_eq!(process(), None);
    let own = std::process::id();
    write(json!({ "state": "loaded", "pid": own, "error": 0 }).to_string());
    assert_eq!(process(), Some(own));
    write(json!({ "state": "waiting", "pid": own }).to_string());
    assert_eq!(process(), None);
    write(json!({ "state": "loaded", "pid": 0 }).to_string());
    assert_eq!(process(), None);
}

#[test]
fn using_a_control_lists_again_in_the_same_connection() {
    let mut hidden = false;
    let pipe = FakePipe::serve(move |request| match request.command.as_str() {
        "status" => Answer::Json(json!({ "ok": true, "generation": 7, "hidden": hidden })),
        "mods" => {
            hidden = request.arguments[0] == "hide";
            Answer::Json(json!({ "ok": true, "hidden": hidden, "changed": true }))
        }
        "list" => Answer::Json(json!({ "ok": true, "generation": 7, "keys": [], "menus": [] })),
        _ => Answer::Json(json!({ "ok": false, "error": "stale" })),
    });
    let control = pipe.control(&efmr_control::SPEC);
    assert!(control.toggle_hidden().unwrap().hidden);
    assert!(!control.toggle_hidden().unwrap().hidden);
    pipe.requests();
    let target = |kind, indices: &[u32]| ControlTarget { source: ControlSource::Efmr, generation: Some(6), kind, indices: indices.into() };
    let using = |kind, indices: &[u32], how| control.use_control(&ControlUse { target: target(kind, indices), how });
    let used = using(TargetKind::Button, &[0, 3], UseKind::Secondary).unwrap();
    assert_eq!((used.outcome.unwrap_err().remote(), used.listed.list.generation), (Some("stale"), Some(7)));
    using(TargetKind::Key, &[2], UseKind::Back).unwrap();
    using(TargetKind::Slider, &[0, 1], UseKind::Set(0.75)).unwrap();
    let sent = pipe.requests();
    assert_eq!(sent[..3], ["button 6 0 3 secondary", "status", "list"]);
    assert_eq!((sent[3].as_str(), sent[6].as_str()), ("key 6 2 back", "slider 6 0 1 0.75"));
    for how in [UseKind::Play, UseKind::Pause, UseKind::Set(0.5)] {
        using(TargetKind::Animation, &[4], how).unwrap();
    }
    let sent = pipe.requests();
    assert_eq!([&sent[0], &sent[3], &sent[6]].map(String::as_str), ["play 6 4", "pause 6 4", "speed 6 4 0.5"]);
    assert_eq!(code(using(TargetKind::Animation, &[4], UseKind::Set(0.))), "invalid");
    for (kind, how) in [(TargetKind::Slider, UseKind::Set(f64::INFINITY)), (TargetKind::Slider, UseKind::Press), (TargetKind::Key, UseKind::Set(1.))] {
        assert_eq!(code(using(kind, &[0], how)), "invalid");
    }
    let eff = pipe.control(&eff_control::SPEC);
    let back = ControlUse { target: ControlTarget { source: ControlSource::Eff, ..target(TargetKind::Key, &[0, 1]) }, how: UseKind::Back };
    assert_eq!(code(eff.use_control(&back)), "invalid");
}

#[test]
fn sessions_take_turns_and_waiting_reloads_are_one() {
    let (arrived, has_arrived) = channel();
    let (release, released) = channel::<()>();
    let mut reloads = 0;
    let pipe = FakePipe::serve(move |request| {
        if request.command == "reload" {
            reloads += 1;
            if reloads == 1 {
                arrived.send(()).unwrap();
                released.recv().unwrap();
            }
        }
        Answer::Json(json!({ "ok": true, "scripts": reloads }))
    });
    let control = pipe.control(&efmr_control::SPEC);
    let waits = |count: u64| {
        // Everyone in line has taken a number by then.
        while TURNS.tickets.lock().unwrap().get(&control.root).is_none_or(|entry| entry.0 < count) {
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    std::thread::scope(|scope| {
        let first = scope.spawn(|| control.reload());
        has_arrived.recv().unwrap();
        let status = scope.spawn(|| control.status());
        waits(2);
        let second = scope.spawn(|| control.reload());
        waits(3);
        let third = scope.spawn(|| control.reload());
        // The third joins the second and leaves no trace of having arrived.
        std::thread::sleep(Duration::from_millis(500));
        release.send(()).unwrap();
        assert_eq!(first.join().unwrap().unwrap().scripts, 1);
        assert!(status.join().unwrap().is_ok());
        assert_eq!(second.join().unwrap().unwrap().scripts, 2);
        assert_eq!(third.join().unwrap().unwrap().scripts, 2);
    });
    assert_eq!(pipe.requests(), ["reload", "status", "reload"]);
    assert!(TURNS.tickets.lock().unwrap().get(&control.root).is_none());
}

#[test]
fn keys_stand_in_only_for_a_pipe_that_cannot_be_reached() {
    use Failure::*;
    let through = |failure: Failure| {
        prefer_channel(|| Err::<&str, _>(efmr_control::SPEC.error(failure)), |error| Ok(error.failure.code()))
    };
    for failure in [NotRunning, TooOld, Unavailable, NotElevated, Foreign] {
        assert_eq!(through(failure.clone()).unwrap(), failure.code());
    }
    // Once a request may have reached the game, its outcome counts.
    for failure in [Busy, Timeout, Disconnected, Remote { error: "not_ready".into(), reason: None, detail: None }] {
        let error = through(failure.clone()).unwrap_err();
        assert_eq!(error.downcast_ref::<ControlError>().unwrap().failure, failure);
    }
}

#[test]
fn eff_waits_for_hiding_as_for_a_reload_and_tells_details() {
    let pipe = FakePipe::serve(|request| match request.command.as_str() {
        "mods" => {
            std::thread::sleep(Duration::from_millis(600));
            Answer::Json(json!({ "ok": true, "hidden": true, "changed": true }))
        }
        _ => Answer::Json(json!({ "ok": false, "error": "reload_failed", "reason": "prepare", "message": "Unknown setting: x" })),
    });
    let eff = pipe.control(&eff_control::SPEC);
    assert!(eff.set_hidden(true).unwrap().hidden);
    let error = eff.reload().unwrap_err();
    assert!(error.to_string().contains("Unknown setting: x"), "{error}");
    let mut release = vec![0; 8];
    release.extend([0xbd, 0x04, 0xef, 0xfe]);
    release.resize(36, 0);
    release[8 + 16 + 2] = 2;
    release[8 + 20 + 2] = 35;
    assert_eq!((eff_control::SPEC.read_version)(&release).as_deref(), Some("2.0.35.0"));
}

#[test]
fn loaded_scripts_follow_the_pages_and_never_come_in_part() {
    let (sender, pages) = channel::<Value>();
    let pipe = FakePipe::serve(move |_| Answer::Json(pages.recv().unwrap()));
    let control = pipe.control(&efmr_control::SPEC);
    let page = |files: &[&str], next: Value| json!({ "ok": true, "generation": 42, "files": files, "next": next });
    sender.send(page(&[r"Mods\佩丽卡\a.ini"], json!(512))).unwrap();
    sender.send(page(&["mods/佩丽卡/A.ini", "Core/EFMI/main.vkini"], json!(719))).unwrap();
    sender.send(page(&[], json!(null))).unwrap();
    let loaded = efmr_control::loaded_scripts(&control, 42).unwrap();
    assert_eq!(loaded.files, [r"Mods\佩丽卡\a.ini", r"Core\EFMI\main.vkini"]);
    assert_eq!(pipe.requests(), ["files 42 0", "files 42 512", "files 42 719"]);
    for last in [page(&[], json!(7)), page(&[r"..\outside.ini"], json!(null)), page(&[], json!("8")), page(&["C:/x"], json!(null))] {
        sender.send(page(&["Mods/before.ini"], json!(7))).unwrap();
        sender.send(last).unwrap();
        assert_eq!(code(efmr_control::loaded_scripts(&control, 42)), "protocol");
    }
    sender.send(json!({ "ok": true, "generation": 43, "files": [], "next": null })).unwrap();
    assert_eq!(efmr_control::loaded_scripts(&control, 42).unwrap_err().remote(), Some("stale"));
}

fn list(value: Value) -> ControlListReply {
    serde_json::from_value(value).unwrap()
}

#[test]
fn animation_tracks_belong_to_their_mod_and_use_runtime_indices() {
    let found = list(json!({ "generation": 8, "animations": [
        { "index": 3, "source": "Mods/Role/Outfit/parts/skirt.efvk", "name": "Skirt",
          "active": false, "paused": false, "group": "dress", "speed": 2.0 }
    ] }));
    let groups = efmr_control_list::organize(&found, false, |_| 2, |group| group.id.clone());
    assert_eq!(groups[0].title, r"mods\role\outfit");
    let item = &groups[0].items[0];
    assert_eq!(item.target.indices, [3]);
    assert!(item.enabled && matches!(&item.kind, ControlKind::Animation { active: false, group, .. } if group == "dress"));
}

#[test]
fn efmr_controls_keep_what_a_player_can_recognise_and_use() {
    let action = |writes: Value, run: bool| json!({ "writes": writes, "page": null, "close": false, "run": run });
    let set = |variable: &str, operand: f64, value: f64| json!([{ "variable": variable, "kind": "set", "operand": operand, "value": value }]);
    let key = |index: u32, scope: &str, section: &str, kind: &str, keys: &[&str]| {
        json!({ "index": index, "scope": scope, "section": section, "type": kind, "keys": keys, "back": [], "steps": 3, "current": 1, "on": true })
    };
    let coat = r"mods\perlica\coat\coat.ini";
    let found = list(json!({
        "generation": 9,
        "keys": [
            key(0, coat, "keycoat", "cycle", &["f8"]),
            key(1, coat, "keyhold", "hold", &["f9"]),
            key(2, coat, "keyhidden", "toggle", &[]),
            key(3, r"core\efmi\library.ini", "keylib", "toggle", &["f5"]),
            key(4, r"mods\perlica\hair\sub\hair.ini", "keyhair", "toggle", &["ctrl f8"]),
        ],
        "menus": [{ "index": 0, "scope": "panel", "section": "nativemenuwardrobe", "active": true, "open": false, "page": 1, "controls": [
            { "id": 1, "kind": "button", "image": r"resource\panel\outfit", "enabled": true, "primary": action(set(r"$\panel\outfit", 2., 2.), false), "secondary": null },
            { "id": 2, "kind": "button", "image": null, "enabled": true, "primary": action(set(r"$\panel\tint", 0., 1.), false), "secondary": action(json!([]), true) },
            { "id": 3, "kind": "button", "image": "resourcenext", "enabled": true, "primary": action(json!([]), false), "secondary": null },
            { "id": 4, "kind": "button", "image": null, "enabled": true, "primary": action(json!([]), true), "secondary": null },
            { "id": 5, "kind": "slider", "image": null, "enabled": false, "variable": r"$\panel\tint", "value": 0.5, "min": 1, "max": 0 },
            { "id": 6, "kind": "pad", "image": null, "enabled": true },
        ] }, { "index": 1, "scope": r"mods\perlica\coat\menu.ini", "section": "nativemenuextra", "active": false, "controls": [
            { "id": 1, "kind": "button", "image": "resourcebig", "enabled": true, "primary": action(json!([{ "variable": r"$\x\big", "kind": "cycle", "operand": 3, "value": 0 }]), false) },
        ] }],
    }));
    let title = |group: &efmr_control_list::ScriptGroup| group.folders.as_ref().map_or(group.id.clone(), |folders| folders.join(" / "));
    let groups = efmr_control_list::organize(&found, false, |_| 2, title);
    let names: Vec<_> = groups.iter().map(|group| (group.title.as_str(), group.items.iter().map(|item| item.label.as_str()).collect::<Vec<_>>())).collect();
    assert_eq!(names, [("perlica / coat", vec!["coat", "big"]), ("perlica / hair", vec!["hair"]), ("panel", vec!["outfit", "tint", "tint"])]);
    let [coat, big] = &groups[0].items[..] else { unreachable!() };
    assert!(matches!(&coat.kind, ControlKind::Key { back: true, current: Some(1), chords, .. } if chords[..] == ["f8"]));
    assert_eq!((big.enabled, big.menu.as_deref()), (false, Some("extra")));
    let [outfit, tint, slider] = &groups[2].items[..] else { unreachable!() };
    assert!(matches!(outfit.kind, ControlKind::Button { selected: Some(true), secondary: false, .. }));
    assert!(matches!(&tint.kind, ControlKind::Button { selected: Some(false), secondary: true, detail, .. } if detail == "= 0"));
    assert_eq!(slider.kind, ControlKind::Slider { value: 0.5, min: 0., max: 1., step: None });
    assert_eq!((slider.target.generation, &slider.target.indices), (Some(9), &vec![0, 5]));
    let hidden = efmr_control_list::organize(&found, true, |_| 2, title);
    assert!(hidden.iter().flat_map(|group| &group.items).all(|item| !item.enabled));
    assert!(efmr_control_list::organize(&ControlListReply::default(), false, |_| 2, title).is_empty());
}

#[test]
fn eff_controls_follow_the_state_of_their_mod() {
    let found = list(json!({ "generation": 5, "mods": [
        { "index": 0, "id": "outfit", "root": r"D:\x", "enabled": true, "keysEnabled": true,
          "keys": [
            { "index": 0, "id": "衣装切换", "type": "cycle", "key": "NUMPAD1", "variable": "$switch", "value": 1 },
            { "index": 1, "id": "increase", "type": "hold", "key": "UP", "variable": "$shape", "value": 0 },
            { "index": 2, "id": "", "type": "toggle", "key": "F5", "variable": "$glow", "value": 0 },
            { "index": 3, "id": "", "type": "press", "key": "F6", "variable": "", "value": 0 },
          ],
          "actions": [{ "index": 0, "id": "ActionToggle" }, { "index": 1, "id": "" }],
          "values": [
            { "index": 0, "variable": "$shape", "value": 0.5, "min": 0, "max": 1, "integer": false },
            { "index": 1, "variable": "$count", "value": 3, "min": null, "max": null, "integer": true },
          ] },
        { "index": 2, "id": "quiet", "enabled": true, "keysEnabled": false,
          "keys": [{ "index": 0, "id": "k", "type": "press", "key": "F7" }], "values": [{ "index": 0, "variable": "$a", "value": 1, "min": 0, "max": 2 }] },
        { "index": 3, "id": "empty", "enabled": true, "keysEnabled": true },
    ] }));
    let groups = eff_control_list::organize(&found, false, |entry| entry.id.clone());
    let items: Vec<_> = groups.iter().map(|group| group.items.iter().map(|item| (item.label.as_str(), item.enabled)).collect::<Vec<_>>()).collect();
    assert_eq!(items, [
        vec![("衣装切换", true), ("glow", true), ("ActionToggle", true), ("shape", true), ("count", true)],
        vec![("k", false), ("a", true)],
    ]);
    let last = |index: usize| &groups[0].items[index];
    assert_eq!(last(3).kind, ControlKind::Slider { value: 0.5, min: 0., max: 1., step: None });
    assert_eq!(last(4).kind, ControlKind::Number { value: 3., min: None, max: None, step: Some(1.) });
    assert_eq!((last(2).target.kind, &last(2).target.indices), (TargetKind::Action, &vec![0, 0]));
}
