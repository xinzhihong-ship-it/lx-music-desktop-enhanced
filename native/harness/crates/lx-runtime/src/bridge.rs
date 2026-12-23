//! Loopback client for the existing authenticated Folia Link RPC.
//! No proxy, redirects or arbitrary URL from the connection file.
use crate::Result;
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
    time::Duration,
};

const UNAVAILABLE: &str = "请打开 LX 完整版并启用「Folia 对接」";
pub(crate) struct Bridge {
    port: u16,
    token: String,
}
impl Bridge {
    pub fn connect() -> Result<Self> {
        let root = crate::store::system_data().ok_or(UNAVAILABLE)?;
        let raw =
            fs::read(root.join("lx-music-folia-link/connection.json")).map_err(|_| UNAVAILABLE)?;
        Self::parse(&raw)
    }
    fn parse(raw: &[u8]) -> Result<Self> {
        let v: Value = serde_json::from_slice(raw)?;
        // This program, or another one like it, cannot play for itself.
        if v["native"] == true || v["pid"] == std::process::id() {
            return Err(UNAVAILABLE.into());
        }
        let port = v["port"]
            .as_u64()
            .and_then(|p| u16::try_from(p).ok())
            .filter(|p| *p > 0)
            .ok_or(UNAVAILABLE)?;
        let token = v["token"].as_str().ok_or(UNAVAILABLE)?;
        if v["version"] != 1
            || token.is_empty()
            || !token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err(UNAVAILABLE.into());
        }
        Ok(Self {
            port,
            token: token.into(),
        })
    }
    pub fn rpc(&self, op: &str, params: Value) -> Result<Value> {
        let mut stream = TcpStream::connect_timeout(
            &(Ipv4Addr::LOCALHOST, self.port).into(),
            Duration::from_secs(1),
        )
        .map_err(|_| UNAVAILABLE)?;
        stream.set_write_timeout(Some(Duration::from_secs(1)))?;
        stream.set_read_timeout(Some(Duration::from_secs(match op {
            "state" | "control" => 3,
            "play" => 10,
            "accountLists" | "boardTracks" | "similarSongs" => 62,
            "songlistAll" | "accountListMusics" => 182,
            _ => 32,
        })))?;
        let body = json!({"op":op,"params":params}).to_string();
        write!(stream,"POST /rpc HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nX-LX-Client: native\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",self.port,self.token,body.len(),body)?;
        let mut buf = Vec::new();
        stream.take(16 * 1024 * 1024).read_to_end(&mut buf)?;
        let pos = buf
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or(UNAVAILABLE)?;
        let mut reply: Value = serde_json::from_slice(&buf[pos + 4..])?;
        if reply["ok"] != true {
            return Err(reply["error"]["message"]
                .as_str()
                .unwrap_or(UNAVAILABLE)
                .to_owned()
                .into());
        }
        Ok(reply["data"].take())
    }
    pub fn control(&self, action: &str, value: Option<f64>) -> Result<()> {
        self.rpc("control", json!({"action":action,"value":value}))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_files() {
        for raw in [
            r#"{"version":1,"port":65536,"token":"valid"}"#,
            r#"{"version":1,"port":10,"token":"bad\r\nhost"}"#,
            r#"{"version":2,"port":42,"token":"valid"}"#,
        ] {
            assert!(Bridge::parse(raw.as_bytes()).is_err())
        }
    }
    #[test]
    fn authenticated_loopback_rpc() {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let bridge=Bridge::parse(json!({"port":listener.local_addr().unwrap().port(),"version":1,"token":"test-token","baseUrl":"https://invalid.invalid"}).to_string().as_bytes()).unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = std::io::BufReader::new(&stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(std::io::BufRead::read_line(&mut reader, &mut headers).unwrap() > 0)
            }
            assert!(headers.contains("Authorization: Bearer test-token\r\n"));
            assert!(headers.contains("X-LX-Client: native\r\n"));
            let n = headers
                .lines()
                .find_map(|s| s.strip_prefix("Content-Length: "))
                .unwrap()
                .parse()
                .unwrap();
            let mut data = vec![0; n];
            reader.read_exact(&mut data).unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&data).unwrap()["params"]["action"],
                "next"
            );
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"ok\":true,\"data\":null}",
                )
                .unwrap()
        });
        bridge.control("next", None).unwrap();
        handle.join().unwrap()
    }
}
