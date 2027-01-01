//! GTK3 is optional. Service/Docker installations need no graphical libraries.
use std::ffi::{c_int, c_void, CStr, CString};
type Ptr = *mut c_void;
type Quit = unsafe extern "C" fn();
unsafe extern "C" fn destroy(_: Ptr, quit: *const Quit) {
    (*quit)();
}
/// The window is called what the page is called.
struct Name {
    window: Ptr,
    read: unsafe extern "C" fn(Ptr) -> *const libc::c_char,
    write: unsafe extern "C" fn(Ptr, *const libc::c_char),
}
unsafe extern "C" fn named(web: Ptr, _: Ptr, name: *const Name) {
    let name = &*name;
    let words = (name.read)(web);
    if !words.is_null() && *words != 0 {
        (name.write)(name.window, words);
    }
}
struct Policy {
    origin: String,
    request: unsafe extern "C" fn(Ptr) -> Ptr,
    uri: unsafe extern "C" fn(Ptr) -> *const libc::c_char,
    ignore: unsafe extern "C" fn(Ptr),
}
unsafe extern "C" fn navigation(
    _: Ptr,
    decision: Ptr,
    kind: c_int,
    policy: *const Policy,
) -> c_int {
    if kind != 0 && kind != 1 {
        return 0;
    }
    let policy = &*policy;
    if kind == 0 {
        let req = (policy.request)(decision);
        if !req.is_null() {
            let uri = (policy.uri)(req);
            if !uri.is_null() {
                let url = CStr::from_ptr(uri).to_string_lossy();
                if matches!(&*url, "about:blank" | "about:srcdoc")
                    || url.starts_with(&policy.origin)
                {
                    return 0;
                }
            }
        }
    }
    // A link that wants a window of its own belongs to the browser.
    if kind == 1 {
        let req = (policy.request)(decision);
        let uri = if req.is_null() { std::ptr::null() } else { (policy.uri)(req) };
        if !uri.is_null() {
            outside(&CStr::from_ptr(uri).to_string_lossy());
        }
    }
    (policy.ignore)(decision);
    1
}
/// Said when the page cannot have a window of its own here.
pub(crate) const MISSING: &str = "缺少 WebKitGTK 4.1 或 4.0";
/// Opens an address in the browser of the system.
pub(crate) fn outside(url: &str) {
    if !["https://", "http://", "mailto:"].iter().any(|s| url.starts_with(s)) {
        return;
    }
    if let Ok(mut open) = std::process::Command::new("xdg-open").arg(url).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        std::thread::spawn(move || open.wait());
    }
}
fn film(order: &serde_json::Value) -> Result<serde_json::Value, String> {
    if order["op"] != "state" {
        lx_runtime::film::act(order).map_err(|e| e.to_string())?;
    }
    Ok(lx_runtime::film::state())
}
/// The window of X11 that MPV draws into, over the web view with the controls.
struct Picture {
    area: Ptr,
    shown: std::cell::Cell<Option<([i32; 4], [i32; 2])>>,
    size: unsafe extern "C" fn(Ptr, c_int, c_int),
    margin_left: unsafe extern "C" fn(Ptr, c_int),
    margin_top: unsafe extern "C" fn(Ptr, c_int),
    show: unsafe extern "C" fn(Ptr),
    hide: unsafe extern "C" fn(Ptr),
    window: unsafe extern "C" fn(Ptr) -> Ptr,
    region: unsafe extern "C" fn(*const [c_int; 4]) -> Ptr,
    drop_region: unsafe extern "C" fn(Ptr),
    shape: unsafe extern "C" fn(Ptr, Ptr, c_int, c_int),
    input: unsafe extern "C" fn(Ptr, Ptr, c_int, c_int),
}
/// Where the page wants the picture, looked at a few dozen times a second.
unsafe extern "C" fn follow(p: *const Picture) -> c_int {
    let p = &*p;
    let place = lx_runtime::film::place();
    let round = |n: f64| n.round() as c_int;
    let want = place.on.then(|| (place.at.map(round), place.seen.map(round))).filter(|(at, seen)| at[2] > 1 && at[3] > 1 && seen[1] > seen[0]);
    if want == p.shown.get() {
        return 1;
    }
    match want {
        None => (p.hide)(p.area),
        Some((at, seen)) => {
            // A margin cannot be negative: the part above the window is left out instead.
            (p.margin_left)(p.area, at[0].max(0));
            (p.margin_top)(p.area, at[1].max(0));
            (p.size)(p.area, at[2], at[3]);
            (p.show)(p.area);
            let window = (p.window)(p.area);
            if !window.is_null() {
                // The controls are seen through what is left out, and the page gets every click.
                let seen = (p.region)(&[0, seen[0], at[2], seen[1] - seen[0]]);
                (p.shape)(window, seen, 0, 0);
                (p.drop_region)(seen);
                let none = (p.region)(&[0, 0, 0, 0]);
                (p.input)(window, none, 0, 0);
                (p.drop_region)(none);
            }
        }
    }
    p.shown.set(want);
    1
}
pub fn run(url: &str) -> Result<(), String> {
    // MPV draws into windows of X11, which Wayland desktops offer as well.
    let films = std::env::var_os("DISPLAY").is_some();
    if films && std::env::var_os("GDK_BACKEND").is_none() {
        std::env::set_var("GDK_BACKEND", "x11");
    }
    // Only use the origin bound by LX. Never feed a command-line URL into the view.
    let addr = url
        .strip_prefix("http://")
        .and_then(|s| s.parse::<std::net::SocketAddr>().ok())
        .filter(|a| a.ip().is_loopback())
        .ok_or("内置窗口仅支持本机地址")?;
    let origin = format!("http://{addr}/");
    // Leave hardware-accelerated sessions and service clients on their normal path.
    let software = ["WEBKIT_DISABLE_COMPOSITING_MODE", "LIBGL_ALWAYS_SOFTWARE", "LX_GTK_SOFT_VIDEO"]
        .iter()
        .any(|name| std::env::var(name).as_deref() == Ok("1"));
    let entry = format!("{origin}?{}", if software { "lx-gtk-canvas" } else { "lx-window" });
    let uri = CString::new(entry).map_err(|e| e.to_string())?;
    unsafe {
        // WebKitGTK 4.1 and 4.0 both use GTK 3. The handle stays alive until process exit.
        let lib = [c"libwebkit2gtk-4.1.so.0", c"libwebkit2gtk-4.0.so.37"]
            .into_iter()
            .map(|n| libc::dlopen(n.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL))
            .find(|p| !p.is_null())
            .ok_or(MISSING)?;
        macro_rules! api {
            ($name:ident, $ty:ty) => {{
                let ptr = libc::dlsym(lib, concat!(stringify!($name), "\0").as_ptr().cast());
                if ptr.is_null() {
                    return Err(format!("缺少 {}", stringify!($name)));
                }
                std::mem::transmute::<Ptr, $ty>(ptr)
            }};
        }
        let init = api!(gtk_init_check, unsafe extern "C" fn(Ptr, Ptr) -> c_int);
        let create = api!(gtk_window_new, unsafe extern "C" fn(c_int) -> Ptr);
        let title = api!(
            gtk_window_set_title,
            unsafe extern "C" fn(Ptr, *const libc::c_char)
        );
        let size = api!(
            gtk_window_set_default_size,
            unsafe extern "C" fn(Ptr, c_int, c_int)
        );
        let view = api!(webkit_web_view_new, unsafe extern "C" fn() -> Ptr);
        let settings = api!(
            webkit_web_view_get_settings,
            unsafe extern "C" fn(Ptr) -> Ptr
        );
        let fullscreen = api!(
            webkit_settings_set_enable_fullscreen,
            unsafe extern "C" fn(Ptr, c_int)
        );
        let load = api!(
            webkit_web_view_load_uri,
            unsafe extern "C" fn(Ptr, *const libc::c_char)
        );
        let add = api!(gtk_container_add, unsafe extern "C" fn(Ptr, Ptr));
        let show = api!(gtk_widget_show_all, unsafe extern "C" fn(Ptr));
        let connect = api!(
            g_signal_connect_data,
            unsafe extern "C" fn(
                Ptr,
                *const libc::c_char,
                *const c_void,
                *const c_void,
                Ptr,
                c_int,
            ) -> libc::c_ulong
        );
        let main = api!(gtk_main, Quit);
        let quit = api!(gtk_main_quit, Quit);
        let policy = Policy {
            origin,
            request: api!(
                webkit_navigation_policy_decision_get_request,
                unsafe extern "C" fn(Ptr) -> Ptr
            ),
            uri: api!(
                webkit_uri_request_get_uri,
                unsafe extern "C" fn(Ptr) -> *const libc::c_char
            ),
            ignore: api!(webkit_policy_decision_ignore, unsafe extern "C" fn(Ptr)),
        };
        if init(std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
            return Err("没有可用的图形会话".into());
        }
        let window = create(0);
        let web = view();
        if window.is_null() || web.is_null() {
            return Err("无法创建内置播放组件".into());
        }
        title(window, c"LX Music".as_ptr());
        // The page names what plays.
        let name = Name { window, read: api!(webkit_web_view_get_title, unsafe extern "C" fn(Ptr) -> *const libc::c_char), write: title };
        connect(web, c"notify::title".as_ptr(), named as _, std::ptr::from_ref(&name).cast(), std::ptr::null_mut(), 0);
        size(window, 1120, 760);
        fullscreen(settings(web), 1);
        // Before the page is loaded: it asks at once whether there is a picture.
        let picture = films.then(|| -> Result<Box<Picture>, String> {
            let overlay = api!(gtk_overlay_new, unsafe extern "C" fn() -> Ptr)();
            let area = api!(gtk_drawing_area_new, unsafe extern "C" fn() -> Ptr)();
            let align = [api!(gtk_widget_set_halign, unsafe extern "C" fn(Ptr, c_int)), api!(gtk_widget_set_valign, unsafe extern "C" fn(Ptr, c_int))];
            let above = api!(gtk_overlay_add_overlay, unsafe extern "C" fn(Ptr, Ptr));
            let own = api!(gtk_widget_set_has_window, unsafe extern "C" fn(Ptr, c_int));
            let late = api!(gtk_widget_set_no_show_all, unsafe extern "C" fn(Ptr, c_int));
            let p = Picture {
                area,
                shown: Default::default(),
                size: api!(gtk_widget_set_size_request, unsafe extern "C" fn(Ptr, c_int, c_int)),
                margin_left: api!(gtk_widget_set_margin_start, unsafe extern "C" fn(Ptr, c_int)),
                margin_top: api!(gtk_widget_set_margin_top, unsafe extern "C" fn(Ptr, c_int)),
                show: api!(gtk_widget_show, unsafe extern "C" fn(Ptr)),
                hide: api!(gtk_widget_hide, unsafe extern "C" fn(Ptr)),
                window: api!(gtk_widget_get_window, unsafe extern "C" fn(Ptr) -> Ptr),
                region: api!(cairo_region_create_rectangle, unsafe extern "C" fn(*const [c_int; 4]) -> Ptr),
                drop_region: api!(cairo_region_destroy, unsafe extern "C" fn(Ptr)),
                shape: api!(gdk_window_shape_combine_region, unsafe extern "C" fn(Ptr, Ptr, c_int, c_int)),
                input: api!(gdk_window_input_shape_combine_region, unsafe extern "C" fn(Ptr, Ptr, c_int, c_int)),
            };
            add(overlay, web);
            align.iter().for_each(|set| set(area, 1));
            own(area, 1);
            late(area, 1);
            above(overlay, area);
            // Clicks on the picture are for the page, also where the overlay has a layer of its own for it.
            api!(gtk_overlay_set_overlay_pass_through, unsafe extern "C" fn(Ptr, Ptr, c_int))(overlay, area, 1);
            add(window, overlay);
            // A window of its own before it is seen, so that MPV has somewhere to draw.
            show(window);
            (p.show)(area);
            api!(gtk_widget_realize, unsafe extern "C" fn(Ptr))(area);
            let native = (p.window)(area);
            if native.is_null() || api!(gdk_window_ensure_native, unsafe extern "C" fn(Ptr) -> c_int)(native) == 0 {
                return Err("没有 X11 窗口".into());
            }
            let id = api!(gdk_x11_window_get_xid, unsafe extern "C" fn(Ptr) -> libc::c_ulong)(native);
            (p.hide)(area);
            lx_runtime::film::lend(id as isize);
            lx_shell_web::film_does(film);
            Ok(Box::new(p))
        });
        let picture = match picture {
            Some(Ok(p)) => Some(p),
            Some(Err(e)) => {
                eprintln!("[lx-harness] 视频由网页组件播放：{e}");
                if api!(gtk_widget_get_parent, unsafe extern "C" fn(Ptr) -> Ptr)(web).is_null() { add(window, web) }
                None
            }
            None => {
                add(window, web);
                None
            }
        };
        if let Some(p) = &picture {
            api!(g_timeout_add, unsafe extern "C" fn(libc::c_uint, unsafe extern "C" fn(*const Picture) -> c_int, *const Picture) -> libc::c_uint)(25, follow, &**p);
        }
        connect(
            window,
            c"destroy".as_ptr(),
            destroy as _,
            std::ptr::from_ref(&quit).cast(),
            std::ptr::null_mut(),
            0,
        );
        connect(
            web,
            c"decide-policy".as_ptr(),
            navigation as _,
            std::ptr::from_ref(&policy).cast(),
            std::ptr::null_mut(),
            0,
        );
        load(web, uri.as_ptr());
        show(window);
        main();
        lx_runtime::film::lend(0);
        lx_runtime::film::close();
    }
    Ok(())
}
