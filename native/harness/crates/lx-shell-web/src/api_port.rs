//! The open interface on a port of its own, where programs made for the original player look for it.
//! Unlike the port of the web page it answers pages from anywhere, so it is off until it is asked for.
use super::*;
use lx_contract::OpenApiDto;
use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::{Duration, Instant},
};

const MOST: usize = 64;

/// Opens, moves and closes the port as the settings say, for as long as the program runs.
pub fn spawn_open_api(kernel: Arc<Mutex<Kernel>>, platform: String) {
    thread::spawn(move || {
        let mut open: Option<((u16, bool), SocketAddr, Arc<AtomicBool>)> = None;
        let mut failed: Option<((u16, bool), Instant)> = None;
        loop {
            let want = kernel.lock().unwrap().open_api();
            if open.as_ref().map(|o| o.0) != want {
                if let Some((_, address, stop)) = open.take() {
                    stop.store(true, Ordering::Relaxed);
                    // The listener waits for a visitor before it can look at `stop`.
                    let _ = TcpStream::connect_timeout(&SocketAddr::new(Ipv4Addr::LOCALHOST.into(), address.port()), Duration::from_secs(1));
                    kernel.lock().unwrap().tell_open_api(OpenApiDto::default());
                }
                match want {
                    Some(want) if failed.is_none_or(|(old, at)| old != want || at.elapsed() > Duration::from_secs(10)) => {
                        let state = match listen(want, &kernel, &platform) {
                            Ok((address, stop)) => {
                                open = Some((want, address, stop));
                                failed = None;
                                OpenApiDto { addresses: addresses(address.port(), want.1), error: String::new() }
                            }
                            Err(error) => {
                                failed = Some((want, Instant::now()));
                                OpenApiDto { addresses: vec![], error }
                            }
                        };
                        kernel.lock().unwrap().tell_open_api(state);
                    }
                    Some(_) => {}
                    None => {
                        if failed.take().is_some() {
                            kernel.lock().unwrap().tell_open_api(OpenApiDto::default());
                        }
                    }
                }
            }
            thread::sleep(Duration::from_millis(700));
        }
    });
}

fn addresses(port: u16, lan: bool) -> Vec<String> {
    let mut all = vec![format!("http://127.0.0.1:{port}")];
    // Choosing a way sends nothing.
    let own = || {
        let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.connect("192.0.2.1:9").ok()?;
        match socket.local_addr().ok()?.ip() {
            IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_unspecified() => Some(ip),
            _ => None,
        }
    };
    if let Some(ip) = lan.then(own).flatten() {
        all.push(format!("http://{ip}:{port}"));
    }
    all
}

fn listen((port, lan): (u16, bool), kernel: &Arc<Mutex<Kernel>>, platform: &str) -> Result<(SocketAddr, Arc<AtomicBool>), String> {
    let ip = if lan { Ipv4Addr::UNSPECIFIED } else { Ipv4Addr::LOCALHOST };
    let listener = TcpListener::bind((ip, port)).map_err(|e| match e.kind() {
        std::io::ErrorKind::AddrInUse | std::io::ErrorKind::PermissionDenied => format!("端口 {port} 被其他程序占用，请换一个"),
        _ => format!("无法打开端口 {port}：{e}"),
    })?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let (stopped, kernel, platform) = (stop.clone(), kernel.clone(), platform.to_owned());
    thread::spawn(move || {
        let count = Arc::new(AtomicUsize::new(0));
        for stream in listener.incoming().flatten() {
            if stopped.load(Ordering::Relaxed) {
                return;
            }
            if count.fetch_add(1, Ordering::Relaxed) >= MOST {
                count.fetch_sub(1, Ordering::Relaxed);
                continue;
            }
            let (stopped, kernel, platform, count) = (stopped.clone(), kernel.clone(), platform.clone(), count.clone());
            thread::spawn(move || {
                let _ = answer(stream, kernel, &platform, &stopped);
                count.fetch_sub(1, Ordering::Relaxed);
            });
        }
    });
    Ok((address, stop))
}

fn answer(mut stream: TcpStream, kernel: Arc<Mutex<Kernel>>, platform: &str, stop: &AtomicBool) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(4)))?;
    // Requests are short. Whoever sends more is cut off.
    let mut reader = BufReader::new(stream.try_clone()?.take(16 * 1024));
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut line = String::new();
    while reader.read_line(&mut line)? > 2 {
        line.clear();
    }
    let target = first.split_whitespace().nth(1).unwrap_or_default();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    // The original only looks at the last part.
    let path = format!("/{}", path.rsplit('/').next().unwrap_or_default());
    if !open_api::matches(&path) {
        return open_api::reply(&mut stream, true, "401 Unauthorized", "text/plain; charset=utf-8", b"Forbidden");
    }
    open_api::serve(&mut stream, kernel, platform, &path, query, Some(stop))
}
