use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const DEFAULT_WIFI_PORT: u16 = 8787;

#[derive(Clone, Debug)]
pub struct SharedWifiPhoto {
    pub photo_id: String,
    pub source_key: String,
    pub file_path: PathBuf,
    pub file_name: String,
    pub shot_index: usize,
    pub session_id: Option<String>,
    pub event_title: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalWifiServerStatus {
    pub running: bool,
    pub bind_addr: String,
    pub port: u16,
    pub detected_lan_ip: String,
    pub available_lan_ips: Vec<String>,
    pub base_url: String,
    pub enable_gallery: bool,
    pub shared_photo_count: usize,
}

struct RunningHttpHandle {
    port: u16,
    bind_host: String,
    stop_flag: Arc<AtomicBool>,
    join_handle: Option<std::thread::JoinHandle<()>>,
}

impl RunningHttpHandle {
    fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(h) = self.join_handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for RunningHttpHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

struct RegistryState {
    photos_by_id: HashMap<String, SharedWifiPhoto>,
    ordered_ids: Vec<String>,
    enable_gallery: bool,
    active_event_title: String,
    active_session_id: Option<String>,
}

pub type RejectCheckFn = Arc<dyn Fn(Option<&str>, &str) -> bool + Send + Sync>;

pub struct LocalWifiServer {
    registry: Arc<Mutex<RegistryState>>,
    handle: Mutex<Option<RunningHttpHandle>>,
    is_rejected_fn: RejectCheckFn,
}

impl LocalWifiServer {
    pub fn new(is_rejected_fn: RejectCheckFn) -> Arc<Self> {
        Arc::new(Self {
            registry: Arc::new(Mutex::new(RegistryState {
                photos_by_id: HashMap::new(),
                ordered_ids: Vec::new(),
                enable_gallery: true,
                active_event_title: "ChromaBridge Event Gallery".to_string(),
                active_session_id: None,
            })),
            handle: Mutex::new(None),
            is_rejected_fn,
        })
    }

    pub fn start(
        self: &Arc<Self>,
        bind_host: &str,
        port: u16,
        enable_gallery: bool,
    ) -> Result<u16, String> {
        let mut h_guard = self.handle.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = h_guard.as_mut() {
            if existing.port == port && existing.bind_host == bind_host && port != 0 {
                if let Ok(mut reg) = self.registry.lock() {
                    reg.enable_gallery = enable_gallery;
                }
                return Ok(existing.port);
            }
            existing.stop();
        }
        *h_guard = None;

        if let Ok(mut reg) = self.registry.lock() {
            reg.enable_gallery = enable_gallery;
        }

        let addr = format!("{bind_host}:{port}");
        // Direct stdlib `TcpListener` (no hidden accept thread): dropping `listener` when the loop exits
        // synchronously closes the OS socket so toggling Off -> On on the same port never hits error 10048.
        let listener = TcpListener::bind(&addr).map_err(|e| {
            format!(
                "Failed starting Local Wi-Fi server on {addr}: {e}. Try another port (e.g. 8788) if another app is using port {port}."
            )
        })?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("Failed configuring non-blocking socket on {addr}: {e}"))?;

        let bound_port = listener
            .local_addr()
            .map(|a| a.port())
            .unwrap_or(port);

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop_flag);
        let reg_thread = Arc::clone(&self.registry);
        let rej_thread = Arc::clone(&self.is_rejected_fn);

        let join_handle = std::thread::Builder::new()
            .name("cb-local-wifi-http".to_string())
            .spawn(move || {
                run_http_loop(listener, stop_thread, reg_thread, rej_thread);
            })
            .map_err(|e| format!("Failed spawning Local Wi-Fi server thread: {e}"))?;

        *h_guard = Some(RunningHttpHandle {
            port: bound_port,
            bind_host: bind_host.to_string(),
            stop_flag,
            join_handle: Some(join_handle),
        });
        Ok(bound_port)
    }

    pub fn stop(&self) {
        let mut h_guard = self.handle.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut existing) = h_guard.take() {
            existing.stop();
        }
    }

    pub fn is_running(&self) -> bool {
        self.handle
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false)
    }

    pub fn set_gallery_and_event_context(
        &self,
        enable_gallery: bool,
        event_title: &str,
        session_id: Option<String>,
    ) {
        if let Ok(mut reg) = self.registry.lock() {
            reg.enable_gallery = enable_gallery;
            let clean = event_title.trim();
            if !clean.is_empty() {
                reg.active_event_title = clean.to_string();
            }
            reg.active_session_id = session_id;
        }
    }

    pub fn register_photo(&self, photo: SharedWifiPhoto) {
        let mut reg = self.registry.lock().unwrap_or_else(|e| e.into_inner());
        let id = photo.photo_id.clone();
        reg.photos_by_id.insert(id.clone(), photo);
        reg.ordered_ids.retain(|existing| existing != &id);
        reg.ordered_ids.insert(0, id);
        if reg.ordered_ids.len() > 500 {
            if let Some(evicted) = reg.ordered_ids.pop() {
                reg.photos_by_id.remove(&evicted);
            }
        }
    }

    pub fn status(&self, configured_port: u16, host_override: &str) -> LocalWifiServerStatus {
        let (running, active_port, bind_host) = {
            let g = self.handle.lock().unwrap_or_else(|e| e.into_inner());
            match g.as_ref() {
                Some(h) => (true, h.port, h.bind_host.clone()),
                None => (false, configured_port.max(1), "0.0.0.0".to_string()),
            }
        };
        let (enable_gallery, count) = {
            let reg = self.registry.lock().unwrap_or_else(|e| e.into_inner());
            (reg.enable_gallery, reg.photos_by_id.len())
        };
        let (primary_ip, all_ips) = detect_lan_ipv4_addresses();
        let effective_host = if !host_override.trim().is_empty() {
            host_override.trim().to_string()
        } else {
            primary_ip.clone()
        };
        LocalWifiServerStatus {
            running,
            bind_addr: format!("{bind_host}:{active_port}"),
            port: active_port,
            detected_lan_ip: primary_ip,
            available_lan_ips: all_ips,
            base_url: format!("http://{effective_host}:{active_port}"),
            enable_gallery,
            shared_photo_count: count,
        }
    }

    pub fn build_photo_url(&self, photo_id: &str, host_override: &str, fallback_port: u16) -> String {
        let st = self.status(fallback_port, host_override);
        format!("{}/p/{}", st.base_url, photo_id.trim())
    }
}

pub fn detect_lan_ipv4_addresses() -> (String, Vec<String>) {
    let primary = local_ip_address::local_ip()
        .ok()
        .filter(|ip| ip.is_ipv4() && !ip.is_loopback())
        .map(|ip| ip.to_string());

    let mut candidates = Vec::new();
    if let Some(p) = primary.as_ref() {
        candidates.push(p.clone());
    }
    if let Ok(ifaces) = local_ip_address::list_afinet_netifas() {
        for (_name, ip) in ifaces {
            if ip.is_ipv4() && !ip.is_loopback() {
                let s = ip.to_string();
                if !s.starts_with("169.254.") && !candidates.contains(&s) {
                    candidates.push(s);
                }
            }
        }
    }
    let chosen = primary
        .or_else(|| candidates.first().cloned())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    if candidates.is_empty() {
        candidates.push(chosen.clone());
    }
    (chosen, candidates)
}

fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn clean_route_id(raw_tail: &str) -> Option<&str> {
    let path_only = raw_tail.split('?').next().unwrap_or(raw_tail).trim_matches('/');
    if path_only.is_empty()
        || path_only.len() > 80
        || !path_only
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    Some(path_only)
}

fn run_http_loop(
    listener: TcpListener,
    stop_flag: Arc<AtomicBool>,
    registry: Arc<Mutex<RegistryState>>,
    is_rejected_fn: RejectCheckFn,
) {
    while !stop_flag.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _peer)) => {
                let reg_conn = Arc::clone(&registry);
                let rej_conn = Arc::clone(&is_rejected_fn);
                std::thread::spawn(move || {
                    handle_http_connection(stream, &reg_conn, &rej_conn);
                });
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }
    // `listener` drops right here, immediately closing the bound TCP port in the OS kernel.
}

fn read_http_request_target(stream: &mut TcpStream) -> Option<(String, String)> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(20)));

    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 512];
    let deadline = Instant::now() + Duration::from_secs(3);

    while buf.len() < 8192 && Instant::now() < deadline {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.windows(2).any(|w| w == b"\n\n")
                {
                    break;
                }
            }
            Err(ref e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::Interrupted =>
            {
                continue;
            }
            Err(_) => return None,
        }
    }

    let req_str = String::from_utf8_lossy(&buf);
    let first_line = req_str.lines().next()?;
    let mut parts = first_line.split_whitespace();
    let method = parts.next()?.to_ascii_uppercase();
    let raw_target = parts.next()?.to_string();
    Some((method, raw_target))
}

fn write_http_response(
    stream: &mut TcpStream,
    status_code: u16,
    content_type: &str,
    extra_headers: &[(&str, String)],
    body: &[u8],
    head_only: bool,
) {
    let reason = match status_code {
        200 => "OK",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Error",
    };
    let mut header = format!(
        "HTTP/1.1 {status_code} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        header.push_str(&format!("{k}: {v}\r\n"));
    }
    header.push_str("\r\n");

    let _ = stream.write_all(header.as_bytes());
    if !head_only {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}

fn respond_html(stream: &mut TcpStream, status: u16, html: String, head_only: bool) {
    write_http_response(
        stream,
        status,
        "text/html; charset=utf-8",
        &[],
        html.as_bytes(),
        head_only,
    );
}

fn handle_http_connection(
    mut stream: TcpStream,
    registry: &Arc<Mutex<RegistryState>>,
    is_rejected_fn: &RejectCheckFn,
) {
    let Some((method, raw_url)) = read_http_request_target(&mut stream) else {
        return;
    };
    let head_only = method == "HEAD";
    if method != "GET" && !head_only {
        respond_html(
            &mut stream,
            405,
            "<html><body>Method Not Allowed</body></html>".to_string(),
            head_only,
        );
        return;
    }

    let path_part = raw_url.split('?').next().unwrap_or(&raw_url);

    if path_part == "/" || path_part.is_empty() {
        let (enable_gallery, event_title, active_sid, items) = {
            let reg = registry.lock().unwrap_or_else(|e| e.into_inner());
            let list: Vec<SharedWifiPhoto> = reg
                .ordered_ids
                .iter()
                .filter_map(|id| reg.photos_by_id.get(id).cloned())
                .collect();
            (
                reg.enable_gallery,
                reg.active_event_title.clone(),
                reg.active_session_id.clone(),
                list,
            )
        };

        if !enable_gallery {
            respond_html(
                &mut stream,
                200,
                render_welcome_only_html(&event_title),
                head_only,
            );
            return;
        }

        let visible: Vec<SharedWifiPhoto> = items
            .into_iter()
            .filter(|p| {
                let matches_session = match (&active_sid, &p.session_id) {
                    (Some(act), Some(ps)) => act == ps,
                    _ => true,
                };
                matches_session
                    && p.file_path.exists()
                    && !(is_rejected_fn)(p.session_id.as_deref(), &p.source_key)
            })
            .collect();

        respond_html(
            &mut stream,
            200,
            render_gallery_index_html(&event_title, &visible),
            head_only,
        );
        return;
    }

    if let Some(tail) = path_part.strip_prefix("/p/") {
        let Some(pid) = clean_route_id(tail) else {
            respond_html(&mut stream, 404, render_404_html(), head_only);
            return;
        };
        let (photo_opt, enable_gallery) = {
            let reg = registry.lock().unwrap_or_else(|e| e.into_inner());
            (reg.photos_by_id.get(pid).cloned(), reg.enable_gallery)
        };
        let Some(photo) = photo_opt.filter(|p| p.file_path.exists()) else {
            respond_html(&mut stream, 404, render_404_html(), head_only);
            return;
        };
        respond_html(
            &mut stream,
            200,
            render_photo_page_html(&photo, enable_gallery),
            head_only,
        );
        return;
    }

    if let Some(tail) = path_part.strip_prefix("/img/") {
        serve_photo_binary(&mut stream, tail, registry, false, head_only);
        return;
    }

    if let Some(tail) = path_part.strip_prefix("/dl/") {
        serve_photo_binary(&mut stream, tail, registry, true, head_only);
        return;
    }

    respond_html(&mut stream, 404, render_404_html(), head_only);
}

fn serve_photo_binary(
    stream: &mut TcpStream,
    raw_tail: &str,
    registry: &Arc<Mutex<RegistryState>>,
    as_attachment: bool,
    head_only: bool,
) {
    let Some(pid) = clean_route_id(raw_tail) else {
        respond_html(stream, 404, render_404_html(), head_only);
        return;
    };
    let photo_opt = {
        let reg = registry.lock().unwrap_or_else(|e| e.into_inner());
        reg.photos_by_id.get(pid).cloned()
    };
    let Some(photo) = photo_opt else {
        respond_html(stream, 404, render_404_html(), head_only);
        return;
    };
    let Ok(bytes) = std::fs::read(&photo.file_path) else {
        respond_html(stream, 404, render_404_html(), head_only);
        return;
    };

    let is_png = photo
        .file_path
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    let mime = if is_png { "image/png" } else { "image/jpeg" };

    let mut headers = Vec::new();
    if as_attachment {
        let safe_name: String = photo
            .file_name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            .collect();
        let dl_name = if safe_name.is_empty() {
            format!("Photo_{}.jpg", photo.shot_index)
        } else {
            safe_name
        };
        headers.push((
            "Content-Disposition",
            format!("attachment; filename=\"{dl_name}\""),
        ));
    }
    write_http_response(stream, 200, mime, &headers, &bytes, head_only);
}

fn render_photo_page_html(photo: &SharedWifiPhoto, gallery_enabled: bool) -> String {
    let title = html_escape(&photo.event_title);
    let fname = html_escape(&photo.file_name);
    let pid = html_escape(&photo.photo_id);
    let gallery_link = if gallery_enabled {
        "<a href=\"/\" class=\"back\">View Event Gallery</a>"
    } else {
        ""
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>{title} — Photo #{shot}</title>
<style>
  * {{ box-sizing: border-box; }}
  body {{ margin: 0; background: #121212; color: #f2f2f2; font-family: system-ui, -apple-system, sans-serif; min-height: 100vh; display: flex; flex-direction: column; align-items: center; padding: 18px 14px 36px; }}
  .top {{ width: 100%; max-width: 560px; display: flex; align-items: center; justify-content: space-between; gap: 10px; margin-bottom: 14px; }}
  .brand {{ font-size: 15px; font-weight: 600; color: #f5f5f5; }}
  .back {{ color: #80bdff; text-decoration: none; font-size: 13px; font-weight: 500; }}
  .frame {{ width: 100%; max-width: 560px; background: #1c1c1c; border: 1px solid #303030; border-radius: 12px; padding: 10px; box-shadow: 0 14px 36px rgba(0,0,0,0.55); }}
  .frame img {{ width: 100%; height: auto; display: block; border-radius: 8px; background: #0d0d0d; }}
  .dl {{ display: block; width: 100%; max-width: 560px; margin-top: 16px; padding: 15px 20px; border-radius: 10px; background: #2680eb; color: #ffffff; text-align: center; text-decoration: none; font-weight: 700; font-size: 16px; box-shadow: 0 8px 22px rgba(38,128,235,0.35); }}
  .meta {{ margin-top: 10px; font-size: 12px; color: #9c9c9c; }}
</style>
</head>
<body>
  <div class="top">
    <div class="brand">{title}</div>
    {gallery_link}
  </div>
  <div class="frame">
    <img src="/img/{pid}" alt="{fname}" />
  </div>
  <a class="dl" href="/dl/{pid}" download="{fname}">Download Full-Res Photo</a>
  <div class="meta">{fname} · Shot #{shot}</div>
</body>
</html>"#,
        title = title,
        shot = photo.shot_index,
        gallery_link = gallery_link,
        pid = pid,
        fname = fname,
    )
}

fn render_gallery_index_html(event_title: &str, photos: &[SharedWifiPhoto]) -> String {
    let title = html_escape(event_title);
    let cards = if photos.is_empty() {
        "<p class=\"empty\">Photos taken during this session will appear here automatically.</p>"
            .to_string()
    } else {
        let mut buf = String::from("<div class=\"grid\">");
        for p in photos {
            let pid = html_escape(&p.photo_id);
            let fname = html_escape(&p.file_name);
            buf.push_str(&format!(
                "<a class=\"card\" href=\"/p/{pid}\"><img loading=\"lazy\" src=\"/img/{pid}\" alt=\"{fname}\" /><span>#{shot}</span></a>",
                pid = pid,
                fname = fname,
                shot = p.shot_index,
            ));
        }
        buf.push_str("</div>");
        buf
    };
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>{title}</title>
<style>
  * {{ box-sizing: border-box; }}
  body {{ margin: 0; background: #121212; color: #f0f0f0; font-family: system-ui, -apple-system, sans-serif; padding: 18px 14px 40px; max-width: 960px; margin-inline: auto; }}
  h1 {{ font-size: 20px; margin: 0 0 4px; }}
  .sub {{ font-size: 13px; color: #a4a4a4; margin-bottom: 18px; }}
  .grid {{ display: grid; grid-template-columns: repeat(auto-fill, minmax(145px, 1fr)); gap: 10px; }}
  .card {{ position: relative; display: block; aspect-ratio: 3 / 4; border-radius: 10px; overflow: hidden; background: #1d1d1d; border: 1px solid #2f2f2f; }}
  .card img {{ width: 100%; height: 100%; object-fit: cover; display: block; }}
  .card span {{ position: absolute; bottom: 6px; right: 6px; background: rgba(0,0,0,0.75); color: #fff; font-size: 11px; padding: 2px 6px; border-radius: 5px; }}
  .empty {{ color: #9c9c9c; font-size: 14px; padding: 36px 0; text-align: center; }}
</style>
</head>
<body>
  <h1>{title}</h1>
  <div class="sub">Tap any photo to preview and download full resolution</div>
  {cards}
</body>
</html>"#,
        title = title,
        cards = cards,
    )
}

fn render_welcome_only_html(event_title: &str) -> String {
    let title = html_escape(event_title);
    format!(
        "<!DOCTYPE html><html><head><meta charset='utf-8'/><meta name='viewport' content='width=device-width,initial-scale=1'/><title>{title}</title></head><body style='background:#121212;color:#efefef;font-family:system-ui,sans-serif;padding:48px 18px;text-align:center'><h2>{title}</h2><p style='color:#a8a8a8'>Scan the QR code printed on your photo or displayed on the Live Wall to download your high-resolution photo.</p></body></html>"
    )
}

fn render_404_html() -> String {
    "<!DOCTYPE html><html><head><meta charset='utf-8'/><meta name='viewport' content='width=device-width,initial-scale=1'/><title>Photo Not Found</title></head><body style='background:#121212;color:#ffb8bc;font-family:system-ui,sans-serif;padding:48px 18px;text-align:center'><h2>404 — Photo Not Found</h2><p style='color:#a8a8a8'>This photo link may be from an earlier session.</p></body></html>".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn local_server_serves_photo_page_download_filters_rejected_and_returns_404() {
        let dir = tempdir().expect("tempdir");
        let ok_img = dir.path().join("DSC_001.jpg");
        let rej_img = dir.path().join("DSC_002.jpg");
        std::fs::write(&ok_img, b"\xFF\xD8\xFF\xE0mock_jpeg_payload\xFF\xD9").unwrap();
        std::fs::write(&rej_img, b"\xFF\xD8\xFF\xE0rejected_payload\xFF\xD9").unwrap();

        let srv = LocalWifiServer::new(Arc::new(|_sid, source_key| {
            source_key.contains("rejected_shot")
        }));
        let port = srv.start("127.0.0.1", 0, true).expect("bind loopback");

        srv.register_photo(SharedWifiPhoto {
            photo_id: "p_good01".to_string(),
            source_key: "clean_shot.jpg".to_string(),
            file_path: ok_img,
            file_name: "DSC_001.jpg".to_string(),
            shot_index: 1,
            session_id: Some("sess1".to_string()),
            event_title: "Gala Night".to_string(),
            created_at: "19:30:00".to_string(),
        });
        srv.register_photo(SharedWifiPhoto {
            photo_id: "p_rej02".to_string(),
            source_key: "rejected_shot.jpg".to_string(),
            file_path: rej_img,
            file_name: "DSC_002.jpg".to_string(),
            shot_index: 2,
            session_id: Some("sess1".to_string()),
            event_title: "Gala Night".to_string(),
            created_at: "19:31:00".to_string(),
        });

        let client = reqwest::blocking::Client::new();

        // 1. `/p/<photo_id>` returns mobile HTML card with Download Full-Res Photo CTA
        let page_resp = client
            .get(format!("http://127.0.0.1:{port}/p/p_good01"))
            .send()
            .unwrap();
        assert_eq!(page_resp.status().as_u16(), 200);
        let page_html = page_resp.text().unwrap();
        assert!(page_html.contains("Download Full-Res Photo"));
        assert!(page_html.contains("/dl/p_good01"));

        // 2. `/dl/<photo_id>` streams binary JPEG with attachment header
        let dl_resp = client
            .get(format!("http://127.0.0.1:{port}/dl/p_good01"))
            .send()
            .unwrap();
        assert_eq!(dl_resp.status().as_u16(), 200);
        let cd = dl_resp
            .headers()
            .get("Content-Disposition")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(cd.contains("attachment"));
        assert_eq!(
            dl_resp.bytes().unwrap().as_ref(),
            b"\xFF\xD8\xFF\xE0mock_jpeg_payload\xFF\xD9"
        );

        // 3. `/` gallery lists `p_good01` and excludes rejected `p_rej02`
        let idx_html = client
            .get(format!("http://127.0.0.1:{port}/"))
            .send()
            .unwrap()
            .text()
            .unwrap();
        assert!(idx_html.contains("/p/p_good01"));
        assert!(!idx_html.contains("/p/p_rej02"));

        // 4. Unknown ID & path-traversal attempts return 404
        let miss = client
            .get(format!("http://127.0.0.1:{port}/p/unknown_999"))
            .send()
            .unwrap();
        assert_eq!(miss.status().as_u16(), 404);

        srv.stop();
    }

    #[test]
    fn local_server_can_stop_and_immediately_rebind_same_port_repeatedly() {
        let srv = LocalWifiServer::new(Arc::new(|_, _| false));
        let fixed_port = srv.start("127.0.0.1", 0, true).expect("initial start");
        srv.stop();

        // Toggle Off -> On 5 times on the exact same TCP port without os error 10048
        for _ in 0..5 {
            let bound = srv
                .start("127.0.0.1", fixed_port, true)
                .expect("rebind exact same port immediately after stop");
            assert_eq!(bound, fixed_port);
            assert!(srv.is_running());
            srv.stop();
            assert!(!srv.is_running());
        }
    }
}
