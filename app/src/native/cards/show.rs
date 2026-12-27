//! A card as a picture, for the pages: the gallery, the column of Notification Center and the desktop while it is edited show the kinds of
//! `DRAWN` this way, so each of them is drawn only once, here. ui/widgets/faces/drawn.js is the other half.
use super::{face, kit::*, live, run, sample, when::{self, Now}};
use crate::{native::{desk::{self, Why}, hud::{asked, glass}, pics}, settings::{Skin, Theme}, state::{lock, AppState}, weather::weather_now, widgets::{self, Item}};
use serde::Serialize;
use std::{io::Cursor, sync::{mpsc::{channel, RecvTimeoutError, Sender}, Mutex}, time::Duration};
use tauri::{async_runtime::{block_on, spawn_blocking}, AppHandle, Manager};
use vt_draw::{Image, Role};

/// The kinds that have no drawing of their own on the pages.
pub const DRAWN: [&str; 9] = ["record", "moon", "daylight", "flip", "year", "instant", "words", "date", "water"];
#[derive(Debug, Serialize)]
pub struct Part { button: bool, r: [f32; 4], text: String }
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
async fn drawn<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    const SORRY: &str = "This widget cannot be shown right now.";
    spawn_blocking(move || { let (s, r) = channel(); at_the_easel(Box::new(move || { let _ = s.send(f()); })); r.recv().map_err(|_| SORRY.to_string())? }).await.map_err(|_| SORRY.to_string())?
}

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
fn show(app: &AppHandle, item: &Item, mono: bool, scale: f32, own: bool) -> Result<Shown, String> {
    let mut f = face(&item.kind).filter(|_| DRAWN.contains(&item.kind.as_str())).ok_or("This widget belongs to a newer Mac_into_pc.")?;
    let (mut d, wish) = data(app, item, own);
    let (now, scale) = (if own { Now::here() } else { sample::now() }, scale.clamp(0.5, 4.));
    let l = Look::new(Wish { mono: mono && wish.forced.is_none(), ..wish }, 0., None);
    for _ in 0..3 {
        let x = Ctx { item, d: &d, now, mouse: None, press: None, scale };
        f.hear(&x);
        let new: Vec<Want> = f.wants(&x).into_iter().filter(|w| !d.pics.contains_key(w)).collect();
        if new.is_empty() { break; }
        for w in new { let i = if own { picture(app, &w, scale) } else { sample::pic(&w, scale) }; d.pics.insert(w, i.map(Pic::new)); }
    }
    let x = Ctx { item, d: &d, now, mouse: None, press: None, scale };
    f.hear(&x);
    let (w, h) = super::board::css(&item.size);
    // The glass itself is made by the page: it knows what lies under it.
    let i = vt_draw::render(w, h, scale, |c| if l.mono { bare(f.as_ref(), c, &x, &l) } else { draw(f.as_ref(), c, &x, &l) });
    let parts = f.names(&x).into_iter().filter(|n| !n.text.is_empty()).map(|n| Part { button: n.role != Role::Text && n.role != Role::Image, r: [n.r.x, n.r.y, n.r.w, n.r.h], text: n.text }).collect();
    Ok(Shown { image: url(&i)?, next: f.next(&x), parts })
}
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
pub async fn widget_card(app: AppHandle, item: Item, mono: bool, scale: f32, sample: bool) -> Result<Shown, String> { drawn(move || show(&app, &item, mono, scale, !sample)).await }

/// A click on a card that a page shows, css px from its corner. Gives "options" when the page has to open those.
#[tauri::command]
pub async fn widget_tap(app: AppHandle, id: String, x: f32, y: f32) -> Result<String, String> {
    let item = widgets::widgets_get(app.clone()).await?.items.into_iter().find(|i| i.id == id).ok_or("This widget is not there any more.")?;
    drawn(move || {
        let (d, _) = data(&app, &item, true);
        let c = Ctx { item: &item, d: &d, now: Now::here(), mouse: None, press: None, scale: 1. };
        let mut f = face(&item.kind).ok_or("This widget belongs to a newer Mac_into_pc.")?;
        f.hear(&c);
        let Some(act) = f.spots(&c).into_iter().rev().find(|s| s.r.has(x, y)).map(|s| s.act) else { return Ok(String::new()) };
        match &act { Act::Edit(Why::Options(_)) => return Ok("options".into()), Act::Edit(w) => { desk::edit(&app, w.clone()); return Ok(String::new()); } _ => {} }
        let (m, k) = vt_win::primary_monitor();
        run::perform(&app, &act, None, item.clone(), f64::from(m.w) / k).map(|()| String::new()).map_err(|e| run::sentence(&e, &act))
    }).await
}
