//! Synced lyrics for the playing song, looked up on a worker thread: on
//! lrclib.net first, then, when it has no version that fits the song, on
//! Unison (Better Lyrics' community lyrics, unison.betterlyrics.org) and on
//! the Better Lyrics API (api.betterlyrics.org, by boidushya). Only the
//! title, the artist, the album and the length are sent, and only while the
//! user has the lyrics island on. Results (found or not) are kept for the
//! session, so a song is looked up once.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::Duration,
};

use norbanner_core::lyrics::{self, Line};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Networking::WinHttp::{
            INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
            WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle,
            WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
            WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
            WinHttpSetTimeouts,
        },
        UI::WindowsAndMessaging::PostMessageW,
    },
    core::{HSTRING, PCWSTR, w},
};

const LRCLIB: &str = "lrclib.net";
const UNISON: &str = "unison.betterlyrics.org";
const BETTER_LYRICS: &str = "api.betterlyrics.org";
/// Unison versions fetched to choose from; each is a request.
const UNISON_TRIES: usize = 3;
/// lrclib asks clients to name themselves.
const AGENT: PCWSTR = w!("Norbanner (https://github.com/NobodyNot543/Norbanner)");
/// Lyric files are small; anything bigger is not one.
// A search answers with every version of the song, each with its plain and
// its synced lyrics: 600 KB for a popular song is common.
const MAX_BYTES: usize = 8 * 1024 * 1024;

/// Which song a lookup is for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Song {
    pub title: String,
    pub artist: String,
    /// Helps choose between versions of the song.
    pub album: String,
    /// The recording's length in whole seconds. Part of the key: right
    /// after a song change a player can report the new title with the old
    /// song's length, and that lookup must not stand in for the real one.
    pub seconds: u64,
}

/// A finished lookup: the lyrics (`None` when the song has none), or `Err`
/// when the service could not be reached, which is tried again later.
pub type Found = (Song, Result<Option<Arc<Vec<Line>>>, ()>);

pub struct Fetcher {
    requests: SyncSender<(Song, Option<Duration>)>,
    results: Arc<Mutex<Vec<Found>>>,
    cache: HashMap<Song, Option<Arc<Vec<Line>>>>,
    pending: Option<Song>,
}

impl Fetcher {
    /// Starts the worker; it posts `message` to `hwnd` when a lookup ends.
    pub fn start(hwnd: HWND, message: u32) -> Option<Self> {
        let (requests, inbox) = mpsc::sync_channel(1);
        let results = Arc::new(Mutex::new(Vec::new()));
        let window = hwnd.0 as isize;
        {
            let results = results.clone();
            thread::Builder::new()
                .name("norbanner-lyrics".into())
                .spawn(move || run(&inbox, &results, window, message))
                .ok()?;
        }
        Some(Self {
            requests,
            results,
            cache: HashMap::new(),
            pending: None,
        })
    }

    /// The lyrics for `song` if they are known; otherwise starts a lookup
    /// (one at a time) and returns `None` until it ends. Called again while
    /// the song plays, it starts the lookup once the worker is free.
    pub fn get(&mut self, song: &Song, length: Option<Duration>) -> Option<Option<Arc<Vec<Line>>>> {
        if let Some(known) = self.cache.get(song) {
            return Some(known.clone());
        }
        if self.pending.as_ref() != Some(song)
            && self.requests.try_send((song.clone(), length)).is_ok()
        {
            self.pending = Some(song.clone());
        }
        None
    }

    /// Takes every finished lookup: found or not found go into the cache;
    /// a song whose lookup failed (no network, the service too slow) is
    /// left out, so asking again looks it up again.
    pub fn collect(&mut self) {
        let finished = self
            .results
            .lock()
            .map(|mut results| std::mem::take(&mut *results))
            .unwrap_or_default();
        for (song, outcome) in finished {
            if self.pending.as_ref() == Some(&song) {
                self.pending = None;
            }
            match outcome {
                Ok(lines) => {
                    if lines.is_none() {
                        norbanner_shell::log::line(&format!(
                            "lyrics: no synced lyrics for \"{}\" by {}",
                            song.title, song.artist
                        ));
                    }
                    self.cache.insert(song, lines);
                }
                Err(()) => norbanner_shell::log::line(&format!(
                    "lyrics: lookup failed for \"{}\" by {}; will try again",
                    song.title, song.artist
                )),
            }
        }
    }
}

fn run(
    inbox: &Receiver<(Song, Option<Duration>)>,
    results: &Mutex<Vec<Found>>,
    window: isize,
    message: u32,
) {
    while let Ok((song, length)) = inbox.recv() {
        let outcome = lookup(&song, length).map(|lines| lines.map(Arc::new));
        if let Ok(mut queue) = results.lock() {
            queue.push((song, outcome));
        }
        // SAFETY: Posts a notification by value to the shell's own window.
        unsafe {
            let _ = PostMessageW(Some(HWND(window as *mut _)), message, WPARAM(0), LPARAM(0));
        }
    }
}

/// Looks the song up on lrclib, then on Unison and Better Lyrics when lrclib
/// has nothing that fits it (no synced version, or none as long as the
/// song). The lookup fails (tried again later) only when a service could
/// not be reached and none found the lyrics.
fn lookup(song: &Song, length: Option<Duration>) -> Result<Option<Vec<Line>>, ()> {
    let mut failed = false;
    for source in [lrclib, unison, better_lyrics] {
        match source(song, length) {
            Ok(Some(lines)) => return Ok(Some(lines)),
            Ok(None) => {}
            Err(()) => failed = true,
        }
    }
    if failed { Err(()) } else { Ok(None) }
}

/// Looks the song up on lrclib as lyric services name it (players add "(Official
/// Video)", "Artist - " and guest lists that the services do not have):
/// first by title and main artist, then with a general search, then with
/// the player's own words. [`lyrics::pick`] chooses among the versions with
/// synced lyrics each time; the first search that yields one wins.
fn lrclib(song: &Song, length: Option<Duration>) -> Result<Option<Vec<Line>>, ()> {
    let title = lyrics::clean_title(&song.title, &song.artist);
    let artist = lyrics::main_artist(&song.artist);
    if title.is_empty() {
        return Ok(None);
    }
    let mut searches = Vec::new();
    let mut by_fields = format!("/api/search?track_name={}", encode(&title));
    if !artist.is_empty() {
        by_fields.push_str(&format!("&artist_name={}", encode(&artist)));
    }
    searches.push(by_fields);
    searches.push(format!(
        "/api/search?q={}",
        encode(format!("{title} {artist}").trim())
    ));
    if title != song.title.trim() || artist != song.artist.trim() {
        let mut raw = format!("/api/search?track_name={}", encode(song.title.trim()));
        if !song.artist.trim().is_empty() {
            raw.push_str(&format!("&artist_name={}", encode(song.artist.trim())));
        }
        searches.push(raw);
    }
    let artist_lower = artist.to_lowercase();
    // A search that could not reach the service makes the whole lookup a
    // failure (tried again later) unless another one found the lyrics.
    let mut failed = false;
    let found = searches.iter().find_map(|path| {
        let body = match get(LRCLIB, path) {
            Ok(Some(body)) => body,
            Ok(None) => return None,
            Err(()) => {
                failed = true;
                return None;
            }
        };
        let results: Vec<serde_json::Value> = serde_json::from_slice(&body).ok()?;
        let mut versions = Vec::new();
        let mut candidates = Vec::new();
        for result in &results {
            // A general search also finds other artists' songs of that name.
            let theirs = result
                .get("artistName")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_lowercase();
            if !artist_lower.is_empty() && !theirs.contains(&artist_lower) {
                continue;
            }
            let Some(lines) = result
                .get("syncedLyrics")
                .and_then(serde_json::Value::as_str)
                .map(lyrics::parse)
                .filter(|lines| !lines.is_empty())
            else {
                continue;
            };
            candidates.push(lyrics::Candidate {
                duration: result.get("duration").and_then(serde_json::Value::as_f64),
                album: result
                    .get("albumName")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                first: lines[0].at,
            });
            versions.push(lines);
        }
        let chosen = lyrics::pick(
            &candidates,
            length.map(|length| length.as_secs_f64()),
            &song.album,
        )?;
        Some(versions.swap_remove(chosen))
    });
    match found {
        Some(lines) => Ok(Some(lines)),
        None if failed => Err(()),
        None => Ok(None),
    }
}

/// A string field of a JSON object, or "".
fn field<'a>(value: &'a serde_json::Value, key: &str) -> &'a str {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
}

/// Unison, Better Lyrics' community lyrics: a search by title and artist,
/// then the best-rated synced versions of that title by that artist, of
/// which [`lyrics::pick`] chooses the one that fits the song's length.
fn unison(song: &Song, length: Option<Duration>) -> Result<Option<Vec<Line>>, ()> {
    let title = lyrics::clean_title(&song.title, &song.artist);
    let artist = lyrics::main_artist(&song.artist);
    if title.is_empty() {
        return Ok(None);
    }
    let path = format!(
        "/lyrics/search?q={}",
        encode(format!("{title} {artist}").trim())
    );
    let Some(body) = get(UNISON, &path)? else {
        return Ok(None);
    };
    let Ok(found) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return Ok(None);
    };
    let (title_lower, artist_lower) = (title.to_lowercase(), artist.to_lowercase());
    let mut entries: Vec<&serde_json::Value> = found
        .get("data")
        .and_then(serde_json::Value::as_array)
        .map(|data| data.iter().collect())
        .unwrap_or_default();
    // Other artists' songs and covers come up too, and unsynced texts.
    entries.retain(|entry| {
        let theirs = field(entry, "artist");
        let name = lyrics::clean_title(field(entry, "song"), theirs);
        field(entry, "syncType") != "plain"
            && (artist_lower.is_empty() || theirs.to_lowercase().contains(&artist_lower))
            && name.to_lowercase() == title_lower
    });
    let score = |entry: &serde_json::Value| {
        entry
            .get("effectiveScore")
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(0.0)
    };
    entries.sort_by(|a, b| score(b).total_cmp(&score(a)));
    let mut versions = Vec::new();
    let mut candidates = Vec::new();
    for entry in entries.into_iter().take(UNISON_TRIES) {
        let Some(id) = entry.get("id").and_then(serde_json::Value::as_u64) else {
            continue;
        };
        let Some(body) = get(UNISON, &format!("/lyrics/{id}"))? else {
            continue;
        };
        let Some(data) = serde_json::from_slice::<serde_json::Value>(&body)
            .ok()
            .and_then(|value| value.get("data").cloned())
        else {
            continue;
        };
        let text = field(&data, "lyrics");
        let lines = match field(&data, "format") {
            "ttml" => lyrics::parse_ttml(text),
            "lrc" => lyrics::parse(text),
            _ => continue,
        };
        if lines.is_empty() {
            continue;
        }
        candidates.push(lyrics::Candidate {
            duration: entry.get("duration").and_then(serde_json::Value::as_f64),
            album: field(&data, "album").to_string(),
            first: lines[0].at,
        });
        versions.push(lines);
    }
    Ok(
        lyrics::pick(&candidates, length.map(|l| l.as_secs_f64()), &song.album)
            .map(|chosen| versions.swap_remove(chosen)),
    )
}

/// The Better Lyrics API, which matches the song by title, artist, album
/// and length itself and answers with TTML. Without a key it only serves
/// the songs it already has; any other is "not found".
fn better_lyrics(song: &Song, length: Option<Duration>) -> Result<Option<Vec<Line>>, ()> {
    let title = lyrics::clean_title(&song.title, &song.artist);
    let artist = lyrics::main_artist(&song.artist);
    if title.is_empty() || artist.is_empty() {
        return Ok(None);
    }
    let mut path = format!("/getLyrics?s={}&a={}", encode(&title), encode(&artist));
    if !song.album.trim().is_empty() {
        path.push_str(&format!("&al={}", encode(song.album.trim())));
    }
    if let Some(length) = length.filter(|l| !l.is_zero()) {
        path.push_str(&format!("&d={}", length.as_secs_f64().round() as u64));
    }
    let Some(body) = get(BETTER_LYRICS, &path)? else {
        return Ok(None);
    };
    Ok(serde_json::from_slice::<serde_json::Value>(&body)
        .ok()
        .map(|value| lyrics::parse_ttml(field(&value, "ttml")))
        .filter(|lines| !lines.is_empty()))
}

/// Percent-encodes a query value.
fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len() * 3);
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Closes a WinHTTP handle when dropped.
struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(raw: *mut core::ffi::c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: The handle came from WinHTTP and is closed once.
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// An HTTPS GET of `path` on `host`: the body of a 200 response,
/// `Ok(None)` for any other answer (nothing there), `Err` when the service
/// could not be reached or did not answer in time.
pub(crate) fn get(host: &str, path: &str) -> Result<Option<Vec<u8>>, ()> {
    get_with_timeout(host, path, 8000)
}

/// A shorter timeout for small, latency-sensitive requests such as weather.
pub(crate) fn get_with_timeout(
    host: &str,
    path: &str,
    timeout_ms: i32,
) -> Result<Option<Vec<u8>>, ()> {
    match request(host, path, timeout_ms) {
        Some((200, body)) => Ok(Some(body)),
        Some(_) => Ok(None),
        None => Err(()),
    }
}

/// The status and, for a 200, the body; `None` on a transport failure.
fn request(host: &str, path: &str, timeout_ms: i32) -> Option<(u32, Vec<u8>)> {
    // SAFETY: Plain WinHTTP calls on handles owned by this function; each
    // buffer outlives the call that fills it.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            AGENT,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        // The service can take several seconds to search.
        WinHttpSetTimeouts(
            session.0,
            timeout_ms,
            timeout_ms,
            timeout_ms,
            timeout_ms.saturating_mul(2),
        )
        .ok()?;
        let host = HSTRING::from(host);
        let connection = Handle::new(WinHttpConnect(
            session.0,
            &host,
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ))?;
        let object = HSTRING::from(path);
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &object,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let mut status = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &raw mut size,
            std::ptr::null_mut(),
        )
        .ok()?;
        if status != 200 {
            return Some((status, Vec::new()));
        }
        let mut body = Vec::new();
        loop {
            let mut available = 0u32;
            WinHttpQueryDataAvailable(request.0, &raw mut available).ok()?;
            if available == 0 {
                break;
            }
            let start = body.len();
            if start + available as usize > MAX_BYTES {
                return None;
            }
            body.resize(start + available as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                body[start..].as_mut_ptr().cast(),
                available,
                &raw mut read,
            )
            .ok()?;
            body.truncate(start + read as usize);
        }
        Some((200, body))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str, artist: &str, album: &str, seconds: u64) -> Song {
        Song {
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            seconds,
        }
    }

    fn show(source: &str, found: Result<Option<Vec<Line>>, ()>) -> usize {
        match found {
            Ok(Some(lines)) => {
                let first = lines.iter().find(|l| !l.text.is_empty());
                println!(
                    "{source}: {} lines, {} with word times; first {:?} at {:?}",
                    lines.len(),
                    lines.iter().filter(|l| !l.words.is_empty()).count(),
                    first.map(|l| &l.text),
                    first.map(|l| l.at)
                );
                lines.len()
            }
            Ok(None) => {
                println!("{source}: not found");
                0
            }
            Err(()) => {
                println!("{source}: unreachable");
                0
            }
        }
    }

    /// Asks the real services (run with `--ignored --nocapture`).
    #[test]
    #[ignore = "needs the network"]
    fn finds_lyrics_on_every_service() {
        let cases = [
            song("In the End", "Linkin Park", "Hybrid Theory", 216),
            song("Blinding Lights", "The Weeknd", "After Hours", 200),
            song("Good Things Go", "Linkin Park", "From Zero", 207),
            song("Kings & Queens", "Ava Max", "Heaven & Hell", 162),
        ];
        let mut unison_found = 0;
        let mut better_found = 0;
        for case in &cases {
            let length = Some(Duration::from_secs(case.seconds));
            println!("== {} - {}", case.artist, case.title);
            show("lrclib", lrclib(case, length));
            unison_found += show("unison", unison(case, length)).min(1);
            better_found += show("better lyrics", better_lyrics(case, length)).min(1);
            assert!(show("lookup", lookup(case, length)) > 0);
        }
        assert!(unison_found > 0 && better_found > 0);
    }

    /// Songs from `NORBANNER_LYRICS_SONGS` ("title|artist|seconds;…"),
    /// to see which service finds each (run with `--ignored --nocapture`).
    #[test]
    #[ignore = "needs the network"]
    fn tries_listed_songs() {
        let list = std::env::var("NORBANNER_LYRICS_SONGS").unwrap_or_default();
        for item in list.split(';').filter(|s| !s.trim().is_empty()) {
            let parts: Vec<&str> = item.split('|').collect();
            let [title, artist, seconds] = parts.as_slice() else {
                continue;
            };
            let case = song(title, artist, "", seconds.parse().unwrap_or(0));
            let length = (case.seconds > 0).then(|| Duration::from_secs(case.seconds));
            println!("== {artist} - {title}");
            for (name, source) in [
                ("lrclib", lrclib as fn(&Song, Option<Duration>) -> _),
                ("unison", unison),
                ("better lyrics", better_lyrics),
            ] {
                show(name, source(&case, length));
            }
        }
    }

    #[test]
    fn encodes_query_values() {
        assert_eq!(encode("A b&c"), "A%20b%26c");
        assert_eq!(encode("ñ"), "%C3%B1");
        assert_eq!(encode("safe-_.~"), "safe-_.~");
    }
}
