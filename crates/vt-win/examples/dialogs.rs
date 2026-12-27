//! What Mac_into_pc does with the windows for Open and Save of other programs, without the panel: hears of them, reads and hides them, and answers.
//! For a desktop that nobody sees: on the visible one it takes the window of a program away from somebody.
//! `dialogs <log> <what> [seconds]`: `answer:C:\a.txt|C:\b.txt#1` (type 1, counted from 0), `exact:C:\a.txt` (this file and no other),
//! `keep:C:\folder` (the name that stands there, into this folder), `cancel`, `back` (shows it again), `bring:C:\folder|name#1`
//! (shows it again there), `hold`, `news` (holds it, and says what happens to it). One line a word into the log, with ms since the window was heard of.
//! `dialogs watchdog <pid>`: what the helper of Mac_into_pc does for these windows when it ends.
use std::io::Write;
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};
use vt_win::{dialogs, folders, taskbar};

#[path = "common/endings.rs"]
mod endings;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [w, pid] = &args[..] { if w == "watchdog" { taskbar::wait_for_exit(pid.parse().expect("a number")); return folders::restore(); } }
    let (Some(log), Some(what)) = (args.first().cloned(), args.get(1).cloned()) else { return eprintln!("dialogs <log> <what> [seconds]") };
    let early = std::env::var("LATE").is_err(); // without the early veil: hidden only when read
    if std::env::var("ENDINGS").is_ok() { endings::show(); }
    let seconds = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(20);
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let _on = dialogs::start(move |h| { let _ = tx.lock().unwrap().send((h, Instant::now())); }).expect("it listens");
    let say = move |t: Instant, s: String| { let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&log).unwrap(); let _ = writeln!(f, "{} {s}", t.elapsed().as_millis()); };
    say(Instant::now(), "listens".into());
    let until = Instant::now() + Duration::from_secs(seconds);
    let mut done: Vec<i64> = Vec::new();
    while let Ok((h, t)) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
        if done.contains(&h) { continue; }
        done.push(h);
        say(t, format!("heard {h} up {}", dialogs::is_up(h)));
        let Some(hidden) = dialogs::hold(h) else { say(t, "not held".into()); continue };
        if early { say(t, format!("early {} up {}", hidden.hide_early(Duration::from_secs(10)), dialogs::is_up(h))); }
        let asked = match dialogs::read_soon(h, Duration::from_secs(3)) { Ok(a) => a, Err(e) => { say(t, format!("not {e:?}")); continue } };
        say(t, format!("read {} up {}", serde_json::to_string(&asked).unwrap(), dialogs::is_up(h)));
        if !hidden.hide() { say(t, "not hidden".into()); continue }
        say(t, format!("hidden up {}", dialogs::is_up(h)));
        while !dialogs::is_up(h) && t.elapsed() < Duration::from_secs(5) { std::thread::sleep(Duration::from_millis(2)); }
        say(t, format!("again {}", dialogs::read(h).map_or_else(|e| format!("{e:?}"), |a| serde_json::to_string(&a).unwrap())));
        say(t, format!("several {:?}", dialogs::several(h)));
        say(t, format!("owner {} stands {:?} program {}", dialogs::owner(h), dialogs::stands(dialogs::owner(h)), dialogs::program(h).rsplit('\\').next().unwrap_or_default()));
        let (word, rest) = what.split_once(':').unwrap_or((&what, ""));
        let (rest, at) = rest.split_once('#').map_or((rest, None), |(r, a)| (r, a.parse::<usize>().ok()));
        let (send, news) = mpsc::channel();
        if word != "hold" { hidden.free(); } // here nobody else gets the keys
        let _follow = dialogs::follow(h, move |n| { let _ = send.send(n); }).expect("it follows");
        match word {
            "answer" | "exact" => say(t, format!("answered {:?}", dialogs::answer(h, &rest.split('|').map(String::from).collect::<Vec<_>>(), at, word == "exact"))),
            "keep" => say(t, format!("answered {:?}", dialogs::name(h).ok_or(String::new()).and_then(|n| dialogs::keep(h, rest, &n)))),
            "cancel" => say(t, format!("cancelled {:?}", dialogs::cancel(h))),
            "bring" => { let (f, n) = rest.split_once('|').unwrap_or((rest, "")); dialogs::bring(h, Some(f), Some(n), at); drop(hidden); say(t, "brought".into()); continue }
            "back" => { drop(hidden); say(t, "back".into()); continue }
            _ => {}
        }
        let end = Instant::now() + Duration::from_secs(if matches!(word, "answer" | "exact" | "keep" | "cancel") { 6 } else { seconds });
        while dialogs::is_there(h) && Instant::now() < end {
            if let Ok(n) = news.recv_timeout(Duration::from_millis(300)) { say(t, format!("{n:?} up {} asks {} there {}", dialogs::is_up(h), dialogs::is_asking(h), dialogs::is_there(h))); }
        }
        say(t, format!("there {} asks {} name {:?}", dialogs::is_there(h), dialogs::is_asking(h), dialogs::name(h)));
        drop(hidden);
        say(t, "end".into());
    }
}
