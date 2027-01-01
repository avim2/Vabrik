// Vabrik: native Windows desktop app (egui). Replaces app\server.mjs + app\public\*.
// (not for the unit tests: without a console of their own, every small program they start would get a window, and it stays)
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod arch;
mod atnames;
mod attach;
mod autoteam;
mod autotook;
mod barred;
mod exam;
mod away;
mod termdesk;
mod atwork;
mod board;
mod bring;
mod cards;
mod chain;
mod chatpull;
mod chats;
mod claude;
mod codex;
mod devin;
mod egress;
mod far;
mod fillin;
mod freecmd;
mod abreast;
mod accounts;
mod alone;
mod freedom;
mod gamekit;
mod gemini;
mod gitbash;
mod gone;
mod google;
mod handover;
mod hooks;
mod halts;
mod checkin;
mod holdout;
mod install;
mod kit;
#[cfg(windows)]
mod letin;
#[cfg(unix)]
#[path = "linux/letin.rs"]
mod letin;
mod made;
#[cfg(windows)]
mod maxmode;
#[cfg(unix)]
#[path = "linux/maxmode.rs"]
mod maxmode;
mod mode;
mod models;
mod move_pc;
mod mqueue;
mod nocode;
mod nodes;
mod place;
mod plans;
mod played;
mod playbooks;
mod points;
mod policies;
mod remove;
mod renew;
mod whatsnew;
mod when;
#[cfg(windows)]
mod rights;
#[cfg(unix)]
#[path = "linux/rights.rs"]
mod rights;
mod rounds;
mod rules;
mod running;
mod runs;
mod saved;
mod aside;
mod keeps;
mod byword;
mod ladder;
mod second;
mod twomakers;
mod stepup;
mod stopwork;
mod commands;
mod connect;
mod plugins;
mod topic;
mod context;
mod core;
mod notes;
mod os;
mod notices;
mod onefile;
mod options;
mod own;
mod passon;
mod pause;
mod pages;
mod pagewin;
mod phone;
mod pieces;
mod phoneask;
mod phoneback;
mod phoneplace;
mod suggest;
mod phonechats;
mod phoneset;
mod phonework;
mod pictures;
mod phonefiles;
#[cfg(feature = "voice")]
mod phonevoice;
mod projects;
mod question;
mod queue;
mod cloud;
mod cloudwork;
mod pullfix;
mod pulls;
mod pushlook;
mod sched;
mod score;
mod search;
mod seen;
mod spectrum;
mod spot;
mod finds;
mod judged;
mod stands;
mod tidy;
mod store;
mod subagents;
mod web;
mod swarm;
mod asis;
mod ask;
mod boxpc;
#[allow(dead_code)]
mod boxunit;
#[cfg_attr(windows, allow(dead_code))]
mod wordsetup;
mod askname;
#[cfg(windows)]
mod onpath;
#[cfg(unix)]
#[path = "linux/onpath.rs"]
mod onpath;
mod practice;
mod tested;
mod testrun;
mod timeline;
mod track;
mod toolbox;
mod screen;
mod selftest;
mod service;
mod sets;
mod shorts;
mod skills;
mod signin;
mod ui;
mod research;
/// the lines of a change, as the phone and the terminal number them
#[path = "../android/src/lines.rs"]
mod lines;
mod learned;
mod prints;
mod listen;
mod lookup;
#[cfg(windows)]
mod media;
#[cfg(unix)]
#[path = "linux/media.rs"]
mod media;
mod timed;
mod updates;
mod util;
mod voice;

/// the end of the program. Not the usual way out: Windows' own reader for PDFs keeps a graphics device that it lets go of only while the
/// program is being taken down, and that aborts it (0xC0000409) once a page was drawn, so a finished run looked like a crash. What was
/// written goes out first; everything else has ended by itself before this
fn end(code: i32) -> ! {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    os::end(code)
}

use os::attach_console;

/// its own key and list of PCs, apart from this PC's desk; `--shots <dir> --addr <host:port> --code <code>` is the tests' run
fn control_main(args: &[String]) -> i32 {
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let cfg = util::Config::load(&|k| std::env::var(k).ok());
    let state = get("--state").map(std::path::PathBuf::from).unwrap_or_else(|| cfg.state_dir.join("control"));
    let name = Some(crate::os::pc_name()).filter(|n| !n.is_empty()).unwrap_or_else(|| "My other PC".into());
    let shots = get("--shots").map(|d| vabrik_phone::Shots::new(d.into(), get("--addr").unwrap_or_default(), get("--code").unwrap_or_default()));
    // Windows' own Open window, over this one (the tests name the files instead)
    let pick: vabrik_phone::Picker = match get("--pick") {
        Some(l) => vabrik_phone::stand_in_picker(&l),
        None => std::sync::Arc::new(|| media::pick(ui::outside::front_window() as isize)),
    };
    // a page of the other PC, in the same window without a network as one of this PC's own (pagewin.rs)
    let pages = state.join("pages");
    let _ = std::fs::remove_dir_all(&pages);
    let test = cfg.test_mode;
    let page: vabrik_phone::Pager = std::sync::Arc::new(move |_, html| {
        let f = pages.join(format!("{}.html", util::rand_hex(8)));
        std::fs::create_dir_all(&pages).and_then(|_| std::fs::write(&f, html)).map_err(|e| e.to_string())?;
        pagewin::open(&cfg, &f).map(|_| ())
    });
    // its files go into this PC's Downloads, and from there nothing is opened: only shown where it is
    let keep = vabrik_phone::Keeper {
        dir: if test { None } else { move_pc::downloads() }.unwrap_or(state.join("Downloads")).join("Vabrik"),
        show: std::sync::Arc::new(projects::reveal),
    };
    vabrik_phone::controller_main(state, &name, shots, pick, page, keep, ui::again::lean)
}

fn main() {
    // Windows watches some programs it starts for troubles with this version of Windows, and says so in this word. A browser that finds it starts
    // itself anew and leaves the pipes behind over which we talk to it: check_page failed all day long in such a Vabrik (31 Dec 2026). It is
    // about this program alone, so nothing that is started from here hears of it.
    // SAFETY: the first thing that happens here, there is no other thread yet
    unsafe { std::env::remove_var("__COMPAT_LAYER") };
    let args: Vec<String> = std::env::args().skip(1).collect();
    // this same program once more, only to open files that others made (toolbox/apart.rs)
    if args == [toolbox::apart::READ] {
        end(toolbox::apart::serve());
    }
    // ends what a Vabrik that is gone has started (os/linux.rs)
    #[cfg(unix)]
    if args.iter().any(|a| a == "--watch-over") {
        return os::watch_over();
    }
    // max mode (maxmode.rs): what Windows starts once after the restart, and the way back without a window
    if let Some(how) = args.iter().find_map(|a| match a.as_str() { "--max-start" => Some("--max"), "--back-start" => Some("--back"), _ => None }) {
        return maxmode::start_again(how);
    }
    if args.iter().any(|a| a == "--normal") {
        let r = maxmode::normal(&util::find_llmroot());
        let t = match &r {
            Ok(true) => "Everything is as it was before max mode. Restart Windows, and your other programs start again.".to_string(),
            Ok(false) => "Max mode is not on, so there was nothing to put back.".to_string(),
            Err(e) => e.clone(),
        };
        os::ask(&t, if r.is_ok() { os::Asks::Note } else { os::Asks::Warn });
        std::process::exit(r.is_err() as i32);
    }
    // what Windows' list of apps starts, and "Remove Vabrik" at its entry in a Linux menu (remove.rs)
    if args.iter().any(|a| a == "--remove") {
        // (a desktop that has no window for a question: in a terminal, which stays until Enter)
        #[cfg(unix)]
        if !args.iter().any(|a| a == "--quiet") && os::nothing_to_ask_with() {
            let r = os::in_window(&util::my_exe().unwrap_or_default().to_string_lossy(), "--remove; printf '\\nEnter closes this window. '; read x");
            std::process::exit(r.is_err() as i32);
        }
        std::process::exit(remove::main(&args));
    }
    if args.iter().any(|a| a == "--version") {
        attach_console();
        println!("{}", renew::VERSION);
        return;
    }
    // the setup program is this program, built with OD_SETUP and with its files attached (install.rs)
    if option_env!("OD_SETUP").is_some() || args.iter().any(|a| a == "--install") {
        end(install::main(&args));
    }
    // a headless node for the owner's other PCs (and the tests' second instance); JSON lines on stdout
    if args.iter().any(|a| a == "--node-host") {
        end(nodes::host_main(&args));
    }
    // without a window, for the program that asks from a terminal (ask.rs)
    if args.iter().any(|a| a == "--serve") {
        end(ask::serve_main(args.iter().any(|a| a == "--stay"), args.iter().any(|a| a == "--as-is")));
    }
    // this PC as a controller of another PC's desk, in its own window (My PCs page, or a shortcut)
    if args.iter().any(|a| a == "--control") {
        end(control_main(&args));
    }
    if args.iter().any(|a| a == "--phone-demo") {
        attach_console();
        end(selftest::run_phone_demo(&args));
    }
    #[cfg(feature = "voice")]
    if args.iter().any(|a| a == "--voice-tool") {
        // the voice workbench (render, measure, round trip); no window
        attach_console();
        end(voice::tool::run(&args));
    }
    #[cfg(feature = "voice")]
    if args.iter().any(|a| a == "--selftest-voice") {
        attach_console();
        end(selftest::run_voice());
    }
    if args.iter().any(|a| a == "--notice-test") {
        return ui::outside::notice_test();
    }
    if args.iter().any(|a| a == "--selftest-phone") {
        attach_console();
        end(selftest::run_phone());
    }
    // the owner's two files for Google tried by hand (notices.rs); no window
    if args.iter().any(|a| a == "--try-notices") {
        attach_console();
        std::process::exit(notices::try_main(&args));
    }
    if args.iter().any(|a| a == "--selftest-notices") {
        attach_console();
        std::process::exit(selftest::run_notices());
    }
    if args.iter().any(|a| a == "--selftest-chats") {
        attach_console();
        end(selftest::run_chats());
    }
    if args.iter().any(|a| a == "--selftest") {
        attach_console();
        let code = selftest::run();
        end(code);
    }
    if let Some(i) = args.iter().position(|a| a == "--ui-test") {
        attach_console();
        let out = args.get(i + 1).cloned().unwrap_or_else(|| ".".into());
        end(selftest::ui_test(std::path::Path::new(&out)));
    }
    if let Some(i) = args.iter().position(|a| a == "--live-test") {
        // the real local models (GPU); not part of --selftest
        attach_console();
        let out = args.get(i + 1).cloned().unwrap_or_else(|| ".".into());
        end(ui::livetest::run(std::path::Path::new(&out)));
    }
    if let Some(i) = args.iter().position(|a| a == "--live-test2") {
        // the features built since --live-test, with the real local models, across a close and reopen; not part of --selftest
        attach_console();
        let out = args.get(i + 1).cloned().unwrap_or_else(|| ".".into());
        end(ui::livetest::livetest2::run(std::path::Path::new(&out), &args));
    }
    if let Some(i) = args.iter().position(|a| a == "--try-lookups") {
        // a real local model that may look things up, on the questions given (GPU, and the web if they need it); not part of --selftest
        attach_console();
        end(selftest::try_lookups(&args[i + 1..]));
    }
    if let Some(i) = args.iter().position(|a| a == "--try-files") {
        // one message with files to a company's real model, on the owner's sign-in; not part of --selftest
        attach_console();
        end(selftest::try_files(&args[i + 1..]));
    }
    if let Some(i) = args.iter().position(|a| a == "--try-tools") {
        // a real model with Vabrik's own tools, on questions about a folder (GPU, or a company's sign-in); not part of --selftest
        attach_console();
        end(selftest::try_tools(&args[i + 1..]));
    }
    if let Some(i) = args.iter().position(|a| a == "--tool") {
        // what one of Vabrik's own tools tells a model about a folder (toolbox/way.rs)
        attach_console();
        end(toolbox::way::command(&args[i + 1..]));
    }
    if let Some(i) = args.iter().position(|a| a == "--listen") {
        // what the tool listen tells a model about a sound or video file (listen.rs)
        attach_console();
        end(listen::command(&args[i + 1..]));
    }
    if let Some(i) = args.iter().position(|a| a == "--prewarm-measure") {
        // reads one card's model files twice (into the OS file cache, then again from it) and prints the times; no server runs
        attach_console();
        let card = args.get(i + 1).cloned().unwrap_or_default();
        end(selftest::prewarm_measure(&card));
    }
    let mut shot = None;
    if let Some(i) = args.iter().position(|a| a == "--screenshot") {
        attach_console();
        let Some(file) = args.get(i + 1) else {
            eprintln!("--screenshot needs a file name");
            end(2);
        };
        let val = |flag: &str| args.iter().position(|a| a == flag).and_then(|k| args.get(k + 1)).cloned();
        shot = Some(ui::ShotCfg {
            file: file.into(),
            select_first: args.iter().any(|a| a == "--select-first-session"),
            card: val("--shot-card"),
            prompt: val("--shot-ask").or_else(|| val("--shot-prompt")),
            ask: args.iter().any(|a| a == "--shot-ask"),
            width: val("--shot-width").and_then(|w| w.parse().ok()),
        });
    }
    // a newer version that was fetched goes in before the window opens (renew.rs)
    if shot.is_none() && args.is_empty() && renew::at_start(&util::Config::from_env(), false) {
        return;
    }
    let code = ui::run(shot);
    end(code);
}
