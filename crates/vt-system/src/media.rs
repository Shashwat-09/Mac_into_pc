use crate::run::{apartment, lock, settle, Gate, Miss, Slow, Switch, PATIENCE, RETRY};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Properties, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
};
use windows::Storage::Streams::{Buffer, DataReader, IBuffer, IRandomAccessStreamWithContentType, InputStreamOptions};

const MAX_ART: u64 = 1024 * 1024;
/// 100 ns steps per second, the unit of WinRT times.
const TICKS: i64 = 10_000_000;

pub(crate) static PLAYING: Slow<Option<crate::Media>> = Slow::new(read_playing);
/// The session manager, asked for once and kept. On some PCs Windows never answers that request; see `run::RETRY`.
static MANAGER: Gate<Manager> = Gate::new(RETRY, true);
/// Per player (its app id), one request of each kind out at a time: a hung player does not hold up another one.
static PROPERTIES: Gate<Properties> = Gate::new(RETRY, false);
static COVER: Gate<IRandomAccessStreamWithContentType> = Gate::new(RETRY, false);
static COVER_BYTES: Gate<IBuffer> = Gate::new(RETRY, false);
static COMMANDS: Switch = Switch::queue(8);

/// None when no player is open, or the player says neither title nor artist.
pub fn now_playing() -> Option<crate::Media> { PLAYING.get() }

/// "playpause" | "next" | "prev"; anything else is an Err. Commands run one at a time in order, up to 8 waiting.
/// Answers within 300 ms with the result of this command, or Ok when it is still waiting or running.
pub fn command(cmd: &str) -> Result<(), String> {
    #[derive(Clone, Copy, PartialEq)]
    enum Key { PlayPause, Next, Prev }
    let key = match cmd {
        "playpause" => Key::PlayPause,
        "next" => Key::Next,
        "prev" => Key::Prev,
        _ => return Err("That media command is not known.".into()),
    };
    COMMANDS.run(move || {
        let _com = apartment();
        let deadline = Instant::now() + PATIENCE;
        let session = session(deadline, true).map_err(Miss::text)?.ok_or("Nothing is playing.")?;
        let accepted = settle(deadline, |done| match key {
            Key::PlayPause => session.TryTogglePlayPauseAsync()?.when(done),
            Key::Next => session.TrySkipNextAsync()?.when(done),
            Key::Prev => session.TrySkipPreviousAsync()?.when(done),
        }).map_err(Miss::text)?;
        if !accepted { return Err("The player did not accept the command.".into()); }
        PLAYING.changed(|media| if let (Some(media), Key::PlayPause) = (media, key) { media.playing = !media.playing });
        Ok(())
    })
}

/// `patient`: a click waits for a request that is already out; a poll does not.
fn session(deadline: Instant, patient: bool) -> Result<Option<Session>, Miss> {
    let manager = MANAGER.ask("", deadline, patient, |done| Manager::RequestAsync()?.when(done))?;
    match manager.GetCurrentSession() {
        Ok(session) => Ok(Some(session)),
        // An empty answer (S_OK) is how "no session" looks from Rust.
        Err(e) if e.code().is_ok() => Ok(None),
        Err(e) => {
            // The manager may be gone (its service restarted): get a new one next time.
            MANAGER.forget("");
            Err(e.into())
        }
    }
}

fn read_playing() -> Option<Option<crate::Media>> {
    let _com = apartment();
    // A little under LIMIT, so a slow cover still leaves time to hand over title and artist.
    match read_session(Instant::now() + Duration::from_millis(250)) {
        Ok(media) => Some(media),
        Err(Miss::Late | Miss::Stuck) => None,
        Err(Miss::Failed(_) | Miss::Gone) => Some(None),
    }
}

fn read_session(deadline: Instant) -> Result<Option<crate::Media>, Miss> {
    let Some(session) = session(deadline, false)? else { return Ok(None) };
    let player = session.SourceAppUserModelId().unwrap_or_default().to_string();
    let properties = PROPERTIES.ask(&player, deadline, false, |done| session.TryGetMediaPropertiesAsync()?.when(done))?;
    let title = properties.Title().unwrap_or_default().to_string();
    let artist = properties.Artist().unwrap_or_default().to_string();
    if title.is_empty() && artist.is_empty() { return Ok(None); }

    let info = session.GetPlaybackInfo().ok();
    let playing = info.as_ref().and_then(|i| i.PlaybackStatus().ok()) == Some(Playback::Playing);
    let rate = info.as_ref().and_then(|i| i.PlaybackRate().ok()).and_then(|r| r.Value().ok()).unwrap_or(1.0);
    let (mut position_s, mut duration_s) = (0, 0);
    if let Ok(line) = session.GetTimelineProperties() {
        let start = line.StartTime().unwrap_or_default().Duration;
        let duration = line.EndTime().unwrap_or_default().Duration.saturating_sub(start);
        let position = line.Position().unwrap_or_default().Duration.saturating_sub(start);
        let age = line.LastUpdatedTime().map_or(0, |t| age(t.UniversalTime, now()));
        position_s = seconds(position_now(position, duration, if playing { age } else { 0 }, rate));
        duration_s = seconds(duration);
    }
    let app = app_name(&player);
    let art = art(&properties, &player, format!("{title}\n{artist}"), deadline);
    Ok(Some(crate::Media { title, artist, app, playing, position_s, duration_s, art }))
}

/// Now in WinRT time: 100 ns steps since 1601.
fn now() -> i64 {
    let since_1970 = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    (since_1970.as_nanos() / 100) as i64 + 11_644_473_600 * TICKS
}

/// How old a player's report is. 0 = the player never gave a time.
fn age(updated: i64, now: i64) -> i64 { if updated > 0 { (now - updated).max(0) } else { 0 } }

/// Players report a position only now and then; while playing, the time since that report is added.
fn position_now(position: i64, duration: i64, age: i64, rate: f64) -> i64 {
    let position = position.saturating_add((age as f64 * rate) as i64).max(0);
    if duration > 0 { position.min(duration) } else { position }
}

fn seconds(ticks: i64) -> u32 { u32::try_from(ticks.max(0) / TICKS).unwrap_or(u32::MAX) }

/// The cover of the current track. `since` = when this track was first seen.
struct Art { track: String, since: Instant, data: Option<String> }

/// Kept per track, so the picture is not read again on each poll. Players often change the title first and the cover a
/// moment later, so during the first seconds of a track it is read again.
fn art(properties: &Properties, player: &str, track: String, deadline: Instant) -> Option<String> {
    static LAST: Mutex<Option<Art>> = Mutex::new(None);
    let mut last = lock(&LAST);
    let entry = match last.take() {
        Some(art) if art.track == track => last.insert(art),
        _ => last.insert(Art { track, since: Instant::now(), data: None }),
    };
    if !is_settled(entry.since.elapsed(), entry.data.is_some()) {
        if let Ok(Some(data)) = read_art(properties, player, deadline) { entry.data = Some(data); }
    }
    entry.data.clone()
}

fn is_settled(age: Duration, found: bool) -> bool { age > Duration::from_secs(if found { 5 } else { 30 }) }

fn read_art(properties: &Properties, player: &str, deadline: Instant) -> Result<Option<String>, Miss> {
    let Ok(thumbnail) = properties.Thumbnail() else { return Ok(None) };
    let stream = COVER.ask(player, deadline, false, |done| thumbnail.OpenReadAsync()?.when(done))?;
    let read = || -> Result<Option<String>, Miss> {
        let size = stream.Size()?;
        if size == 0 || size >= MAX_ART { return Ok(None); }
        let buffer = Buffer::Create(size as u32)?;
        let filled = COVER_BYTES.ask(player, deadline, false, |done| stream.ReadAsync(&buffer, size as u32, InputStreamOptions::None)?.when(done))?;
        let mut bytes = vec![0; filled.Length()? as usize];
        DataReader::FromBuffer(&filled)?.ReadBytes(&mut bytes)?;
        Ok(data_url(&bytes))
    };
    let result = read();
    let _ = stream.Close();
    result
}

fn data_url(bytes: &[u8]) -> Option<String> { Some(format!("data:{};base64,{}", image_type(bytes)?, STANDARD.encode(bytes))) }

fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { Some("image/png") }
    else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) { Some("image/jpeg") }
    else { None }
}

/// A name for people from an app id: "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify" -> "Spotify".
fn app_name(id: &str) -> String {
    const KNOWN: [(&str, &str); 14] = [
        ("spotify", "Spotify"), ("msedge", "Edge"), ("microsoftedge", "Edge"), ("chrome", "Chrome"), ("firefox", "Firefox"),
        ("308046b0af4a39cb", "Firefox"), ("brave", "Brave"), ("opera", "Opera"), ("vlc", "VLC"), ("zunemusic", "Media Player"),
        ("zunevideo", "Movies & TV"), ("applemusic", "Apple Music"), ("itunes", "iTunes"), ("whatsapp", "WhatsApp"),
    ];
    let lower = id.to_lowercase();
    if let Some((_, name)) = KNOWN.iter().find(|(part, _)| lower.contains(part)) { return (*name).to_string(); }
    // Store apps: "Publisher.Package_hash!Entry". The entry is often just "App", and then the package says more.
    let (package, entry) = id.split_once('!').unwrap_or((id, ""));
    let package = if entry.is_empty() { package } else { package.split('_').next().unwrap_or(package) };
    let name = if entry.is_empty() || entry.eq_ignore_ascii_case("app") { package } else { entry };
    let name = name.rsplit(['\\', '/']).next().unwrap_or(name);
    let name = if name.to_ascii_lowercase().ends_with(".exe") { &name[..name.len() - 4] } else { name };
    let name = name.rsplit('.').find(|part| !part.is_empty()).unwrap_or(name);
    let mut letters = name.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_command_is_refused() {
        for word in ["bogus", "", "Next", "play"] { assert_eq!(command(word), Err("That media command is not known.".to_string()), "{word:?}"); }
    }

    #[test]
    fn app_names() {
        for (id, name) in [
            ("Chrome", "Chrome"), ("chrome.exe", "Chrome"), ("Chrome._crx_agimnkijcaahngcdmfeangaknmldooml", "Chrome"), ("MSEdge", "Edge"),
            ("Spotify.exe", "Spotify"), ("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Spotify"), ("308046B0AF4A39CB", "Firefox"),
            ("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic", "Media Player"), (r"C:\Program Files\VideoLAN\VLC\vlc.exe", "VLC"),
            (r"D:\Tools\foobar2000.exe", "Foobar2000"), ("com.squirrel.Discord.Discord", "Discord"),
            ("Contoso.TapeDeck_1a2b3c!App", "TapeDeck"), ("Contoso.Suite_1a2b3c!Radio", "Radio"), ("", ""), ("\u{e9}.exe", "\u{c9}"),
        ] { assert_eq!(app_name(id), name, "{id}"); }
    }

    #[test]
    fn pictures_are_recognised_by_content() {
        assert_eq!(image_type(b"\x89PNG\r\n\x1a\n...."), Some("image/png"));
        assert_eq!(image_type(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!((image_type(b"GIF89a"), image_type(b""), image_type(&[0xFF, 0xD8])), (None, None, None));
        assert_eq!(data_url(&[0xFF, 0xD8, 0xFF]).as_deref(), Some("data:image/jpeg;base64,/9j/"));
        assert_eq!(data_url(b"text"), None);
    }

    #[test]
    fn position_moves_on_while_playing() {
        let s = |n: i64| n * TICKS;
        assert_eq!(position_now(s(10), s(100), s(5), 1.0), s(15));
        assert_eq!(position_now(s(10), s(100), s(5), 2.0), s(20));
        assert_eq!(position_now(s(98), s(100), s(60), 1.0), s(100));
        assert_eq!(position_now(s(10), 0, s(5), 1.0), s(15));
        assert_eq!((age(0, s(9)), age(s(4), s(9)), age(s(9), s(4))), (0, s(5), 0));
        assert_eq!((seconds(s(75)), seconds(-1), seconds(i64::MAX)), (75, 0, u32::MAX));
    }

    #[test]
    fn cover_is_read_again_only_at_the_start_of_a_track() {
        let s = Duration::from_secs;
        assert_eq!([is_settled(s(1), true), is_settled(s(6), true), is_settled(s(6), false), is_settled(s(31), false)], [false, true, false, true]);
    }
}
