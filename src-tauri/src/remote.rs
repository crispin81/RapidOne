//! RapidOne Streaming (Chris, 27 Nov 2026): edit from a tablet or a low-powered laptop in its own
//! browser, while this computer does the rendering. No app or plugin on either device.
//!
//! Off until the QR button by RAW / Creative is pressed. It listens on the home network address
//! only (never VPN or virtual adapters), with a fresh random key each time: the QR code carries
//! it, and the typed address asks for the 6-digit code instead. Every request is checked
//! (session cookie and Host header).
//!
//! The browser gets RapidOne's own interface (from Vite in a dev copy, from the app's bundled
//! files in an installed one) with a small script (`remote/shim.js`) in front of it that stands
//! in for Tauri: each call the interface makes goes to `/rpc/<command>`. Only the Edit calls in
//! `ALLOWED` are answered, and every photo or folder they name must be inside the folder open
//! on this computer. `render_preview` (every slider frame) is rendered here directly; the others
//! are run by this computer's own window (`desktop_call`, answered through `remote_reply`), so
//! they behave exactly as they do on the desktop. Events (photos arriving during a scan, render
//! progress) reach the browser by long polling `/events`.
//!
//! Cull's calls (`CULL_ALLOWED`) go the same way; its previews are fetched from `/rcthumb/`.
//!
//! `/speed` keeps the stage 1 speed test page (Exposure only).

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Component, Path};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Listener, Manager};

const SPEED_PAGE: &str = include_str!("../remote/tablet.html");
const PAIR_PAGE: &str = include_str!("../remote/pair.html");
const SHIM: &str = include_str!("../remote/shim.js");
/// Stands in for Vite's live-reload client in the browser (it would keep trying to reach Vite).
const VITE_CLIENT_STUB: &str = include_str!("../remote/vite-client-stub.js");
/// The app's own icon, for a web app on a home screen (256 and 512 px).
const ICON_256: &[u8] = include_bytes!("../icons/128x128@2x.png");
const ICON_512: &[u8] = include_bytes!("../icons/icon.png");
/// Tags that let a tablet put the page on its home screen as a web app (Safari reads the apple ones).
const APP_TAGS: &str = "<link rel=\"manifest\" href=\"/manifest.webmanifest\">\
    <link rel=\"apple-touch-icon\" href=\"/apple-touch-icon.png\">\
    <link rel=\"icon\" type=\"image/png\" href=\"/icon-256.png\">\
    <meta name=\"apple-mobile-web-app-capable\" content=\"yes\">\
    <meta name=\"mobile-web-app-capable\" content=\"yes\">\
    <meta name=\"apple-mobile-web-app-status-bar-style\" content=\"black\">\
    <meta name=\"apple-mobile-web-app-title\" content=\"RapidOne\">\
    <meta name=\"theme-color\" content=\"#080808\">";
/// The port tried first (so a bookmarked address keeps working); any free one if it's taken.
const PORT: u16 = 7341;
/// Wrong codes before the server stops (start it again for a new code).
const MAX_WRONG_CODES: u32 = 5;
/// Stops by itself after this long with no request from the browser.
const IDLE_STOP: Duration = Duration::from_secs(30 * 60);
/// A call run by the desktop window (a folder's first scan can take minutes).
const CALL_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// How long an `/events` request waits for something to send.
const EVENT_WAIT: Duration = Duration::from_secs(20);
const COOKIE: &str = "ro_stream";

/// The Edit calls the browser can make, Creative's (depth, Bokeh, Mist, Relight) included. Not: export, deleting or moving photos, choosing files,
/// downloads, app settings, presets written to disk, Retouch, closing the app (Cull's are `CULL_ALLOWED`).
const ALLOWED: &[&str] = &[
    "adobe_color_available",
    "auto_style_list",
    "auto_style_look",
    "auto_style_photo",
    "auto_transform",
    "bokeh_focus",
    "bokeh_focus_nearest",
    "bokeh_lens",
    "bokeh_tint",
    "bokeh_zone",
    "cache_preview",
    "cached_preview",
    "cached_preview_key",
    "camera_thumbs",
    "can_find_objects",
    "cancel_scan",
    "core_count",
    "depth_at",
    "depth_overlay",
    "depth_quality",
    "develop_preview",
    "download_hq_depth",
    "find_depth",
    "find_objects",
    "find_subject",
    "folder_views",
    "frame_to_shown",
    "get_full_preview",
    "lens_info",
    "lens_names",
    "lens_search",
    "list_presets",
    "mask_overlay",
    "parametric_curve_points",
    "pick_colour",
    "prefetch_scene",
    "prepare_find",
    "prepare_noise",
    "prepare_subject",
    "read_flags",
    "read_lightroom_edit",
    "read_lightroom_preset",
    "read_sidecar",
    "refresh_photo",
    "relight_match",
    "removal_available",
    "removal_hold",
    "removal_modes",
    "remove_object",
    "remove_painted",
    "render_detail",
    "render_preview",
    "render_status",
    "scan_folder",
    "scene_info",
    "scene_points",
    "set_depth_quality",
    "set_label",
    "set_open_photo",
    "set_rating",
    "set_rating_and_pick",
    "shot_details",
    "subject_snapshot",
    "user_profiles",
    "version_is_newer",
    "warm_denoise",
    "warm_lite",
    "write_sidecar",
];

/// Cull's calls (the RapidCulling module, Chris 4 Dec 2026): looking through the folder, grouping,
/// stars, picks and rejects. Not: moving files (Organise, Move), the phone page and phone app, the
/// favourite and recent folders (other folders on this computer). Every photo or folder they name
/// must be in the folder open on this computer, as for Edit's calls.
const CULL_ALLOWED: &[&str] = &[
    "plugin:rapidculling|folder_views",
    "plugin:rapidculling|get_full_preview",
    "plugin:rapidculling|get_grouping",
    "plugin:rapidculling|recompute_groups",
    "plugin:rapidculling|refresh_flags",
    "plugin:rapidculling|scan_folder",
    "plugin:rapidculling|set_grouping",
    "plugin:rapidculling|set_pick",
    "plugin:rapidculling|set_rating",
    "plugin:rapidculling|set_rating_and_pick",
];

/// Cull's grid and loupe previews: `/rcthumb/<photo path>` in the browser, answered by the module's
/// own `rcthumb://` handler (only previews it made, never the file itself).
const THUMB_ROUTE: &str = "/rcthumb/";

/// Cull's zoom on the device (pinch): `/rcfull/<photo path>`, the photo's own preview at full size
/// (the RAW's embedded JPEG, or the JPEG beside it), for a photo in the folder open on this computer.
/// Cull's loupe preview is 1,200 px and its magnifier's 2,400 px, too soft for checking focus zoomed in.
const FULL_ROUTE: &str = "/rcfull/";
/// Longest side sent: a 100-megapixel JPEG isn't sent whole.
const FULL_MAX_DIM: u32 = 8192;

/// What the QR pop-up shows.
#[derive(serde::Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    pub running: bool,
    /// `http://192.168.1.20:7341` (to type).
    pub address: String,
    /// The address with the key, for the QR code.
    pub link: String,
    /// Six digits, shown as "482 913".
    pub code: String,
    /// The QR code of `link`, as an SVG.
    pub qr_svg: String,
    /// A browser asked for something in the last 10 s (it asks every 20 s at most while open).
    pub connected: bool,
    /// The connected device's address.
    pub device: String,
    /// The network adapter it's on (shown small, so a wrong pick is easy to spot).
    pub adapter: String,
    /// Linux with a firewall on (ufw or firewalld): the command that lets the home network in on the
    /// port. Linux shows no pop-up for a program listening, as Windows does, and ufw drops it unasked
    /// (seen on Arch Linux, 29 Nov). Empty elsewhere.
    pub firewall: String,
}

/// On Linux, the command to let the home network reach `port` when a firewall is on; else empty.
/// Read without admin rights: ufw's own settings file and the services' state.
fn firewall_hint(ip: Ipv4Addr, port: u16) -> String {
    if !cfg!(target_os = "linux") {
        return String::new();
    }
    let active = |unit: &str| {
        std::process::Command::new("systemctl")
            .args(["is-active", "--quiet", unit])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };
    let ufw_on = std::fs::read_to_string("/etc/ufw/ufw.conf")
        .map(|c| c.lines().any(|l| l.trim().eq_ignore_ascii_case("ENABLED=yes")))
        .unwrap_or(false);
    // The home network as address/prefix, from the adapter's own mask.
    let net = if_addrs::get_if_addrs()
        .ok()
        .and_then(|all| {
            all.into_iter().find_map(|i| match i.addr {
                if_addrs::IfAddr::V4(v4) if v4.ip == ip => {
                    let mask = u32::from(v4.netmask);
                    Some(format!("{}/{}", Ipv4Addr::from(u32::from(ip) & mask), mask.count_ones()))
                }
                _ => None,
            })
        })
        .unwrap_or_else(|| format!("{ip}/24"));
    if ufw_on && active("ufw") {
        format!("sudo ufw allow from {net} to any port {port} proto tcp")
    } else if active("firewalld") {
        format!("sudo firewall-cmd --permanent --add-rich-rule='rule family=ipv4 source address={net} port port={port} protocol=tcp accept' && sudo firewall-cmd --reload")
    } else {
        String::new()
    }
}

struct Running {
    info: RemoteInfo,
    stop: Arc<AtomicBool>,
    seen: Arc<Mutex<Option<(Instant, String)>>>,
}

/// The folder and photo open in Edit and the photo's edit as the engine takes it, sent by the
/// desktop while the server runs (`remote_set_photo`).
#[derive(Default, Clone)]
struct Current {
    folder: Option<String>,
    path: Option<String>,
    settings: serde_json::Value,
}

/// Events for the browser: the newest few hundred, numbered, and a wait for the next one.
#[derive(Default)]
struct Events {
    queue: Mutex<(VecDeque<(u64, String, serde_json::Value)>, u64)>,
    arrived: Condvar,
    /// Event names already forwarded (a Tauri listener each, kept for the app's life).
    listening: Mutex<HashSet<String>>,
}

impl Events {
    fn push(&self, name: &str, payload: serde_json::Value) {
        let mut q = self.queue.lock().unwrap();
        q.1 += 1;
        let seq = q.1;
        q.0.push_back((seq, name.to_string(), payload));
        while q.0.len() > 500 {
            q.0.pop_front();
        }
        self.arrived.notify_all();
    }

    fn latest(&self) -> u64 {
        self.queue.lock().unwrap().1
    }

    /// The events after `after`, waiting up to `EVENT_WAIT` for one.
    fn after(&self, after: u64, stop: &AtomicBool) -> (Vec<serde_json::Value>, u64) {
        let deadline = Instant::now() + EVENT_WAIT;
        let mut q = self.queue.lock().unwrap();
        loop {
            let found: Vec<serde_json::Value> = q
                .0
                .iter()
                .filter(|(seq, _, _)| *seq > after)
                .map(|(seq, name, payload)| serde_json::json!({ "seq": seq, "name": name, "payload": payload }))
                .collect();
            let now = Instant::now();
            if !found.is_empty() || now >= deadline || stop.load(Ordering::SeqCst) {
                return (found, q.1);
            }
            q = self.arrived.wait_timeout(q, (deadline - now).min(Duration::from_millis(500))).unwrap().0;
        }
    }
}

#[derive(Default)]
pub struct RemoteServer {
    running: Mutex<Option<Running>>,
    current: Arc<Mutex<Current>>,
    events: Arc<Events>,
    /// Calls the desktop window is running for the browser, by id.
    pending: Arc<Mutex<HashMap<u64, mpsc::Sender<Result<serde_json::Value, String>>>>>,
    next_call: Arc<AtomicU64>,
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    if getrandom::getrandom(&mut b).is_err() {
        // No OS randomness (never seen): the std hasher's random seed instead.
        use std::hash::{BuildHasher, Hasher};
        for chunk in b.chunks_mut(8) {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(Instant::now().elapsed().as_nanos());
            let v = h.finish().to_le_bytes();
            chunk.copy_from_slice(&v[..chunk.len()]);
        }
    }
    b
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Names of adapters that are never the home network: VPNs, virtual machines, containers.
fn is_virtual(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "vpn", "tailscale", "zerotier", "wireguard", "wg", "tun", "tap", "docker", "podman", "virbr", "veth", "br-",
        "vethernet", "vmware", "virtualbox", "vbox", "hyper-v", "loopback", "utun", "bridge", "llw", "awdl",
    ]
    .iter()
    .any(|k| n.starts_with(k) || n.contains(&format!(" {k}")) || n.contains(&format!("({k}")) || (k.len() > 3 && n.contains(k)))
}

fn is_private(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 192 && o[1] == 168)
}

/// The home network address: a private IPv4 address on a real adapter, 192.168.x.x first.
fn home_address() -> Option<(Ipv4Addr, String)> {
    let mut found: Vec<(Ipv4Addr, String)> = if_addrs::get_if_addrs()
        .ok()?
        .into_iter()
        .filter(|i| !i.is_loopback() && !is_virtual(&i.name))
        .filter_map(|i| match i.ip() {
            IpAddr::V4(v4) if is_private(v4) => Some((v4, i.name.clone())),
            _ => None,
        })
        .collect();
    found.sort_by_key(|(ip, _)| if ip.octets()[0] == 192 { 0 } else if ip.octets()[0] == 10 { 1 } else { 2 });
    found.into_iter().next()
}

/// A QR code as an SVG (dark squares on white, with the quiet zone round it).
fn qr_svg(text: &str) -> String {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else { return String::new() };
    let w = code.width();
    let colors = code.to_colors();
    let q = 4;
    let size = w + 2 * q;
    let mut path = String::new();
    for y in 0..w {
        for x in 0..w {
            if colors[y * w + x] == qrcode::Color::Dark {
                path.push_str(&format!("M{} {}h1v1h-1z", x + q, y + q));
            }
        }
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {size} {size}\" shape-rendering=\"crispEdges\">\
         <rect width=\"{size}\" height=\"{size}\" fill=\"#fff\"/><path d=\"{path}\" fill=\"#000\"/></svg>"
    )
}

/// `path` is `folder` or inside it (no `..` steps, compared component by component).
fn is_inside(path: &str, folder: &str) -> bool {
    let p = Path::new(path);
    if p.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    // Windows: one spelling for both slashes and either case of the drive letter.
    let norm = |s: &str| if cfg!(windows) { s.replace('/', "\\").to_lowercase() } else { s.to_string() };
    Path::new(&norm(path)).starts_with(Path::new(&norm(folder)))
}

/// Every photo or folder a call names (`path`, `folder`, `paths`) is in the folder open in Edit.
fn check_paths(args: &serde_json::Value, folder: Option<&str>) -> Result<(), String> {
    let mut named: Vec<&str> = Vec::new();
    for key in ["path", "folder", "source"] {
        if let Some(s) = args.get(key).and_then(|v| v.as_str()) {
            named.push(s);
        }
    }
    if let Some(list) = args.get("paths").and_then(|v| v.as_array()) {
        named.extend(list.iter().filter_map(|v| v.as_str()));
    }
    if named.is_empty() {
        return Ok(());
    }
    let Some(folder) = folder else { return Err("Open a folder on the computer first".into()) };
    if named.iter().all(|p| is_inside(p, folder)) {
        Ok(())
    } else {
        Err("Only photos in the folder open on the computer can be edited".into())
    }
}

fn header<'a>(req: &'a tiny_http::Request, name: &'static str) -> Option<&'a str> {
    req.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str())
}

fn has_cookie(req: &tiny_http::Request, token: &str) -> bool {
    header(req, "Cookie").is_some_and(|c| c.split(';').any(|p| p.trim() == format!("{COOKIE}={token}")))
}

fn respond(req: tiny_http::Request, status: u16, content_type: &str, body: Vec<u8>, extra: &[(&str, String)]) {
    let mut r = tiny_http::Response::from_data(body).with_status_code(status);
    let mut add = |k: &str, v: &str| {
        if let Ok(h) = tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()) {
            r.add_header(h);
        }
    };
    add("Content-Type", content_type);
    add("Cache-Control", "no-store");
    add("X-Content-Type-Options", "nosniff");
    add("Referrer-Policy", "no-referrer");
    for (k, v) in extra {
        add(k, v);
    }
    let _ = req.respond(r);
}

fn json(req: tiny_http::Request, status: u16, value: &serde_json::Value) {
    respond(req, status, "application/json", serde_json::to_vec(value).unwrap_or_default(), &[]);
}

struct Shared {
    app: AppHandle,
    token: String,
    code: String,
    host: String,
    wrong: AtomicU32,
    stop: Arc<AtomicBool>,
    seen: Arc<Mutex<Option<(Instant, String)>>>,
    current: Arc<Mutex<Current>>,
    events: Arc<Events>,
    pending: Arc<Mutex<HashMap<u64, mpsc::Sender<Result<serde_json::Value, String>>>>>,
    next_call: Arc<AtomicU64>,
}

fn handle(shared: &Shared, mut req: tiny_http::Request) {
    // Another site's page in the browser could aim requests here by a made-up name (DNS
    // rebinding): only our own address is answered.
    if header(&req, "Host") != Some(shared.host.as_str()) {
        return respond(req, 421, "text/plain", b"Wrong address".to_vec(), &[]);
    }
    let url = req.url().to_string();
    let (route, query) = url.split_once('?').unwrap_or((url.as_str(), ""));
    let method = req.method().clone();
    let session = format!("{COOKIE}={}; Path=/; HttpOnly; SameSite=Lax; Max-Age=86400", shared.token);

    // The QR link: the key in the address, swapped for a session cookie, then the clean address.
    if route == "/" && query.split('&').any(|p| p == format!("k={}", shared.token)) {
        return respond(req, 303, "text/plain", Vec::new(), &[("Set-Cookie", session), ("Location", "/".into())]);
    }
    // The typed address: the 6-digit code instead.
    if route == "/pair" && method == tiny_http::Method::Post {
        let mut body = String::new();
        let _ = req.as_reader().take(256).read_to_string(&mut body);
        let typed: String = body.chars().filter(|c| c.is_ascii_digit()).collect();
        if typed == shared.code {
            return respond(req, 200, "application/json", b"{\"ok\":true}".to_vec(), &[("Set-Cookie", session)]);
        }
        let wrong = shared.wrong.fetch_add(1, Ordering::SeqCst) + 1;
        if wrong >= MAX_WRONG_CODES {
            shared.stop.store(true, Ordering::SeqCst);
        }
        return json(req, 403, &serde_json::json!({ "ok": false, "left": MAX_WRONG_CODES.saturating_sub(wrong) }));
    }
    // The icons and the web app description are the same for everyone (a home screen asks
    // for them without the session).
    match route {
        "/apple-touch-icon.png" | "/icon-256.png" => return respond(req, 200, "image/png", ICON_256.to_vec(), &[]),
        "/icon-512.png" => return respond(req, 200, "image/png", ICON_512.to_vec(), &[]),
        "/manifest.webmanifest" => {
            let manifest = serde_json::json!({
                "name": "RapidOne Streaming",
                "short_name": "RapidOne",
                "start_url": "/",
                "scope": "/",
                "display": "standalone",
                "background_color": "#080808",
                "theme_color": "#080808",
                "icons": [
                    { "src": "/icon-256.png", "sizes": "256x256", "type": "image/png" },
                    { "src": "/icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "any" },
                ],
            });
            return respond(req, 200, "application/manifest+json", serde_json::to_vec(&manifest).unwrap_or_default(), &[]);
        }
        _ => {}
    }
    if !has_cookie(&req, &shared.token) {
        return if route == "/" || route == "/index.html" || route == "/speed" {
            let page = PAIR_PAGE.replace("<head>", &format!("<head>{APP_TAGS}"));
            respond(req, 200, "text/html; charset=utf-8", page.into_bytes(), &[])
        } else {
            respond(req, 401, "text/plain", b"Not paired".to_vec(), &[])
        };
    }
    let device = req.remote_addr().map(|a| a.ip().to_string()).unwrap_or_default();
    *shared.seen.lock().unwrap() = Some((Instant::now(), device));

    match (route, &method) {
        ("/speed", tiny_http::Method::Get) => respond(req, 200, "text/html; charset=utf-8", SPEED_PAGE.as_bytes().to_vec(), &[]),
        ("/events", tiny_http::Method::Get) => {
            let after: u64 = query.split('&').find_map(|p| p.strip_prefix("after=")).and_then(|v| v.parse().ok()).unwrap_or(0);
            let (events, next) = shared.events.after(after, &shared.stop);
            json(req, 200, &serde_json::json!({ "events": events, "next": next }))
        }
        (r, tiny_http::Method::Post) if r.starts_with("/rpc/") => {
            let command = percent_decode(&r["/rpc/".len()..]);
            let mut body = Vec::new();
            // Settings with removals and gradients stay well under this.
            let _ = req.as_reader().take(16 * 1024 * 1024).read_to_end(&mut body);
            let args: serde_json::Value = serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null);
            match dispatch(shared, &command, args) {
                Ok(v) => json(req, 200, &v),
                Err(e) => json(req, 500, &serde_json::json!({ "error": e })),
            }
        }
        (r, tiny_http::Method::Get) if r.starts_with(THUMB_ROUTE) => serve_thumb(shared, req, &r[THUMB_ROUTE.len()..]),
        (r, tiny_http::Method::Get) if r.starts_with(FULL_ROUTE) => serve_full(shared, req, &r[FULL_ROUTE.len()..]),
        (_, tiny_http::Method::Get) => serve_ui(shared, req, route, query),
        _ => respond(req, 404, "text/plain", b"Not found".to_vec(), &[]),
    }
}

/// A Cull preview (`encoded`: the photo's path, as the browser's `encodeURIComponent` wrote it), for
/// a photo in the folder open on this computer.
fn serve_thumb(shared: &Shared, req: tiny_http::Request, encoded: &str) {
    let path = percent_decode(encoded);
    let folder = shared.current.lock().unwrap().folder.clone();
    if path.is_empty() || !folder.as_deref().is_some_and(|f| is_inside(&path, f)) {
        return respond(req, 404, "text/plain", Vec::new(), &[]);
    }
    let Ok(request) = tauri::http::Request::builder().uri(format!("http://localhost/{encoded}")).body(Vec::new()) else {
        return respond(req, 404, "text/plain", Vec::new(), &[]);
    };
    let answer = tauri_plugin_rapidculling::thumbs::respond(&request);
    if answer.status() != tauri::http::StatusCode::OK {
        return respond(req, 404, "text/plain", Vec::new(), &[]);
    }
    let mut r = tiny_http::Response::from_data(answer.body().to_vec());
    for (k, v) in [
        ("Content-Type", "image/jpeg"),
        // The address carries the scan's number (`?v=`), so a photo read again gets a new one.
        ("Cache-Control", "private, max-age=31536000, immutable"),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
    ] {
        if let Ok(h) = tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()) {
            r.add_header(h);
        }
    }
    let _ = req.respond(r);
}

/// Cull's zoom picture (see `FULL_ROUTE`): made only when the device zooms in, on its own thread.
fn serve_full(shared: &Shared, req: tiny_http::Request, encoded: &str) {
    let path = percent_decode(encoded);
    let folder = shared.current.lock().unwrap().folder.clone();
    if path.is_empty() || !folder.as_deref().is_some_and(|f| is_inside(&path, f)) {
        return respond(req, 404, "text/plain", Vec::new(), &[]);
    }
    // As the module's own full preview (get_full_preview): a JPEG beside the RAW wins.
    let raw = std::path::PathBuf::from(&path);
    let jpeg = ["jpg", "jpeg", "JPG", "JPEG"].iter().map(|ext| raw.with_extension(ext)).find(|p| p.is_file());
    let made = tauri_plugin_rapidculling::preview::extract_source_image(&raw, jpeg.as_deref()).and_then(|x| {
        // The module reads one preview per RAW, often far smaller than the camera's full-size JPEG
        // in the same file (a Lumix RW2: 1920 x 1280 read, a 6000 x 4000 one beside it). The largest
        // JPEG in the file, when it's the same shape; else the module's.
        let bigger = if jpeg.is_none() { largest_embedded_jpeg(&raw) } else { None };
        let same_shape = |b: &image::DynamicImage| {
            let (a, c) = (x.image.width() as f64 / x.image.height().max(1) as f64, b.width() as f64 / b.height().max(1) as f64);
            (a - c).abs() < 0.02 && b.width() > x.image.width()
        };
        let img = bigger.filter(|b| same_shape(b)).unwrap_or(x.image);
        tauri_plugin_rapidculling::preview::make_thumb_jpeg_sized(&img, x.orientation, FULL_MAX_DIM, 90)
    });
    let Ok((body, _, _)) = made else {
        return respond(req, 404, "text/plain", Vec::new(), &[]);
    };
    let mut r = tiny_http::Response::from_data(body);
    for (k, v) in [
        ("Content-Type", "image/jpeg"),
        // The address carries the scan's number (`?v=`), as the thumbnails'.
        ("Cache-Control", "private, max-age=3600"),
        ("X-Content-Type-Options", "nosniff"),
        ("Referrer-Policy", "no-referrer"),
    ] {
        if let Ok(h) = tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()) {
            r.add_header(h);
        }
    }
    let _ = req.respond(r);
}

/// The largest baseline or progressive JPEG stored inside a RAW file (the camera's own pictures), by
/// the size its frame header gives; decoded only if it reads as a JPEG to its end.
fn largest_embedded_jpeg(raw: &Path) -> Option<image::DynamicImage> {
    let b = std::fs::read(raw).ok()?;
    let mut best: Option<(u64, usize)> = None;
    let mut i = 0;
    while i + 3 < b.len() {
        if b[i] == 0xFF && b[i + 1] == 0xD8 && b[i + 2] == 0xFF {
            if let Some(area) = jpeg_frame_area(&b[i..]) {
                if best.map_or(true, |(a, _)| area > a) {
                    best = Some((area, i));
                }
            }
        }
        i += 1;
    }
    let (_, start) = best?;
    image::load_from_memory_with_format(&b[start..], image::ImageFormat::Jpeg).ok()
}

/// Width x height from a JPEG's frame header (SOF0/1/2), walking its segments from the start.
fn jpeg_frame_area(j: &[u8]) -> Option<u64> {
    let mut i = 2;
    for _ in 0..64 {
        if i + 9 > j.len() || j[i] != 0xFF {
            return None;
        }
        let marker = j[i + 1];
        let len = u16::from_be_bytes([j[i + 2], j[i + 3]]) as usize;
        if matches!(marker, 0xC0..=0xC2) {
            let h = u16::from_be_bytes([j[i + 5], j[i + 6]]) as u64;
            let w = u16::from_be_bytes([j[i + 7], j[i + 8]]) as u64;
            return (w > 0 && h > 0).then_some(w * h);
        }
        i += 2 + len;
    }
    None
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The page's start: the stand-in for Tauri, with the folder and photo open on this computer
/// (so Resume opens them) and where the event numbering is now.
fn shim_tag(shared: &Shared) -> String {
    let current = shared.current.lock().unwrap().clone();
    let seed = serde_json::json!({
        "folder": current.folder,
        "photo": current.path,
        "eventSeq": shared.events.latest(),
        "version": shared.app.package_info().version.to_string(),
    });
    // `</` can't end the script early: JSON's own escape for it.
    let seed = serde_json::to_string(&seed).unwrap_or_default().replace("</", "<\\/");
    format!("{APP_TAGS}<script>window.__RAPIDONE_STREAM_SEED__={seed};\n{SHIM}</script>")
}

fn inject(html: &str, tag: &str) -> String {
    match html.find("<head>") {
        Some(i) => format!("{}{}{}", &html[..i + 6], tag, &html[i + 6..]),
        None => format!("{tag}{html}"),
    }
}

/// The repo's built interface (`dist/`), only in a dev run started with RAPIDONE_STREAM_DIST set
/// and only once `npm run build` has made it. Release builds never use it.
fn built_ui() -> Option<std::path::PathBuf> {
    if !cfg!(debug_assertions) || std::env::var_os("RAPIDONE_STREAM_DIST").is_none() {
        return None;
    }
    let dist = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("dist");
    dist.join("index.html").is_file().then_some(dist)
}

fn mime_of(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "html" => "text/html; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// RapidOne's interface for the browser: from Vite while developing, the bundled files otherwise.
fn serve_ui(shared: &Shared, req: tiny_http::Request, route: &str, query: &str) {
    let is_page = route == "/" || route == "/index.html";
    if route == "/@vite/client" {
        return respond(req, 200, "text/javascript", VITE_CLIENT_STUB.as_bytes().to_vec(), &[]);
    }
    // The dev copy, started with RAPIDONE_STREAM_DIST set: the ready-built interface from `dist/`
    // (`npm run build`), so the device runs the lean production React, not Vite's debug one.
    // The computer's own window still uses Vite.
    if let Some(dist) = built_ui() {
        let rel = if is_page { "index.html" } else { route.trim_start_matches('/') };
        if rel.split('/').any(|part| part == ".." || part.contains('\\')) {
            return respond(req, 404, "text/plain", b"Not found".to_vec(), &[]);
        }
        return match std::fs::read(dist.join(rel)) {
            Ok(body) if is_page => {
                let html = inject(&String::from_utf8_lossy(&body), &shim_tag(shared));
                respond(req, 200, "text/html; charset=utf-8", html.into_bytes(), &[])
            }
            Ok(body) => respond(req, 200, mime_of(rel), body, &[]),
            Err(_) => respond(req, 404, "text/plain", b"Not found".to_vec(), &[]),
        };
    }
    #[cfg(debug_assertions)]
    if let Some(dev) = shared.app.config().build.dev_url.clone() {
        let base = dev.as_str().trim_end_matches('/');
        let url = if query.is_empty() { format!("{base}{route}") } else { format!("{base}{route}?{query}") };
        return match ureq::get(&url).call() {
            Ok(mut resp) => {
                let ct = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("application/octet-stream").to_string();
                let body = resp.body_mut().with_config().limit(200 * 1024 * 1024).read_to_vec().unwrap_or_default();
                if is_page {
                    let html = inject(&String::from_utf8_lossy(&body), &shim_tag(shared));
                    respond(req, 200, "text/html; charset=utf-8", html.into_bytes(), &[])
                } else {
                    respond(req, 200, &ct, body, &[])
                }
            }
            Err(_) => respond(req, 404, "text/plain", b"Not found".to_vec(), &[]),
        };
    }
    let _ = query;
    let name = if is_page { "index.html".to_string() } else { route.trim_start_matches('/').to_string() };
    match shared.app.asset_resolver().get(name) {
        Some(asset) => {
            let mime = asset.mime_type().to_string();
            if is_page {
                let html = inject(&String::from_utf8_lossy(asset.bytes()), &shim_tag(shared));
                respond(req, 200, "text/html; charset=utf-8", html.into_bytes(), &[])
            } else {
                respond(req, 200, &mime, asset.bytes().to_vec(), &[])
            }
        }
        None => respond(req, 404, "text/plain", b"Not found".to_vec(), &[]),
    }
}

fn arg<T: serde::de::DeserializeOwned>(args: &serde_json::Value, name: &str) -> Result<T, String> {
    serde_json::from_value(args.get(name).cloned().unwrap_or(serde_json::Value::Null)).map_err(|e| format!("{name}: {e}"))
}

/// Runs a call in this computer's own window, exactly as its interface would, and waits for the
/// answer (`remote_reply`).
fn desktop_call(shared: &Shared, command: &str, args: serde_json::Value) -> Result<serde_json::Value, String> {
    let window = shared.app.get_webview_window("main").ok_or("RapidOne's window isn't open")?;
    let id = shared.next_call.fetch_add(1, Ordering::SeqCst) + 1;
    let (tx, rx) = mpsc::channel();
    shared.pending.lock().unwrap().insert(id, tx);
    let js = format!(
        "window.__rapidoneStreamCall&&window.__rapidoneStreamCall({id},{},{})",
        serde_json::to_string(command).unwrap_or_default(),
        serde_json::to_string(&args).unwrap_or_else(|_| "{}".into())
    );
    if let Err(e) = window.eval(&js) {
        shared.pending.lock().unwrap().remove(&id);
        return Err(e.to_string());
    }
    let answer = rx.recv_timeout(CALL_TIMEOUT);
    shared.pending.lock().unwrap().remove(&id);
    answer.unwrap_or_else(|_| Err("The computer didn't answer in time".into()))
}

/// The calls the browser can make.
fn dispatch(shared: &Shared, command: &str, args: serde_json::Value) -> Result<serde_json::Value, String> {
    let current = shared.current.lock().unwrap().clone();
    match command {
        "current" => {
            return Ok(serde_json::json!({ "folder": current.folder, "path": current.path, "settings": current.settings }));
        }
        // The browser's interface listens for an event: forward it from now on.
        "__listen" => {
            let name: String = arg(&args, "event")?;
            if !name.starts_with("tauri://") && shared.events.listening.lock().unwrap().insert(name.clone()) {
                let events = shared.events.clone();
                let n = name.clone();
                shared.app.listen_any(name, move |e| {
                    let payload = serde_json::from_str(e.payload()).unwrap_or(serde_json::Value::Null);
                    events.push(&n, payload);
                });
            }
            return Ok(serde_json::Value::Null);
        }
        _ => {}
    }
    if !ALLOWED.contains(&command) && !CULL_ALLOWED.contains(&command) {
        return Err(format!("{command} isn't available in RapidOne Streaming"));
    }
    check_paths(&args, current.folder.as_deref())?;
    if command == "render_preview" {
        // Every slider frame: rendered here, not through the desktop window.
        let path: String = arg(&args, "path")?;
        let settings: crate::pipeline::RenderSettings = arg(&args, "settings")?;
        let app = &shared.app;
        let interactive: Option<bool> = arg(&args, "interactive")?;
        let background: Option<bool> = arg(&args, "background")?;
        // The photo shown on the device (not one made ahead, not a drag frame): the computer's
        // window notes it (App.tsx, "stream-photo"), to open it when streaming stops.
        let follow = (interactive != Some(true) && background != Some(true)).then(|| path.clone());
        let preview = tauri::async_runtime::block_on(crate::commands::render_preview(
            app.state(),
            app.state(),
            path,
            settings,
            arg(&args, "cacheKey")?,
            interactive,
            arg(&args, "shownLong")?,
            background,
        ));
        if let Some(path) = follow {
            use tauri::Emitter;
            let _ = app.emit("stream-photo", &path);
        }
        return serde_json::to_value(&preview?).map_err(|e| e.to_string());
    }
    desktop_call(shared, command, args)
}

fn serve(server: tiny_http::Server, shared: Shared) {
    let shared = Arc::new(shared);
    let started = Instant::now();
    loop {
        if shared.stop.load(Ordering::SeqCst) {
            break;
        }
        let idle = shared.seen.lock().unwrap().as_ref().map(|(t, _)| t.elapsed()).unwrap_or_else(|| started.elapsed());
        if idle > IDLE_STOP {
            break;
        }
        match server.recv_timeout(Duration::from_millis(250)) {
            Ok(Some(req)) => {
                // Each request on its own thread, so a render or a waiting /events doesn't hold up the next.
                let shared = shared.clone();
                std::thread::spawn(move || handle(&shared, req));
            }
            Ok(None) => {}
            Err(_) => break,
        }
    }
    shared.stop.store(true, Ordering::SeqCst);
    shared.events.arrived.notify_all();
}

impl RemoteServer {
    fn info(&self) -> RemoteInfo {
        let mut running = self.running.lock().unwrap();
        if running.as_ref().is_some_and(|r| r.stop.load(Ordering::SeqCst)) {
            *running = None;
        }
        match running.as_ref() {
            Some(r) => {
                let mut info = r.info.clone();
                if let Some((t, device)) = r.seen.lock().unwrap().as_ref() {
                    // /events answers every 20 s at most, so an open page asks well within 30 s.
                    info.connected = t.elapsed() < Duration::from_secs(30);
                    info.device = device.clone();
                }
                info
            }
            None => RemoteInfo::default(),
        }
    }
}

/// Starts the server (or returns the one running): what the QR pop-up shows.
#[tauri::command]
pub fn remote_start(app: AppHandle, state: tauri::State<'_, RemoteServer>) -> Result<RemoteInfo, String> {
    let info = state.info();
    if info.running {
        return Ok(info);
    }
    let (ip, adapter) = home_address().ok_or("No home network found. Connect this computer to Wi-Fi or a router.")?;
    let server = tiny_http::Server::http(SocketAddr::from((ip, PORT)))
        .or_else(|_| tiny_http::Server::http(SocketAddr::from((ip, 0))))
        .map_err(|e| format!("Couldn't start RapidOne Streaming: {e}"))?;
    let port = server.server_addr().to_ip().map(|a| a.port()).unwrap_or(PORT);
    let token = hex(&random_bytes::<16>());
    let n = u32::from_le_bytes(random_bytes::<4>()) % 1_000_000;
    let code = format!("{n:06}");
    let host = format!("{ip}:{port}");
    let address = format!("http://{host}");
    let link = format!("{address}/?k={token}");
    let stop = Arc::new(AtomicBool::new(false));
    let seen = Arc::new(Mutex::new(None));
    let info = RemoteInfo {
        running: true,
        address,
        qr_svg: qr_svg(&link),
        link,
        code: code.clone(),
        adapter,
        firewall: firewall_hint(ip, port),
        ..Default::default()
    };
    let shared = Shared {
        app,
        token,
        code,
        host,
        wrong: AtomicU32::new(0),
        stop: stop.clone(),
        seen: seen.clone(),
        current: state.current.clone(),
        events: state.events.clone(),
        pending: state.pending.clone(),
        next_call: state.next_call.clone(),
    };
    std::thread::Builder::new()
        .name("rapidone-streaming".into())
        .spawn(move || serve(server, shared))
        .map_err(|e| e.to_string())?;
    *state.running.lock().unwrap() = Some(Running { info: info.clone(), stop, seen });
    Ok(info)
}

#[tauri::command]
pub fn remote_stop(state: tauri::State<'_, RemoteServer>) {
    if let Some(r) = state.running.lock().unwrap().take() {
        r.stop.store(true, Ordering::SeqCst);
        state.events.arrived.notify_all();
    }
}

#[tauri::command]
pub fn remote_status(state: tauri::State<'_, RemoteServer>) -> RemoteInfo {
    state.info()
}

/// The folder and photo open in Edit and the photo's engine settings (sent while the server runs).
#[tauri::command]
pub fn remote_set_photo(state: tauri::State<'_, RemoteServer>, folder: Option<String>, path: Option<String>, settings: serde_json::Value) {
    *state.current.lock().unwrap() = Current { folder, path, settings };
}

/// The desktop window's answer to a call it ran for the browser (`desktop_call`).
#[tauri::command]
pub fn remote_reply(state: tauri::State<'_, RemoteServer>, id: u64, ok: bool, value: serde_json::Value) {
    if let Some(tx) = state.pending.lock().unwrap().remove(&id) {
        let _ = tx.send(if ok { Ok(value) } else { Err(value.as_str().map(str::to_string).unwrap_or_else(|| value.to_string())) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_adapters_are_skipped() {
        for name in ["tailscale0", "Tailscale", "docker0", "virbr0", "vEthernet (WSL)", "VMware Network Adapter VMnet8", "wg0", "utun3"] {
            assert!(is_virtual(name), "{name}");
        }
        for name in ["wlan0", "Wi-Fi", "Ethernet", "enp5s0", "wlp3s0", "en0", "Ethernet 2"] {
            assert!(!is_virtual(name), "{name}");
        }
    }

    #[test]
    fn private_ranges() {
        assert!(is_private(Ipv4Addr::new(192, 168, 1, 20)));
        assert!(is_private(Ipv4Addr::new(10, 0, 0, 5)));
        assert!(is_private(Ipv4Addr::new(172, 20, 0, 1)));
        assert!(!is_private(Ipv4Addr::new(172, 32, 0, 1)));
        assert!(!is_private(Ipv4Addr::new(8, 8, 8, 8)));
    }

    #[test]
    fn qr_is_an_svg() {
        let s = qr_svg("http://192.168.1.20:7341/?k=0123456789abcdef0123456789abcdef");
        assert!(s.starts_with("<svg") && s.contains("<path"));
    }

    #[test]
    fn paths_stay_in_the_open_folder() {
        let folder = if cfg!(windows) { "C:\\Photos\\Wedding" } else { "/photos/wedding" };
        let inside = if cfg!(windows) { "C:/Photos/Wedding/DSC_1.NEF" } else { "/photos/wedding/DSC_1.NEF" };
        let sub = if cfg!(windows) { "c:\\photos\\wedding\\sidecars\\a.rpd" } else { "/photos/wedding/sidecars/a.rpd" };
        let outside = if cfg!(windows) { "C:\\Photos\\Other\\a.NEF" } else { "/photos/other/a.NEF" };
        let sneaky = if cfg!(windows) { "C:\\Photos\\Wedding\\..\\Other\\a.NEF" } else { "/photos/wedding/../other/a.NEF" };
        let similar = if cfg!(windows) { "C:\\Photos\\Wedding2\\a.NEF" } else { "/photos/wedding2/a.NEF" };
        assert!(is_inside(inside, folder));
        assert!(is_inside(sub, folder));
        assert!(!is_inside(outside, folder));
        assert!(!is_inside(sneaky, folder));
        assert!(!is_inside(similar, folder));
        assert!(check_paths(&serde_json::json!({ "path": inside }), Some(folder)).is_ok());
        assert!(check_paths(&serde_json::json!({ "paths": [inside, outside] }), Some(folder)).is_err());
        assert!(check_paths(&serde_json::json!({ "path": inside }), None).is_err());
        assert!(check_paths(&serde_json::json!({ "settings": {} }), None).is_ok());
    }

    #[test]
    fn cull_never_moves_files_or_reaches_other_folders() {
        for name in ["move_items", "organise_folder", "add_favourite", "remove_favourite", "folder_lists", "phone_start", "phone_app_unpair"] {
            assert!(!CULL_ALLOWED.contains(&format!("plugin:rapidculling|{name}").as_str()), "{name}");
        }
        assert!(CULL_ALLOWED.iter().all(|c| c.starts_with("plugin:rapidculling|")));
    }

    #[test]
    fn decodes_command_names() {
        assert_eq!(percent_decode("plugin%3Aevent%7Clisten"), "plugin:event|listen");
        assert_eq!(percent_decode("render_preview"), "render_preview");
    }

    #[test]
    fn shim_goes_first_in_head() {
        assert_eq!(inject("<html><head><title>x</title></head>", "<script>s</script>"), "<html><head><script>s</script><title>x</title></head>");
    }
}
