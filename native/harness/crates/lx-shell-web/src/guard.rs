//! Request checks for every route. Browsers can reach a loopback port from any web page, so a
//! request must come from this page itself or from a program that is not a browser.

#[derive(Default)]
pub(super) struct Caller {
    host: String,
    origin: Option<String>,
    cross_site: bool,
    bearer: Option<String>,
    cookie: Option<String>,
    /// Another server passed it on.
    forwarded: bool,
    /// The window of the app on a Mac, which shows this page.
    pub in_app: bool,
}

pub(super) enum Verdict {
    Allow,
    /// Correct `?token=`; store it and drop it from the address bar.
    SignIn(String),
    Deny(&'static str, &'static str),
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |n, (x, y)| n | (x ^ y)) == 0
}

/// DNS rebinding needs a domain name, so only addresses and configured names are accepted.
fn known_host(host: &str, extra: &str) -> bool {
    let name = if let Some(v6) = host.strip_prefix('[') {
        v6.split(']').next().unwrap_or_default()
    } else {
        host.split(':').next().unwrap_or_default()
    };
    name == "localhost"
        || name.parse::<std::net::IpAddr>().is_ok()
        || extra
            .split(',')
            .any(|h| !name.is_empty() && h.trim().eq_ignore_ascii_case(name))
}

impl Caller {
    pub fn header(&mut self, key: &str, value: &str) {
        match key.to_ascii_lowercase().as_str() {
            "user-agent" => self.in_app = value.contains("LXMusicApp"),
            "x-forwarded-for" | "x-forwarded-host" | "x-real-ip" | "forwarded" | "via" => self.forwarded = true,
            "host" => self.host = value.to_ascii_lowercase(),
            "origin" => self.origin = Some(value.to_ascii_lowercase()),
            "sec-fetch-site" => self.cross_site = value == "cross-site",
            "authorization" => self.bearer = value.strip_prefix("Bearer ").map(str::to_owned),
            "cookie" => {
                self.cookie = value
                    .split(';')
                    .find_map(|c| c.trim().strip_prefix("lx_token="))
                    .map(str::to_owned)
            }
            _ => {}
        }
    }

    /// Whether whoever asks sits at this computer. A proxy on it speaks for people elsewhere.
    pub fn at_home(&self, peer: Option<std::net::IpAddr>) -> bool {
        let name = self.host.strip_prefix('[').map_or_else(|| self.host.split(':').next(), |v6| v6.split(']').next()).unwrap_or_default();
        let near = name == "localhost" || name.parse::<std::net::IpAddr>().is_ok_and(|a| a.is_loopback());
        near && !self.forwarded && peer.is_some_and(|a| a.to_canonical().is_loopback())
    }
    pub fn check(&self, method: &str, path: &str, query: &str) -> Verdict {
        let env = |key| std::env::var(key).unwrap_or_default();
        self.check_with(method, path, query, &env("LX_WEB_HOSTS"), &env("LX_WEB_TOKEN"))
    }

    fn check_with(&self, method: &str, path: &str, query: &str, hosts: &str, token: &str) -> Verdict {
        const FORBIDDEN: &str = "403 Forbidden";
        if path == "/health" {
            return Verdict::Allow;
        }
        if !known_host(&self.host, hosts) {
            return Verdict::Deny(FORBIDDEN, "请使用 IP 地址或 localhost 访问，域名需加入 LX_WEB_HOSTS");
        }
        if let Some(origin) = &self.origin {
            let own = [format!("http://{}", self.host), format!("https://{}", self.host)];
            if !own.contains(origin) {
                return Verdict::Deny(FORBIDDEN, "已拒绝其他网页发来的请求");
            }
        }
        // Following a link to the player is fine; anything else from another site is not.
        if self.cross_site && !(method == "GET" && path == "/") {
            return Verdict::Deny(FORBIDDEN, "已拒绝其他网页发来的请求");
        }
        if token.is_empty() {
            return Verdict::Allow;
        }
        let known = [&self.bearer, &self.cookie];
        if known.iter().any(|v| v.as_deref().is_some_and(|v| same(v, token))) {
            return Verdict::Allow;
        }
        let given = super::extract_query_param(query, "token");
        if method == "GET" && path == "/" && given.is_some_and(|v| same(&v, token)) {
            return Verdict::SignIn(format!("lx_token={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age=31536000"));
        }
        Verdict::Deny("401 Unauthorized", "需要访问令牌，请打开 /?token=你的令牌")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_people_here_are_at_home() {
        let home = |headers: &[(&str, &str)], peer: &str| {
            let mut caller = Caller::default();
            headers.iter().for_each(|(k, v)| caller.header(k, v));
            caller.at_home(peer.parse().ok())
        };
        assert!(home(&[("Host", "127.0.0.1:19520")], "127.0.0.1") && home(&[("Host", "[::1]:19520")], "::1") && home(&[("host", "localhost")], "::ffff:127.0.0.1"));
        assert!(!home(&[("Host", "127.0.0.1:19520")], "192.168.1.5") && !home(&[("Host", "music.example.com")], "127.0.0.1"));
        assert!(!home(&[("Host", "127.0.0.1"), ("X-Forwarded-For", "1.2.3.4")], "127.0.0.1") && !home(&[], "127.0.0.1"));
    }
    fn allowed(headers: &[(&str, &str)], method: &str, path: &str, token: &str) -> bool {
        let mut caller = Caller::default();
        for (k, v) in headers {
            caller.header(k, v);
        }
        matches!(caller.check_with(method, path, "", "music.home", token), Verdict::Allow)
    }

    #[test]
    fn other_websites_cannot_send_commands() {
        let host = ("Host", "127.0.0.1:19520");
        assert!(allowed(&[host], "POST", "/mcp", ""));
        assert!(allowed(&[host, ("Origin", "http://127.0.0.1:19520")], "POST", "/api/command", ""));
        assert!(allowed(&[("Host", "music.home")], "GET", "/", ""));
        assert!(allowed(&[("Host", "[::1]:80")], "GET", "/", ""));
        for bad in ["https://evil.test", "null", "http://127.0.0.1:3000"] {
            assert!(!allowed(&[host, ("Origin", bad)], "POST", "/api/command", ""));
        }
        assert!(!allowed(&[("Host", "rebind.evil.test:19520")], "GET", "/api/snapshot", ""));
        assert!(!allowed(&[], "GET", "/api/snapshot", ""));
        assert!(!allowed(&[host, ("Sec-Fetch-Site", "cross-site")], "GET", "/pause", ""));
        assert!(allowed(&[host, ("Sec-Fetch-Site", "cross-site")], "GET", "/", ""));
    }

    #[test]
    fn token_protects_remote_access() {
        let host = ("Host", "192.168.1.8:19520");
        assert!(!allowed(&[host], "GET", "/api/snapshot", "secret"));
        assert!(!allowed(&[host, ("Authorization", "Bearer secreT")], "GET", "/", "secret"));
        assert!(allowed(&[host, ("Authorization", "Bearer secret")], "POST", "/mcp", "secret"));
        assert!(allowed(&[host, ("Cookie", "a=1; lx_token=secret")], "GET", "/", "secret"));
        let mut caller = Caller::default();
        caller.header("Host", "192.168.1.8");
        assert!(matches!(caller.check_with("GET", "/", "token=secret", "", "secret"), Verdict::SignIn(_)));
    }
}
