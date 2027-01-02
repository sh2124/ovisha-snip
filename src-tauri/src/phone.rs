//! The camera of a phone on the same Wi-Fi. A small page goes to the phone, and its picture comes straight to this computer.
//! Phones allow a page to use the camera only over HTTPS, so the page has a certificate that is made here each time.
use crate::*;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::sync::mpsc;

pub struct Phone {
    stop: Arc<AtomicBool>,
    answer: Arc<Mutex<Option<mpsc::Sender<String>>>>,
    link: Link,
}

#[derive(Clone, Serialize)]
pub struct Link {
    url: String,
    ip: String,
    /// The QR code, row by row
    code: Vec<String>,
}

const PAGE: &str = include_str!("phone.html");
/// The same one when it is free, so that the firewall of Windows asks only once.
const PORT: u16 = 47831;
const LARGEST: usize = 200_000;

/// The address of this computer on the network. Nothing is sent: this only asks which way it would go.
fn address() -> R<Ipv4Addr> {
    let find = |to: &str| -> Option<Ipv4Addr> {
        let u = UdpSocket::bind("0.0.0.0:0").ok()?;
        u.connect(to).ok()?;
        match u.local_addr().ok()?.ip() {
            IpAddr::V4(a) if !a.is_loopback() && !a.is_unspecified() => Some(a),
            _ => None,
        }
    };
    find("192.168.1.1:9").filter(|a| a.is_private()).or_else(|| find("8.8.8.8:9")).ok_or("Connect this computer to your Wi-Fi first.".into())
}

fn secret() -> R<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(s)?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}

fn tls(ip: Ipv4Addr) -> R<Arc<rustls::ServerConfig>> {
    let key = rcgen::KeyPair::generate().map_err(s)?;
    let mut p = rcgen::CertificateParams::new(vec![]).map_err(s)?;
    p.subject_alt_names = vec![rcgen::SanType::IpAddress(IpAddr::V4(ip))];
    p.distinguished_name.push(rcgen::DnType::CommonName, "Ovisha Snip on this computer");
    let now = chrono::Utc::now();
    use chrono::Datelike;
    // Phones refuse certificates that are valid for years.
    p.not_before = rcgen::date_time_ymd(now.year() - 1, 12, 1);
    p.not_after = rcgen::date_time_ymd(now.year() + 1, 1, 31);
    let cert = p.self_signed(&key).map_err(s)?;
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(key.serialize_der().into());
    let c = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider())).with_safe_default_protocol_versions().map_err(s)?;
    c.with_no_client_auth().with_single_cert(vec![cert.der().clone()], key).map(Arc::new).map_err(s)
}

fn code(url: &str) -> Vec<String> {
    let Ok(q) = qrcodegen::QrCode::encode_text(url, qrcodegen::QrCodeEcc::Low) else { return vec![] };
    (0..q.size()).map(|y| (0..q.size()).map(|x| if q.get_module(x, y) { '1' } else { '0' }).collect()).collect()
}

/// The page for the phone, in the language of the menus
fn page(lang: &str) -> String {
    PAGE.replace("lang=\"en\"", &format!("lang=\"{lang}\"")).replace("/*words*/{}", &crate::lang::words_in(lang, PAGE))
}

/// Opens the door for one phone. Answers its address, also as a QR code.
fn open(page: String, offer: impl Fn(String) + Send + Sync + 'static) -> R<Phone> {
    let ip = address()?;
    let (secret, page) = (secret()?, Arc::new(page));
    let tls = tls(ip)?;
    let door = TcpListener::bind(("0.0.0.0", PORT)).or_else(|_| TcpListener::bind(("0.0.0.0", 0))).map_err(|_| "The connection for the phone could not be opened")?;
    door.set_nonblocking(true).map_err(s)?;
    let url = format!("https://{ip}:{}/{secret}", door.local_addr().map_err(s)?.port());
    let link = Link { code: code(&url), url, ip: ip.to_string() };
    let (stop, answer): (Arc<AtomicBool>, Arc<Mutex<Option<mpsc::Sender<String>>>>) = Default::default();
    let (halt, reply, offer) = (stop.clone(), answer.clone(), Arc::new(offer));
    std::thread::spawn(move || {
        let guests = Arc::new(AtomicU64::new(0));
        while !halt.load(SeqCst) {
            match door.accept() {
                Ok((c, _)) if guests.load(SeqCst) < 12 => {
                    let (tls, secret, page, reply, offer, guests) = (tls.clone(), secret.clone(), page.clone(), reply.clone(), offer.clone(), guests.clone());
                    guests.fetch_add(1, SeqCst);
                    std::thread::spawn(move || {
                        let _ = serve(c, tls, &secret, &page, &reply, &*offer);
                        guests.fetch_sub(1, SeqCst);
                    });
                }
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(60)),
            }
        }
    });
    Ok(Phone { stop, answer, link })
}

fn serve(c: TcpStream, tls: Arc<rustls::ServerConfig>, secret: &str, page: &str, reply: &Mutex<Option<mpsc::Sender<String>>>, offer: &dyn Fn(String)) -> std::io::Result<()> {
    let wrong = |_| std::io::Error::from(std::io::ErrorKind::InvalidData);
    c.set_nonblocking(false)?;
    c.set_read_timeout(Some(Duration::from_secs(20)))?;
    c.set_write_timeout(Some(Duration::from_secs(20)))?;
    let mut t = rustls::StreamOwned::new(rustls::ServerConnection::new(tls).map_err(wrong)?, c);
    let mut data = vec![];
    let mut buf = [0u8; 8192];
    let (head, mut body) = loop {
        let n = t.read(&mut buf)?;
        data.extend_from_slice(&buf[..n]);
        if let Some(i) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break (String::from_utf8_lossy(&data[..i]).into_owned(), data[i + 4..].to_vec());
        }
        if n == 0 || data.len() > 16_000 {
            return Ok(());
        }
    };
    let mut first = head.lines().next().unwrap_or("").split(' ');
    let (method, path) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    let mut say = |status: &str, kind: &str, text: &str| {
        write!(t, "HTTP/1.1 {status}\r\nContent-Type: {kind}; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{text}", text.len())?;
        t.conn.send_close_notify();
        t.flush()
    };
    // Only someone who saw the QR code knows the secret.
    let known = path.trim_start_matches('/').split('/').next() == Some(secret);
    if !known {
        return say("404 Not Found", "text/plain", "Scan the code on your computer again.");
    }
    if method == "GET" {
        return say("200 OK", "text/html", page);
    }
    let length = head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse::<usize>().ok()).unwrap_or(0);
    if method != "POST" || length == 0 || length > LARGEST {
        return say("400 Bad Request", "text/plain", "");
    }
    drop(say);
    while body.len() < length {
        let n = t.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        body.extend_from_slice(&buf[..n]);
    }
    body.truncate(length);
    let (tx, rx) = mpsc::channel();
    *reply.lock().unwrap() = Some(tx);
    offer(String::from_utf8_lossy(&body).into_owned());
    let text = rx.recv_timeout(Duration::from_secs(15)).unwrap_or_default();
    let status = if text.is_empty() { "503 Service Unavailable" } else { "200 OK" };
    write!(t, "HTTP/1.1 {status}\r\nContent-Type: application/sdp\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{text}", text.len())?;
    t.conn.send_close_notify();
    t.flush()
}

pub fn close(app: &AppHandle) {
    if let Some(p) = app.state::<App>().phone.lock().unwrap().take() {
        p.stop.store(true, SeqCst);
    }
}

#[tauri::command(async)]
pub fn phone_open(app: AppHandle, a: State<App>) -> R<Link> {
    let mut g = a.phone.lock().unwrap();
    if let Some(p) = g.as_ref() {
        return Ok(p.link.clone());
    }
    let p = open(page(crate::lang::of(&a.settings())), move |sdp| drop(app.emit_to("cam", "phone", sdp)))?;
    let link = p.link.clone();
    *g = Some(p);
    Ok(link)
}

#[tauri::command(async)]
pub fn phone_answer(sdp: String, a: State<App>) {
    if let Some(p) = a.phone.lock().unwrap().as_ref() {
        if let Some(tx) = p.answer.lock().unwrap().take() {
            let _ = tx.send(sdp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_only_with_the_secret() {
        assert!(page("mr").contains("कॅमेरा") && !page("en").contains("कॅमेरा"));
        let Ok(p) = open(page("en"), |_| {}) else { return };
        let base = p.link.url.replace(&p.link.ip, "127.0.0.1");
        let web = reqwest::blocking::Client::builder().danger_accept_invalid_certs(true).no_proxy().timeout(Duration::from_secs(5)).build().unwrap();
        let page = web.get(&base).send().unwrap();
        assert_eq!(page.status(), 200);
        assert!(page.text().unwrap().contains("getUserMedia"));
        let (root, _) = base.rsplit_once('/').unwrap();
        assert_eq!(web.get(format!("{root}/wrong")).send().unwrap().status(), 404);
        assert_eq!(web.get(format!("{root}/")).send().unwrap().status(), 404);
        // The computer answers the phone.
        let reply = p.answer.clone();
        std::thread::spawn(move || loop {
            if let Some(tx) = reply.lock().unwrap().take() {
                let _ = tx.send("answer".into());
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        });
        let r = web.post(format!("{base}/offer")).body("offer").send().unwrap();
        assert_eq!(r.text().unwrap(), "answer");
        assert!(p.link.code.len() > 20 && p.link.code.iter().all(|r| r.len() == p.link.code.len()));
        p.stop.store(true, SeqCst);
    }
}
