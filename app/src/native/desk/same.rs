//! The places and names against the page itself: `gen-places.mjs` asks places.js and select.js, here the port answers the same questions.
use super::{places::*, words};
use serde_json::{json, Value};

fn strings(v: &Value) -> Vec<String> { v.as_array().into_iter().flatten().map(|s| s.as_str().unwrap().to_string()).collect() }
fn place(v: &Value) -> Option<Place> { Some(v.as_array()?.iter().map(|a| (a[0].as_str().unwrap().to_string(), spot(a[1].as_i64().unwrap() as i32, a[2].as_i64().unwrap() as i32))).collect()) }
fn told(p: &Place) -> Value { p.iter().map(|(p, s)| json!([p, s.col, s.row])).collect() }
fn at(s: Spot) -> Value { json!({ "col": s.col, "row": s.row }) }
fn n(v: &Value) -> i32 { v.as_i64().unwrap() as i32 }
fn f(v: &Value) -> f64 { v.as_f64().unwrap() }

fn item(v: &Value) -> Item {
    let system = match v["system"].as_str() { Some("computer") => "computer", Some("home") => "home", Some("network") => "network", Some("trash") => "trash", _ => "" };
    Item { e: serde_json::from_value(v.clone()).unwrap(), system }
}

fn answers(i: &Value) -> Value {
    let items: Vec<Item> = i["items"].as_array().unwrap().iter().map(item).collect();
    let mut spots = Spots::default();
    for s in i["saved"].as_array().unwrap() { spots.read(s["path"].as_str().unwrap(), spot(n(&s["col"]), n(&s["row"]))); }
    let screen = Screen { w: f(&i["scr"]["w"]), h: f(&i["scr"]["h"]), top: f(&i["scr"]["top"]), bottom: f(&i["scr"]["bottom"]) };
    let rects: Vec<Area> = i["rects"].as_array().unwrap().iter().map(|r| Area { x: f(&r["x"]), y: f(&r["y"]), w: f(&r["w"]), h: f(&r["h"]) }).collect();
    let (g, g2) = (grid(screen, n(&i["icon"]), &rects, items.len()), grid(screen, n(&i["icon"]), rects.get(1..).unwrap_or(&[]), items.len()));
    let (must, stay, keep) = (strings(&i["must"]), place(&i["stay"]), place(&i["keep"]));
    let near = i["near"].as_object().map(|s| spot(n(&s["col"]), n(&s["row"])));
    let a = arrange(&items, &spots, &g, &Rules { sort: i["sort"].as_str().unwrap(), near, must: &must, stay: stay.as_ref(), keep: keep.as_ref() });
    let (pick, to, by) = (strings(&i["pick"]), spot(n(&i["at"]["col"]), n(&i["at"]["row"])), (n(&i["dc"]), n(&i["dr"])));
    let goes = |s: Spot, _: usize| if i["toOne"].as_bool().unwrap() { to } else { spot(s.col + by.0, s.row + by.1) };
    let b: Vec<f64> = i["box"].as_array().unwrap().iter().map(f).collect();
    let hit = touched(&a.place, &g, b[0], b[1], b[2], b[3]);
    let way = match i["dir"].as_str().unwrap() { "ArrowLeft" => Way::Left, "ArrowRight" => Way::Right, "ArrowUp" => Way::Up, _ => Way::Down };
    let wide = |s: &str| s.chars().count() as f32 * 6.5;
    let e = usize::try_from(n(&i["e"])).ok().map(|x| &items[x]);
    let plain = e.map(|e| js_plain(shown_name(e)));
    let room = f(&i["room"]) as f32;
    let some = strings(&i["some"]);
    let reach = reach(&a.place, &pick, &g, by.0, by.1);
    json!({
        "g": { "icon": g.icon, "cell": g.cell, "high": g.high, "lines": g.lines, "right": g.right, "top": g.top, "cols": g.cols, "rows": g.rows, "blocked": g.blocked, "more": g.more },
        "place": told(&a.place), "fresh": a.fresh, "more": a.more, "last": at(g.last_spot()), "spotAt": at(g.at(f(&i["x"]), f(&i["y"]))), "hasRoom": g.has_room(&a.place), "sameRows": g.same_rows(&g2), "sameGrid": g == g2,
        "order": in_order(&a.place), "move": told(&moved(&a.place, &pick, &g, goes, i["swap"].as_bool().unwrap())), "reach": [reach.0, reach.1], "clean": told(&clean_up(&a.place, &g)),
        "step": step(&a.place, i["from"].as_str(), way), "lassoed": lassoed(&strings(&i["base"]), &hit, i["mods"]["ctrl"].as_bool().unwrap(), i["mods"]["shift"].as_bool().unwrap()), "touched": hit,
        "save": spots.to_save(&items).iter().map(|(p, s)| json!([p, s.col, s.row])).collect::<Value>(),
        "shown": e.map(|e| shown_name(e)), "stem": e.map_or(0, |e| stem(e).encode_utf16().count()), "whole": e.map(|e| whole_name(e, i["next"].as_str().unwrap())),
        "lines": plain.as_ref().map_or(vec![], |p| words::name_lines(p, room, &wide)), "middle": plain.map_or(String::new(), |p| words::cut_middle(&p, room, &wide)),
        "typed": words::typed(&items.iter().map(|i| shown_name(i).to_string()).collect::<Vec<_>>(), i["typed"].as_str().unwrap()).map_or(-1, |x| x as i64),
        "mayDrop": may_drop(&some, i["to"].as_str().unwrap(), false), "mayCopy": may_drop(&some, i["to"].as_str().unwrap(), true),
    })
}
fn js_plain(s: &str) -> String { words::one_space(s) }

/// Numbers of JSON may be written as 5 or as 5.0.
fn even(v: &Value) -> Value {
    match v { Value::Number(n) => json!(n.as_f64()), Value::Array(a) => a.iter().map(even).collect(), Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), even(v))).collect()), v => v.clone() }
}

#[test]
#[ignore = "needs the answers of the page: node gen-places.mjs <ui> <file>, then DESK_PLACES=<file>"]
fn the_same_answers_as_the_page_itself() {
    let text = std::fs::read_to_string(std::env::var("DESK_PLACES").unwrap()).unwrap();
    let (mut all, mut bad) = (0, 0);
    for (i, line) in text.lines().enumerate() {
        let v: Value = serde_json::from_str(line).unwrap();
        let (ours, theirs) = (even(&answers(&v["in"])), even(&v["out"]));
        all += 1;
        for (k, want) in theirs.as_object().unwrap() {
            let got = &ours[k];
            if got != want { bad += 1; if bad < 12 { let cut = |v: &Value| v.to_string().chars().take(300).collect::<String>(); println!("{i} {k}\n  page {}\n  ours {}", cut(want), cut(got)); } }
        }
    }
    println!("{all} inputs, {bad} differences");
    assert_eq!((all >= 2000, bad), (true, 0));
}
