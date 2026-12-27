//! The scenes of the rounds in which the moving of icons was repaired (scripts r2-page, r3-page and bench), each with the result that ui/desktop.js
//! gives today. Where a script gave only numbers, the numbers are here.
use super::{model::{Given, Model, Mods, Sys}, places::*, play::{at, entry, Pc, CTRL, MINE, NONE, PUB}};
use std::collections::BTreeMap;

fn sys(l: &[&str]) -> Vec<Sys> { l.iter().map(|k| match *k { "computer" => ("mac_into_pc:computer", "This PC"), "home" => ("C:\\Users\\x", "x"), _ => ("mac_into_pc:trash", "Trash") }).zip(l).map(|((p, n), k)| Sys { kind: (*k).into(), path: p.into(), name: n.into() }).collect() }
fn f(n: usize) -> Vec<String> { (0..n).map(|i| format!("f{i:02}")).collect() }
fn refs(l: &[String]) -> Vec<&str> { l.iter().map(String::as_str).collect() }
/// f00, f01, … in columns of `rows`, the first column at `from`.
fn in_rows(l: &[String], rows: i32, from: i32) -> Vec<(&str, i32, i32)> { l.iter().enumerate().map(|(i, n)| (n.as_str(), from + i as i32 / rows, i as i32 % rows)).collect() }
fn many(n: usize, rows: i32, more: Given) -> Pc { let l = f(n); Pc::with(&refs(&l), &in_rows(&l, rows, 0), more, 1706.6667, 1066.6667) }
fn icon(icon: i32) -> Given { Given { icon, ..Given::default() } }
fn sorted(by: &str) -> Given { Given { sort: by.into(), ..Given::default() } }
fn with(system: &[&str]) -> Given { Given { system: sys(system), ..Given::default() } }
/// a, b, c, d in the first column and a folder.
fn five() -> Pc { Pc::files(&["a", "b", "c", "d", "Box"], &[("a", 0, 0), ("b", 0, 1), ("c", 0, 2), ("d", 0, 3), ("Box", 3, 3)]) }
const FAR: &[(f64, f64, f64, f64)] = &[(30., 60., 170., 170.)];

// ---------- r2-page a: the mouse ----------
#[test]
fn a_drag_ends_where_the_outline_was() {
    let mut p = many(12, 9, Given::default());
    p.hold("f04"); p.go(8, 3);
    assert_eq!(p.land().as_deref(), Some("8,3"));
    p.drop(); p.clean();
    assert_eq!(p.stands("f04"), "8,3");
    // A lasso over all of them.
    p.go(6, 8); p.press(0, NONE); let (x, y) = p.at; p.to(x + 20., y - 5., true); p.go(0, 0);
    assert!(p.m.sel.contains(&at("f05")));
    p.free(0, NONE); p.clean();
}
#[test]
fn the_right_button_in_the_middle_of_a_drag() {
    let mut p = many(12, 9, Given::default());
    p.hold("f04"); p.go(8, 3); p.press(2, NONE); p.free(2, NONE);
    assert!(p.menu.is_empty() && !p.carried("f04"), "no menu, and out of the hand");
    p.drop(); p.clean();
    assert_eq!(p.stands("f04"), "0,4");
    // The left one let go first: nobody meant this place.
    p.hold("f04"); p.go(8, 3); p.press(2, NONE); p.free(0, NONE); p.free(2, NONE); p.pass(400.); p.clean();
    assert_eq!(p.stands("f04"), "0,4");
    // In a lasso, and as a plain click.
    let mut p = five();
    p.go(6, 5); p.press(0, NONE); p.go(4, 3); p.go(0, 0); p.press(2, NONE); p.free(2, NONE);
    assert!(p.menu.is_empty() && p.m.lasso.is_none());
    p.free(0, NONE); p.click("a", NONE); p.press(2, NONE); p.free(2, NONE);
    assert!(!p.menu.is_empty());
}
#[test]
fn escape_puts_back_and_the_next_drag_works() {
    let mut p = many(12, 9, Given::default());
    p.hold("f04"); p.go(8, 3); p.key("Escape", NONE); p.clean();
    p.go(7, 3); p.clean(); p.drop();
    assert_eq!(p.stands("f04"), "0,4");
    p.hold("f05"); p.go(8, 3);
    assert_eq!(p.land().as_deref(), Some("8,3"));
    p.drop(); p.clean();
    assert_eq!((p.stands("f05"), p.stands("f04")), ("8,3".into(), "0,4".into()));
    // From a Finder window afterwards, twice.
    p.from(&[&at("f04")], 7, 7, ""); assert_eq!(p.stands("f04"), "7,7");
    p.from(&[&at("f04")], 3, 2, ""); assert_eq!(p.stands("f04"), "3,2");
}
#[test]
fn what_was_held_before_says_nothing_about_files_from_a_finder_window() {
    for how in ["Escape", "lost", "unheard"] {
        let mut p = Pc::with(&["a", "b"], &[("mac_into_pc:computer", 0, 0), ("mac_into_pc:trash", 0, 1), ("a", 0, 3), ("b", 0, 5)], with(&["computer", "trash"]), 1706.6667, 1066.6667);
        p.hold("mac_into_pc:computer"); let (x, y) = p.at; p.to(x - 200., y, true);
        match how { "Escape" => { p.key("Escape", NONE); p.free(0, NONE); } "lost" => p.m.lost(), _ => { p.m.held = 0; p.to(500., 500., false); } }
        p.clean(); p.pass(100.);
        p.over(&[&at("a")], 5, 4);
        assert_eq!(p.land().as_deref(), Some("5,4"), "{how}");
        p.from(&[&at("a")], 5, 4, "");
        assert_eq!((p.stands("a"), p.stands("mac_into_pc:computer")), ("5,4".into(), "0,0".into()), "{how}");
    }
    // Nothing chosen any more, and a file of another folder.
    let mut p = many(12, 8, with(&["computer", "trash"]));
    p.hold("mac_into_pc:computer"); let (x, y) = p.at; p.to(x - 200., y, true); p.key("Escape", NONE); p.free(0, NONE); p.key("Escape", NONE);
    p.over(&["D:\\q"], 5, 4);
    assert_eq!(p.land().as_deref(), Some("5,4"));
}
#[test]
fn held_files_that_somebody_deletes_or_writes_anew() {
    let mut p = many(12, 9, Given::default());
    p.choose(&["f04", "f05"]); p.hold("f04"); p.go(8, 3); p.goes("f04"); p.go(8, 3); p.drop(); p.clean();
    assert_eq!((p.stands("f05"), p.m.words.clone(), p.did()), ("8,4".into(), None, "[]".into()), "the other one goes on");
    let mut p = many(12, 9, Given::default());
    p.choose(&["f05", "f04"]); p.hold("f04"); p.go(8, 3); p.goes("f05"); p.go(8, 3);
    assert_eq!(p.land().as_deref(), Some("8,3"));
    p.drop(); p.clean(); assert_eq!(p.stands("f04"), "8,3");
    // Gone, and back in the next reading.
    let mut p = many(12, 8, Given::default());
    p.hold("f04"); p.go(5, 3); let e = p.goes("f04"); p.disk.push(e); p.m.folder_changed(); p.pass(100.); p.go(5, 4);
    assert!(!p.carried("f04"));
    let o = p.land(); p.drop(); p.clean();
    assert_eq!((o.as_deref(), p.stands("f04").as_str()), (Some("5,4"), "5,4"));
    // Gone for good.
    let mut p = five();
    p.hold("a"); p.go(5, 5); p.goes("a"); p.go(5, 6);
    assert_eq!(p.land().as_deref(), Some("5,6"));
    p.drop(); p.clean();
    assert_eq!((p.all().as_str(), p.did().as_str()), ("Box 3,3; b 0,1; c 0,2; d 0,3", "[]"));
    // A group of which one is replaced by its program.
    let mut p = five();
    p.choose(&["a", "b"]); p.hold("b"); p.go(5, 5); let e = p.goes("a"); p.disk.insert(0, e); p.m.folder_changed(); p.pass(300.); p.go(5, 6); p.drop(); p.clean();
    assert_eq!(p.all(), "Box 3,3; a 5,5; b 5,6; c 0,2; d 0,3");
    p.again();
}

// ---------- r2-page b: renaming, slow copies, the drag of Windows ----------
#[test]
fn an_icon_is_taken_while_its_new_name_is_on_the_way() {
    for (wait, enter) in [(0., false), (0., true), (300., false), (900., false)] {
        let mut p = Pc::files(&["New Folder", "b"], &[("New Folder", 0, 0), ("b", 0, 1)]);
        p.wait = wait;
        p.write("New Folder", "Letters");
        if enter { p.enter(); p.pass(300.); }
        p.hold(if enter { "Letters" } else { "New Folder" }); p.pass(150.); p.go(6, 4);
        assert_eq!(p.land().as_deref(), Some("6,4"));
        p.free(0, NONE); p.pass(2500.); p.clean();
        assert_eq!((p.all().as_str(), p.m.words.clone()), ("Letters 6,4; b 0,1", None), "{wait}");
        p.again();
    }
}
#[test]
fn renamed_by_another_program_while_it_is_in_the_hand() {
    let mut p = many(12, 9, Given::default());
    p.hold("f04"); p.go(8, 3); let i = p.disk.iter().position(|e| e.name == "f04").unwrap(); p.disk[i] = entry(&at("other")); p.m.folder_changed(); p.pass(200.); p.go(8, 3); p.drop(); p.clean();
    assert_eq!((p.stands("other"), p.m.words.clone()), ("0,4".into(), None));
}
#[test]
fn files_that_are_copied_slowly_stay_where_they_came_or_were_put() {
    let mut p = many(12, 9, Given::default());
    p.holds = "drop";
    p.from(&["D:\\big1", "D:\\big2"], 6, 4, ""); p.comes("big1");
    assert_eq!(p.stands("big1"), "6,4");
    p.drag("big1", 9, 7);
    assert_eq!(p.stands("big1"), "9,7");
    p.disk.push(entry(&at("big2"))); p.ended(Ok(vec![at("big1"), at("big2")])); p.clean();
    assert_eq!((p.stands("big1"), p.stands("big2")), ("9,7".into(), "6,4".into()));
    // Three of them: nobody jumps when the command ends.
    let mut p = many(12, 9, Given::default());
    p.holds = "drop";
    p.from(&["D:\\z", "D:\\m", "D:\\a"], 6, 4, ""); for n in ["z", "m", "a"] { p.comes(n); }
    let s = p.all(); p.ended(Ok(["z", "m", "a"].map(at).into())); p.clean();
    assert_eq!((p.all(), p.stands("z")), (s, "6,4".into()));
    // A name that stood elsewhere long ago comes where it is let go, read at once or in the middle.
    for middle in [false, true] {
        let mut p = Pc::files(&["a", "b", "c"], &[("a", 0, 0), ("b", 0, 1), ("c", 0, 2), ("old", 11, 6)]);
        p.holds = "drop";
        p.from(&["D:\\old"], 6, 4, ""); if middle { p.comes("old"); } else { p.disk.push(entry(&at("old"))); }
        p.ended(Ok(vec![at("old")]));
        assert_eq!(p.stands("old"), "6,4");
    }
}
#[test]
fn over_another_window_it_goes_on_as_a_drag_of_windows() {
    for how in ["move", "none", "copy", "link"] {
        let mut p = many(12, 9, Given::default());
        let was = p.all();
        p.hold("f04"); let (x, y) = p.at; p.to(x - 300., y, true); let id = p.leave.take().unwrap(); p.m.went(id, true); p.settle(); p.clean();
        assert_eq!(p.going.as_ref().unwrap().1, [at("f04")]);
        p.m.came_back(id, Ok(how.into()), p.now); p.pass(400.); p.clean();
        assert_eq!(p.all(), was);
        p.drag("f05", 8, 3); assert_eq!(p.stands("f05"), "8,3", "{how}"); p.clean();
    }
    let mut p = many(12, 9, Given::default());
    p.hold("f04"); let id = p.leave.take().unwrap(); p.m.went(id, true); p.settle(); p.m.came_back(id, Err("Dragging does not work right now.".into()), p.now); p.pass(400.); p.clean();
    assert_eq!(p.m.words.as_deref(), Some("Dragging does not work right now."));
}
#[test]
fn an_answer_that_comes_late_belongs_to_its_own_drag() {
    // The drag of Windows ends while the next icon is in the hand.
    let mut p = many(12, 9, Given::default());
    p.hold("f04"); let id = p.leave.take().unwrap(); p.m.went(id, true); p.settle();
    p.hold("f05"); p.go(8, 3); p.m.came_back(id, Ok("copy".into()), p.now); p.pass(50.);
    assert!(p.carried("f05"));
    p.go(8, 3); p.drop(); p.clean(); assert_eq!(p.stands("f05"), "8,3");
    // It never ends: the next ones work.
    let mut p = many(12, 9, Given::default());
    p.hold("f04"); let id = p.leave.take().unwrap(); p.m.went(id, true); p.settle();
    for (n, c, r) in [("f05", 8, 3), ("f04", 9, 1)] { p.drag(n, c, r); assert_eq!(p.stands(n), format!("{c},{r}")); p.clean(); }
    // "Out" for an older drag, and after the release.
    let mut p = many(12, 9, Given::default());
    p.hold("f04"); let old = p.leave.take().unwrap(); p.key("Escape", NONE); p.free(0, NONE); p.hold("f05"); p.m.went(old, true); p.settle();
    assert!(p.carried("f05") && p.drags == 0);
    p.go(8, 3); let two = p.leave.take().unwrap(); p.free(0, NONE); for _ in 0..2 { p.m.went(two, true); } p.pass(100.);
    assert_eq!((p.drags, p.stands("f05").as_str()), (0, "8,3")); p.clean();
}
#[test]
fn out_and_back_again_with_a_group() {
    // The answer comes before the news of the drop.
    let mut p = many(12, 9, with(&["computer", "trash"]));
    p.choose(&["f01", "f02", "f04"]); p.hold("f04"); let id = p.leave.take().unwrap(); p.m.went(id, true); p.settle();
    let l: Vec<String> = p.going.take().unwrap().1; p.over(&refs(&l), 7, 6);
    let o = p.land(); p.m.came_back(id, Ok("copy".into()), p.now); p.pass(30.); p.from(&refs(&l), 7, 6, ""); p.clean();
    assert_eq!((o.as_deref(), p.stands("f04").as_str(), p.stands("f01").as_str()), (Some("7,6"), "7,6", "7,3"));
    // Out, in, out, in: held at the last one.
    let mut p = five();
    p.choose(&["a", "b", "c"]); p.hold("c"); let id = p.leave.take().unwrap(); p.m.went(id, true); p.settle();
    let l = p.going.take().unwrap().1; p.over(&refs(&l), 7, 5); p.m.drag_left(); p.over(&refs(&l), 7, 5);
    assert_eq!(p.land().as_deref(), Some("7,5"));
    p.from(&refs(&l), 7, 5, "");
    assert_eq!((p.stands("a"), p.stands("b"), p.stands("c")), ("7,3".into(), "7,4".into(), "7,5".into()));
}
#[test]
fn news_of_other_files_does_not_touch_what_is_in_the_hand() {
    for kind in ["over", "leave", "drop"] {
        let mut p = many(12, 9, Given::default());
        p.hold("f04"); p.go(8, 3);
        match kind { "over" => p.over(&["D:\\q"], 12, 4), "leave" => p.m.drag_left(), _ => p.from(&["D:\\q"], 12, 4, "") }
        assert_eq!(p.land().as_deref(), Some("8,3"));
        p.drop(); p.clean();
        assert_eq!((p.stands("f04").as_str(), p.did().as_str()), ("8,3", "[]"), "{kind}");
    }
    // One arrives while another is in the hand.
    let mut p = five();
    p.hold("a"); p.go(5, 5); p.comes("0new");
    assert!(p.carried("a") && p.stands("0new") == "0,4");
    p.drop(); assert_eq!(p.stands("a"), "5,5"); p.clean(); p.again();
}

// ---------- r2-page d: groups with the Trash and folders, changes in the middle ----------
#[test]
fn a_group_never_falls_into_its_own_trash_or_folder() {
    let system = || with(&["home", "trash"]);
    for (other, at_) in [("mac_into_pc:trash", [(0, 1), (3, 3)]), ("x", [(3, 1), (0, 1)])] {
        let mut p = Pc::with(&["a", "b"], &[("a", 0, 0), ("b", 0, 5), ("mac_into_pc:trash", at_[0].0, at_[0].1), ("C:\\Users\\x", at_[1].0, at_[1].1)], system(), 1706.6667, 1066.6667);
        let path = if other == "x" { "C:\\Users\\x" } else { other };
        p.click(path, NONE); p.click("a", CTRL); p.hold("a"); p.go(0, 1);
        assert_eq!((p.m.over.clone(), p.land().as_deref()), (None, Some("0,1")));
        p.drop(); p.clean();
        assert_eq!((p.did().as_str(), p.stands("a").as_str(), p.stands(other).as_str()), ("[]", "0,1", "0,2"));
    }
    // All of them by one place down; and a lasso over three, moved the same way.
    let mut p = Pc::with(&["a", "b"], &[("a", 0, 0), ("b", 0, 1), ("mac_into_pc:trash", 0, 2), ("C:\\Users\\x", 3, 3)], system(), 1706.6667, 1066.6667);
    p.key("a", CTRL); p.hold("b"); p.go(0, 2); p.drop();
    assert_eq!((p.did().as_str(), p.all().as_str()), ("[]", "a 0,1; b 0,2; mac_into_pc:trash 0,3; x 3,4"));
    let mut p = Pc::with(&["a", "b"], &[("a", 0, 0), ("b", 0, 1), ("mac_into_pc:trash", 0, 2)], with(&["trash"]), 1706.6667, 1066.6667);
    p.go(1, 3); p.press(0, NONE); p.go(1, 2); p.go(0, 0); p.free(0, NONE); p.hold("b"); p.go(0, 2); p.drop();
    assert_eq!((p.did().as_str(), p.all().as_str()), ("[]", "a 0,1; b 0,2; mac_into_pc:trash 0,3"));
    // A folder that goes along.
    let mut p = Pc::files(&["a", "Box"], &[("a", 0, 0), ("Box", 0, 1)]);
    p.choose(&["Box", "a"]); p.hold("a"); p.go(0, 1); p.drop();
    assert_eq!((p.did().as_str(), p.all().as_str()), ("[]", "Box 0,2; a 0,1"));
    // The control: a file let go on the Trash goes there.
    let mut p = Pc::with(&["a", "b"], &[("a", 2, 1), ("b", 2, 2), ("mac_into_pc:trash", 2, 3)], with(&["trash"]), 1706.6667, 1066.6667);
    p.drag("b", 2, 3);
    assert_eq!(p.did(), r#"[["trash",["b"],null,null]]"#);
}
#[test]
fn the_screen_the_size_and_the_widgets_change_in_the_middle_of_a_drag() {
    let mut p = many(30, 8, Given::default());
    p.hold("f04"); p.go(5, 3); p.screen(1280., 720.); p.go(4, 2);
    let o = p.land(); p.drop(); p.clean();
    assert_eq!((o.as_deref(), p.stands("f04").as_str()), (Some("7,2"), "7,2"));
    let mut p = many(12, 8, Given::default());
    p.hold("f04"); p.go(5, 3); p.m.size(96, p.now); p.settle(); p.go(4, 2);
    let o = p.land(); p.drop(); p.clean();
    assert_eq!((o.as_deref(), p.stands("f04").as_str()), (Some("4,3"), "4,3"));
    let mut p = many(12, 8, Given::default());
    p.hold("f04"); p.go(5, 3); p.m.cover(vec![Area { x: 0., y: 40., w: 1200., h: 500. }], p.now); p.settle(); p.go(5, 2);
    let o = p.land(); p.drop(); p.clean();
    assert_eq!((o.as_deref(), p.stands("f04").as_str()), (Some("3,2"), "3,2"));
}
#[test]
fn while_the_widgets_are_edited_nothing_moves() {
    let mut p = many(12, 8, Given::default());
    let was = p.all();
    p.hold("f04"); p.go(5, 3); p.m.editing = true; p.m.let_go(); p.clean(); p.go(5, 4); p.drop();
    p.from(&["D:\\x"], 5, 4, "");
    assert_eq!((p.all(), p.did().as_str()), (was, "[]")); p.clean();
}
#[test]
fn outside_of_the_screen_the_nearest_place_counts() {
    for (x, y) in [(-500., -300.), (9999., 9999.), (-1., 500.), (800., -1.)] {
        let mut p = many(12, 8, Given::default());
        p.hold("f04"); p.to(x, y, true); let o = p.land(); p.drop(); p.clean();
        assert_eq!(p.stands("f04"), o.unwrap());
    }
}
#[test]
fn clicks_open_choose_and_rename() {
    let mut p = Pc::files(&["Box", "f00", "f01", "f02"], &[]);
    let was = p.all();
    p.click("Box", NONE); p.click("Box", NONE); let (x, y) = p.at; p.m.double(x, y, p.now); p.pass(900.);
    assert!(p.m.edit.is_none() && p.asked.contains(&super::model::Do::Folder(at("Box"))));
    assert_eq!((p.all(), p.did().as_str()), (was, "[]"));
    p.click("f01", NONE); p.click("f01", NONE); p.m.double(p.at.0, p.at.1, p.now); p.pass(300.);
    assert_eq!(p.did(), r#"[["open",["f01"],null,null]]"#);
    // A slow second click on the name renames, one on the picture does not.
    p.pass(700.); p.click("f01", NONE); p.pass(700.);
    assert!(p.m.edit.is_none());
    let (x, y) = p.middle("f01"); p.to(x, y + 32. + 18., false); p.press(0, NONE); p.free(0, NONE); p.pass(700.);
    assert_eq!(p.m.edit.as_ref().map(|e| e.path.clone()), Some(at("f01")));
}
#[test]
fn a_lasso_and_the_keys_choose() {
    for lost in [false, true] {
        let mut p = many(12, 8, Given::default());
        let was = p.all();
        p.go(5, 7); p.press(0, NONE); p.go(3, 5); p.go(0, 0);
        assert_eq!(p.m.sel.len(), 12);
        if lost { p.m.lost(); } else { p.free(0, NONE); } p.clean(); p.to(300., 300., false); p.clean();
        assert_eq!((p.m.sel.len(), p.all()), (12, was));
    }
    let mut p = many(12, 8, Given::default());
    for k in ["ArrowRight", "ArrowDown", "ArrowLeft"] { p.key(k, NONE); }
    assert_eq!(p.m.sel.len(), 1);
    for k in ["f", "0", "7"] { p.key(k, NONE); }
    assert_eq!(p.m.sel, [at("f07")]);
    p.key("Escape", NONE); assert!(p.m.sel.is_empty());
    p.key("a", CTRL); assert_eq!(p.m.sel.len(), 12);
    p.key("Escape", NONE); p.choose(&["f03"]); p.keyed("Delete", NONE);
    assert_eq!(p.did(), r#"[["trash",["f03"],null,null]]"#);
}
#[test]
fn the_tile_and_a_full_desktop() {
    let l = f(170);
    let full = || Pc::with(&refs(&l), &[], Given::default(), 1280., 720.);
    let mut p = full();
    let t = p.m.tile().unwrap(); p.hold("f04"); p.to(t.x + 20., t.y + 20., true); let o = p.land(); p.drop(); p.clean();
    assert_eq!((o.as_deref(), p.stands("f04").as_str(), p.m.more), (Some("11,8"), "11,8", 54));
    let mut p = full();
    p.over(&["D:\\zz"], 5, 3); assert_eq!(p.land(), None);
    p.from(&["D:\\zz"], 5, 3, ""); p.clean();
    assert_eq!(p.stands("zz"), "12,7");
    // One out of "N more" by a drag from a Finder window comes where it is let go.
    let mut p = full();
    let hidden = l.iter().find(|n| p.stands(n) == "nowhere").unwrap().clone();
    p.from(&[&at(&hidden)], 3, 3, "");
    assert_eq!(p.stands(&hidden), "3,3"); p.again();
    // A click on the tile shows all, two clicks once.
    let t = p.m.tile().unwrap(); p.to(t.x + 9., t.y + 9., false); for _ in 0..2 { p.press(0, NONE); p.free(0, NONE); }
    assert_eq!(p.asked.iter().filter(|d| **d == super::model::Do::Folder(MINE.into())).count(), 1);
}

// ---------- r2-page r1 to r10 ----------
#[test]
fn undo_of_a_rename_leaves_the_icon_where_it_is() {
    let mut p = Pc::files(&["a", "b", "c", "d"], &[("a", 6, 4), ("b", 0, 0), ("c", 0, 1), ("d", 0, 2)]);
    p.rename("a", "report"); assert_eq!(p.all(), "b 0,0; c 0,1; d 0,2; report 6,4");
    p.keyed("z", CTRL); assert_eq!((p.all().as_str(), p.m.words.clone()), ("a 6,4; b 0,0; c 0,1; d 0,2", None)); p.again();
    // Only the case.
    let mut p = Pc::files(&["a", "b"], &[("a", 6, 4), ("b", 0, 0)]);
    p.rename("a", "A"); assert_eq!((p.all().as_str(), p.did().as_str()), ("A 6,4; b 0,0", r#"[["rename-whole",["a"],null,"A"]]"#)); p.again();
    // A new folder with its name, then Undo, in a full row.
    let mut p = Pc::files(&["a", "b", "c", "d", "e"], &[("a", 0, 0), ("b", 0, 1), ("c", 8, 4), ("d", 0, 3), ("e", 0, 4)]);
    p.rename("c", "Plan"); p.keyed("z", CTRL); assert_eq!(p.all(), "a 0,0; b 0,1; c 8,4; d 0,3; e 0,4");
}
/// How many of the others stand elsewhere, over all 28 icons as the one that is touched.
#[allow(clippy::too_many_arguments)]
fn others(rows: i32, first: i32, size: i32, w: f64, h: f64, first_change: impl Fn(&mut Pc), touch: impl Fn(&mut Pc, &str), then: impl Fn(&mut Pc)) -> usize {
    let l = f(28);
    l.iter().map(|n| {
        let mut p = Pc::with(&refs(&l), &in_rows(&l, rows, first), icon(size), w, h);
        first_change(&mut p); touch(&mut p, n); let s = p.shown(); then(&mut p); p.other(&s, &[]).len()
    }).sum()
}
fn trash(p: &mut Pc, n: &str) { p.click(n, NONE); p.keyed("Delete", NONE); }
#[test]
fn after_a_deletion_nobody_moves_not_even_later() {
    // The script had no store for the last picture; with it all of these are 0.
    assert_eq!(others(9, 0, 48, 1706.6667, 1066.6667, |p| p.size(64), trash, |p| p.open()), 0);
    assert_eq!(others(9, 0, 64, 1706.6667, 1066.6667, |p| p.size(96), trash, |p| p.open()), 0);
    assert_eq!(others(8, 10, 64, 1366., 768., |_| {}, trash, |p| p.open()), 0, "laid out on a large screen");
    assert_eq!(others(9, 0, 48, 1706.6667, 1066.6667, |p| p.size(64), trash, |p| p.widgets(FAR)), 0);
    assert_eq!(others(9, 0, 48, 1706.6667, 1066.6667, |p| p.size(64), trash, |p| { let s = Given { bottom: 83., icons: true, spots: vec![], ..p.m.st.clone() }; p.m.changed(s, p.now); p.pass(400.); }), 0, "the dock is a pixel higher");
}
#[test]
fn whoever_steps_aside_comes_home() {
    let l = f(28);
    // Laid out on a large screen, then the small one, one deletion or none, a new file or a drag, and the large one again.
    for (delete, new) in [(true, true), (true, false), (false, true), (false, false)] {
        for i in (0..28).step_by(4) {
            let mut p = Pc::with(&refs(&l), &in_rows(&l, 8, 10), Given::default(), 1920., 1080.);
            let big = p.shown(); p.screen(1366., 768.); if delete { trash(&mut p, &l[i]); }
            let other = p.shown().keys().nth(5).unwrap().clone();
            if new { p.comes("zz"); } else { let (c, r) = free(&p); p.drag(&other, c, r); }
            p.screen(1920., 1080.);
            assert_eq!(p.other(&big, &[&l[i], &other]), Vec::<String>::new());
        }
    }
    // Three reasons that go away again, one drag in between (r8).
    type Go = fn(&mut Pc);
    let wall: Go = |p| p.widgets(&[(p.m.w - 5. - 124., 39., 124., 336.)]);
    for (rows, size, there, back) in [(9, 48, (|p| p.size(64)) as Go, (|p| p.size(48)) as Go), (8, 64, wall, |p| p.widgets(&[])), (8, 64, |p| p.screen(1366., 768.), |p| p.screen(1706.6667, 1066.6667))] {
        for n in &l {
            let mut p = many(28, rows, icon(size));
            let big = p.shown(); there(&mut p); let s = p.shown(); let (c, r) = free(&p); p.drag(n, c, r);
            assert_eq!(p.other(&s, &[n]), Vec::<String>::new(), "moved by the drag");
            back(&mut p); assert_eq!(p.other(&big, &[n]), Vec::<String>::new(), "{n} did not come home");
        }
    }
    // A widget over three, one deleted, one dragged, the widget gone.
    let l = f(20);
    let mut p = Pc::with(&refs(&l), &in_rows(&l, 8, 0), Given::default(), 1706.6667, 1066.6667);
    let s = p.shown(); wall(&mut p); let w = p.shown(); trash(&mut p, "f12"); assert!(p.other(&w, &[]).is_empty()); p.drag("f15", 8, 5); p.widgets(&[]);
    assert_eq!(p.other(&s, &["f12", "f15"]), Vec::<String>::new());
}
/// The free place farthest from the corner.
fn free(p: &Pc) -> (i32, i32) { let (g, s) = (p.m.g.as_ref().unwrap(), p.shown()); (0..g.cols).rev().flat_map(|c| (0..g.rows).rev().map(move |r| (c, r))).find(|(c, r)| !g.is_blocked(spot(*c, *r)) && !s.values().any(|v| *v == format!("{c},{r}"))).unwrap() }

#[test]
fn renaming_beside_other_things() {
    let slow = |ms: f64, n: &str, to: &str| { let mut p = five(); p.wait = ms; p.write(n, to); p };
    // It ends while another is in the hand.
    let mut p = slow(300., "a", "aa"); p.enter(); p.pass(20.); p.hold("b"); p.pass(400.); assert!(p.stands("aa") == "0,0" && p.carried("b")); p.go(5, 5); assert_eq!(p.land().as_deref(), Some("5,5")); p.drop(); p.clean();
    assert_eq!(p.all(), "Box 3,3; aa 0,0; b 5,5; c 0,2; d 0,3"); p.again();
    // While three are in the hand, let go on a folder.
    let mut p = slow(300., "a", "aa"); p.enter(); p.pass(20.); for n in ["b", "c"] { p.click(n, CTRL); } p.hold("b"); p.pass(400.); p.go(3, 3); assert_eq!(p.m.over, Some(at("Box"))); p.drop(); p.pass(700.); p.clean();
    assert_eq!((p.did().as_str(), p.all().as_str()), (r#"[["rename-whole",["a"],null,"aa"],["drop",["aa","b","c"],"Box",""]]"#, "Box 3,3; d 0,3"));
    // Only the case, and the same icon in the hand.
    let mut p = slow(300., "a", "A"); p.hold("a"); p.pass(410.); assert!(p.carried("A")); p.go(5, 5); assert_eq!(p.land().as_deref(), Some("5,5")); p.drop(); p.clean(); assert_eq!(p.stands("A"), "5,5"); p.again();
    // Let go before it ends: at a place, and on a folder.
    let mut p = slow(500., "a", "aa"); p.hold("a"); p.go(5, 5); p.free(0, NONE); p.pass(100.); assert_eq!(p.stands("a"), "5,5"); p.pass(900.); assert_eq!(p.stands("aa"), "5,5"); p.again();
    let mut p = slow(500., "a", "aa"); p.hold("a"); p.go(3, 3); p.free(0, NONE); p.pass(1500.);
    assert_eq!((p.did().as_str(), p.all().as_str(), p.m.words.as_deref()), (r#"[["rename-whole",["a"],null,"aa"]]"#, "Box 3,3; aa 0,0; b 0,1; c 0,2; d 0,3", Some("This item is still being changed. Try again in a moment.")));
    // It fails.
    let mut p = five(); p.fails = Some(("rename-whole", "There is an item with this name already.")); p.write("a", "b"); p.hold("a"); p.pass(400.); p.go(5, 5); p.drop(); p.clean();
    assert_eq!((p.stands("a").as_str(), p.m.names[&at("a")].full.as_str(), p.m.words.as_deref()), ("5,5", "a", Some("There is an item with this name already.")));
    // With a lasso; and two at once.
    let mut p = slow(300., "a", "aa"); p.enter(); p.go(6, 6); p.press(0, CTRL); p.go(5, 5); p.pass(500.); p.go(4, 4); p.free(0, CTRL); p.pass(500.); assert_eq!(p.m.sel, [at("aa")]);
    let mut p = slow(400., "a", "aa"); p.enter(); p.pass(10.); p.click("b", NONE); p.key("Enter", NONE); p.m.edit.as_mut().unwrap().text = "bb".into(); p.enter(); p.pass(2000.); assert_eq!(p.all(), "Box 3,3; aa 0,0; bb 0,1; c 0,2; d 0,3"); p.again();
    // Sorted by name.
    let mut p = Pc::with(&["a", "b", "c", "d", "Box"], &[], sorted("name"), 1706.6667, 1066.6667);
    assert_eq!(p.all(), "Box 0,2; a 0,0; b 0,1; c 0,3; d 0,4"); p.rename("a", "zz"); assert_eq!(p.all(), "Box 0,1; b 0,0; c 0,2; d 0,3; zz 0,4"); p.again();
    // The menu key and Delete while the name field is open are the field's; busy files say so.
    let mut p = five(); p.wait = 3000.; p.click("a", NONE); p.key("Delete", NONE); p.key("Enter", NONE); assert!(p.m.edit.is_none()); assert_eq!(p.m.words.as_deref(), Some("This item is still being changed. Try again in a moment."));
}
#[test]
fn a_file_that_is_dropped_while_its_name_is_written() {
    // r6 and a13: it goes into a folder by a Finder window; the page goes on reading afterwards.
    let mut p = Pc::files(&["a", "b", "Box"], &[("a", 0, 0), ("b", 0, 1), ("Box", 3, 3)]);
    p.wait = 3000.; p.write("a", "aa"); p.from(&[&at("a")], 3, 3, ""); p.enter(); p.pass(300.);
    assert_eq!((p.m.words.as_deref(), p.all().as_str(), p.m.names[&at("a")].full.as_str()), (Some("This item is still being changed. Try again in a moment."), "Box 3,3; a 0,0; b 0,1", "a"));
    p.pass(8000.); assert_eq!(p.all(), "Box 3,3; b 0,1");
    p.comes("new1"); assert_eq!(p.all(), "Box 3,3; b 0,1; new1 0,0");
}
#[test]
fn two_folders_make_one_desktop() {
    let two = |mine: &[&str], spots: &[(&str, i32, i32)]| { let mut k = Pc::given(spots); k.folders.push(PUB.into()); let public = format!("{PUB}\\x"); let l = mine.iter().map(|n| entry(&at(n))).chain([entry(&public)]).collect(); Pc::new(l, k, 1706.6667, 1066.6667, vec![]) };
    let by = |p: &Pc| { let mut l: Vec<String> = p.m.place.iter().map(|(q, s)| format!("{} {} {},{}", if q.starts_with(PUB) { "P" } else { "M" }, q.rsplit('\\').next().unwrap(), s.col, s.row)).collect(); l.sort(); l.join("; ") };
    let x = format!("{PUB}\\x");
    // The same name in both: each keeps its place, one is renamed, one moved.
    let mut p = two(&["x", "y"], &[("x", 0, 0), ("y", 0, 1), (&x, 2, 2)]);
    assert_eq!(by(&p), "M x 0,0; M y 0,1; P x 2,2");
    p.go(2, 2); p.press(0, NONE); p.free(0, NONE); p.pass(600.); p.key("Enter", NONE); p.m.edit.as_mut().unwrap().text = "z".into(); p.enter(); p.pass(700.);
    assert_eq!(by(&p), "M x 0,0; M y 0,1; P z 2,2");
    p.from(&[&format!("{PUB}\\z"), &at("y")], 5, 5, ""); assert_eq!(by(&p), "M x 0,0; M y 3,4; P z 5,5"); p.open(); assert_eq!(by(&p), "M x 0,0; M y 3,4; P z 5,5");
    // One from elsewhere with the name of a public one.
    let mut p = two(&["y"], &[("y", 0, 1), (&x, 2, 2)]);
    p.from(&["D:\\x"], 5, 5, ""); assert_eq!(by(&p), "M x 5,5; M y 0,1; P x 2,2"); p.open(); assert_eq!(by(&p), "M x 5,5; M y 0,1; P x 2,2");
}
#[test]
fn copies_on_their_way_and_what_else_happens() {
    let copying = |l: &[&str]| { let mut p = five(); p.holds = "drop"; p.from(l, 5, 5, ""); p };
    // One that arrived is renamed while the other is still copied.
    let mut p = copying(&["D:\\big1", "D:\\big2"]); p.comes("big1"); assert_eq!(p.stands("big1"), "5,5"); p.rename("big1", "mine"); p.comes("big2"); let s = p.all(); p.ended(Ok(vec![at("big1"), at("big2")]));
    assert_eq!((p.all(), p.stands("mine"), p.stands("big2")), (s, "5,5".into(), "4,5".into())); p.clean(); p.again();
    // The name field is open while files are dropped from elsewhere.
    let mut p = five(); p.write("a", "aa"); p.from(&["D:\\n1"], 5, 5, ""); assert_eq!(p.stands("n1"), "nowhere"); p.enter(); p.pass(900.); assert_eq!((p.stands("n1"), p.stands("aa")), ("5,5".into(), "0,0".into())); p.again();
    // One that arrived was moved, goes and comes back.
    let mut p = copying(&["D:\\big1", "D:\\big2"]); p.comes("big1"); p.drag("big1", 7, 7); let e = p.goes("big1"); p.disk.push(e); p.m.folder_changed(); p.pass(300.); let there = p.stands("big1"); p.comes("big2"); p.ended(Ok(vec![at("big1"), at("big2")]));
    assert_eq!((there.as_str(), p.stands("big1").as_str(), p.stands("big2").as_str()), ("5,5", "5,5", "4,5"));
    // A program saves its file anew while a copy of that name is on its way; and Undo while another whose name begins the same is.
    let mut p = Pc::files(&["report.docx", "x"], &[("report.docx", 2, 2), ("x", 0, 0)]); p.holds = "drop"; p.from(&["D:\\report.docx"], 6, 6, ""); let e = p.goes("report.docx"); p.disk.push(e); p.m.folder_changed(); p.pass(300.); assert_eq!(p.all(), "report.docx 6,6; x 0,0");
    let mut p = Pc::files(&["photo 2.jpg", "x"], &[("photo 2.jpg", 2, 2), ("x", 0, 0)]); p.holds = "drop"; p.from(&["D:\\photo.jpg"], 6, 6, ""); trash(&mut p, "photo 2.jpg"); p.keyed("z", CTRL); assert_eq!(p.all(), "photo 2.jpg 2,2; x 0,0"); p.comes("photo.jpg"); p.ended(Ok(vec![at("photo.jpg")])); assert_eq!(p.all(), "photo 2.jpg 2,2; photo.jpg 6,6; x 0,0");
    // Sorted by name, then None: they stay.
    let mut p = Pc::with(&["a", "b", "c", "d", "Box"], &[], sorted("name"), 1706.6667, 1066.6667); p.from(&["D:\\bb"], 5, 5, ""); let s = p.all(); assert_eq!(s, "Box 0,3; a 0,0; b 0,1; bb 0,2; c 0,4; d 0,5"); p.m.sort_by("none", p.now); p.pass(700.); assert_eq!(p.all(), s); p.again();
    // Another with the same path comes from elsewhere in place of the one that is there.
    let mut p = five(); p.holds = "drop"; p.from(&["D:\\a"], 5, 5, ""); p.ended(Ok(vec![at("a")])); assert_eq!(p.all(), "Box 3,3; a 5,5; b 0,1; c 0,2; d 0,3"); p.again();
    // A rename ends while its icon is outside.
    let mut p = five(); p.wait = 300.; p.write("a", "aa"); p.hold("a"); let id = p.leave.take().unwrap(); p.m.went(id, true); p.settle(); p.pass(500.); p.from(&[&at("a")], 5, 5, ""); p.m.came_back(id, Ok("copy".into()), p.now); p.pass(900.);
    assert_eq!((p.all().as_str(), p.m.words.as_deref()), ("Box 3,3; aa 0,0; b 0,1; c 0,2; d 0,3", Some("This item is not there any more.")));
}

// ---------- r3-page a1 to a14: the last picture, screens, names ----------
#[test]
fn two_screens_and_a_file_let_go_on_one_of_them() {
    let spots = [("a", 0, 0), ("b", 0, 1), ("c", 0, 2), ("far", 15, 3)];
    for again in [true, false] {
        let mut p = Pc::with(&["a", "b", "c", "far"], &spots, Given::default(), 1366., 768.);
        assert_eq!(p.all(), "a 0,0; b 0,1; c 0,2; far 9,3"); if again { p.again(); }
        p.screen(2560., 1440.); assert_eq!(p.stands("far"), "15,3");
        p.from(&["D:\\new"], 9, 3, ""); assert_eq!((p.stands("new"), p.own("new"), p.stands("far")), ("9,3".into(), "9,3".into(), "15,3".into()));
        p.screen(1366., 768.); assert_eq!(p.all(), "a 0,0; b 0,1; c 0,2; far 8,3; new 9,3", "who was put there stands there");
    }
    let w = (1366. - 5. - 124. * 6., 39. + 112., 170., 170.);
    let mut k = Pc::given(&[("a", 0, 0), ("b", 0, 1), ("c", 0, 2), ("x", 5, 1)]); k.icon = 64;
    let mut p = Pc::new(["a", "b", "c", "x"].iter().map(|n| entry(&at(n))).collect(), k, 1366., 768., vec![Area { x: w.0, y: w.1, w: w.2, h: w.3 }]);
    p.again(); assert_eq!(p.stands("x"), "5,0"); p.widgets(&[(30., w.1, w.2, w.3)]); assert_eq!(p.stands("x"), "5,1");
    p.from(&["D:\\new"], 5, 0, ""); p.widgets(&[w]); assert_eq!(p.all(), "a 0,0; b 0,1; c 0,2; new 5,0; x 6,1");
}
#[test]
fn one_icon_is_moved_and_days_later_something_far_away_changes() {
    // a2, a2b, a10, a14: nobody else moves at the drag, at the next start, or when a widget comes where no icon is.
    let l = f(28);
    for (size, then, rows, first, w, h) in [(48, 64, 9, 0, 1706.6667, 1066.6667), (64, 96, 9, 0, 1706.6667, 1066.6667), (64, 64, 8, 10, 1366., 768.)] {
        for i in (0..28).step_by(3) {
            let mut p = Pc::with(&refs(&l), &in_rows(&l, rows, first), icon(size), w, h);
            p.size(then);
            let (a, cols) = (p.shown(), p.m.g.as_ref().unwrap().cols); let (n, c) = (&l[i], if w < 1400. { free(&p).0 } else { cols - 3 });
            let r = if w < 1400. { free(&p).1 } else { 4 };
            p.drag(n, c, r); assert_eq!(p.other(&a, &[n]), Vec::<String>::new()); p.again(); let a = p.shown();
            if w > 1400. { p.widgets(FAR); assert_eq!(p.other(&a, &[]), Vec::<String>::new()); p.widgets(&[]); assert_eq!(p.other(&a, &[]), Vec::<String>::new()); }
        }
    }
    let rows = |act: fn(&mut Pc)| { let mut p = many(28, 9, icon(64)); p.size(96); act(&mut p); p.pass(500.); let a = p.shown(); p.again(); p.widgets(FAR); assert!(p.other(&a, &[]).is_empty()); p.widgets(&[]); assert!(p.other(&a, &[]).is_empty()); };
    rows(|p| p.drag("f03", 8, 4)); rows(|p| { p.drag("f03", 8, 4); p.comes("new"); }); rows(|p| { trash(p, "f03"); p.comes("new"); });
}
#[test]
fn downloads_on_the_large_screen_stand_on_their_places_on_the_small_one() {
    let mut turn = Turn(7);
    for _ in 0..40 {
        let l = f(10 + turn.n(25));
        let mut p = Pc::with(&refs(&l), &in_rows(&l, 11, 0), Given::default(), 1366., 768.);
        p.open(); p.screen(2560., 1440.); for k in 0..4 { p.comes(&format!("dl{k}")); } p.screen(1366., 768.);
        for k in 0..4 { let n = format!("dl{k}"); let o = p.own(&n); let (c, r) = o.split_once(',').unwrap(); if c.parse::<i32>().unwrap() < 10 && r.parse::<i32>().unwrap() < 5 { assert_eq!(p.stands(&n), o); } }
    }
}
#[test]
fn names_that_come_again() {
    let base = || Pc::files(&["a", "x", "y"], &[("a", 2, 2), ("x", 0, 0), ("y", 0, 1)]);
    let mut p = base(); p.rename("a", "b"); p.comes("a"); assert_eq!((p.all().as_str(), p.own("a").as_str(), p.own("b").as_str()), ("a 0,2; b 2,2; x 0,0; y 0,1", "0,2", "2,2"));
    p.drag("b", 8, 5); let s = p.shown(); p.widgets(FAR); assert!(p.other(&s, &[]).is_empty()); assert_eq!(p.own("a"), "0,2");
    let mut p = base(); p.rename("a", "b"); p.comes("a"); trash(&mut p, "b"); assert_eq!(p.all(), "a 0,2; x 0,0; y 0,1");
    let mut p = base(); p.rename("a", "b"); p.drag("b", 8, 5); p.keyed("z", CTRL); assert_eq!(p.all(), "a 8,5; x 0,0; y 0,1");
    let mut p = base(); p.rename("a", "b"); p.keyed("z", CTRL); p.comes("b"); assert_eq!(p.all(), "a 2,2; b 0,2; x 0,0; y 0,1"); p.widgets(FAR); p.again();
    let mut p = base(); p.rename("a", "b"); p.drag("b", 8, 5); p.drag("x", 2, 2); p.keyed("z", CTRL); assert_eq!(p.all(), "a 8,5; x 2,2; y 0,1"); p.widgets(FAR); assert_eq!(p.all(), "a 8,5; x 2,2; y 0,1");
    // Duplicate, a name for the copy, and once more.
    let twice = |p: &mut Pc| { p.click("a", NONE); p.keyed("d", CTRL); };
    let mut p = base(); twice(&mut p); assert_eq!(p.stands("a copy"), "0,2"); p.rename("a copy", "January"); p.drag("January", 6, 6); twice(&mut p); assert_eq!(p.all(), "January 6,6; a 2,2; a copy 0,2; x 0,0; y 0,1");
    let mut p = base(); twice(&mut p); p.rename("a copy", "January"); twice(&mut p); assert_eq!(p.all(), "January 0,2; a 2,2; a copy 0,3; x 0,0; y 0,1"); assert_eq!(p.own("January"), "0,2");
    // Five names one after the other, then programs make files with three of them (a12).
    let mut p = Pc::files(&["a", "x"], &[("a", 2, 2), ("x", 0, 0)]);
    for i in 0..5 { let old = if i > 0 { format!("n{}", i - 1) } else { "a".into() }; p.rename(&old, &format!("n{i}")); } p.pass(400.);
    assert_eq!(p.kept.spots.iter().map(|s| format!("{} {},{}", s.path.rsplit('\\').next().unwrap(), s.col, s.row)).collect::<Vec<_>>(), ["x 0,0", "n4 2,2"]);
    for i in 0..3 { p.comes(&format!("n{i}")); } assert_eq!(p.all(), "n0 0,1; n1 0,2; n2 0,3; n4 2,2; x 0,0");
}
#[test]
fn new_folders_take_the_next_place() {
    let shift = Mods { shift: true, ..CTRL };
    let mut p = Pc::files(&["z"], &[("z", 0, 0)]);
    p.keyed("n", shift); assert_eq!(p.m.edit.as_ref().map(|e| e.text.as_str()), Some("New folder")); p.m.edit.as_mut().unwrap().text = "Projects".into(); p.enter(); p.pass(900.); assert_eq!(p.all(), "Projects 0,1; z 0,0");
    p.keyed("n", shift); assert_eq!(p.all(), "New folder 0,2; Projects 0,1; z 0,0");
    let mut p = Pc::files(&["a"], &[("a", 2, 2)]);
    p.keyed("n", shift); p.m.end_edit(false, p.now); p.pass(300.); p.keyed("n", shift); p.m.edit.as_mut().unwrap().text = "Projects".into(); p.enter(); p.pass(900.); p.keyed("n", shift);
    assert_eq!(p.all(), "New folder 0,0; New folder (2) 0,2; Projects 0,1; a 2,2");
}
#[test]
fn a_folder_that_is_read_late_costs_no_place() {
    let l = f(20);
    for system in [&["computer", "trash"][..], &[]] {
        let mut spots = in_rows(&l, 6, 11); spots.extend([("mac_into_pc:computer", 0, 0), ("mac_into_pc:trash", 0, 1)]);
        let mut p = Pc::with(&refs(&l), &spots, with(system), 1366., 768.);
        trash(&mut p, "f03"); trash(&mut p, "f09"); let s = p.shown(); p.again();
        p.locked = 1; p.open(); assert!(p.asked.contains(&super::model::Do::Unread)); p.pass(3000.); assert!(p.other(&s, &[]).is_empty() && p.shown().len() == s.len()); p.again();
    }
    // The shared one.
    let l = f(10);
    let shared: Vec<String> = (0..5).map(|i| format!("{PUB}\\p{i}")).collect();
    let mut k = Pc::given(&in_rows(&l, 10, 11)); k.folders.push(PUB.into()); k.spots.extend(Pc::given(&shared.iter().enumerate().map(|(i, p)| (p.as_str(), 12, i as i32)).collect::<Vec<_>>()).spots);
    let mut p = Pc::new(l.iter().map(|n| entry(&at(n))).chain(shared.iter().map(|p| entry(p))).collect(), k, 1366., 768., vec![]);
    trash(&mut p, "f01"); trash(&mut p, "f02"); let s = p.shown(); p.again();
    (p.locked, p.locked_one) = (1, Some(PUB.into())); p.open(); p.pass(500.); p.m.folder_changed(); p.pass(500.); assert!(p.other(&s, &[]).is_empty() && p.shown().len() == s.len()); p.again();
}
#[test]
fn a_full_and_sorted_desktop_shows_what_is_new() {
    let l: Vec<String> = (0..320).map(|i| format!("g{i:03}")).collect();
    let full = |by: &str| { let mut p = Pc::with(&refs(&l), &[], sorted(by), 1706.6667, 1066.6667); for (i, e) in p.disk.iter_mut().enumerate() { e.modified = 1000 + i as u64; } p.m.folder_changed(); p.pass(400.); p };
    for (by, name, when) in [("modified", "download.pdf", 99999), ("name", "aaa", 5)] {
        let mut p = full(by); assert_eq!(p.m.more, 69);
        p.disk.push(vt_files::folder::Entry { modified: when, ..entry(&at(name)) }); p.m.folder_changed(); p.pass(400.);
        assert_eq!((p.stands(name).as_str(), p.m.more), ("0,0", 70)); p.open(); assert_eq!(p.stands(name), "0,0"); p.open(); assert_eq!(p.stands(name), "0,0");
    }
    // One of "N more" was just saved again.
    let mut p = full("modified"); assert_eq!(p.stands("g000"), "nowhere"); p.disk[0].modified = 500000; p.m.folder_changed(); p.pass(400.); assert_eq!(p.stands("g000"), "0,0");
    // By name, then the person chooses the date: the 50 newest all show.
    let mut p = full("name"); p.m.sort_by("modified", p.now); p.pass(700.); assert!((270..320).all(|i| p.stands(&format!("g{i:03}")) != "nowhere")); assert_eq!((p.stands("g319").as_str(), p.kept.sort.as_str(), p.m.more), ("0,0", "modified", 69));
    // Not sorted: a new file, a deletion, a start.
    let l: Vec<String> = (0..99).map(|i| format!("f{i:02}")).chain((0..60).map(|i| format!("h{i}"))).collect();
    let mut p = Pc::with(&refs(&l), &[], Given::default(), 1366., 768.); let s = p.shown(); p.comes("new"); assert!(p.other(&s, &[]).is_empty()); let s = p.shown(); trash(&mut p, "f05"); assert!(p.other(&s, &[]).is_empty()); p.again();
}
#[test]
fn whatever_the_last_picture_says_all_icons_show() {
    let l = f(20);
    let start = |change: &dyn Fn(&mut Pc)| { let mut p = Pc::with(&refs(&l), &in_rows(&l, 6, 11), Given::default(), 1366., 768.); trash(&mut p, "f03"); trash(&mut p, "f09"); p.pass(400.); let s = p.shown(); change(&mut p); p.open(); p.clean(); assert_eq!(p.shown().len(), 18); p.other(&s, &[]).len() };
    let edit = |go: &'static dyn Fn(&mut serde_json::Value)| move |p: &mut Pc| { let mut v: serde_json::Value = serde_json::from_str(p.shows.as_ref().unwrap()).unwrap(); go(&mut v); p.shows = Some(v.to_string()); };
    assert_eq!(start(&|_| {}), 0);
    assert_eq!(start(&|p| p.shows = None), 5);
    assert_eq!(start(&|p| { let s = p.shows.take().unwrap(); p.shows = Some(s[..200].into()); }), 5, "cut off");
    for t in ["null", "{}", "[]", "1", "\"x\"", r#"{"g":null}"#, r#"{"g":{}}"#, r#"{"g":{},"at":[]}"#] { assert_eq!(start(&|p| p.shows = Some(t.into())), 5, "{t}"); }
    assert_eq!(start(&edit(&|v| { v.as_object_mut().unwrap().remove("at"); })), 5);
    assert_eq!(start(&edit(&|v| v["at"] = serde_json::Value::Null)), 5);
    assert_eq!(start(&edit(&|v| for a in v["at"].as_array_mut().unwrap() { let (c, r) = (a[1]["col"].to_string(), a[1]["row"].to_string()); a[1] = serde_json::json!({ "col": c, "row": r }); })), 5, "spots of strings");
    assert_eq!(start(&edit(&|v| { v["at"][0][1] = serde_json::json!({ "col": 1.5, "row": 2 }); v["at"][1][1] = serde_json::json!({ "col": -1, "row": 0 }); v["at"][2][1] = serde_json::json!({ "col": 99, "row": 99 }); })), 0);
    assert_eq!(start(&edit(&|v| for a in v["at"].as_array_mut().unwrap() { a.as_array_mut().unwrap().truncate(2); })), 5, "without the own place");
    start(&edit(&|v| for a in v["at"].as_array_mut().unwrap() { a[1] = serde_json::json!({ "col": 3, "row": 3 }); }));
    start(&|p| p.kept.spots.clear());
    // Deleted and added while closed: nobody else moves.
    let mut p = Pc::with(&refs(&l), &in_rows(&l, 6, 11), Given::default(), 1366., 768.); trash(&mut p, "f03"); trash(&mut p, "f09"); p.pass(400.); let s = p.shown(); p.disk.drain(4..6); for n in ["n1", "n2", "n3"] { p.disk.push(entry(&at(n))); } p.open();
    assert!(p.other(&s, &[]).is_empty()); assert_eq!((p.stands("n1"), p.stands("n2"), p.stands("n3")), ("0,0".into(), "0,1".into(), "0,2".into()));
    // The icons switched off in Windows and on again.
    let s = p.shown(); for on in [false, true] { let g = Given { icons: on, spots: vec![], ..p.m.st.clone() }; p.m.changed(g, p.now); p.pass(300.); assert_eq!(p.m.place.is_empty(), !on); } assert!(p.other(&s, &[]).is_empty()); p.again();
}
#[test]
fn a_new_name_while_a_widget_lies_on_the_own_place() {
    let w = Area { x: 1366. - 5. - 124. * 6., y: 39. + 112., w: 170., h: 170. };
    let start = |l: &[&str], s: &[(&str, i32, i32)]| Pc::new(l.iter().map(|n| entry(&at(n))).collect(), Pc::given(s), 1366., 768., vec![w]);
    let mut p = start(&["a", "x", "m"], &[("a", 0, 0), ("x", 5, 1), ("m", 5, 0)]); assert_eq!(p.stands("x"), "6,1"); p.drag("m", 1, 1);
    p.rename("x", "x2"); assert_eq!(p.all(), "a 0,0; m 1,1; x2 6,1"); p.keyed("z", CTRL); assert_eq!(p.stands("x"), "6,1"); p.again(); p.widgets(&[]); assert_eq!(p.stands("x"), "5,1", "home again");
    let mut p = start(&["a", "x"], &[("a", 0, 0), ("x", 5, 1)]); assert_eq!(p.stands("x"), "5,0"); p.rename("x", "x2"); p.keyed("z", CTRL); p.again(); p.widgets(&[]); assert_eq!(p.stands("x"), "5,1");
}
#[test]
fn widgets_that_are_known_later_than_the_icons() {
    let l = f(12);
    let w = Area { x: 1366. - 5. - 248., y: 39., w: 248., h: 170. };
    for new in [false, true] {
        let mut p = Pc::new(l.iter().map(|n| entry(&at(n))).collect(), Pc::given(&in_rows(&l, 5, 0)), 1366., 768., vec![w]);
        trash(&mut p, "f07"); if new { trash(&mut p, "f00"); } let s = p.shown(); p.pass(400.); if new { p.disk.push(entry(&at("new"))); }
        p.m.rects.clear(); p.open(); p.m.cover(vec![w], p.now); p.pass(400.);
        assert_eq!(p.other(&s, &[]), Vec::<String>::new());
    }
}

// ---------- bench: hist, more, cases ----------
#[test]
fn from_the_life_of_an_icon() {
    let mut p = Pc::files(&["a", "b"], &[("a", 0, 0), ("b", 0, 1)]);
    p.goes("a"); p.from(&["D:\\Work\\a"], 6, 4, ""); assert_eq!(p.all(), "a 6,4; b 0,1", "away and back to another place");
    let mut p = Pc::files(&["a", "b", "c"], &[("a", 0, 0), ("b", 0, 1), ("c", 0, 2)]);
    trash(&mut p, "a"); p.drag("c", 0, 0); p.keyed("z", CTRL); assert_eq!(p.all(), "a 1,0; b 0,1; c 0,0");
    let mut p = Pc::files(&["a", "b"], &[("a", 0, 0), ("b", 0, 1)]);
    p.drag("a", 3, 3); p.from(&[&at("a")], 5, 5, ""); assert_eq!(p.all(), "a 5,5; b 0,1");
    let mut p = Pc::with(&["a", "b", "c", "d"], &[("a", 0, 0), ("b", 0, 1), ("c", 0, 2), ("d", 2, 2)], with(&["trash"]), 1706.6667, 1066.6667);
    assert_eq!(p.stands("mac_into_pc:trash"), "0,3"); p.choose(&["mac_into_pc:trash", "a"]); p.drag("mac_into_pc:trash", 2, 1); assert_eq!(p.all(), "a 2,0; b 0,1; c 0,2; d 2,2; mac_into_pc:trash 2,3", "the group keeps its shape");
    // Against the edges.
    let mut p = Pc::files(&["a", "b", "c"], &[("a", 1, 0), ("b", 1, 1), ("c", 0, 0)]); p.choose(&["a", "b"]); p.hold("b"); let (x, _) = p.spot(1, 0); p.to(x, 6., true); p.drop(); assert_eq!(p.all(), "a 1,0; b 1,1; c 0,0");
    let mut p = Pc::files(&["a", "b", "c"], &[("a", 1, 3), ("b", 0, 3), ("c", 0, 2)]); p.choose(&["a", "b"]); p.drag("a", 0, 3); assert_eq!(p.all(), "a 1,3; b 0,3; c 0,2");
    let mut p = Pc::files(&["a", "b", "c"], &[("a", 0, 0), ("b", 0, 1), ("c", 0, 2)]); p.hold("a"); p.to(p.m.w - 2., 2., true); p.drop(); assert_eq!(p.all(), "a 0,0; b 0,1; c 0,2");
    // Shift within the desktop is still a move: they change places. Ctrl makes a copy.
    p.hold("a"); let (x, y) = p.spot(0, 1); let m = Mods { shift: true, ..NONE }; p.m.moved(x, y, true, m, p.now); p.m.up(x, y, 0, m, p.now); p.pass(600.); assert_eq!((p.all().as_str(), p.did().as_str()), ("a 0,1; b 0,0; c 0,2", "[]"));
    p.hold("a"); let (x, y) = p.spot(4, 4); p.m.moved(x, y, true, CTRL, p.now); p.m.up(x, y, 0, CTRL, p.now); p.pass(600.); assert_eq!(p.all(), "a 0,1; a copy 4,4; b 0,0; c 0,2");
    // Size 48, then 80, one drag to an empty place.
    let l = f(20); let mut p = Pc::with(&refs(&l), &[], icon(48), 1706.6667, 1066.6667); p.size(80);
    assert_eq!(["f06", "f07", "f08", "f16", "f17"].map(|n| p.stands(n)), ["0,6", "2,6", "2,5", "3,6", "2,4"]); let s = p.shown(); p.drag("f02", 6, 2); assert!(p.other(&s, &["f02"]).is_empty() && p.stands("f02") == "6,2");
    // Sorted: a sentence, and with Ctrl a copy among the others.
    let mut p = Pc::with(&["a", "b"], &[], sorted("name"), 1706.6667, 1066.6667); p.from(&[&at("a")], 5, 5, "");
    assert_eq!(p.m.words.as_deref(), Some("The icons are sorted by name. To place them yourself, right-click the desktop and choose Sort By, None.")); p.pass(7000.); assert_eq!(p.m.words, None);
    p.from(&[&at("a")], 5, 5, "copy"); assert_eq!(p.all(), "a 0,0; a copy 0,1; b 0,2");
    let mut p = Pc::with(&["a"], &[("a", 0, 1)], Given { sort: "size".into(), ..with(&["computer"]) }, 1706.6667, 1066.6667); p.drag("mac_into_pc:computer", 3, 3); assert!(p.m.words.as_ref().unwrap().contains("sorted by size"));
}
#[test]
fn full_places_double_places_and_places_far_outside() {
    // 130 icons on 1366 x 768 with three widgets: one is dropped on another at the far end, they change places.
    let l: Vec<String> = (0..130).map(|i| format!("f{i:03}")).collect();
    let mut p = Pc::with(&refs(&l), &[], Given::default(), 1366., 768.); assert_eq!((p.m.more, p.m.g.as_ref().unwrap().icon), (0, 32));
    p.m.rects = vec![Area { x: 16., y: 48., w: 344., h: 344. }, Area { x: 376., y: 48., w: 344., h: 344. }, Area { x: 16., y: 408., w: 344., h: 164. }]; p.open(); assert_eq!((p.m.more, p.shown().len()), (51, 79));
    let s = p.shown(); assert_eq!(s["f075"], "12,9"); p.drag("f000", 12, 9); assert_eq!((p.stands("f000"), p.stands("f075")), ("12,9".into(), "0,0".into())); assert!(p.other(&s, &["f000", "f075"]).is_empty());
    // One place for two, one far outside, one named twice.
    let mut k = Pc::given(&[("a", 0, 0), ("b", 0, 0), ("c", 400, 300)]); k.spots.retain(|s| s.path != at("nobody"));
    let mut p = Pc::new(["a", "b", "c"].iter().map(|n| entry(&at(n))).collect(), k, 1706.6667, 1066.6667, vec![]); p.clean(); p.drag("b", 5, 2); assert_eq!(p.stands("b"), "5,2"); p.again();
    // Two far apart, dropped on a third.
    let mut p = Pc::files(&["a", "b", "c"], &[("a", 0, 0), ("b", 10, 6), ("c", 11, 6)]); p.choose(&["a", "b"]); p.drag("b", 11, 6); assert_eq!((p.stands("a"), p.stands("b"), p.stands("c")), ("1,0".into(), "11,6".into(), "10,6".into()));
}
#[test]
fn nobody_jumps_who_was_not_touched() {
    // cases 1 to 5: groups past the edges, other sizes, a large widget in the corner.
    let mut turn = Turn(5);
    for _ in 0..400 {
        let mut p = many(28, 9, icon(48)); let was = p.shown(); let (c, r) = (turn.n(3) as i32, turn.n(6) as i32);
        let l: Vec<String> = (0..(2 + turn.n(4) as i32).min(9 - r)).map(|i| format!("f{:02}", c * 9 + r + i)).filter(|n| was.contains_key(n)).collect(); if l.len() < 2 { continue; }
        p.choose(&refs(&l)); p.pass(600.); let (dc, dr) = (turn.n(3) as i32 - 1, turn.n(13) as i32 - 6); p.hold(&l[0]); let g = p.m.g.clone().unwrap(); let (x, y) = p.at; p.to(x - 9. - f64::from(dc * g.cell), y + f64::from(dr * g.high), true); p.drop();
        let by: std::collections::HashSet<(i32, i32)> = l.iter().map(|n| { let v = |s: &str| { let (c, r) = s.split_once(',').unwrap(); (c.parse::<i32>().unwrap(), r.parse::<i32>().unwrap()) }; let (a, b) = (v(&was[n]), v(&p.stands(n))); (b.0 - a.0, b.1 - a.1) }).collect(); assert_eq!(by.len(), 1, "the group keeps its shape");
    }
    for (size, then, widget) in [(48, 64, false), (48, 96, false), (64, 48, false), (48, 48, true)] {
        for n in f(28).iter().step_by(3) { for (dc, dr) in [(5, 0), (6, 1), (7, 2), (4, -2)] {
            let mut p = many(28, if size == 48 { 9 } else { 8 }, icon(size)); p.size(then); if widget { p.widgets(&[(1706.6667 - 5. - 344., 48., 344., 344.)]); }
            let was = p.shown(); let (c, r) = was[n].split_once(',').map(|(c, r)| (c.parse::<i32>().unwrap(), r.parse::<i32>().unwrap())).unwrap(); let g = p.m.g.clone().unwrap(); let to = (c + dc, (r + dr).clamp(0, g.rows - 1)); if to.0 >= g.cols || g.is_blocked(spot(to.0, to.1)) { continue; }
            p.drag(n, to.0, to.1); let landed = p.stands(n);
            assert!(p.other(&was, &[n]).iter().all(|o| o.split_once(' ').unwrap().1.starts_with(&format!("{landed}->"))), "only who stood there steps aside");
        } }
    }
}

// ---------- everything at random ----------
/// The numbers of the old scripts.
struct Turn(u32);
impl Turn {
    fn n(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x6D2B79F5);
        let mut t = self.0;
        t = (t ^ t >> 15).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ t >> 7).wrapping_mul(t | 61));
        ((t ^ t >> 14) as usize) % n
    }
}
/// 20,000 steps, as a9: drag, let go from elsewhere, new, delete, rename, Undo, sort, size, widgets come and go, start, other screen.
#[test]
fn twenty_thousand_steps_and_no_icon_is_lost_or_moves_without_a_reason() {
    let (mut steps, mut seed) = (0, 0);
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    while steps < 20_000 {
        seed += 1;
        let mut t = Turn(seed);
        let sizes = [(1366., 768.), (2560., 1440.)];
        let one = |t: &mut Turn| (1366. - 5. - 124. * (2 + t.n(6)) as f64, 39. + 112. * t.n(3) as f64, 170., 170.);
        let covers: [Vec<(f64, f64, f64, f64)>; 3] = [vec![], vec![one(&mut t)], vec![((20 + t.n(900)) as f64, (60 + t.n(300)) as f64, 350., 170.)]];
        let l = f(6 + t.n(25));
        let spots: Vec<(&str, i32, i32)> = l.iter().map(|n| (n.as_str(), t.n(14) as i32, t.n(9) as i32)).collect();
        let mut screen = t.n(2);
        let mut p = Pc::with(&refs(&l), &spots, if t.n(3) == 0 { with(&["computer", "trash"]) } else { Given::default() }, sizes[screen].0, sizes[screen].1);
        // Where the person has put each: there it stands whenever that place is there.
        let mut hand: BTreeMap<String, String> = BTreeMap::new();
        let (mut k, mut renamed): (usize, Option<(String, String)>) = (0, None);
        for _ in 0..40 {
            steps += 1;
            let (was, now) = (p.shown(), format!("seed {seed} step {steps}"));
            let mine: Vec<String> = was.keys().filter(|n| !n.starts_with("mac_into_pc:")).cloned().collect();
            let a = mine[t.n(mine.len())].clone();
            let g = p.m.g.clone().unwrap();
            let to = spot(t.n(g.cols as usize) as i32, t.n(g.rows as usize) as i32);
            let there = format!("{},{}", to.col, to.row);
            let open = !g.is_blocked(to) && !was.values().any(|s| *s == there);
            let what = ["drop", "add", "del", "rename", "undo", "widget", "restart", "screen", "drag", "drag", "swap", "drop", "restart", "widget", "sort", "size", "group"][t.n(17)];
            if std::env::var("DESK_SEED").is_ok_and(|s| s == seed.to_string()) { println!("{steps} {what} {a} {there} blocked {:?} | {}", g.blocked, p.all()); }
            p.key("Escape", NONE); // nothing is chosen: a chosen one takes the others along
            // Those that may stand elsewhere afterwards; None: the ground changed.
            let mut may: Option<Vec<String>> = Some(vec![]);
            match what {
                "drop" => { if !open || g.more { continue; } k += 1; let n = format!("n{k}"); p.from(&[&format!("D:\\{n}")], to.col, to.row, ""); assert_eq!(p.stands(&n), there, "{now}: a dropped file is not where it was let go"); hand.insert(n, there); }
                "add" => { k += 1; p.comes(&format!("p{k}")); p.pass(600.); }
                "del" => { if mine.len() < 3 { continue; } trash(&mut p, &a); hand.remove(&a); renamed = None; }
                "rename" => { k += 1; let n = format!("r{k}"); p.rename(&a, &n); assert_eq!(p.stands(&n), was[&a], "{now}: a new name is no reason to move"); if let Some(s) = hand.remove(&a) { hand.insert(n.clone(), s); } renamed = Some((a.clone(), n)); }
                "undo" => { let Some((old, new)) = renamed.take() else { continue }; if !was.contains_key(&new) { continue; } p.keyed("z", CTRL); assert_eq!(p.stands(&old), was[&new], "{now}: nor is Undo of it"); if let Some(s) = hand.remove(&new) { hand.insert(old, s); } }
                "widget" => { p.widgets(&covers[t.n(3)]); may = None; }
                "screen" => { screen = 1 - screen; p.screen(sizes[screen].0, sizes[screen].1); may = None; }
                "restart" => { p.pass(400.); p.open(); renamed = None; }
                "size" => { p.size([48, 64, 64, 96][t.n(4)]); may = None; }
                "sort" => { p.m.sort_by(["name", "modified", "size"][t.n(3)], p.now); p.pass(400.); p.clean(); let s = p.shown(); p.m.sort_by("none", p.now); p.pass(400.); assert_eq!(p.shown(), s, "{now}: None leaves all where they are"); hand.clear(); may = None; }
                "drag" => { if !open { continue; } p.drag(&a, to.col, to.row); assert_eq!(p.stands(&a), there, "{now}: a dragged icon is not where it was let go"); hand.insert(a.clone(), there); may = Some(vec![a.clone()]); }
                "swap" => { let b = mine[t.n(mine.len())].clone(); if a == b { continue; } let (c, r) = was[&b].split_once(',').unwrap(); p.drag(&a, c.parse().unwrap(), r.parse().unwrap()); assert_eq!((p.stands(&a), p.stands(&b)), (was[&b].clone(), was[&a].clone()), "{now}: two change places"); hand.insert(a.clone(), was[&b].clone()); hand.insert(b.clone(), was[&a].clone()); may = Some(vec![a.clone(), b]); }
                _ => { p.choose(&[&a, &mine[t.n(mine.len())]]); let l: Vec<String> = p.m.sel.iter().map(|q| q.rsplit('\\').next().unwrap().to_string()).collect(); if !l.contains(&a) { continue; } p.pass(600.); p.hold(&a); p.go(to.col, to.row); if p.m.over.is_some() { p.key("Escape", NONE); p.free(0, NONE); continue; } let o = p.land(); p.drop(); assert_eq!(p.stands(&a), o.unwrap_or(was[&a].clone()), "{now}: the outline said something else"); let taken: Vec<String> = l.iter().map(|n| p.stands(n)).collect(); may = Some(was.iter().filter(|(n, s)| l.contains(n) || taken.contains(s)).map(|(n, _)| n.clone()).collect()); for n in may.iter().flatten() { hand.insert(n.clone(), p.own(n)); } }
            }
            *kinds.entry(what).or_default() += 1;
            p.pass(300.);
            p.clean();
            let is = p.shown();
            assert_eq!(is.len(), p.disk.iter().filter(|e| same(parent_of(&e.path), MINE)).count() + p.kept.system.len(), "{now} {what}: an icon is lost");
            // One more icon can be one too many for this size: then the grid is another one.
            if let Some(m) = may.filter(|_| p.m.g.as_ref() == Some(&g)) { let odd: Vec<String> = p.other(&was, &m.iter().map(String::as_str).collect::<Vec<_>>()); assert!(odd.is_empty(), "{now} {what}: moved without a reason: {odd:?}"); }
            // Unless two were given the same place, on two screens: the last one has it.
            let g = p.m.g.clone().unwrap();
            for (n, s) in &hand {
                let own = p.own(n);
                assert_eq!(own, *s, "{now} {what}: the place that the person gave to {n} is another one");
                let (c, r) = s.split_once(',').map(|(c, r)| (c.parse::<i32>().unwrap(), r.parse::<i32>().unwrap())).unwrap();
                if c < g.cols && r < g.rows && !g.is_blocked(spot(c, r)) && is.get(n) != Some(s) { let by = is.iter().find(|(_, x)| *x == s).map(|(m, _)| m.clone()); assert!(by.as_ref().is_some_and(|m| p.own(m) == *s || !hand.contains_key(m)) || by.is_none(), "{now} {what}: {n} was put to {s}, stands at {:?}, there is {by:?}", is.get(n)); }
            }
        }
    }
    println!("{seed} desktops, {kinds:?}");
}

// ---------- what an independent look at it has found ----------
#[test]
fn a_click_and_then_a_quick_drag_opens_nothing() {
    for (dx, dy) in [(0., 0.), (15., 10.), (-20., 0.), (0., 25.), (40., 0.)] {
        let mut p = Pc::files(&["a", "b", "Box"], &[("a", 0, 0), ("b", 0, 1), ("Box", 3, 3)]);
        let (x, y) = p.middle("a");
        p.to(x, y, false); p.press(0, NONE); p.free(0, NONE);
        p.pass(200.);
        p.press(0, NONE);
        let (tx, ty) = p.spot(6, 4);
        p.to(x + 30., y + 10., true); p.pass(600.); p.to(tx + dx, ty + dy, true); p.pass(300.);
        p.free(0, NONE);
        p.m.double(p.at.0, p.at.1, p.now); p.settle();
        assert_eq!((p.did().as_str(), p.stands("a").as_str()), ("[]", "6,4"));
    }
    // Without moving it opens, as before; and so with a hand that shakes a little.
    let mut p = Pc::files(&["a"], &[("a", 0, 0)]);
    let (x, y) = p.middle("a");
    p.to(x, y, false); p.press(0, NONE); p.free(0, NONE); p.pass(200.); p.press(0, NONE); p.to(x + 2., y + 1., true); p.free(0, NONE);
    p.m.double(p.at.0, p.at.1, p.now); p.settle();
    assert!(p.did().contains("open"), "{}", p.did());
}
#[test]
fn a_button_that_came_up_unheard_leaves_nothing_in_the_hand() {
    let new = || Pc::files(&["a", "b", "Box"], &[("a", 0, 0), ("b", 0, 1), ("Box", 3, 3)]);
    // On the lock screen, while an icon is in the hand. Then the mouse moves again, or the next message is already a press.
    for moves in [true, false] {
        let mut p = new();
        p.hold("a"); p.go(2, 2);
        assert!(p.carried("a"));
        assert!(p.m.buttons(0) && !p.m.buttons(0) && !p.carried("a"));
        p.settle();
        if moves { let (x, y) = p.spot(5, 5); p.to(x, y, false); }
        p.click("Box", NONE); p.pass(700.);
        assert_eq!((p.did().as_str(), p.stands("a").as_str(), p.m.sel.clone()), ("[]", "0,0", vec![at("Box")]));
    }
    // The right one: the next click still chooses, and what is still held stays held.
    let mut p = new();
    p.press(2, NONE); p.m.buttons(0); p.settle();
    p.click("b", NONE);
    assert_eq!(p.m.sel, [at("b")]);
    p.hold("a");
    assert!(!p.m.buttons(1) && p.carried("a"));
}
#[test]
fn undo_waits_for_the_work_that_is_still_done() {
    let mut p = Pc::files(&["a", "b"], &[("a", 0, 0), ("b", 0, 1)]);
    p.rename("b", "Report"); p.pass(60000.);
    p.wait = 800.; // the Trash takes its time
    p.click("a", NONE); p.key("Delete", NONE); p.pass(250.); p.key("z", CTRL);
    assert!(!p.did().contains("undo") && p.m.words.as_deref().is_some_and(|w| w.contains("still being changed")));
    p.pass(3000.);
    assert_eq!((p.stands("a").as_str(), p.stands("Report").as_str()), ("nowhere", "0,1"), "the older name was not taken back");
    // Two at once: the second waits.
    p.key("z", CTRL); p.key("z", CTRL); p.pass(3000.);
    assert_eq!((p.stands("a").as_str(), p.stands("Report").as_str()), ("0,0", "0,1"), "and now it is the Trash that is undone");
    p.key("z", CTRL); p.pass(3000.);
    assert_eq!(p.stands("b"), "0,1");
    // A long copy does not switch Undo off; but when it is the next to be undone, that waits for its end.
    let mut p = Pc::files(&["a", "b"], &[("a", 0, 0), ("b", 0, 1)]);
    p.rename("b", "Report"); p.pass(900.);
    p.holds = "drop"; p.from(&["D:\\film.mkv"], 5, 5, "copy");
    p.keyed("Escape", NONE); p.click("a", NONE); p.keyed("Delete", NONE); p.keyed("z", CTRL);
    assert_eq!((p.stands("a").as_str(), p.stands("Report").as_str()), ("0,0", "0,1"));
    p.keyed("z", CTRL);
    assert_eq!(p.stands("Report"), "0,1", "the name is older than the copy");
}
#[test]
fn what_is_under_way_goes_on_when_the_old_page_was_over_ours() {
    let mut p = Pc::files(&["a", "b", "c"], &[("a", 0, 0), ("b", 0, 1), ("c", 0, 2)]);
    p.m.set_tags(&serde_json::json!({ "colors": ["Red"], "of": { at("b"): ["Red"] } }));
    p.holds = "drop"; p.from(&["D:\\film.mkv"], 5, 5, "copy"); // takes an hour
    let film = *p.m.running().first().unwrap();
    // The page comes. It moves an icon and saves that; ours sleeps, and saves nothing even when something new turns up.
    p.pass(600.);
    p.m.page_comes(p.now); p.m.flush(); p.settle();
    (p.m.editing, p.m.asleep) = (true, true);
    let had = p.kept.clone();
    p.disk.push(entry(&at("new"))); p.m.folder_changed(); p.pass(3000.);
    assert_eq!(serde_json::to_string(&p.kept.spots).unwrap(), serde_json::to_string(&had.spots).unwrap(), "the places are those of the page now");
    for s in &mut p.kept.spots { if s.path == at("c") { (s.col, s.row) = (4, 4); } }
    let old = std::mem::replace(&mut p.m, Model::new(Given::default(), 1., 1., None, 0.));
    p.m = old.again(Given { top: 34., bottom: 82., icons: true, ..p.kept.clone() }, None, p.now);
    p.m.start(); p.pass(900.);
    assert_eq!((p.stands("a").as_str(), p.stands("c").as_str()), ("0,0", "4,4"));
    assert_eq!(p.m.tags_of(&at("b")), ["Red"], "the tags are still there");
    // Another command, and only then the end of the copy: each has its own number, and the film lies where it was let go.
    p.holds = "rename-whole"; p.held = None;
    p.write("a", "Report"); p.enter();
    let name = *p.m.running().iter().find(|id| **id != film).unwrap();
    assert!(name > film);
    p.disk.push(entry(&at("film.mkv")));
    p.m.did(film, Ok(vec![at("film.mkv")]), p.now); p.pass(900.);
    assert!(p.m.items.iter().any(|e| e.path == at("a")), "{}", p.all());
    let i = p.disk.iter().position(|e| e.path == at("a")).unwrap();
    p.disk[i] = entry(&at("Report"));
    p.m.did(name, Ok(vec![at("Report")]), p.now); p.pass(900.);
    assert_eq!((p.stands("film.mkv").as_str(), p.stands("Report").as_str()), ("5,5", "0,0"), "{}", p.all());
}
#[test]
fn what_was_begun_ends_when_the_old_page_is_called() {
    let mut p = Pc::files(&["a", "b"], &[("a", 0, 0), ("b", 0, 1)]);
    // A name that was typed before counts, as with every click elsewhere. One icon in the hand goes back, and the slow second click means nothing.
    p.write("a", "Report"); p.m.page_comes(p.now); p.pass(900.);
    assert_eq!((p.stands("Report").as_str(), p.m.edit.is_none()), ("0,0", true));
    p.hold("b"); p.go(4, 4); p.m.page_comes(p.now); p.pass(900.);
    assert_eq!((p.stands("b").as_str(), p.carried("b")), ("0,1", false));
    let (x, y) = p.middle("b");
    p.click("b", NONE); p.pass(900.); p.to(x, y + 45., false); p.press(0, NONE); p.free(0, NONE); p.m.page_comes(p.now); p.pass(2000.);
    assert!(p.m.edit.is_none());
}
