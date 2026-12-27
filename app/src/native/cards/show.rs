//! A card as a picture, for the pages: the gallery, the column of Notification Center and the desktop while it is edited show the kinds of
//! `DRAWN` this way, so each of them is drawn only once, here. ui/widgets/faces/drawn.js is the other half.
use super::{face, kit::*, live, run, sample, when::{self, Now}};
use crate::{native::{desk::Why, hud::{asked, glass}, pics}, settings::{Skin, Theme}, state::{lock, AppState}, weather::weather_now, widgets::{self, Item}};
use serde::Serialize;
use std::{io::Cursor, sync::{mpsc::{channel, RecvTimeoutError, Sender}, Mutex}, time::Duration};
use tauri::{async_runtime::{block_on, spawn_blocking}, AppHandle, Manager};
use vt_draw::{Image, Role, R};

/// The kinds that have no drawing of their own on the pages.
pub const DRAWN: [&str; 9] = ["record", "moon", "daylight", "flip", "year", "instant", "words", "date", "water"];
/// `look`: the picture that a press opens. The page hands it back, so it is the one that was seen, whatever came into the folder since.
#[derive(Debug, Serialize)]
pub struct Part { button: bool, r: [f32; 4], text: String, look: Option<String> }
/// `next`: unix ms at which something else will show.
#[derive(Debug, Serialize)]
pub struct Shown { image: String, next: Option<i64>, parts: Vec<Part> }

type Job = Box<dyn FnOnce() + Send>;
/// One thread for all of them, and only while there is something to draw: what it keeps for its pictures goes with it.
static EASEL: Mutex<Option<Sender<Job>>> = Mutex::new(None);
fn at_the_easel(mut job: Job) {
    let mut e = lock(&EASEL);
    if let Some(s) = &*e { match s.send(job) { Ok(()) => return, Err(back) => job = back.0 } }
    let (s, r) = channel::<Job>();
    let _ = s.send(job);
    *e = Some(s);
    crate::background::aside(move || {
        loop {
            match r.recv_timeout(Duration::from_secs(2)) {
                Ok(j) => { crate::background::guard(j); }
                Err(RecvTimeoutError::Disconnected) => break,
                // Under the lock nobody can send: so nothing is left behind.
                Err(RecvTimeoutError::Timeout) => { let mut e = lock(&EASEL); match r.try_recv() { Ok(j) => { drop(e); crate::background::guard(j); } Err(_) => { *e = None; break; } } }
            }
        }
        vt_draw::forget();
    });
}
const SORRY: &str = "This widget cannot be shown right now.";
const NEWER: &str = "This widget belongs to a newer Mac_into_pc.";
/// Nothing here may wait for a disk, a server or a person: all the cards of all pages would stand still. Such things are done `aside`.
async fn drawn<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    spawn_blocking(move || { let (s, r) = channel(); at_the_easel(Box::new(move || { let _ = s.send(f()); })); r.recv().map_err(|_| SORRY.to_string())? }).await.map_err(|_| SORRY.to_string())?
}
async fn aside<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> { spawn_blocking(f).await.map_err(|_| SORRY.to_string()) }

fn data(app: &AppHandle, item: &Item, own: bool) -> (Data, Wish) {
    let st = app.state::<AppState>();
    let (settings, language) = (lock(&st.settings).clone(), when::language());
    let forced = asked::Forced::now().map(|f| Sys { canvas: f.canvas, text: f.text, light: f.highlight, on_light: f.canvas, grey: f.border, button: f.canvas, on_button: f.border });
    let dark = match settings.theme { Theme::Auto => lock(&st.look).dark, Theme::Dark => true, Theme::Light => false };
    let wish = Wish { dark, solid: settings.skin == Skin::Solid || asked::opaque(), more: forced.is_some(), calm: true, forced, ..Default::default() };
    // Calm: a picture never catches a movement half-way.
    let mut d = Data { week: when::week(&language), language, settings, calm: true, ..Default::default() };
    if !own { sample::fill(&mut d); return (d, wish); }
    d.weather = block_on(weather_now(app.clone())).unwrap_or_default();
    d.status = lock(&st.status).as_ref().map(Status::of);
    if item.kind == "instant" { let f = item.opt["folder"].as_str().unwrap_or_default().to_owned(); let l = block_on(widgets::widget_photos(Some(f.clone()).filter(|f| !f.is_empty()))).ok().map(|p| p.paths); d.photos.insert(f, l); }
    (d, wish)
}
fn picture(app: &AppHandle, w: &Want, scale: f32) -> Option<Image> {
    match w {
        Want::Photo { path, px, w, h } => pics::thumb(app, path, *px).and_then(|b| Image::decode(&b)).map(|i| run::filling(i, *w, *h)),
        Want::Cover(id) | Want::Back(id) => {
            let art = lock(&app.state::<AppState>().status).as_ref().and_then(|s| s.media.as_ref()?.art.clone()).filter(|a| run::number_of_art(a) == *id)?;
            let i = Image::decode(&run::from_base64(art.split_once(',')?.1))?;
            let side = (164. * scale).ceil() as u32;
            Some(if matches!(w, Want::Back(_)) { live::back(&i) } else { run::filling(i, side, side) })
        }
        _ => None,
    }
}
/// So often a card may ask for pictures: Instant Photo gives up after eight that cannot be read.
const ROUNDS: usize = 10;
/// A card that has heard everything and has its pictures, for `then` at the easel. Gives back what it was told, too.
async fn settled<T: Send + 'static>(app: &AppHandle, item: &Item, scale: f32, own: bool, then: impl Fn(&dyn Card, &Ctx, Wish) -> Result<T, String> + Clone + Send + 'static) -> Result<(Data, T), String> {
    if !DRAWN.contains(&item.kind.as_str()) { return Err(NEWER.into()); }
    let now = if own { Now::here() } else { sample::now() };
    let (a, i) = (app.clone(), item.clone());
    let (mut d, wish) = aside(move || data(&a, &i, own)).await?;
    for round in 0.. {
        let (item, then) = (item.clone(), then.clone());
        let (back, found) = drawn(move || {
            let mut f = face(&item.kind).ok_or(NEWER)?;
            loop {
                let x = Ctx { item: &item, d: &d, now, mouse: None, press: None, scale };
                f.hear(&x);
                let new: Vec<Want> = f.wants(&x).into_iter().filter(|w| !d.pics.contains_key(w)).collect();
                if new.is_empty() || round == ROUNDS { let t = then(f.as_ref(), &x, wish)?; return Ok((d, Ok(t))); }
                if own { return Ok((d, Err(new))); }
                for w in new { let i = sample::pic(&w, scale); d.pics.insert(w, i.map(Pic::new)); }
            }
        }).await?;
        d = back;
        match found {
            Ok(t) => return Ok((d, t)),
            Err(new) => { let a = app.clone(); d = aside(move || { for w in new { let i = picture(&a, &w, scale); d.pics.insert(w, i.map(Pic::new)); } d }).await?; }
        }
    }
    Err(SORRY.into())
}
fn hit(f: &dyn Card, c: &Ctx, x: f32, y: f32) -> Option<Act> { f.spots(c).into_iter().rev().find(|s| s.r.has(x, y)).map(|s| s.act) }
/// As a png in a data url.
fn url(i: &Image) -> Result<String, String> {
    let mut rgba = i.bits().to_vec();
    for p in rgba.as_chunks_mut::<4>().0 { let a = u32::from(p[3]); if a > 0 && a < 255 { for v in &mut p[..3] { *v = ((u32::from(*v) * 255 + a / 2) / a).min(255) as u8; } } p.swap(0, 2); }
    let mut png = Cursor::new(Vec::new());
    image::RgbaImage::from_raw(i.w(), i.h(), rgba).ok_or("This widget could not be drawn.")?.write_to(&mut png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(format!("data:image/png;base64,{}", crate::account::base64(png.get_ref())))
}

/// `mono`: for clear glass, which the page puts under it. `sample`: for the gallery, with something in it whatever is on this PC.
#[tauri::command]
pub async fn widget_card(app: AppHandle, item: Item, mono: bool, scale: f32, sample: bool) -> Result<Shown, String> {
    settled(&app, &item, scale.clamp(0.5, 4.), !sample, move |f, x, wish| {
        let l = Look::new(Wish { mono: mono && wish.forced.is_none(), ..wish }, 0., None);
        let (w, h) = super::board::css(x.size());
        // The glass itself is made by the page: it knows what lies under it.
        let i = vt_draw::render(w, h, x.scale, |c| if l.mono { bare(f, c, x, &l) } else { draw(f, c, x, &l) });
        let look = |r: R| match hit(f, x, r.x + r.w / 2., r.y + r.h / 2.) { Some(Act::Look(p, _)) => Some(p), _ => None };
        let parts = f.names(x).into_iter().filter(|n| !n.text.is_empty()).map(|n| { let button = n.role != Role::Text && n.role != Role::Image; Part { button, r: [n.r.x, n.r.y, n.r.w, n.r.h], text: n.text, look: if button { look(n.r) } else { None } } }).collect();
        Ok(Shown { image: url(&i)?, next: f.next(x), parts })
    }).await.map(|(_, s)| s)
}

/// A click on a card that a page shows, css px from its corner. `look`: that of the part. Gives "options" when the page has to open those.
#[tauri::command]
pub async fn widget_tap(app: AppHandle, id: String, x: f32, y: f32, look: Option<String>) -> Result<String, String> {
    let item = run::newest(app.clone(), id).await?;
    let act = if let Some(p) = look { Act::Look(p, "This picture could not be opened.".into()) } else {
        let (d, act) = settled(&app, &item, 1., true, move |f, c, _| Ok(hit(f, c, x, y))).await?;
        let Some(act) = act else { return Ok(String::new()) };
        if matches!(act, Act::Keep(_)) {
            // Read, counted and written in one step, and at the easel, where one comes after the other: two quick clicks are two glasses.
            return drawn(move || {
                let item = block_on(run::newest(app.clone(), item.id))?;
                let mut f = face(&item.kind).ok_or(NEWER)?;
                let c = Ctx { item: &item, d: &d, now: Now::here(), mouse: None, press: None, scale: 1. };
                f.hear(&c);
                let Some(act @ Act::Keep(_)) = hit(f.as_ref(), &c, x, y) else { return Ok(String::new()) };
                run::perform(&app, &act, None, item.clone(), 0.).map(|()| String::new()).map_err(|e| run::sentence(&e, &act))
            }).await;
        }
        act
    };
    if let Act::Edit(Why::Options(_)) = &act { return Ok("options".into()); }
    let (m, k) = vt_win::primary_monitor();
    aside(move || run::perform(&app, &act, None, item, f64::from(m.w) / k).map(|()| String::new()).map_err(|e| run::sentence(&e, &act))).await?
}
