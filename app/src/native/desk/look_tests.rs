//! Ours beside the page. `web.mjs` (crew/desk) saves what desktop.html shows, its ground and all its pictures; here the same is drawn into `<name>-ours.png`.
use super::{look::*, model::*, places::*, play};
use serde_json::Value;
use vt_draw::{render, Colour, Image, R};
use vt_files::folder::Entry;

fn f(v: &Value) -> f32 { v.as_f64().unwrap() as f32 }
fn area(v: &Value) -> Area { let n = |i: usize| v[i].as_f64().unwrap(); Area { x: n(0), y: n(1), w: n(2), h: n(3) } }
fn rgb(v: &Value) -> Colour { let l: Vec<u8> = v.as_str().unwrap().split_whitespace().map(|n| n.parse().unwrap()).collect(); Colour::rgb(l[0], l[1], l[2]) }
fn png(v: &Value) -> Option<Image> { Image::decode(&base64(v.as_str()?.split_once(',')?.1)) }
pub fn base64(s: &str) -> Vec<u8> {
    let of = |c: u8| match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' => 62, _ => 63 } as u32;
    s.trim_end_matches('=').as_bytes().chunks(4).flat_map(|q| { let n = q.iter().fold(0, |n, c| n << 6 | of(*c)) << (6 * (4 - q.len())); n.to_be_bytes()[1..q.len()].to_vec() }).collect()
}

/// The model as the page has it: the same files on the same places.
fn model(v: &Value) -> Model {
    let g = &v["g"];
    let cells = v["cells"].as_array().unwrap();
    let mut files = Vec::new();
    let mut given = Given { folders: vec!["C:\\Users\\me\\Desktop".into()], sort: "none".into(), icon: g["icon"].as_i64().unwrap() as i32, top: 34., bottom: 82., icons: true, ..Given::default() };
    for c in cells {
        let (path, at) = (c["path"].as_str().unwrap().to_string(), area(&c["at"]));
        let col = ((g["right"].as_f64().unwrap() - at.x) / g["cell"].as_f64().unwrap()).round() as i32 - 1;
        let row = ((at.y - g["top"].as_f64().unwrap()) / g["high"].as_f64().unwrap()).round() as i32;
        // One in the hand is shown where the mouse is.
        let (col, row) = if c["cls"].as_str().unwrap().contains("carry") { (400, 0) } else { (col, row) };
        given.spots.push(Saved { path: path.clone(), col, row });
        let system = match path.as_str() { "mac_into_pc:computer" => ("computer", "This PC"), "mac_into_pc:network" => ("network", "Network"), "mac_into_pc:trash" => ("trash", "Trash"), "C:\\Users\\me" => ("home", "me"), _ => ("", "") };
        if system.0.is_empty() { files.push(Entry { is_dir: c["dir"].as_bool().unwrap(), hidden: c["cls"].as_str().unwrap().contains("faint"), ..play::entry(&path) }); } else { given.system.push(Sys { kind: system.0.into(), path, name: system.1.into() }); }
    }
    let mut m = Model::new(given, v["w"].as_f64().unwrap(), v["h"].as_f64().unwrap(), None, 0.);
    m.start();
    m.listed(vec![("C:\\Users\\me\\Desktop".into(), Ok(files))], 0.);
    // More of them than places: the page has made the icons smaller, and so do we with as many.
    let is = m.g.as_mut().unwrap();
    (is.icon, is.cell, is.high, is.lines, is.cols, is.rows) = (g["icon"].as_i64().unwrap() as i32, g["cell"].as_i64().unwrap() as i32, g["high"].as_i64().unwrap() as i32, g["lines"].as_i64().unwrap() as i32, g["cols"].as_i64().unwrap() as i32, g["rows"].as_i64().unwrap() as i32);
    for c in cells {
        let p = c["path"].as_str().unwrap();
        let has = |k: &str| c["cls"].as_str().unwrap().split(' ').any(|x| x == k);
        let tags: Vec<&str> = c["dots"].as_array().unwrap().iter().map(|d| d.as_str().unwrap()).collect();
        if !tags.is_empty() { m.set_tags(&merge(&m, p, &tags)); }
        if has("sel") { m.sel.push(p.into()); }
        if has("lead") { m.lead = Some(p.into()); }
        if has("drop") { m.over = Some(p.into()); }
        if has("dim") { m.cut.insert(p.into()); }
    }
    let class = v["cls"].as_str().unwrap();
    m.keys = class.contains("keys");
    m.away = class.contains("away");
    if let Some(e) = v["edit"].as_object() {
        let path = cells.iter().find(|c| c["cls"].as_str().unwrap().contains(" edit")).unwrap()["path"].as_str().unwrap().to_string();
        let text = e["text"].as_str().unwrap().to_string();
        let byte = |n: &Value| text.char_indices().nth(n.as_u64().unwrap() as usize).map_or(text.len(), |c| c.0);
        m.edit = Some(Edit { path, before: text.clone(), from: byte(&e["from"]), to: byte(&e["to"]), text, ..Edit::default() });
    }
    m
}
fn merge(m: &Model, p: &str, tags: &[&str]) -> Value {
    let mut of = serde_json::Map::new();
    for (q, _) in m.place.iter() { if !m.tags_of(q).is_empty() { of.insert(q.into(), m.tags_of(q).into()); } }
    of.insert(p.into(), tags.to_vec().into());
    serde_json::json!({ "colors": [], "of": of })
}

#[test]
#[ignore = "needs the pictures of the page: web.sh, then DESK_LOOK=<folder>"]
fn beside_the_page() {
    let dir = std::path::PathBuf::from(std::env::var("DESK_LOOK").unwrap());
    let only = std::env::var("ONLY").ok();
    let mut worst = Vec::new();
    for file in std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")) {
        let name = file.file_stem().unwrap().to_string_lossy().into_owned();
        if only.as_ref().is_some_and(|o| *o != name) { continue; }
        let v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let open = |n: String| Image::decode(&std::fs::read(dir.join(n)).unwrap()).unwrap();
        let (web, bg) = (open(format!("{name}.png")), open(format!("{name}-bg.png")));
        let mut m = model(&v);
        let k = f(&v["k"]);
        let look = Look { lit: rgb(&v["lit"]), tint: rgb(&v["tint"]), dark: v["theme"] == "dark", forced: None };
        let mut view = View::default();
        for c in v["cells"].as_array().unwrap() {
            let has = |k: &str| c["cls"].as_str().unwrap().split(' ').any(|x| x == k);
            let p = c["path"].as_str().unwrap().to_string();
            view.pics.insert(p.clone(), Pic { image: png(&c["png"]), photo: has("photo"), page: has("page") });
            view.halo.insert(p, c["halo"].as_str().unwrap().parse().unwrap_or(1.));
        }
        let (w, h) = (bg.w() as f32 / k, bg.h() as f32 / k);
        let held: Vec<(String, f32, f32)> = v["cells"].as_array().unwrap().iter().filter(|c| c["cls"].as_str().unwrap().contains("carry")).map(|c| (c["path"].as_str().unwrap().to_string(), f(&c["at"][0]), f(&c["at"][1]))).collect();
        let ours = render(w, h, k, |c| {
            m.lay_names(&|s| c.measure(s, &NAME));
            c.image(&bg, R::new(0., 0., w, h), 1.);
            if let Some(l) = v["land"].as_array() { m.land = Some(Area { x: l[0].as_f64().unwrap() - 3., y: l[1].as_f64().unwrap() + 2., w: l[2].as_f64().unwrap() + 6., h: l[3].as_f64().unwrap() + 2. }); }
            let g = m.g.clone().unwrap();
            let out = |p: &str| held.iter().any(|h| h.0 == p).then_some((-9999., -9999.));
            icons(c, &m, &view, &look, &out);
            for (p, x, y) in &held {
                let r = around(g.cell as f32, g.high as f32).moved(*x, *y);
                c.save(); c.fade(r, 0.8); cell(c, whole((*x).into(), k), whole((*y).into(), k), g.cell as f32, g.icon as f32, &m.names[p], view.pics.get(p), marks(&m, p), view.halo[p], &look); c.restore();
            }
            if let Some(t) = v["more"].as_object() {
                let at = area(&t["at"]);
                let n: usize = t["text"].as_str().unwrap().trim().split(' ').next().unwrap().parse().unwrap();
                tile(c, whole(at.x, k), whole(at.y, k), g.cell as f32, g.high as f32, g.icon as f32, n, t["cls"].as_str().unwrap().contains("over"), false, t["halo"].as_str().unwrap().parse().unwrap_or(1.), &look);
            }
            if v["lasso"].is_array() { lasso(c, area(&v["lasso"]), &look); }
            if let Some(e) = &m.edit { let r = field_at(c, &e.text, g.rect(m.place.get(&e.path).unwrap()), g.icon as f32, v["w"].as_f64().unwrap() as f32); field(c, e, r, false, &look); let a = area(&v["edit"]["at"]); println!("{name}: field {r:?}, page {a:?}"); }
        });
        ours.save_png(dir.join(format!("{name}-ours.png"))).unwrap();
        // The shadow that the wallpaper asks for, from the same blurred picture.
        if let Some(soft) = png(&v["soft"]) {
            let light = super::ground::Light::new(&soft, v["w"].as_f64().unwrap(), v["h"].as_f64().unwrap());
            let g = m.g.clone().unwrap();
            let off: Vec<f32> = v["cells"].as_array().unwrap().iter().filter(|c| !c["cls"].as_str().unwrap().contains("carry")).map(|c| { let p = c["path"].as_str().unwrap(); (super::ground::halo(light.as_ref(), super::ground::words(g.rect(m.place.get(p).unwrap()), g.icon, g.lines)) - view.halo[p]).abs() }).collect();
            println!("{name}: shadow differs by at most {:.3}, in {} of {} by more than a step", off.iter().fold(0f32, |a, b| a.max(*b)), off.iter().filter(|o| **o > 0.026).count(), off.len());
        }
        // The words, as the page broke them.
        for c in v["cells"].as_array().unwrap() {
            let (p, t) = (c["path"].as_str().unwrap(), c["text"].as_str().unwrap());
            if m.names[p].lines.join("\n") != t { println!("{name}: {p}\n  page {t:?}\n  ours {:?}", m.names[p].lines); }
        }
        let (mut most, mut n, mut over) = (0u32, 0u32, 0u32);
        let mut diff = vec![0u8; (web.w() * web.h() * 4) as usize];
        for y in 0..web.h() { for x in 0..web.w() {
            let (a, b) = (web.pixel(x, y), ours.pixel(x, y));
            let d = (0..3).map(|i| u32::from(a[i].abs_diff(b[i]))).max().unwrap();
            most = most.max(d);
            if d > 2 { n += 1; }
            if d > 24 { over += 1; }
            let i = ((y * web.w() + x) * 4) as usize;
            let g = (d * 6).min(255) as u8;
            diff[i..i + 4].copy_from_slice(&[g, g, g, 255]);
        } }
        Image::from_rgba(web.w(), web.h(), &diff).save_png(dir.join(format!("{name}-diff.png"))).unwrap();
        worst.push(format!("{name:12} most {most:3}, over 2: {n:6}, over 24: {over:5} of {} pixels", web.w() * web.h()));
    }
    worst.sort();
    println!("{}", worst.join("\n"));
}
