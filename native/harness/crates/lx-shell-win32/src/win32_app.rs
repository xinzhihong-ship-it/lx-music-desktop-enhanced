mod arrange;
mod canvas;
mod motion;
mod parts;
mod queue;
mod reorder;
mod typography;
mod way;
mod tray;
mod popup;
mod system;
mod instance;
mod start;
mod themes;
pub use instance::{bring, end, hand_over};
pub use start::ask;
mod language;
mod hotkeys;
mod dav;
mod lists;
mod picked;
mod home;
mod hub;
mod market;
mod kit;
mod desk;
mod hint;
mod frame;
mod jobs;
mod settings;
mod slide;
mod sound;
mod effects;
mod form;
mod recognize;
mod sources;
mod scene;
mod sing;
mod split;
mod tone;
mod stage;
mod talk;
mod find;
mod finder;
mod island;
mod key;
mod bars;
mod deck;
mod panels;
mod covers;
mod accounts;
mod sync;
mod folia;
mod video;
mod plaza;
mod search;
mod tracks;
mod transfers;
mod own;
mod embedded;
use crate::Win32LaunchOptions;
use lx_contract::{
    parse_hex_rgb, KernelCommand, KernelSnapshot, PluginRuntime, SecurityLevel,
};
use lx_kernel::Kernel;
use std::cell::RefCell;
use std::fs::File;
use std::io::Write;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::{
    COLORREF, HANDLE, HWND, LPARAM, LRESULT,
    POINT, RECT, SIZE, WAIT_ABANDONED, WAIT_OBJECT_0,
    WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLACK_BRUSH, BLENDFUNCTION, BeginPaint,
    BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, ClientToScreen, CombineRgn,
    CreateBitmap, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection, CreateFontIndirectW,
    CreateFontW, CreateRectRgn, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH,
    DIBSECTION, DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS,
    DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
    DT_WORDBREAK, DeleteDC, DeleteObject, DrawTextW, EndPaint,
    FillRect, GdiFlush, GetClipBox, GetCurrentObject, GetDC,
    GetMonitorInfoW, GetObjectW, GetStockObject, GetTextExtentPoint32W, GetTextMetricsW,
    HBITMAP, HBRUSH, HDC, HFONT, HGDIOBJ,
    HMONITOR, IntersectClipRect, IntersectRect, InvalidateRect, LOGFONTW,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MonitorFromPoint, MonitorFromRect,
    MonitorFromWindow, OBJ_BITMAP, OUT_TT_ONLY_PRECIS, PAINTSTRUCT, RDW_ALLCHILDREN,
    RDW_ERASE, RDW_INVALIDATE, RGN_DIFF, RedrawWindow, ReleaseDC,
    RestoreDC, SRCCOPY, SaveDC, ScreenToClient, SelectObject,
    SetBkColor, SetBkMode, SetTextColor, SetWindowRgn, TEXTMETRICW,
    TRANSPARENT, UpdateWindow,
};
use windows_sys::Win32::Graphics::GdiPlus::{
    CombineModeIntersect, CombineModeReplace, DashCapRound, FillModeAlternate, FillModeWinding,
    FlushIntentionSync, FontStyleBold, FontStyleItalic, FontStyleRegular, GdipAddPathArc,
    GdipAddPathBezier, GdipAddPathEllipse, GdipAddPathLine, GdipAddPathString, GdipCloneStringFormat,
    GdipClosePathFigure, GdipCreateBitmapFromScan0, GdipCreateFontFamilyFromName, GdipCreateFontFromDC, GdipCreateFromHDC,
    GdipCreateLineBrushFromRect, GdipCreatePath, GdipCreatePath2, GdipCreatePen1, GdipCreateSolidFill,
    GdipDeleteBrush, GdipDeleteFont, GdipDeleteFontFamily, GdipDeleteGraphics, GdipDeletePath,
    GdipDeletePen, GdipDeleteStringFormat, GdipDisposeImage, GdipDrawEllipse, GdipDrawImageRectRectI,
    GdipDrawLine, GdipDrawLineI, GdipDrawLines, GdipDrawPath, GdipDrawString,
    GdipFillEllipse, GdipFillPath, GdipFillPolygon, GdipFillPolygon2, GdipFillRectangle,
    GdipFillRectangleI, GdipFlush, GdipGetCellAscent, GdipGetCellDescent, GdipGetEmHeight,
    GdipGetImageGraphicsContext, GdipResetClip, GdipRestoreGraphics, GdipRotateWorldTransform, GdipSaveGraphics,
    GdipScaleWorldTransform, GdipSetClipPath, GdipSetClipRect, GdipSetClipRectI, GdipSetInterpolationMode,
    GdipSetPenEndCap, GdipSetPenLineCap197819, GdipSetPenLineJoin, GdipSetPenStartCap, GdipSetPixelOffsetMode,
    GdipSetSmoothingMode, GdipSetStringFormatAlign, GdipSetStringFormatFlags, GdipSetStringFormatLineAlign, GdipSetStringFormatTrimming,
    GdipSetTextRenderingHint, GdipStartPathFigure, GdipStringFormatGetGenericTypographic, GdipTranslateWorldTransform, GdiplusShutdown,
    GdiplusStartup, GdiplusStartupInput, GpBitmap, GpBrush, GpGraphics,
    GpLineGradient, GpPath, GpPen, GpSolidFill, InterpolationModeBilinear,
    InterpolationModeHighQualityBicubic, InterpolationModeNearestNeighbor, LineCapRound, LineJoinRound, LinearGradientMode,
    LinearGradientModeForwardDiagonal, LinearGradientModeVertical, MatrixOrderPrepend, PixelOffsetModeHalf, PixelOffsetModeHighQuality,
    PointF, RectF, SmoothingModeAntiAlias, StringAlignmentCenter, StringAlignmentFar,
    StringAlignmentNear, StringFormatFlagsLineLimit, StringFormatFlagsMeasureTrailingSpaces, StringFormatFlagsNoFitBlackBox, StringFormatFlagsNoWrap,
    StringTrimmingEllipsisCharacter, StringTrimmingNone, TextRenderingHintAntiAliasGridFit, UnitPixel, WrapModeTileFlipXY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
    OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE, VK_F11, VK_RETURN};
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, AllowSetForegroundWindow, BN_CLICKED, BS_OWNERDRAW, CS_DBLCLKS,
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CallWindowProcW, CreateIconFromResourceEx,
    CreateIconIndirect, CreateWindowExW, DLGTEMPLATE, DS_MODALFRAME, DefWindowProcW,
    DestroyIcon, DestroyWindow, DialogBoxIndirectParamW, DispatchMessageW, EN_CHANGE,
    EN_KILLFOCUS, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_PASSWORD,
    EndDialog, FindWindowExW, FindWindowW, GWLP_USERDATA, GWLP_WNDPROC,
    GWL_EXSTYLE, GWL_STYLE, GW_HWNDPREV, GetClassNameW, GetClientRect,
    GetCursorPos, GetDesktopWindow, GetDlgItem, GetForegroundWindow, GetMessageW,
    GetParent, GetPropW, GetShellWindow, GetSystemMetrics, GetWindow,
    GetWindowLongPtrW, GetWindowLongW, GetWindowPlacement, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, HICON, HMENU, HTBOTTOM,
    HTCAPTION, HTCLIENT, HTCLOSE, HTLEFT, HTMAXBUTTON,
    HTMINBUTTON, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT,
    HTTRANSPARENT, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, ICONINFO,
    IDC_ARROW, IDC_HAND, IDC_SIZEALL, IDC_SIZENS, IDC_SIZEWE, IsIconic,
    IsWindow, IsWindowVisible, IsZoomed, KillTimer, LR_DEFAULTCOLOR,
    LoadCursorW, MA_NOACTIVATE, MINMAXINFO, MSG, MoveWindow,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SC_CLOSE,
    SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SMTO_ABORTIFHUNG, SM_CXPADDEDBORDER,
    SM_CXSCREEN, SM_CXSMICON, SM_CYSCREEN, SM_CYSIZEFRAME, SM_CYSMICON,
    SPI_GETWORKAREA, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_MINIMIZE, SW_RESTORE,
    SW_SHOW, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SW_SHOWNOACTIVATE, SW_SHOWNORMAL,
    SendMessageTimeoutW, SendMessageW, SetCursor, SetForegroundWindow, SetPropW,
    SetTimer, SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, SetWindowTextW,
    ShowWindow, SystemParametersInfoW, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow,
    WINDOWPLACEMENT, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE,
    WM_APPCOMMAND, WM_COMMAND, WM_COPYDATA, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DRAWITEM, WM_DROPFILES,
    WM_ENTERSIZEMOVE, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_HOTKEY,
    WM_IME_STARTCOMPOSITION, WM_INITDIALOG, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVING, WM_NCACTIVATE, WM_NCCALCSIZE,
    WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMOUSEMOVE,
    WM_NCRBUTTONDOWN, WM_NCRBUTTONUP, WM_NULL, WM_PAINT, WM_QUIT,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SETFONT, WM_SETTINGCHANGE,
    WM_SIZE, WM_SYSCHAR, WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WM_TIMER, WNDCLASSW, WPF_RESTORETOMAXIMIZED, WS_CAPTION, WS_CHILD,
    WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_DISABLED, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_OVERLAPPEDWINDOW,
    WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WindowFromPoint,
};

const SEARCH_EDIT_ID: usize = 201;
const URL_EDIT_ID: usize = 202;

#[derive(Clone, PartialEq, Eq)]
enum ActivePopover {
    None,
    Layout,
    Mode,
    Speed,
    Quality,
    SleepTimer,
    SettingsQuality,
    SettingsSource,
    SettingsMode,
    SettingsSpeed,
    SettingsEngine,
    /// Of this group: what decodes videos, or what their controls look like.
    SettingsVideo(&'static str),
    SettingsDevice,
    OnlineImportModal,
    SearchTips,
    /// The key of the playing song.
    Key,
    /// Light cards: the time of the lyrics, how they look, and what the bar does not show all the time.
    LyricTime,
    LyricLooks,
    More,
}

#[derive(Clone)]
enum HitAction {
    /// Keeps a click from what lies below.
    Nothing,
    /// Shows the newest comments, or the best.
    CommentTab(bool),
    /// Open or close the categories of the playlist square.
    Categories,
    /// Same as `Run`, and close them.
    PickCategory(KernelCommand),
    /// The picture was clicked, twice fills the screen.
    Picture,
    /// Forward a command as is. Failures appear in the status bar.
    Run(KernelCommand),
    /// Same, then show another page.
    RunOn(KernelCommand, &'static str),
    RecognizeMic(bool),
    /// Work that opens a dialog and must run after the click is handled.
    Later(PostAction),
    PickEffectFolder,
    /// Type what to look for, or `true`: look for nothing.
    /// The card with the downloads becomes small, or large again.
    FoldJobs,
    FilterEffects(bool),
    SwitchPage(String),
    ToggleLyricsStage,
    SwitchPluginGroup(String),
    SelectPlatform(String),
    SetSearchType(bool),
    QuickSearchKeyword(String),
    ClearHistory,
    SelectChartTab(String),
    OpenPlaylist(String),
    CreateQuickPlaylist,
    ListMenu(String),
    /// Move the parts of the window, or go on as usual.
    Arrange(bool),
    ArrangeUndo,
    /// Shows what plays and what follows.
    QueuePanel(bool),
    TriggerSearch,
    ClearSearch,
    ApplyPreset(String),
    ActivatePlugin(String),
    TogglePlugin(String),
    EditAnyPlugin(String),
    PlayTrack(String),
    ToggleLike(String),
    DownloadTab(&'static str),
    TogglePlay,
    PrevTrack,
    NextTrack,
    /// Track of a slider and what it sets.
    Slide(RECT, slide::Slide),
    /// A lyric line and the button on the guide both start playback here.
    PlayFrom(u64),
    /// How the list goes on: the next way. The button itself, where the right mouse button shows all of them.
    NextMode(RECT),
    EffectsTab(bool),
    SettingsTab(&'static str),
    SettingsMore(&'static str),
    OpenDropdown(ActivePopover, RECT),
    ClosePopover,
    SetPlaybackMode(usize),
    SetSpeed(u16),
    SetPreferredQuality(String),
    SetSleepTimerMinutes(u32),
    SetActiveLxSource(String),
    SetAudioDevice(String),
    SetAutoSkipOnError(bool),
    SetStartupAutoPlay(bool),
    ToggleDesktopLyrics,
    // Layout & Sidebar full customization
    SetTransportPos(String),
    SetSidebarPos(String),
    ToggleAudioBar(bool),
    ToggleChartsShelf(bool),
    ToggleSidebarPlaylists(bool),
    FontSize(u32),
    CycleDensity(String),
    CycleSidebarWidth(u32),
    ToggleSidebarItem(String),
    MoveSidebarItemUp(String),
    // Plugins & pickers (both Online URL & Local .js!)
    ReloadPlugins,
    OpenPluginsFolder,
    OpenOnlineImportModal,
    PasteClipboardToUrl,
    SubmitOnlineLxSource,
    ImportLxSourcePicker,
    ExportBackupPicker,
    ImportBackupPicker,
    OpenWebUrl(String),
}

#[derive(Clone)]
enum PostAction {
    /// What the sidebar keeps behind 「工具」.
    Tools,
    /// The link of a playlist is asked for.
    OpenListLink,
    /// The lists these songs can go to.
    AddSongs(Vec<String>),
    /// The cursor goes into the search box.
    TypeSearch,
    /// Something of a plugin of the user.
    Own(Box<own::Do>),
    LayoutPresets,
    SaveLayout,
    PartMenu(arrange::Grip),
    /// An entry of the sidebar.
    RenameNav(String),
    /// How to write plugins.
    PluginGuide,
    /// To the page or list before.
    Back,
    /// To the song that plays, in its list.
    Locate,
    Market(market::Do),
    SleepTime,
    RecordKey(lx_contract::HotkeyScope, String),
    AddCookie,
    SyncPort,
    SyncName,
    /// Which sources or plugins are shared.
    SyncPick(&'static str),
    SyncPicture,
    SyncRelay,
    CloudForm,
    CloudMenu,
    SyncConnect(bool),
    EditDislikes,
    Confirm(Box<kit::Confirm>),
    AcrcloudForm,
    CopyText(String),
    PickEffectFolder,
    /// Type what to look for, or `true`: look for nothing.
    FilterEffects(bool),
    /// Name a new preset, of a room or of the equalizer.
    SaveSound(bool),
    SoundMenu(bool),
    /// A field of the desktop lyrics.
    LyricColor(&'static str),
    /// The same colour, typed in.
    LyricCode(&'static str),
    LyricFont,
    PlayerFont,
    FontFile(bool),
    OpenInEditor(PathBuf),
    OpenFolder(PathBuf),
    OpenUrl(String),
    /// The web component may be there by now.
    WebViewAgain,
    ImportLxOnline(String),
    SourceImport,
    AddMusic,
    PluginMenu(String),
    PlazaMenu(plaza::Choice),
    SearchMenu,
    PluginLog(String),
    AllowProgram(String),
    NewPlugin(String),
    /// With what a script begins.
    NewPluginFrom(String, String),
    NewCategory(Option<String>),
    CategoryMenu(String),
    RenameCategory(String),
    PickPlugins(String),
    SourceMenu(String),
    SourceAddress(String),
    /// One script, or all that are enabled.
    SourceTest(Option<String>),
    SourceExport(String),
    SourceReport,
    PickLxSourceJs,
    PickLocalAudio,
    DownloadMenu,
    DownloadPlace,
    RecordPlace,
    RecordFormat,
    RecordMenu,
    VoiceMenu,
    SingSizes,
    MicMenu,
    DownloadName,
    Proxy,
    SongIndex,
    MpvPath,
    /// For the music, or only for videos.
    InstallMpv(bool),
    /// The picture of a song, for which there is no MPV yet.
    FirstFilm,
    ApiPort,
    SaveSettings,
    MoveIn,
    MpvArgs,
    ThemeName,
    ThemePicture,
    ThemeRemove,
    DownloadFormat,
    /// Songs of the list on screen, all of them when empty.
    DownloadAs(Vec<String>),
    ConvertFiles,
    ConvertTrack(String),
    /// Shows a file in its folder.
    Reveal(String),
    LibraryMenu,
    NewList,
    ListMenu(String),
    RenameList(String, String),
    ExportList(String, String),
    AddFiles(String),
    /// Songs of the list on screen, and whether they leave it.
    NewListOf(Vec<String>, bool),
    /// Asks where to keep the playing song.
    Collect,
    PlaceSongs(Vec<String>),
    /// Keep the originating list even if the view changes while a menu is open.
    RemoveSongs(String, Vec<String>),
    /// A local song whose file is somewhere else now.
    Relocate(String),
    PickSongs(Vec<String>),
    /// A button of the bar below chosen songs.
    Picked(&'static str),
    Find(find::Where),
    /// Empties the field and stays in it.
    FindAll(find::Where),
    ExportLrc,
    StageMenu,
    LyricTime,
    LyricStep,
    LyricSteps,
    LyricImport,
    LyricCopy,
    /// A page of the settings.
    Settings(&'static str),
    /// One of the light cards, at its button.
    Panel(ActivePopover),
    PlayFrom(u64),
    LyricWords,
    SingVoice,
    LyricFile,
    TrackMenu,
    /// The key of the playing song.
    Key,
    VideoMenu,
    Film,
    FullScreen,
    ExportBackup,
    ImportBackup,
    DavFolder,
}

struct HitBox {
    rect: RECT,
    action: HitAction,
}

struct UiState {
    /// Buttons that are only a picture, and what they do in words.
    hints: Vec<(RECT, String)>,
    /// The one the mouse rests on.
    hinted: Option<RECT>,
    kernel: Arc<Mutex<Kernel>>,
    page: String,
    prev_page: String,
    catalog_view: Option<lx_contract::CatalogView>,
    /// The side of 「发现」 that was open last.
    found: &'static str,
    plugin_group: String,
    search_source: String, // "wy" | "tx" | "kg" | "kw" | "mg" | "all"
    search_lists: bool,    // false = 单曲, true = 歌单
    last_query: String,
    chart_tab: String,     // "all" | "wy" | "tx" | "kg" | "kw"
    popover: ActivePopover,
    key_scroll: i32,
    popover_anchor: RECT,
    web_url: Option<String>,
    dpi: i32,
    scroll_y: i32,
    /// Where the wheel wants the page to be, and where the last step left it.
    glide: Option<(i32, i32)>,
    /// Nothing glides.
    still: bool,
    /// How far each page and list was scrolled, and which one was drawn last.
    places: (String, std::collections::HashMap<String, i32>),
    /// What was looked at before, the page on screen at the end.
    been: Vec<way::Place>,
    /// The song that plays comes into view with the next picture.
    locate: bool,
    picked: picked::Picked,
    list_region:RECT,
    /// The whole sidebar, where the wheel is not for the page beside it.
    side_region:RECT,
    split: split::Split,
    /// The colour of a cover behind the page, see `tone`.
    tone: tone::Known,
    list_offset:usize,
    effect_filter: String,
    effect_typing: bool,
    /// The VST3 half of the effects page is shown.
    effects_vst: bool,
    /// The slider held with the mouse.
    drag: Option<slide::Drag>,
    /// What the bars drawn at the moment belong to.
    scrolls: slide::Scrolled,
    /// Listen to the microphone instead of the computer.
    recognize_mic: bool,
    /// Milliseconds between two looks at the state.
    pace: u32,
    /// Put the cursor into the search box.
    focus_search: bool,
    bars: bars::Bars,
    deck: deck::Deck,
    /// Where the level of the microphone is shown, and when it was drawn.
    meters: (Vec<RECT>, std::time::Instant),
    /// The only part that moves while the song plays on, up to this position.
    live: Option<(RECT, u64)>,
    /// How long that part stays as it is, in milliseconds, and when it was drawn.
    live_rest: u32,
    live_at: std::time::Instant,
    /// The lyrics page stays as it is up to this position.
    still_until: Option<u64>,
    /// The last message and when it came.
    notice: (Option<String>, std::time::Instant),
    notice_until: Option<std::time::Instant>,
    stage: stage::Stage,
    talk: talk::Talk,
    search_box: search::Entry,
    screen: video::Screen,
    /// All categories of the playlist square are shown.
    categories: bool,
    /// They were drawn last time.
    controls: bool,
    transport: RECT,
    /// Where the song that plays is shown.
    now: RECT,
    arrange: arrange::Arrange,
    queue: queue::Queue,
    reorder: reorder::Reorder,
    find: find::Find,
    /// Something held was let go with Esc: the button that comes up later is no click.
    let_go: bool,
    plugin_query: String,
    /// The groups in the plugin centre: how far moved, and where they are.
    hub_side: i32,
    hub_region: RECT,
    hub_cards: Vec<(RECT, String)>,
    /// Plugins are being put into the group of the user that is shown.
    hub_pick: bool,
    /// The line shown by the desktop lyrics.
    canvas: canvas::Canvas,
    /// What was drawn last, to draw again only when something changed.
    look: Option<lx_contract::memo::Look>,
    drawn_ms: u64,
    drawn_at: Option<std::time::Instant>,
    covers_seen: u64,
    hits: Vec<HitBox>,
    font_size:u32,
    font_weight:u32,
    font_family:String,
    fonts: [HFONT; 8],
    search_hwnd: HWND,
    url_hwnd: HWND,
    settings_tab: &'static str,
    /// What is looked for in the settings, and the sections that show their advanced lines.
    settings_find: String,
    settings_more: Vec<&'static str>,
    /// The search page was open a moment ago.
    searching: bool,
    download_tab: &'static str,
    jobs_small: bool,
    is_screenshot: bool,
    edit_bg_brush: HBRUSH,
    edit_bg_color: COLORREF,
    edit_fg_color: COLORREF,
    last_dark: Option<bool>,
    backdrop: themes::Backdrop,
    motion: motion::Motion,
    hover_pt: Option<(i32, i32)>,
}

thread_local! {
    static STATE: RefCell<Option<UiState>> = const { RefCell::new(None) };
    static ORIG_EDIT_PROC: RefCell<isize> = const { RefCell::new(0) };
    static ORIG_URL_EDIT_PROC: RefCell<isize> = const { RefCell::new(0) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn colorref(hex: &str) -> COLORREF {
    let (r, g, b) = parse_hex_rgb(hex);
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

fn argb(hex: &str, alpha: u8) -> u32 {
    let (r, g, b) = parse_hex_rgb(hex);
    ((alpha as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// The first colour with a part of the second in it.
fn mix(a: &str, b: &str, part: f32) -> String {
    let (a, b) = (parse_hex_rgb(a), parse_hex_rgb(b));
    let of = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * part).round() as u8;
    format!("#{:02X}{:02X}{:02X}", of(a.0, b.0), of(a.1, b.1), of(a.2, b.2))
}
/// Where something is typed: no line around it, a little darker or lighter than what is behind.
fn field_color(th: &lx_contract::ThemeTokens) -> String {
    mix(&th.bg_sidebar, &th.text_primary, 0.07)
}

fn argb_rgb(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

fn rc(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

fn pt_in(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn s(v: i32, dpi: i32) -> i32 {
    (v * dpi + 48) / 96
}

unsafe fn make_font(dpi: i32, height: i32, weight: i32, family: &str) -> HFONT {
    let (family, weight) = typography::face(family, weight);
    CreateFontW(
        -(height * dpi + 48) / 96,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_TT_ONLY_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        DEFAULT_PITCH as u32,
        wide(&family).as_ptr(),
    )
}

unsafe fn create_fonts(dpi:i32,body:u32,weight:u32,family:&str)->[HFONT;8]{
    typography::clear();
    let n=body.clamp(15,18) as i32;
    let family=if family.trim().is_empty(){typography::USUAL}else{family};
    typography::family(family, weight);
    [(n,400),((n-2).min(15),400),(n,400),(28,700),(13,400),(19,700),(25,700),(38,700)]
        .map(|(height,weight)|make_font(dpi,height,weight,family))
}

unsafe fn update_fonts(st:&mut UiState) {
    let old=st.fonts;
    st.fonts=create_fonts(st.dpi,st.font_size,st.font_weight,&st.font_family);
    for edit in [st.search_hwnd,st.url_hwnd]{
        if !edit.is_null(){SendMessageW(edit,WM_SETFONT,st.fonts[0] as usize,1);}
    }
    find::font(st.fonts[0]);
    for font in old{DeleteObject(font as HGDIOBJ);}
}

fn process_memory_mib() -> f64 {
    unsafe {
        let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        pmc.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) != 0 {
            return pmc.WorkingSetSize as f64 / (1024.0 * 1024.0);
        }
    }
    0.0
}

unsafe fn get_search_text(edit_hwnd: HWND) -> String {
    if edit_hwnd.is_null() {
        return String::new();
    }
    let len = GetWindowTextLengthW(edit_hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    GetWindowTextW(edit_hwnd, buf.as_mut_ptr(), len + 1);
    String::from_utf16_lossy(&buf[..len as usize])
}

unsafe fn album_image(g:*mut GpGraphics,snap:&KernelSnapshot,r:RECT,radius:f32)->bool {
    snap.artwork.as_ref().is_some_and(|art|draw_picture(g,art,r,radius,true))
}

/// Fill `r` with the middle of a picture. Codes and other hard edges want `smooth` off.
unsafe fn draw_picture(g:*mut GpGraphics,art:&lx_contract::Artwork,r:RECT,radius:f32,smooth:bool)->bool {
    let mut bitmap=null_mut();
    let (w,h)=(art.width as i32,art.height as i32);
    let (rw,rh)=(r.right-r.left,r.bottom-r.top);
    if w<=0 || h<=0 || rw<=0 || rh<=0 || art.bgra.len()!=w as usize*h as usize*4{return false;}
    if GdipCreateBitmapFromScan0(w,h,4*w,0x26200a,art.bgra.as_ptr() as *mut u8,&mut bitmap)!=0{return false;}
    let mut state=0;
    GdipSaveGraphics(g,&mut state);
    if radius>0.0 {
        let path=make_round_path(r,radius);
        if !path.is_null(){GdipSetClipPath(g,path,CombineModeIntersect);GdipDeletePath(path);}
    }
    // Pictures close to their final size need no expensive filter.
    let near=w<=rw*3/2 && w*3/2>=rw;
    GdipSetInterpolationMode(g,if !smooth {InterpolationModeNearestNeighbor} else if near {InterpolationModeBilinear} else {InterpolationModeHighQualityBicubic});
    GdipSetPixelOffsetMode(g,PixelOffsetModeHalf);
    let (cw,ch)=if w*rh>h*rw {(h*rw/rh,h)} else {(w,w*rh/rw)};
    let ok=GdipDrawImageRectRectI(g,bitmap.cast(),r.left,r.top,rw,rh,(w-cw)/2,(h-ch)/2,cw,ch,UnitPixel,null(),0,null_mut())==0;
    GdipRestoreGraphics(g,state);
    GdipDisposeImage(bitmap.cast());
    ok
}


unsafe fn make_round_path(r: RECT, radius: f32) -> *mut GpPath {
    let w = (r.right - r.left).max(1) as f32;
    let h = (r.bottom - r.top).max(1) as f32;
    let x = r.left as f32;
    let y = r.top as f32;
    let d = (radius * 2.0).min(w).min(h).max(1.0);
    let mut path: *mut GpPath = null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) != 0 || path.is_null() {
        return null_mut();
    }
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}

unsafe fn gp_round_rect(
    g: *mut GpGraphics,
    r: RECT,
    radius: f32,
    fill_argb: Option<u32>,
    stroke_argb: Option<u32>,
) {
    let path = make_round_path(r, radius);
    if path.is_null() {
        return;
    }
    if let Some(fc) = fill_argb {
        let mut brush: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(fc, &mut brush) == 0 && !brush.is_null() {
            GdipFillPath(g, brush as *mut GpBrush, path);
            GdipDeleteBrush(brush as *mut GpBrush);
        }
    }
    if let Some(sc) = stroke_argb {
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(sc, 1.0, UnitPixel, &mut pen) == 0 && !pen.is_null() {
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
    }
    GdipDeletePath(path);
}

unsafe fn gp_grad_round_rect(
    g: *mut GpGraphics,
    r: RECT,
    radius: f32,
    c1: u32,
    c2: u32,
    mode: LinearGradientMode,
    stroke: Option<u32>,
) {
    let path = make_round_path(r, radius);
    if path.is_null() {
        return;
    }
    let rf = RectF {
        X: r.left as f32,
        Y: r.top as f32,
        Width: (r.right - r.left).max(1) as f32,
        Height: (r.bottom - r.top).max(1) as f32,
    };
    let mut brush: *mut GpLineGradient = null_mut();
    if GdipCreateLineBrushFromRect(&rf, c1, c2, mode, WrapModeTileFlipXY, &mut brush) == 0
        && !brush.is_null()
    {
        GdipFillPath(g, brush as *mut GpBrush, path);
        GdipDeleteBrush(brush as *mut GpBrush);
    }
    if let Some(sc) = stroke {
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(sc, 1.0, UnitPixel, &mut pen) == 0 && !pen.is_null() {
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
    }
    GdipDeletePath(path);
}

unsafe fn gp_soft_shadow(g: *mut GpGraphics, r: RECT, radius: f32, dark: bool) {
    let base_a = if dark { 24 } else { 14 };
    for step in (1..=3).rev() {
        let expand = step * 3;
        let sr = RECT {
            left: r.left - expand / 2,
            top: r.top + step * 2,
            right: r.right + expand / 2,
            bottom: r.bottom + expand,
        };
        gp_round_rect(
            g,
            sr,
            radius + step as f32,
            Some(argb_rgb(0, 0, 0, (base_a / step) as u8)),
            None,
        );
    }
}

unsafe fn gp_circle(g: *mut GpGraphics, cx: f32, cy: f32, r: f32, fill: u32) {
    let mut brush: *mut GpSolidFill = null_mut();
    if GdipCreateSolidFill(fill, &mut brush) == 0 && !brush.is_null() {
        GdipFillEllipse(g, brush as *mut GpBrush, cx - r, cy - r, r * 2.0, r * 2.0);
        GdipDeleteBrush(brush as *mut GpBrush);
    }
}

/// Moves the page on after a turn of the wheel.
const GLIDE: usize = 8;
/// Whether a click on a song starts it: every one, or only the second of two when the user wants that. A finger or a pen
/// needs one, as on the web page.
unsafe fn aimed(st: &UiState, song: &str, x: i32, y: i32) -> bool {
    thread_local! {static LAST: std::cell::RefCell<Option<(i32, i32, i32, String)>> = const { std::cell::RefCell::new(None) };}
    // Windows marks clicks made of touches.
    let touch = windows_sys::Win32::UI::WindowsAndMessaging::GetMessageExtraInfo() as u32 & 0xFFFF_FF00 == 0xFF51_5700;
    if touch || !st.kernel.lock().unwrap().snapshot("").options.double_click {
        return true;
    }
    let now = windows_sys::Win32::UI::WindowsAndMessaging::GetMessageTime();
    let near = s(6, st.dpi);
    let second = LAST.take().is_some_and(|(at, a, b, last)| last == song && now.wrapping_sub(at) as u32 <= windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() && (a - x).abs() <= near && (b - y).abs() <= near);
    LAST.set((!second).then(|| (now, x, y, song.to_owned())));
    second
}
/// One step of it. True when the page has arrived.
fn glide(st: &mut UiState) -> bool {
    let Some((goal, last)) = st.glide else { return true };
    // The end of the page or another page came in between.
    if st.scroll_y != last || goal == last {
        st.glide = None;
        return true;
    }
    let rest = goal - last;
    if st.still {
        st.scroll_y = goal;
        st.glide = None;
        return true;
    }
    let step = rest * 3 / 10;
    st.scroll_y += if step == 0 { rest.signum() } else { step };
    st.glide = Some((goal, st.scroll_y));
    st.scroll_y == goal
}

unsafe fn draw_apple_art(
    g: *mut GpGraphics,
    dc: HDC,
    font: HFONT,
    r: RECT,
    seed: usize,
    title_overlay: &str,
    radius: f32,
) {
    let palettes: [(u32, u32, u32); 8] = [
        (argb_rgb(250, 45, 72, 255), argb_rgb(132, 18, 62, 255), argb_rgb(255, 138, 128, 120)),
        (argb_rgb(56, 118, 246, 255), argb_rgb(28, 42, 118, 255), argb_rgb(130, 210, 255, 120)),
        (argb_rgb(244, 114, 54, 255), argb_rgb(122, 34, 48, 255), argb_rgb(254, 210, 122, 120)),
        (argb_rgb(138, 66, 234, 255), argb_rgb(46, 22, 96, 255), argb_rgb(214, 148, 255, 120)),
        (argb_rgb(24, 168, 134, 255), argb_rgb(14, 62, 76, 255), argb_rgb(112, 240, 206, 110)),
        (argb_rgb(228, 62, 132, 255), argb_rgb(86, 20, 68, 255), argb_rgb(255, 152, 204, 115)),
        (argb_rgb(76, 86, 108, 255), argb_rgb(26, 28, 36, 255), argb_rgb(180, 194, 220, 95)),
        (argb_rgb(214, 146, 42, 255), argb_rgb(74, 42, 18, 255), argb_rgb(255, 224, 130, 110)),
    ];
    let (c1, c2, glow) = palettes[seed % palettes.len()];
    gp_grad_round_rect(
        g,
        r,
        radius,
        c1,
        c2,
        LinearGradientModeForwardDiagonal,
        Some(argb_rgb(255, 255, 255, 28)),
    );

    let clip = make_round_path(r, radius);
    if !clip.is_null() {
        // Whatever else is clipped stays so.
        let mut before = 0;
        GdipSaveGraphics(g, &mut before);
        GdipSetClipPath(g, clip, CombineModeIntersect);
        let w = (r.right - r.left) as f32;
        let h = (r.bottom - r.top) as f32;
        gp_circle(g, r.left as f32 + w * 0.80, r.top as f32 + h * 0.20, w * 0.46, glow);
        gp_circle(
            g,
            r.left as f32 + w * 0.16,
            r.top as f32 + h * 0.88,
            w * 0.34,
            argb_rgb(255, 255, 255, 26),
        );
        GdipRestoreGraphics(g, before);
        GdipDeletePath(clip);
    }
    if !title_overlay.is_empty() {
        draw_text(
            dc,
            font,
            rc(r.left + 8, r.top, r.right - r.left - 16, r.bottom - r.top),
            title_overlay,
            colorref("#FFFFFF"),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }
}

#[derive(Clone, Copy)]
enum AppleIcon {
    Home,
    Browse,
    Square,
    Songs,
    Lyrics,
    Downloads,
    Plugins,
    Settings,
    Globe,
    Clock,
    Phones,
    Search,
    Heart,
    HeartFull,
    Sliders,
    Wave,
    Person,
    Sync,
    Queue,
    Remove,
    More,
    Folder,
    /// Songs on this computer.
    Local,
    Start,
    Pause,
    Loud,
    Mute,
    /// How the list goes on, in the order of the player.
    Order,
    Loop,
    Shuffle,
    One,
    Last,
    /// Lyrics on the desktop.
    Words,
    Speaker,
    Parts,
    Plus,
    Down,
    Up,
    Compass,
    Tools,
    AddTo,
    Left,
    Right,
    /// Where something is.
    Aim,
}

/// A row of the sidebar: a page, or the name of a group.
enum Entry {
    Head(&'static str),
    Item(own::Nav),
}
/// What a plugin put in between belongs to the entry above it.
fn group_nav(all: Vec<own::Nav>, grouped: bool) -> Vec<Entry> {
    if !grouped {
        return all.into_iter().map(Entry::Item).collect();
    }
    let (mut find, mut mine, mut now) = (Vec::new(), Vec::new(), "find");
    for item in all {
        if !item.id.is_empty() {
            now = lx_contract::nav_group(&item.id);
        }
        if now == "find" { &mut find } else { &mut mine }.push(Entry::Item(item));
    }
    if !mine.is_empty() {
        find.push(Entry::Head("我的音乐"));
    }
    find.extend(mine);
    find
}
fn nav_icon_for(id: &str) -> AppleIcon {
    match id {
        "home" => AppleIcon::Home,
        "discover" => AppleIcon::Compass,
        "songlist" => AppleIcon::Square,
        "charts" => AppleIcon::Browse,
        "library" => AppleIcon::Songs,
        "local" => AppleIcon::Local,
        "downloads" => AppleIcon::Downloads,
        "lyrics" => AppleIcon::Lyrics,
        "effects" => AppleIcon::Sliders,
        "recognize" => AppleIcon::Wave,
        "accounts" => AppleIcon::Person,
        "sync" => AppleIcon::Sync,
        _ => AppleIcon::Songs,
    }
}

unsafe fn draw_apple_icon(
    g: *mut GpGraphics,
    cx: f32,
    cy: f32,
    sz: f32,
    kind: AppleIcon,
    color: u32,
) {
    popup::draw_svg(g, svg_of(kind), cx - sz * 0.65, cy - sz * 0.65, sz * 1.3, color);
}
/// The same pictures as on the web page, 24 wide.
fn svg_of(kind: AppleIcon) -> &'static str {
    match kind {
        AppleIcon::Home => r#"<path d="M3 11.5 12 4l9 7.5M5.5 10v9.5h13V10"/>"#,
        AppleIcon::Compass => r#"<circle cx="12" cy="12" r="8.500"/><path d="m15.500 8.500-2 5-5 2 2-5z"/>"#,
        AppleIcon::Tools => r#"<rect x="4" y="4" width="6.500" height="6.500" rx="1.800"/><circle cx="16.750" cy="7.250" r="3.250"/><circle cx="7.250" cy="16.750" r="3.250"/><rect x="13.500" y="13.500" width="6.500" height="6.500" rx="1.800"/>"#,
        AppleIcon::Browse => r#"<path d="M5 20v-7M12 20V4M19 20v-11"/>"#,
        AppleIcon::Square => r#"<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2.5"/>"#,
        AppleIcon::Songs => r#"<path d="M9 18V6l11-2v12"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="17.5" cy="16" r="2.5"/>"#,
        AppleIcon::Lyrics => r#"<rect x="3" y="5" width="18" height="14" rx="3"/><path d="M7 10h10M7 14h6"/>"#,
        AppleIcon::Downloads => r#"<path d="M12 4v11M7.5 11l4.5 4.5 4.5-4.5M5 20h14"/>"#,
        AppleIcon::Plugins => r#"<rect x="4" y="4" width="7" height="7" rx="1.5"/><rect x="4" y="13.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="13.5" width="7" height="7" rx="1.5"/><path d="M17 4v7M13.5 7.5h7"/>"#,
        AppleIcon::Settings => r#"<circle cx="12" cy="12" r="3"/><circle cx="12" cy="12" r="8.5"/>"#,
        AppleIcon::Globe => r#"<circle cx="12" cy="12" r="8.5"/><path d="M3.500 12h17M12 3.500c5 5 5 12 0 17M12 3.500c-5 5-5 12 0 17"/>"#,
        AppleIcon::Clock => r#"<circle cx="12" cy="12" r="8.5"/><path d="M12 7.500V12l3 2"/>"#,
        AppleIcon::Phones => r#"<path d="M4 15v-2.500a8 8 0 0 1 16 0V15"/><rect x="3.500" y="13.500" width="4" height="6.500" rx="1.800"/><rect x="16.500" y="13.500" width="4" height="6.500" rx="1.800"/>"#,
        AppleIcon::Search => r#"<circle cx="11" cy="11" r="6.5"/><path d="m16 16 4.500 4.500"/>"#,
        AppleIcon::Heart => r#"<path d="M12 20S4 14.700 4 9.200A4.200 4.200 0 0 1 12 7.300a4.200 4.200 0 0 1 8 1.900C20 14.700 12 20 12 20Z"/>"#,
        AppleIcon::HeartFull => r#"<path d="M12 20S4 14.700 4 9.200A4.200 4.200 0 0 1 12 7.300a4.200 4.200 0 0 1 8 1.900C20 14.700 12 20 12 20Z" fill="currentColor"/>"#,
        AppleIcon::Sliders => r#"<path d="M4 8h2.500M11.500 8H20M4 16h8.500M17.500 16H20"/><circle cx="9" cy="8" r="2.2"/><circle cx="15" cy="16" r="2.2"/>"#,
        AppleIcon::Wave => r#"<path d="M4 10v4M8 6v12M12 9v6M16 4v16M20 10v4"/>"#,
        AppleIcon::Person => r#"<circle cx="12" cy="8" r="4"/><path d="M4 20.5c1-4.2 4-6 8-6s7 1.8 8 6"/>"#,
        AppleIcon::Sync => r#"<path d="M4.500 10a8 8 0 0 1 14.500-2.500M19.500 14A8 8 0 0 1 5 16.500M19 3.500v4h-4M5 20.500v-4h4"/>"#,
        AppleIcon::Queue => r#"<path d="M4 6.500h16M4 12h9M4 17.500h9M18 12v8M14 16h8"/>"#,
        AppleIcon::Remove => r#"<path d="M6.500 6.500l11 11M17.500 6.500l-11 11"/>"#,
        AppleIcon::More => r#"<circle cx="5.500" cy="12" r="1" fill="currentColor"/><circle cx="12" cy="12" r="1" fill="currentColor"/><circle cx="18.500" cy="12" r="1" fill="currentColor"/>"#,
        AppleIcon::Local => r#"<path d="M3.500 18V7a1.500 1.500 0 0 1 1.500-1.500h4l2 2.500h8A1.500 1.500 0 0 1 20.500 9.500V18a1.500 1.500 0 0 1-1.500 1.500H5A1.500 1.500 0 0 1 3.500 18Z"/><path d="M10.700 16v-4.200l3.800-.8v4"/><circle cx="9.700" cy="16" r="1"/><circle cx="13.500" cy="15" r="1"/>"#,
        AppleIcon::Folder => r#"<path d="M4 7a2 2 0 0 1 2-2h3.500l2 2.500H18a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2z"/>"#,
        AppleIcon::Start => r#"<path d="M8 5.500v13l10.500-6.500z" fill="currentColor"/>"#,
        AppleIcon::Pause => r#"<path d="M9 6v12M15 6v12"/>"#,
        AppleIcon::Loud => r#"<path d="M4 9.500v5h3.500l4.500 4v-13l-4.500 4zM15.500 9.300a4 4 0 0 1 0 5.400M18 6.800a7.500 7.500 0 0 1 0 10.400"/>"#,
        AppleIcon::Mute => r#"<path d="M4 9.500v5h3.500l4.500 4v-13l-4.500 4zM16 10l4.500 4M20.500 10 16 14"/>"#,
        AppleIcon::Order => r#"<path d="M4 7h16M4 12h16M4 17h10M17 14.500l3 2.500-3 2.500"/>"#,
        AppleIcon::Loop => r#"<path d="M4.500 11V9.500A3.500 3.500 0 0 1 8 6h11M16.500 3 19.500 6l-3 3M19.500 13v1.500A3.500 3.500 0 0 1 16 18H5M7.500 21l-3-3 3-3"/>"#,
        AppleIcon::Shuffle => r#"<path d="M3.500 7H6c5.500 0 6.500 10 12 10h2M3.500 17H6c1.900 0 3.200-1.200 4.200-2.700M13.800 9.700C14.800 8.200 16.100 7 18 7h2M17.500 4 20.500 7l-3 3M17.500 14l3 3-3 3"/>"#,
        AppleIcon::One => r#"<path d="M4.500 11V9.500A3.500 3.500 0 0 1 8 6h11M16.500 3 19.500 6l-3 3M19.500 13v1.500A3.500 3.500 0 0 1 16 18H5M7.500 21l-3-3 3-3M11 10.500l1.500-1v5"/>"#,
        AppleIcon::Last => r#"<path d="M4 7h16M4 12h9M4 17h9"/><rect x="16" y="13" width="5" height="5" rx="1.2"/>"#,
        AppleIcon::Words => r#"<rect x="3.500" y="5" width="17" height="12" rx="3"/><path d="M7 9.500h6M7 13h10M9 20.500h6"/>"#,
        AppleIcon::Speaker => r#"<rect x="6" y="3.500" width="12" height="17" rx="3"/><circle cx="12" cy="14.500" r="3"/><circle cx="12" cy="7.700" r=".6" fill="currentColor"/>"#,
        AppleIcon::Parts => r#"<rect x="4" y="4.500" width="16" height="15" rx="3.5"/><path d="M9.500 4.500v15M9.500 10.500H20"/>"#,
        AppleIcon::AddTo => r#"<path d="M4 6.500h16M4 12h16M4 17.500h7M17.500 14.500v6M14.500 17.500h6"/>"#,
        AppleIcon::Plus => r#"<path d="M12 5v14M5 12h14"/>"#,
        AppleIcon::Down => r#"<path d="m7 10 5 5 5-5"/>"#,
        AppleIcon::Up => r#"<path d="m7 14 5-5 5 5"/>"#,
        AppleIcon::Left => r#"<path d="m14.500 6-5 6 5 6"/>"#,
        AppleIcon::Right => r#"<path d="m9.500 6 5 6-5 6"/>"#,
        AppleIcon::Aim => r#"<circle cx="12" cy="12" r="6.500"/><circle cx="12" cy="12" r="1.500" fill="currentColor"/><path d="M12 2.500v3M12 18.500v3M2.500 12h3M18.500 12h3"/>"#,
    }
}

unsafe fn draw_transport_icon(
    g: *mut GpGraphics,
    cx: f32,
    cy: f32,
    sz: f32,
    kind: i32,
    color: u32,
) {
    let mut brush: *mut GpSolidFill = null_mut();
    if GdipCreateSolidFill(color, &mut brush) != 0 || brush.is_null() {
        return;
    }
    match kind {
        0 => {
            let pts = [
                PointF { X: cx - sz * 0.28, Y: cy - sz * 0.48 },
                PointF { X: cx + sz * 0.48, Y: cy },
                PointF { X: cx - sz * 0.28, Y: cy + sz * 0.48 },
            ];
            GdipFillPolygon(g, brush as *mut GpBrush, pts.as_ptr(), 3, FillModeAlternate);
        }
        1 => {
            let bw = sz * 0.27;
            let bh = sz * 0.88;
            GdipFillRectangle(g, brush as *mut GpBrush, cx - sz * 0.34, cy - bh * 0.5, bw, bh);
            GdipFillRectangle(g, brush as *mut GpBrush, cx + sz * 0.08, cy - bh * 0.5, bw, bh);
        }
        2 => {
            GdipFillRectangle(g, brush as *mut GpBrush, cx - sz * 0.46, cy - sz * 0.42, sz * 0.16, sz * 0.84);
            let pts = [
                PointF { X: cx + sz * 0.44, Y: cy - sz * 0.44 },
                PointF { X: cx - sz * 0.24, Y: cy },
                PointF { X: cx + sz * 0.44, Y: cy + sz * 0.44 },
            ];
            GdipFillPolygon(g, brush as *mut GpBrush, pts.as_ptr(), 3, FillModeAlternate);
        }
        _ => {
            let pts = [
                PointF { X: cx - sz * 0.44, Y: cy - sz * 0.44 },
                PointF { X: cx + sz * 0.24, Y: cy },
                PointF { X: cx - sz * 0.44, Y: cy + sz * 0.44 },
            ];
            GdipFillPolygon(g, brush as *mut GpBrush, pts.as_ptr(), 3, FillModeAlternate);
            GdipFillRectangle(g, brush as *mut GpBrush, cx + sz * 0.30, cy - sz * 0.42, sz * 0.16, sz * 0.84);
        }
    }
    GdipDeleteBrush(brush as *mut GpBrush);
}

unsafe fn draw_text(dc: HDC, font: HFONT, r: RECT, text: &str, color: COLORREF, flags: u32) {
    if own::drawn(&r, text) {
        draw_plain(dc, font, r, &language::say(text), color, flags);
    }
}
/// Text that is the same in every language.
unsafe fn draw_plain(dc: HDC, font: HFONT, mut r: RECT, text: &str, color: COLORREF, flags: u32) {
    if r.right <= r.left || r.bottom <= r.top || text.is_empty() {
        return;
    }
    let prev = SelectObject(dc, font as HGDIOBJ);
    if typography::draw(dc, font, r, text, color, flags) {
        SelectObject(dc, prev);
        return;
    }
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    // Lines of some fonts are higher than the place for them: as much too high as too low, and nothing is cut off.
    let mut line: TEXTMETRICW = std::mem::zeroed();
    GetTextMetricsW(dc, &mut line);
    let more = line.tmHeight - (r.bottom - r.top);
    if flags & DT_SINGLELINE != 0 && more > 0 {
        r.top -= more / 2;
        r.bottom += more - more / 2;
    }
    let w = wide(text);
    DrawTextW(
        dc,
        w.as_ptr(),
        (w.len() - 1) as i32,
        &mut r,
        DT_NOPREFIX | DT_END_ELLIPSIS | flags,
    );
    SelectObject(dc, prev);
}

unsafe fn fill_solid(dc: HDC, r: RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &r, brush);
    DeleteObject(brush as HGDIOBJ);
}

unsafe fn sync_titlebar_and_edit_colors(
    hwnd: HWND,
    st: &mut UiState,
    th: &lx_contract::ThemeTokens,
) {
    let dark = th.dark;
    if st.last_dark != Some(dark) {
        let val: i32 = if dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &val as *const i32 as *const _,
            size_of::<i32>() as u32,
        );
        // Windows 10 draws the title bar anew only when the window seems to change between active and not.
        let active = usize::from(GetForegroundWindow() == hwnd);
        PostMessageW(hwnd, WM_NCACTIVATE, 1 - active, 0);
        PostMessageW(hwnd, WM_NCACTIVATE, active, 0);
        st.last_dark = Some(dark);
    }
    let bg_col = colorref(&field_color(th));
    let fg_col = colorref(&th.text_primary);
    if st.edit_bg_color != bg_col || st.edit_bg_brush.is_null() {
        if !st.edit_bg_brush.is_null() {
            DeleteObject(st.edit_bg_brush as HGDIOBJ);
        }
        st.edit_bg_brush = CreateSolidBrush(bg_col);
        st.edit_bg_color = bg_col;
        st.edit_fg_color = fg_col;
        if !st.search_hwnd.is_null() {
            InvalidateRect(st.search_hwnd, null(), 1);
        }
        if !st.url_hwnd.is_null() {
            InvalidateRect(st.url_hwnd, null(), 1);
        }
        find::colours();
    }
}

const SEARCH_BOX: &str = "歌曲、歌手、链接";
unsafe fn position_search_edit(st: &UiState, side_x: i32, sidebar_w: i32, top: i32) {
    if st.search_hwnd.is_null() {
        return;
    }
    let dpi = st.dpi;
    let x = side_x + s(25, dpi);
    let _in = own::inside(&["侧栏", "侧边栏"]);
    let y = if own::hidden(SEARCH_BOX) { -s(100, dpi) } else { top + s(19, dpi) };
    let cross = if GetWindowTextLengthW(st.search_hwnd) > 0 { s(22, dpi) } else { 0 };
    let w = (sidebar_w - s(72, dpi) - cross).max(s(60, dpi));
    let h = s(20, dpi);
    MoveWindow(st.search_hwnd, x, y, w, h, 1);
}

const QUALITY_OPTIONS: &[(&str, &str, &str)] = &[
    ("128k", "128K", "128K · 标准音质"),
    ("320k", "320K", "320K · 高品音质"),
    ("flac", "FLAC", "FLAC · 无损音质"),
    ("hires", "Hi-Res", "Hi-Res · 高解析 24Bit"),
    ("atmos", "臻品", "臻品音质"),
    ("atmos_plus", "臻品2.0", "臻品音质 2.0"),
    ("master", "母带", "臻品母带"),
];

fn quality_short_label(q: &str) -> &'static str {
    let norm = if q == "flac24bit" { "hires" } else { q };
    QUALITY_OPTIONS
        .iter()
        .find(|(k, _, _)| *k == norm)
        .map(|(_, short, _)| *short)
        .unwrap_or("320K")
}

fn quality_full_label(q: &str) -> &'static str {
    let norm = if q == "flac24bit" { "hires" } else { q };
    QUALITY_OPTIONS
        .iter()
        .find(|(k, _, _)| *k == norm)
        .map(|(_, _, full)| *full)
        .unwrap_or("320K · 高品音质")
}

fn active_lx_source_display(snap: &KernelSnapshot) -> String {
    let on = snap.sources.scripts.iter().filter(|s| s.enabled).count();
    match snap.playback.active_lx_source.as_str() {
        "public" => "只用公开的免费歌曲".into(),
        _ if on == 0 => "还没有导入音源".into(),
        "" | "auto" => format!("按顺序使用 {on} 个音源"),
        id => match snap.sources.scripts.iter().find(|s| s.id == id) {
            Some(s) if on > 1 => format!("优先「{}」，共 {on} 个", s.name),
            Some(s) => s.name.clone(),
            None => format!("按顺序使用 {on} 个音源"),
        },
    }
}

/// Whether a plugin that is off has to be allowed to run programs before it begins.
fn asks(snap: &KernelSnapshot, id: &str) -> bool {
    snap.plugins.iter().any(|r| r.manifest.id == id && !r.asks.is_empty() && !r.active && !r.enabled)
}
fn mode_label(snap: &KernelSnapshot) -> &str {
    snap.playback_modes.get(snap.playback.active_mode_idx).map_or("播放模式", String::as_str)
}
/// The pictures of the usual ways the list goes on. Those of plugins have the first.
fn mode_icon(index: usize) -> AppleIcon {
    [AppleIcon::Order, AppleIcon::Loop, AppleIcon::Shuffle, AppleIcon::One, AppleIcon::Last].get(index).copied().unwrap_or(AppleIcon::Order)
}

// === Main Frame Renderer (Supports Top/Bottom Transport, Left/Right Custom Sidebar, 5 Platforms, Cover->Lyrics) ===

unsafe fn render_frame(hwnd: HWND, dc: HDC, width: i32, height: i32, st: &mut UiState) {
    // Buttons, hotkeys, overlays and back navigation all converge here.
    let mut snap: KernelSnapshot = {
        let mut kernel = st.kernel.lock().unwrap();
        let view = search::catalog_view(&st.page, &st.last_query, st.search_lists);
        if st.catalog_view != Some(view) {
            kernel.catalog_view(view);
            st.catalog_view = Some(view);
        }
        kernel.snapshot("Windows Native · Apple & LX Full Plugins")
    };
    arrange::begin(st, &mut snap, (width, height));
    way::visit(st, &snap);
    st.hints.clear();
    embedded::begin();
    embedded::film::music(snap.playback.playing);
    own::begin(st, &snap);
    let dpi = st.dpi;
    let th = &snap.theme;
    let lay = &snap.layout;
    let dark = th.dark;
    let family = if th.font.is_empty() { &lay.font_family } else { &th.font };
    if st.font_size!=lay.font_size || st.font_weight!=lay.font_weight || st.font_family!=*family{
        st.font_size=lay.font_size;
        st.font_weight=lay.font_weight;
        st.font_family=family.clone();
        update_fonts(st);
    }
    sync_titlebar_and_edit_colors(hwnd, st, th);

    st.hits.clear();
    st.meters.0.clear();
    st.screen.area = None;
    st.screen.holes.clear();
    find::begin(st, &snap.active_playlist_id);
    let full = st.screen.full.is_some();

    let mut g: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(dc, &mut g);
    if !g.is_null() {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
    }

    let hairline = if dark { argb_rgb(255, 255, 255, 22) } else { argb_rgb(0, 0, 0, 20) };
    let rim_card = if dark { argb_rgb(255, 255, 255, 28) } else { argb_rgb(0, 0, 0, 18) };
    let sidebar_sel = if dark { argb_rgb(255, 255, 255, 24) } else { argb_rgb(0, 0, 0, 16) };

    themes::prepare(st, &snap, dc, width, height);
    themes::ground(st, dc, g, rc(0, 0, width, height), &th.bg_canvas, 0);

    let tinted = lay.cover_tint > 0;
    let tone = tone::of(st, &snap);
    let sidebar_w = s(lay.sidebar_width as i32, dpi).clamp(s(186, dpi), s(310, dpi));
    // Folded away it is out of sight, except while parts are moved. The page then has the whole window.
    let side_off = lay.sidebar_hidden && !st.arrange.on;
    let whole = full || side_off;
    let sidebar_right = lay.sidebar_position == "right" && !side_off;
    let transport_bottom = lay.transport_position == "bottom" || full;
    let transport_h = if transport_bottom { s(62, dpi) } else { s(54, dpi) };

    // On the whole screen the sidebar is out of sight.
    let side_x = if whole { -sidebar_w } else if sidebar_right { width - sidebar_w } else { 0 };
    let side_h = height;
    let main_x = if sidebar_right || whole { 0 } else { sidebar_w };
    let main_w = if whole { width } else { (width - sidebar_w).max(320) };
    // Without parts there is no room for it either, except to put some there.
    let quick = |zone| lay.zone(zone).iter().any(|id| parts::visible(id, &snap, st.arrange.on));
    let show_subbar = (st.arrange.on || lay.show_audio_bar && (quick("quick-left") || quick("quick-right")))
        && matches!(
            st.page.as_str(),
            "home" | "shelf" | "search" | "library" | "charts" | "songlist"
        );
    let subbar_h = if show_subbar { s(38, dpi) } else { 0 };
    // The buttons of the window lie in the bar on top. Without one there, the page begins a little lower.
    let bar_h = if !transport_bottom { transport_h } else if show_subbar { subbar_h } else { s(frame::STRIP, dpi) };
    let lead = if transport_bottom && !show_subbar && !full && !sidebar_right { s(24, dpi) } else { 0 };
    let side_top = if sidebar_right && !full { s(30, dpi) } else { 0 };
    let field = rc(side_x + s(12, dpi), side_top + s(13, dpi), sidebar_w - s(24, dpi), s(32, dpi));
    if full {
        frame::none();
    } else {
        let bar = if sidebar_right { s(38, dpi) } else { bar_h };
        frame::place(width, bar, rc(main_x, 0, main_w, bar_h), rc(side_x, 0, sidebar_w, side_top + s(56, dpi)), field, lead, dpi);
    }
    // Beside the bar at the right end, where they are in the same row.
    let beside = if full || sidebar_right { 0 } else { frame::room(dpi) - s(6, dpi) };

    position_search_edit(st, side_x, sidebar_w, side_top);

    // === 1. Freely Definable Sidebar (Left or Right, Reorderable/Toggleable Menu Items) ===
    themes::ground(st, dc, g, rc(side_x, 0, sidebar_w, side_h), &th.bg_sidebar, 150);
    if !g.is_null() {
        let div_x = if sidebar_right { side_x } else { side_x + sidebar_w - 1 };
        if !tinted {
            gp_round_rect(g, rc(div_x, 0, 1, side_h), 0.0, Some(hairline), None);
        }
    }

    let search_place = own::inside(&["侧栏", "侧边栏"]);
    let no_search = own::hidden(SEARCH_BOX);
    if !no_search {
        let search_r = field;
        if !g.is_null() {
            gp_round_rect(g, search_r, s(16, dpi) as f32, Some(argb(&field_color(th), 255)), None);
        }
        let go_btn = rc(search_r.right - s(32, dpi), search_r.top, s(32, dpi), s(32, dpi));
        // Seen by plugins under the name it always had.
        if own::drawn(&go_btn, "搜") && !g.is_null() {
            let over = st.hover_pt.is_some_and(|(x, y)| pt_in(&go_btn, x, y));
            draw_apple_icon(g, (go_btn.left + s(15, dpi)) as f32, (go_btn.top + s(16, dpi)) as f32, s(12, dpi) as f32, AppleIcon::Search, argb(if over { &th.accent } else { &th.text_secondary }, 255));
        }
        st.hits.push(HitBox { rect: go_btn, action: HitAction::TriggerSearch });
        if !st.search_hwnd.is_null() && GetWindowTextLengthW(st.search_hwnd) > 0 {
            let cross = rc(go_btn.left - s(22, dpi), go_btn.top, s(24, dpi), s(32, dpi));
            if own::drawn(&cross, "清空搜索框") && !g.is_null() {
                let over = st.hover_pt.is_some_and(|(x, y)| pt_in(&cross, x, y));
                draw_apple_icon(g, (cross.left + s(12, dpi)) as f32, (cross.top + s(16, dpi)) as f32, s(11, dpi) as f32, AppleIcon::Remove, argb(if over { &th.text_primary } else { &th.text_muted }, 255));
            }
            st.hits.push(HitBox { rect: cross, action: HitAction::ClearSearch });
            st.hints.push((cross, "清空搜索框".into()));
        }
    }
    drop(search_place);

    let arranging = st.arrange.on;
    // In groups, unless they are being moved about.
    let grouped = lay.nav_groups && !arranging;
    let mut ny = side_top + s(if arranging { 76 } else { 56 }, dpi);
    draw_text(
        dc,
        st.fonts[4],
        rc(side_x + s(18, dpi), ny, sidebar_w - s(28, dpi), s(16, dpi)),
        if grouped { "听歌发现" } else { "浏览" },
        colorref(&th.text_muted),
        DT_LEFT | DT_SINGLELINE,
    );
    ny += s(18, dpi);

    let tools = home::tool_items(&snap);
    let items = lay.sidebar_items.iter().filter(|i| (i.visible || arranging) && !(grouped && lx_contract::nav_group(&i.id) == "tools") && (i.id != "local" || tray::enabled(&snap, lists::LOCAL_PLUGIN))).map(|item| own::Nav {
        id: item.id.clone(),
        label: item.label.clone(),
        badge: String::new(),
        visible: item.visible,
        icon: own::Picture::Usual(nav_icon_for(&item.id)),
        // The library is all lists; one that has an entry below is shown there.
        on: match item.id.as_str() {
            "library" => st.page == "shelf" || st.page == "library" && !lists::local(&snap) && !(lay.show_sidebar_playlists && snap.playlists.iter().any(|l| l.id == snap.active_playlist_id && lists::beside(l))),
            "local" => st.page == "library" && lists::local(&snap),
            "discover" => ["charts", "songlist"].contains(&st.page.as_str()),
            id => st.page == id,
        },
        action: match item.id.as_str() {
            "library" => HitAction::SwitchPage("shelf".into()),
            "local" => HitAction::OpenPlaylist("local:all".into()),
            "discover" => HitAction::SwitchPage(st.found.into()),
            id => HitAction::SwitchPage(id.into()),
        },
    }).collect();
    let aside = own::inside(&["侧栏", "侧边栏"]);
    let enabled_plugins = snap.plugins.iter().filter(|p| p.enabled).count();
    let below = |id: &str, label: &str, icon, badge: String, action| own::Nav { id: id.into(), label: label.into(), badge, visible: true, icon: own::Picture::Usual(icon), on: st.page == id, action };
    let mut bottom_nav = vec![
        below("plugins", "插件中心", AppleIcon::Plugins, if snap.market.updates > 0 { language::say(&format!("{} 个更新", snap.market.updates)).into_owned() } else { enabled_plugins.to_string() }, HitAction::SwitchPage("plugins".into())),
        below("settings", "设置", AppleIcon::Settings, String::new(), HitAction::SwitchPage("settings".into())),
    ];
    if grouped && !tools.is_empty() {
        let on = tools.iter().any(|t| t.0 == st.page) || st.page == "sources";
        bottom_nav.insert(0, own::Nav { on, ..below("tools", "工具", AppleIcon::Tools, String::new(), HitAction::Later(PostAction::Tools)) });
    }
    if let Some(url) = &st.web_url {
        bottom_nav.push(below("", "打开网页", AppleIcon::Globe, String::new(), HitAction::OpenWebUrl(url.clone())));
    }
    let bottom_nav = own::nav("foot", bottom_nav, &st.page);
    let foot = side_h - s(14 + 34 * bottom_nav.len() as i32, dpi);
    let parts_h = parts::side_height(&mut kit::Pane::new(dc, g, st, &snap, rc(side_x, 0, sidebar_w, side_h)), &snap, sidebar_w - s(24, dpi));
    let bottom_util_y = foot - parts_h;
    let items = group_nav(own::nav("side", items, &st.page), grouped);
    let (nav_y, below_nav) = (ny, bottom_util_y - s(8, dpi));
    // Without the lists there is nothing to share the room with.
    let kept = if lay.show_sidebar_playlists { lay.lists_shift } else { 0 };
    let (nav_h, turned) = st.split.place(RECT { left: side_x, top: ny, right: side_x + sidebar_w, bottom: below_nav }, items.len(), kept, dpi);
    for item in items.into_iter().skip(turned) {
        if ny + s(30, dpi) > nav_y + nav_h {
            break;
        }
        let ir = rc(side_x + s(10, dpi), ny, sidebar_w - s(20, dpi), s(30, dpi));
        let item = match item {
            Entry::Item(item) => item,
            Entry::Head(name) => {
                draw_text(dc, st.fonts[4], rc(side_x + s(18, dpi), ny + s(8, dpi), sidebar_w - s(28, dpi), s(18, dpi)), name, colorref(&th.text_muted), DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                ny += s(32, dpi);
                continue;
            }
        };
        if !g.is_null() && item.on {
            gp_round_rect(g, ir, s(12, dpi) as f32, Some(sidebar_sel), None);
        }
        item.icon.draw(dc, g, st.fonts[4], ir.left + s(16, dpi), ir.top + s(15, dpi), s(13, dpi), argb(if item.on { &th.accent } else { tone::ink(&snap) }, if item.visible { 255 } else { 90 }));
        draw_text(
            dc,
            if item.on { st.fonts[2] } else { st.fonts[0] },
            rc(ir.left + s(34, dpi), ir.top, ir.right - ir.left - s(42, dpi), s(30, dpi)),
            &item.label,
            colorref(if item.visible { &th.text_primary } else { &th.text_muted }),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        if !item.id.is_empty() {
            st.arrange.spot(arrange::Grip::Nav(item.id.clone()), ir);
        }
        st.hits.push(HitBox { rect: ir, action: item.action });
        ny += s(32, dpi);
    }
    ny = nav_y + nav_h;

    st.list_region=RECT::default();
    st.side_region=if whole{RECT::default()}else{rc(side_x,0,sidebar_w,side_h)};
    st.split.head = RECT::default();
    parts::side(&mut kit::Pane::new(dc, g, st, &snap, rc(side_x, 0, sidebar_w, side_h)), &snap, rc(side_x + s(12, dpi), bottom_util_y - s(8, dpi), sidebar_w - s(24, dpi), parts_h));
    if lay.show_sidebar_playlists && ny + s(48, dpi) < bottom_util_y {
        ny += s(8, dpi);
        draw_text(
            dc,
            st.fonts[4],
            rc(side_x + s(18, dpi), ny, sidebar_w - s(76, dpi), s(18, dpi)),
            "我的歌单",
            colorref(&th.text_muted),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        let head = rc(side_x + s(10, dpi), ny - s(6, dpi), sidebar_w - s(52, dpi), s(28, dpi));
        st.split.head = head;
        st.hits.push(HitBox { rect: head, action: HitAction::Nothing });
        if st.split.holds() || st.popover == ActivePopover::None && st.hover_pt.is_some_and(|(x, y)| pt_in(&head, x, y)) {
            if !g.is_null() {
                gp_round_rect(g, rc(side_x + s(18, dpi), head.top, sidebar_w - s(36, dpi), s(2, dpi)), s(1, dpi) as f32, Some(argb(&th.accent, if st.split.holds() { 255 } else { 120 })), None);
            }
            if !st.split.holds() {
                st.hints.push((head, "上下拖动调整位置，双击恢复".into()));
            }
        }
        let new_pl_r = rc(side_x + sidebar_w - s(40, dpi), ny - s(4, dpi), s(24, dpi), s(24, dpi));
        if own::drawn(&new_pl_r, "+新建") && !g.is_null() {
            if st.hover_pt.is_some_and(|(x, y)| pt_in(&new_pl_r, x, y)) {
                gp_round_rect(g, new_pl_r, s(12, dpi) as f32, Some(sidebar_sel), None);
            }
            draw_apple_icon(g, (new_pl_r.left + s(12, dpi)) as f32, (new_pl_r.top + s(12, dpi)) as f32, s(11, dpi) as f32, AppleIcon::Plus, argb(&th.text_secondary, 255));
            st.hints.push((new_pl_r, "新建歌单".into()));
        }
        st.hits.push(HitBox { rect: new_pl_r, action: HitAction::CreateQuickPlaylist });
        ny += s(21, dpi);

        let lists = snap.playlists.iter().enumerate().filter(|(_, l)| lists::beside(l) && !own::hidden(&l.name)).collect::<Vec<_>>();
        // With their covers the lists need a little more room.
        let pictured = lay.list_covers;
        let tall = s(if pictured { 36 } else { 29 }, dpi);
        let row = tall - s(2, dpi);
        let visible=((bottom_util_y-s(7,dpi)-ny)/tall).max(0) as usize;
        st.list_offset=st.list_offset.min(lists.len().saturating_sub(visible));
        st.list_region=rc(side_x,ny,sidebar_w,bottom_util_y-ny);
        for (idx, pl) in lists.into_iter().skip(st.list_offset) {
            if ny + row > bottom_util_y - s(8, dpi) {
                break;
            }
            let ir = rc(side_x + s(10, dpi), ny, sidebar_w - s(20, dpi), row);
            let act = st.page == "library" && snap.active_playlist_id == pl.id;
            if !g.is_null() && act {
                gp_round_rect(g, ir, s(8, dpi) as f32, Some(sidebar_sel), None);
            }
            if pictured {
                let face = rc(ir.left + s(8, dpi), ir.top + (row - s(26, dpi)) / 2, s(26, dpi), s(26, dpi));
                tone::face(&mut kit::Pane::new(dc, g, st, &snap, ir), face, pl, idx + 1, 6);
            } else if !g.is_null() && pl.id == "native:favorites" {
                draw_apple_icon(g, (ir.left + s(18, dpi)) as f32, (ir.top + s(13, dpi)) as f32, s(14, dpi) as f32, AppleIcon::HeartFull, argb(&th.accent, 255));
            } else if !g.is_null() {
                draw_apple_art(
                    g,
                    dc,
                    st.fonts[4],
                    rc(ir.left + s(10, dpi), ir.top + s(5, dpi), s(16, dpi), s(16, dpi)),
                    idx + 1,
                    "",
                    s(4, dpi) as f32,
                );
            }
            let menu = pl.id.starts_with("native:");
            let right_pad = if menu { s(50, dpi) } else { s(34, dpi) };
            let text_at = s(if pictured { 42 } else { 32 }, dpi);
            let at = rc(ir.left + text_at, ir.top, ir.right - ir.left - text_at - right_pad, row);
            let flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE;
            if !lists::named_by_user(pl) {
                draw_text(dc, st.fonts[0], at, &pl.name, colorref(&th.text_secondary), flags);
            } else if own::drawn(&at, &pl.name) {
                draw_plain(dc, st.fonts[0], at, &pl.name, colorref(&th.text_secondary), flags);
            }
            draw_text(
                dc,
                st.fonts[4],
                rc(ir.right - right_pad, ir.top, s(24, dpi), row),
                &if pl.updating { "↻".to_string() } else { pl.count.to_string() },
                colorref(&th.text_muted),
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            );
            st.hits.push(HitBox {
                rect: ir,
                action: HitAction::OpenPlaylist(pl.id.clone()),
            });
            if menu {
                let del_r = rc(ir.right - s(22, dpi), ir.top + (row - s(20, dpi)) / 2, s(18, dpi), s(20, dpi));
                draw_text(dc, st.fonts[4], del_r, "⋯", colorref(&th.text_muted), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                st.hits.push(HitBox {
                    rect: del_r,
                    action: HitAction::ListMenu(pl.id.clone()),
                });
            }
            ny += tall;
        }
    }

    // Bottom Pinned Standalone Entries: 「插件中心」 + 「设置」
    if !g.is_null() {
        gp_round_rect(
            g,
            rc(side_x + s(14, dpi), foot - s(6, dpi), sidebar_w - s(28, dpi), 1),
            0.0,
            Some(hairline),
            None,
        );
    }
    for (i, item) in bottom_nav.into_iter().enumerate() {
        let ir = rc(
            side_x + s(10, dpi),
            foot + i as i32 * s(34, dpi),
            sidebar_w - s(20, dpi),
            s(30, dpi),
        );
        if !g.is_null() && item.on {
            gp_round_rect(g, ir, s(12, dpi) as f32, Some(sidebar_sel), None);
        }
        let col = if item.on { argb(&th.accent, 255) } else { argb(&th.text_secondary, 220) };
        item.icon.draw(dc, g, st.fonts[4], ir.left + s(16, dpi), ir.top + s(15, dpi), s(13, dpi), col);
        // A number is short, "2 updates" is not.
        let badge_w = (language::width(dc, st.fonts[4], &item.badge) + s(2, dpi)).clamp(s(26, dpi), sidebar_w / 2);
        draw_text(
            dc,
            if item.on { st.fonts[2] } else { st.fonts[0] },
            rc(ir.left + s(34, dpi), ir.top, ir.right - ir.left - s(40, dpi) - badge_w, s(30, dpi)),
            &item.label,
            colorref(&th.text_primary),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text(
            dc,
            st.fonts[4],
            rc(ir.right - s(8, dpi) - badge_w, ir.top, badge_w, s(30, dpi)),
            &item.badge,
            colorref(&th.text_muted),
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        );
        st.hits.push(HitBox { rect: ir, action: item.action });
    }
    drop(aside);

    if arranging {
        // Beside the search box, which keeps its place.
        let grip = rc(side_x + s(12, dpi), side_top + s(50, dpi), sidebar_w - s(24, dpi), s(20, dpi));
        gp_round_rect(g, grip, s(12, dpi) as f32, Some(argb(&th.text_primary, 20)), None);
        draw_text(dc, st.fonts[4], grip, "⠿ 拖动侧边栏", colorref(&th.text_secondary), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        st.arrange.spot(arrange::Grip::Side, grip);
        let edge = rc(if sidebar_right { side_x } else { side_x + sidebar_w - s(6, dpi) }, 0, s(6, dpi), side_h);
        gp_round_rect(g, edge, 0., Some(argb(&th.accent, 110)), None);
        st.arrange.spot(arrange::Grip::Edge, edge);
    }

    // === 2. Unified Player Transport Bar (Top Apple Style OR Bottom Classic LX Style!) ===
    // Beside the sidebar either way, which keeps its full height.
    let (tb_x, tb_y, tb_w) = (main_x, if transport_bottom { height - transport_h } else { 0 }, main_w);
    st.transport = rc(tb_x, tb_y, tb_w, transport_h);
    let plain = tinted && st.backdrop.plain();
    themes::ground(st, dc, g, st.transport, if plain { &th.bg_canvas } else { &th.bg_footer }, 150);
    if let Some(tone) = tone.as_ref().filter(|_| !transport_bottom) {
        tone::plate(st, dc, g, st.transport, &th.bg_canvas, tone);
    }
    if !g.is_null() && !(tinted && plain) {
        let border_y = if transport_bottom { tb_y } else { tb_y + transport_h - 1 };
        gp_round_rect(g, rc(tb_x, border_y, tb_w, 1), 0.0, Some(hairline), None);
    }

    let mut inner = rc(tb_x + s(14, dpi), tb_y, tb_w - s(28, dpi) - if transport_bottom { 0 } else { beside }, transport_h);
    if arranging {
        let grip = rc(tb_x + s(6, dpi), tb_y + s(10, dpi), s(20, dpi), transport_h - s(20, dpi));
        draw_text(dc, st.fonts[0], grip, "⠿", colorref(&th.text_muted), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
        st.arrange.spot(arrange::Grip::Bar, grip);
        inner.left += s(20, dpi);
    }
    parts::row(&mut kit::Pane::new(dc, g, st, &snap, inner), &snap, inner, &["left", "center", "right"]);

    // === 2.5 Main-Screen EQ & Sleep Timer / Play Queue Quick Bar ===
    let stage_y0 = if transport_bottom { 0 } else { transport_h };

    if show_subbar {
        let aby = stage_y0;
        themes::ground(st, dc, g, rc(main_x, aby, main_w, subbar_h), &th.bg_canvas, 0);
        if let Some(tone) = &tone {
            tone::plate(st, dc, g, rc(main_x, aby, main_w, subbar_h), &th.bg_canvas, tone);
        }
        let inner = rc(main_x + s(24, dpi), aby, main_w - s(48, dpi) - if transport_bottom { (beside - s(10, dpi)).max(0) } else { 0 }, subbar_h);
        parts::row(&mut kit::Pane::new(dc, g, st, &snap, inner), &snap, inner, &["quick-left", "quick-right"]);
    }

    // === 3. Main Content Stage ===
    let stage_top = stage_y0 + subbar_h + lead;
    let stage_bottom_limit = if transport_bottom { height - transport_h } else { height };
    let max_y = stage_bottom_limit - s(10, dpi);
    let pad = s(24, dpi);
    let cx = main_x + pad;
    let cy = stage_top + s(14, dpi);
    let cw = main_w - pad * 2;

    // Every page and list goes on where it was left.
    let place = match st.page.as_str() {
        "library" => format!("library {}", snap.active_playlist_id),
        "search" => format!("search {} {} {}", st.search_source, st.search_lists, st.last_query),
        "settings" => format!("settings {}", st.settings_tab),
        "lyrics" => String::new(),
        page => page.to_string(),
    };
    if st.places.0 != place {
        (st.scroll_y, st.glide) = (st.places.1.get(&place).copied().unwrap_or(0), None);
        st.places.0 = place;
    }
    st.still = !snap.options.animations;
    if let Some(tone) = &tone {
        // It begins right below the bars and goes away with the page.
        let top = stage_top - lead;
        let view = rc(main_x, top, main_w, stage_bottom_limit - top);
        tone::fade(st, dc, g, rc(main_x, top - st.scroll_y, main_w, s(300, dpi)), view, &th.bg_canvas, tone);
    }

    let place = own::on_page(&st.page.clone());
    let mut room = rc(cx, cy, cw, max_y - cy);
    own::strip(dc, g, st, &snap, &mut room);
    match st.page.as_str() {
        "home" => home::render(kit::Pane::new(dc, g, st, &snap, room), &snap),
        "search" => search::render(kit::Pane::new(dc, g, st, &snap, room), &snap),
        "songlist" => plaza::render(kit::Pane::new(dc, g, st, &snap, room), &snap),
        "charts" => home::charts(kit::Pane::new(dc, g, st, &snap, room), &snap),
        "shelf" => lists::shelf(kit::Pane::new(dc, g, st, &snap, room), &snap),
        "library" => lists::render(kit::Pane::new(dc, g, st, &snap, room), &snap),
        "lyrics" => stage::render(kit::Pane::new(dc, g, st, &snap, rc(main_x, stage_top - lead, main_w, stage_bottom_limit - stage_top + lead)), &snap),
        "downloads" => transfers::render(kit::Pane::new(dc, g, st, &snap, room), &snap),
        "sync" => sync::render(kit::Pane::new(dc, g, st, &snap, room), &snap),
        "accounts" => accounts::render(kit::Pane::new(dc, g, st, &snap, room), &snap),
        "recognize" => recognize::render(kit::Pane::new(dc, g, st, &snap, room), &snap),
        "sources" => sources::render(kit::Pane::new(dc, g, st, &snap, room), &snap),
        "effects" => effects::render(kit::Pane::new(dc, g, st, &snap, room), &snap),
        "plugins" => hub::render(kit::Pane::new(dc, g, st, &snap, rc(main_x, stage_top, main_w, max_y - stage_top)), &snap),
        page if page.starts_with("own:") => own::render(kit::Pane::new(dc, g, st, &snap, room), &snap),
        "settings" => settings::render(kit::Pane::new(dc, g, st, &snap, room), &snap),
        _ => home::render(kit::Pane::new(dc, g, st, &snap, room), &snap),
    }
    drop(place);

    if st.places.1.len() > 200 {
        st.places.1.clear();
    }
    st.places.1.insert(st.places.0.clone(), st.scroll_y);

    // What lies over the page stays below the buttons of the window.
    let over_top = if transport_bottom && !full && !sidebar_right { bar_h } else { stage_y0 };
    let stage_r = rc(main_x, over_top, main_w, stage_bottom_limit - over_top);
    if !full {
        if st.queue.open {
            queue::render(kit::Pane::new(dc, g, st, &snap, stage_r), &snap, stage_r);
        }
        parts::floating(&mut kit::Pane::new(dc, g, st, &snap, stage_r), &snap, width, height);
        let lift = if st.picked.active() && ["library", "search", "home"].contains(&st.page.as_str()) { s(picked::BAR, dpi) } else { 0 };
        jobs::render(&mut kit::Pane::new(dc, g, st, &snap, stage_r), &snap, stage_r, lift);
        if !st.arrange.on {
            let right = lay.sidebar_position == "right";
            way::handle(&mut kit::Pane::new(dc, g, st, &snap, stage_r), side_off, right, if right { main_x + main_w } else { main_x }, height);
        }
    }

    // === 3b. Notice, gone after a few seconds ===
    if st.notice.0 != snap.status_message {
        st.notice = (snap.status_message.clone(), std::time::Instant::now());
    }
    st.notice_until = None;
    // Pages show themselves that they load and what was found.
    let known = |m: &String| ["正在加载", "正在搜索", "已加载「", "找到「"].iter().any(|w| m.starts_with(w)) || panels::is(&st.popover) || st.page == "lyrics" && m.starts_with("歌词时间轴偏移");
    if let (Some(msg), since) = (st.notice.0.as_ref().filter(|m| !known(m) && !lx_contract::told_by_card(&snap.jobs, m)), &st.notice.1) {
        let warn = ["失败", "停用", "无法", "不支持", "错误"].iter().any(|w| msg.contains(w));
        let until = *since + std::time::Duration::from_secs(if warn { 9 } else { 5 });
        if std::time::Instant::now() < until {
            let msg = msg.clone();
            st.notice_until = Some(until);
            let old = SelectObject(dc, st.fonts[4] as HGDIOBJ);
            let text = wide(&msg);
            let mut size = SIZE::default();
            GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32 - 1, &mut size);
            SelectObject(dc, old);
            let w = (size.cx + s(44, dpi)).min(main_w - s(32, dpi));
            // Above the bar of chosen songs, never over it.
            let lift = if st.picked.active() && ["library", "search", "home"].contains(&st.page.as_str()) { s(picked::BAR, dpi) } else { 0 };
            let r = rc(main_x + (main_w - w) / 2, stage_bottom_limit - s(48, dpi) - lift, w, s(32, dpi));
            st.screen.holes.push(r);
            if !g.is_null() {
                gp_soft_shadow(g, r, s(16, dpi) as f32, dark);
                gp_round_rect(g, r, s(16, dpi) as f32, Some(if dark { argb_rgb(58, 58, 62, 250) } else { argb_rgb(255, 255, 255, 250) }), Some(hairline));
                if warn {
                    gp_circle(g, (r.left + s(16, dpi)) as f32, (r.top + r.bottom) as f32 / 2., s(3, dpi) as f32, argb(&th.accent, 255));
                }
            }
            let label = rc(r.left + s(if warn { 26 } else { 16 }, dpi), r.top, w - s(if warn { 38 } else { 32 }, dpi), r.bottom - r.top);
            draw_text(dc, st.fonts[4], label, &msg, colorref(&th.text_primary), DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
    }

    find::finish(hwnd, st);

    if arranging {
        arrange::finish(kit::Pane::new(dc, g, st, &snap, stage_r), &snap, stage_r);
    }

    // === 4. Popovers, Dropdown Menus & Online Import Modal ===
    render_popovers(
        dc,
        g,
        st,
        &snap,
        width,
        height,
        transport_bottom,
        rim_card,
        hairline,
    );
    own::finish(&mut st.hits);
    let light = st.page == "lyrics" && transport_bottom && !sidebar_right && stage::is_dark(&themes::seen(st, &snap));
    frame::draw(hwnd, g, if light { "#FFFFFF" } else { &th.text_primary }, dpi);
    if st.screen.place() {
        // The place of the picture was left out of this drawing.
        InvalidateRect(hwnd, null(), 0);
    }

    if !g.is_null() {
        GdipDeleteGraphics(g);
    }
}

unsafe fn place_dropdown_rect(
    anchor: RECT,
    pw: i32,
    ph: i32,
    win_w: i32,
    win_h: i32,
    prefer_above: bool,
    dpi: i32,
) -> RECT {
    let mut px = anchor.left;
    if px + pw > win_w - s(12, dpi) {
        px = (anchor.right - pw).max(s(12, dpi));
    }
    px = px.clamp(s(10, dpi), (win_w - pw - s(10, dpi)).max(s(10, dpi)));
    let below_y = anchor.bottom + s(6, dpi);
    let above_y = anchor.top - ph - s(6, dpi);
    let py = if prefer_above && above_y >= s(8, dpi) {
        above_y
    } else if below_y + ph > win_h - s(10, dpi) && above_y >= s(8, dpi) {
        above_y
    } else {
        below_y.max(s(8, dpi))
    };
    rc(px, py, pw, ph)
}

unsafe fn render_dropdown_menu(
    dc: HDC,
    g: *mut GpGraphics,
    st: &mut UiState,
    snap: &KernelSnapshot,
    win_w: i32,
    win_h: i32,
    prefer_above: bool,
    pw: i32,
    header: Option<&str>,
    items: &[(String, bool, HitAction)],
    footer: Option<(&str, HitAction)>,
    rim_card: u32,
    hairline: u32,
) {
    let dpi = st.dpi;
    let th = &snap.theme;
    let dark = th.dark;
    let hdr_h = if header.is_some() { s(24, dpi) } else { 0 };
    let ftr_h = if footer.is_some() { s(34, dpi) } else { 0 };
    let item_h = s(29, dpi);
    let ph = s(14, dpi) + hdr_h + (items.len() as i32) * item_h + ftr_h;
    let pr = place_dropdown_rect(st.popover_anchor, pw, ph, win_w, win_h, prefer_above, dpi);

    st.screen.holes.push(pr);
    if !g.is_null() {
        gp_soft_shadow(g, pr, s(14, dpi) as f32, dark);
        gp_round_rect(
            g,
            pr,
            s(14, dpi) as f32,
            Some(argb(&th.bg_surface, 253)),
            Some(rim_card),
        );
    }

    let mut cy = pr.top + s(7, dpi);
    if let Some(h_txt) = header {
        draw_text(
            dc,
            st.fonts[4],
            rc(pr.left + s(12, dpi), cy, pw - s(24, dpi), s(18, dpi)),
            h_txt,
            colorref(&th.text_muted),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        cy += hdr_h;
    }

    for (label, act, action) in items {
        // Looks like the entries of popup.rs.
        let ir = rc(pr.left + s(5, dpi), cy, pw - s(10, dpi), item_h);
        if !g.is_null() {
            if st.hover_pt.is_some_and(|(x, y)| pt_in(&ir, x, y)) {
                gp_round_rect(g, ir, s(8, dpi) as f32, Some(popup::shade(dark, if dark { 30 } else { 20 })), None);
            }
            if *act {
                popup::check(g, (ir.left + s(8, dpi)) as f32, (ir.top + ir.bottom) as f32 / 2., s(16, dpi) as f32, argb(&th.accent, 255));
            }
        }
        draw_text(
            dc,
            st.fonts[1],
            rc(ir.left + s(30, dpi), ir.top, ir.right - ir.left - s(38, dpi), item_h),
            label,
            colorref(&th.text_primary),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        st.hits.push(HitBox {
            rect: ir,
            action: action.clone(),
        });
        cy += item_h;
    }

    if let Some((f_txt, f_act)) = footer {
        if !g.is_null() {
            gp_round_rect(
                g,
                rc(pr.left + s(10, dpi), cy + s(3, dpi), pw - s(20, dpi), 1),
                0.0,
                Some(hairline),
                None,
            );
        }
        let fr = rc(pr.left + s(7, dpi), cy + s(7, dpi), pw - s(14, dpi), s(24, dpi));
        draw_text(
            dc,
            st.fonts[4],
            rc(fr.left + s(10, dpi), fr.top, fr.right - fr.left - s(16, dpi), s(24, dpi)),
            f_txt,
            colorref(&th.accent),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        st.hits.push(HitBox {
            rect: fr,
            action: f_act,
        });
    }
}

unsafe fn render_popovers(
    dc: HDC,
    g: *mut GpGraphics,
    st: &mut UiState,
    snap: &KernelSnapshot,
    win_w: i32,
    win_h: i32,
    transport_bottom: bool,
    rim_card: u32,
    hairline: u32,
) {
    let dpi = st.dpi;
    let th = &snap.theme;
    let lay = &snap.layout;
    let dark = th.dark;

    if st.popover != ActivePopover::OnlineImportModal && !st.url_hwnd.is_null() {
        ShowWindow(st.url_hwnd, SW_HIDE);
    }

    match st.popover {
        ActivePopover::None => {}
        ActivePopover::Key => key::card(&mut kit::Pane::new(dc, g, st, snap, rc(0, 0, win_w, win_h)), snap, transport_bottom),
        ActivePopover::LyricTime | ActivePopover::LyricLooks | ActivePopover::More => panels::card(&mut kit::Pane::new(dc, g, st, snap, rc(0, 0, win_w, win_h)), snap, transport_bottom),
        ActivePopover::SearchTips => {
            let side = s(lay.sidebar_width as i32, dpi);
            let left = if lay.sidebar_position == "right" { win_w - side } else { 0 };
            let entry = rc(left + s(12, dpi), s(13, dpi), side - s(24, dpi), s(32, dpi));
            search::tips(kit::Pane::new(dc, g, st, snap, rc(0, 0, win_w, win_h)), snap, entry);
        }
        ActivePopover::Mode | ActivePopover::SettingsMode => {
            let prefer_up = st.popover == ActivePopover::Mode && transport_bottom;
            let items: Vec<(String, bool, HitAction)> = snap
                .playback_modes
                .iter()
                .enumerate()
                .map(|(idx, lbl)| {
                    (
                        lbl.clone(),
                        snap.playback.active_mode_idx == idx,
                        HitAction::SetPlaybackMode(idx),
                    )
                })
                .collect();
            render_dropdown_menu(
                dc,
                g,
                st,
                snap,
                win_w,
                win_h,
                prefer_up,
                s(172, dpi),
                Some("播放模式"),
                &items,
                None,
                rim_card,
                hairline,
            );
        }
        ActivePopover::Speed | ActivePopover::SettingsSpeed => {
            let prefer_up = st.popover == ActivePopover::Speed && transport_bottom;
            let speeds: &[(u16, &str)] = &[
                (50, "0.50x 慢速"),
                (75, "0.75x 舒缓"),
                (100, "1.00x 原速"),
                (110, "1.10x 轻快"),
                (125, "1.25x 倍速"),
                (150, "1.50x 快速"),
                (175, "1.75x 高速"),
                (200, "2.00x 极速"),
            ];
            let items: Vec<(String, bool, HitAction)> = speeds
                .iter()
                .map(|&(sp, lbl)| {
                    (
                        lbl.to_string(),
                        snap.playback.speed_percent == sp,
                        HitAction::SetSpeed(sp),
                    )
                })
                .collect();
            render_dropdown_menu(
                dc,
                g,
                st,
                snap,
                win_w,
                win_h,
                prefer_up,
                s(164, dpi),
                Some("选择播放倍速"),
                &items,
                None,
                rim_card,
                hairline,
            );
        }
        ActivePopover::Quality | ActivePopover::SettingsQuality => {
            let prefer_up = st.popover == ActivePopover::Quality && transport_bottom;
            let cur_q = if snap.playback.preferred_quality == "flac24bit" {
                "hires"
            } else {
                snap.playback.preferred_quality.as_str()
            };
            let items: Vec<(String, bool, HitAction)> = QUALITY_OPTIONS
                .iter()
                .map(|&(code, _, full)| {
                    (
                        full.to_string(),
                        cur_q == code,
                        HitAction::SetPreferredQuality(code.to_string()),
                    )
                })
                .collect();
            let footer = if st.popover == ActivePopover::Quality {
                Some(("播放与音源 >", HitAction::SwitchPage("settings".into())))
            } else {
                None
            };
            render_dropdown_menu(
                dc,
                g,
                st,
                snap,
                win_w,
                win_h,
                prefer_up,
                s(216, dpi),
                Some("默认优先播放音质"),
                &items,
                footer,
                rim_card,
                hairline,
            );
        }
        ActivePopover::SleepTimer => {
            let cur_mins = snap
                .playback
                .sleep_timer_rem_sec
                .map(|s| (s + 59) / 60)
                .unwrap_or(0);
            let opts: &[(u32, &str)] = &[
                (0, "关闭定时停止"),
                (15, "15 分钟后暂停"),
                (30, "30 分钟后暂停"),
                (60, "60 分钟后暂停"),
                (90, "90 分钟后暂停"),
            ];
            let mut items: Vec<(String, bool, HitAction)> = opts
                .iter()
                .map(|&(m, lbl)| {
                    let act = (m == 0 && snap.playback.sleep_timer_rem_sec.is_none())
                        || (m > 0 && cur_mins > 0 && cur_mins.abs_diff(m) <= 5);
                    (lbl.to_string(), act, HitAction::SetSleepTimerMinutes(m))
                })
                .collect();
            items.push(("其他时间…".into(), false, HitAction::Later(PostAction::SleepTime)));
            let finish = snap.options.finish_song;
            items.push(("播完当前歌曲再停".into(), finish, HitAction::Run(tray::options(serde_json::json!({ "finish_song": !finish })))));
            render_dropdown_menu(
                dc,
                g,
                st,
                snap,
                win_w,
                win_h,
                false,
                s(176, dpi),
                Some("定时停止播放"),
                &items,
                None,
                rim_card,
                hairline,
            );
        }
        ActivePopover::SettingsSource => {
            let cur = if snap.playback.active_lx_source.is_empty() {
                "auto"
            } else {
                snap.playback.active_lx_source.as_str()
            };
            let mut items: Vec<(String, bool, HitAction)> = vec![(
                "按顺序使用全部音源".into(),
                cur == "auto",
                HitAction::SetActiveLxSource("auto".into()),
            )];
            for p in snap.plugins.iter() {
                if p.manifest.id.starts_with("user.source.")
                    && p.manifest.config.get("script_file").is_some()
                {
                    items.push((
                        p.manifest.name.clone(),
                        cur == p.manifest.id,
                        HitAction::SetActiveLxSource(p.manifest.id.clone()),
                    ));
                }
            }
            items.push((
                "只用公开的免费歌曲".into(),
                cur == "public",
                HitAction::SetActiveLxSource("public".into()),
            ));
            items.push((
                "从链接导入…".into(),
                false,
                HitAction::OpenOnlineImportModal,
            ));
            items.push((
                "从文件导入…".into(),
                false,
                HitAction::ImportLxSourcePicker,
            ));
            render_dropdown_menu(
                dc,
                g,
                st,
                snap,
                win_w,
                win_h,
                false,
                s(276, dpi),
                Some("音源"),
                &items,
                Some(("管理音源 >", HitAction::SwitchPage("sources".into()))),
                rim_card,
                hairline,
            );
        }
        ActivePopover::SettingsEngine | ActivePopover::SettingsVideo(_) => {
            let (group, title) = match st.popover {
                ActivePopover::SettingsVideo("video-player") => ("video-player", "选择视频播放器插件"),
                ActivePopover::SettingsVideo(_) => ("video-engine", "选择视频引擎插件"),
                _ => ("audio-engine", "选择默认播放引擎插件"),
            };
            let items: Vec<(String, bool, HitAction)> = snap
                .plugins
                .iter()
                .filter(|p| p.manifest.group.id() == group)
                .map(|p| {
                    (
                        p.manifest.name.clone(),
                        p.active,
                        HitAction::ActivatePlugin(p.manifest.id.clone()),
                    )
                })
                .collect();
            render_dropdown_menu(
                dc,
                g,
                st,
                snap,
                win_w,
                win_h,
                false,
                s(260, dpi),
                Some(title),
                &items,
                None,
                rim_card,
                hairline,
            );
        }
        ActivePopover::SettingsDevice => {
            let devs = if snap.audio_devices.is_empty() {
                vec![snap.playback.active_device.clone()]
            } else {
                snap.audio_devices.to_vec()
            };
            let items: Vec<(String, bool, HitAction)> = devs
                .into_iter()
                .take(8)
                .map(|d| {
                    let act = d == snap.playback.active_device && snap.playback.browser.is_none();
                    (d.clone(), act, HitAction::SetAudioDevice(d))
                })
                .collect();
            // The sound went to a phone or another browser: this brings it back.
            let items = if snap.playback.browser.is_some() {
                vec![("现在由网页或手机出声".into(), true, HitAction::ClosePopover), ("改成这台电脑出声".into(), false, HitAction::ActivatePlugin("audio.rust-native".into()))]
            } else {
                items
            };
            render_dropdown_menu(
                dc,
                g,
                st,
                snap,
                win_w,
                win_h,
                false,
                s(280, dpi),
                Some("声音从哪里放出来"),
                &items,
                None,
                rim_card,
                hairline,
            );
        }
        ActivePopover::OnlineImportModal => {
            // Translucent dark backdrop
            if !g.is_null() {
                gp_round_rect(
                    g,
                    rc(0, 0, win_w, win_h),
                    0.0,
                    Some(argb_rgb(0, 0, 0, if dark { 145 } else { 95 })),
                    None,
                );
            }
            let mw = s(520, dpi).min(win_w - s(40, dpi));
            let mh = s(206, dpi);
            let mx = (win_w - mw) / 2;
            let my = (win_h - mh) / 2;
            let mr = rc(mx, my, mw, mh);
            st.screen.area = None;
            // Swallow clicks inside modal card so clicking background doesn't accidentally dismiss when clicking text
            st.hits.push(HitBox {
                rect: rc(0, 0, win_w, win_h),
                action: HitAction::ClosePopover,
            });
            st.hits.push(HitBox {
                rect: mr,
                action: HitAction::OpenOnlineImportModal,
            });
            if !g.is_null() {
                gp_soft_shadow(g, mr, s(16, dpi) as f32, dark);
                gp_round_rect(
                    g,
                    mr,
                    s(16, dpi) as f32,
                    Some(argb(&th.bg_surface, 255)),
                    Some(rim_card),
                );
            }
            draw_text(
                dc,
                st.fonts[5],
                rc(mx + s(22, dpi), my + s(18, dpi), mw - s(44, dpi), s(24, dpi)),
                "从链接导入音源",
                colorref(&th.text_primary),
                DT_LEFT | DT_SINGLELINE,
            );
            draw_text(
                dc,
                st.fonts[1],
                rc(mx + s(22, dpi), my + s(46, dpi), mw - s(44, dpi), s(36, dpi)),
                "粘贴落雪音源脚本（.js）的地址，最大 9 MB：",
                colorref(&th.text_secondary),
                DT_LEFT | DT_WORDBREAK,
            );
            let inp_r = rc(mx + s(22, dpi), my + s(90, dpi), mw - s(44, dpi), s(36, dpi));
            if !g.is_null() {
                gp_round_rect(
                    g,
                    inp_r,
                    s(12, dpi) as f32,
                    Some(argb(&field_color(th), 255)),
                    None,
                );
            }
            if !st.url_hwnd.is_null() {
                MoveWindow(
                    st.url_hwnd,
                    inp_r.left + s(12, dpi),
                    inp_r.top + s(8, dpi),
                    (inp_r.right - inp_r.left) - s(24, dpi),
                    s(20, dpi),
                    1,
                );
                ShowWindow(st.url_hwnd, SW_SHOW);
            } else {
                draw_text(
                    dc,
                    st.fonts[0],
                    rc(inp_r.left + s(12, dpi), inp_r.top, inp_r.right - inp_r.left - s(24, dpi), s(36, dpi)),
                    "https://example.com/lx-custom-source.js",
                    colorref(&th.text_muted),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }

            let paste_r = rc(mx + s(22, dpi), my + mh - s(48, dpi), s(112, dpi), s(30, dpi));
            let local_r = rc(paste_r.right + s(8, dpi), my + mh - s(48, dpi), s(112, dpi), s(30, dpi));
            let cancel_r = rc(mx + mw - s(194, dpi), my + mh - s(48, dpi), s(76, dpi), s(30, dpi));
            let ok_r = rc(mx + mw - s(110, dpi), my + mh - s(48, dpi), s(88, dpi), s(30, dpi));

            if !g.is_null() {
                gp_round_rect(g, paste_r, s(16, dpi) as f32, Some(argb(&th.text_primary, 20)), None);
                gp_round_rect(g, local_r, s(16, dpi) as f32, Some(argb(&th.text_primary, 20)), None);
                gp_round_rect(g, cancel_r, s(16, dpi) as f32, Some(argb(&th.text_primary, 20)), None);
                gp_round_rect(g, ok_r, s(16, dpi) as f32, Some(argb(&th.accent, 255)), None);
            }
            draw_text(dc, st.fonts[4], paste_r, "粘贴", colorref(&th.text_primary), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            draw_text(dc, st.fonts[4], local_r, "选择文件…", colorref(&th.text_secondary), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            draw_text(dc, st.fonts[4], cancel_r, "取消", colorref(&th.text_secondary), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            draw_text(dc, st.fonts[4], ok_r, "导入", colorref(&th.accent_text), DT_CENTER | DT_VCENTER | DT_SINGLELINE);

            st.hits.push(HitBox { rect: paste_r, action: HitAction::PasteClipboardToUrl });
            st.hits.push(HitBox { rect: local_r, action: HitAction::ImportLxSourcePicker });
            st.hits.push(HitBox { rect: cancel_r, action: HitAction::ClosePopover });
            st.hits.push(HitBox { rect: ok_r, action: HitAction::SubmitOnlineLxSource });
        }
        ActivePopover::Layout => {
            let pw = s(324, dpi);
            let item_count = lay.sidebar_items.len() as i32;
            let ph = s(308, dpi) + item_count * s(27, dpi);
            let pr = place_dropdown_rect(
                st.popover_anchor,
                pw,
                ph,
                win_w,
                win_h,
                transport_bottom,
                dpi,
            );
            if !g.is_null() {
                gp_soft_shadow(g, pr, s(14, dpi) as f32, dark);
                gp_round_rect(g, pr, s(16, dpi) as f32, Some(argb(&th.bg_surface, 252)), Some(rim_card));
            }
            draw_text(
                dc,
                st.fonts[2],
                rc(pr.left + s(14, dpi), pr.top + s(12, dpi), pw - s(28, dpi), s(20, dpi)),
                "布局",
                colorref(&th.text_primary),
                DT_LEFT | DT_SINGLELINE,
            );

            let rows: [(&str, &str, HitAction); 7] = [
                (
                    "播放栏位置",
                    if lay.transport_position == "bottom" { "底部" } else { "顶部" },
                    HitAction::SetTransportPos(if lay.transport_position == "bottom" { "top".into() } else { "bottom".into() }),
                ),
                (
                    "侧边栏位置",
                    if lay.sidebar_position == "right" { "右侧" } else { "左侧" },
                    HitAction::SetSidebarPos(if lay.sidebar_position == "right" { "left".into() } else { "right".into() }),
                ),
                (
                    "侧边栏宽度",
                    if lay.sidebar_width <= 205 { "窄" } else if lay.sidebar_width >= 255 { "宽" } else { "标准" },
                    HitAction::CycleSidebarWidth(lay.sidebar_width),
                ),
                (
                    "侧边栏歌单",
                    if lay.show_sidebar_playlists { "已显示" } else { "已隐藏" },
                    HitAction::ToggleSidebarPlaylists(!lay.show_sidebar_playlists),
                ),
                (
                    "音效快捷栏",
                    if lay.show_audio_bar { "已显示" } else { "已隐藏" },
                    HitAction::ToggleAudioBar(!lay.show_audio_bar),
                ),
                (
                    "主页排行榜",
                    if lay.show_charts_shelf { "已显示" } else { "已隐藏" },
                    HitAction::ToggleChartsShelf(!lay.show_charts_shelf),
                ),
                (
                    "歌曲行高",
                    match lay.density.as_str() {
                        "compact" => "紧凑",
                        "relaxed" => "宽松",
                        _ => "标准",
                    },
                    HitAction::CycleDensity(lay.density.clone()),
                ),
            ];

            let mut ry = pr.top + s(38, dpi);
            for (label, val, act) in rows {
                draw_text(
                    dc,
                    st.fonts[1],
                    rc(pr.left + s(14, dpi), ry, s(170, dpi), s(25, dpi)),
                    label,
                    colorref(&th.text_secondary),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
                let br = rc(pr.right - s(114, dpi), ry + s(1, dpi), s(100, dpi), s(23, dpi));
                if !g.is_null() {
                    gp_round_rect(g, br, s(12, dpi) as f32, Some(argb(&th.text_primary, 20)), None);
                }
                draw_text(dc, st.fonts[4], br, val, colorref(&th.text_primary), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                st.hits.push(HitBox { rect: br, action: act });
                ry += s(29, dpi);
            }

            if !g.is_null() {
                gp_round_rect(g, rc(pr.left + s(14, dpi), ry + s(3, dpi), pw - s(28, dpi), 1), 0.0, Some(hairline), None);
            }
            ry += s(9, dpi);
            draw_text(
                dc,
                st.fonts[4],
                rc(pr.left + s(14, dpi), ry, pw - s(28, dpi), s(18, dpi)),
                "侧边栏菜单",
                colorref(&th.text_muted),
                DT_LEFT | DT_SINGLELINE,
            );
            ry += s(21, dpi);

            for item in &lay.sidebar_items {
                draw_text(
                    dc,
                    st.fonts[1],
                    rc(pr.left + s(16, dpi), ry, s(160, dpi), s(24, dpi)),
                    &item.label,
                    colorref(if item.visible { &th.text_primary } else { &th.text_muted }),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
                let up_r = rc(pr.right - s(94, dpi), ry + s(1, dpi), s(26, dpi), s(22, dpi));
                if !g.is_null() {
                    gp_round_rect(g, up_r, s(12, dpi) as f32, Some(argb(&th.text_primary, 20)), None);
                }
                draw_text(dc, st.fonts[4], up_r, "↑", colorref(&th.text_secondary), DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                st.hits.push(HitBox {
                    rect: up_r,
                    action: HitAction::MoveSidebarItemUp(item.id.clone()),
                });

                let vis_r = rc(pr.right - s(62, dpi), ry + s(1, dpi), s(48, dpi), s(22, dpi));
                if !g.is_null() {
                    gp_round_rect(
                        g,
                        vis_r,
                        s(11, dpi) as f32,
                        Some(if item.visible { argb(&th.accent_soft, 255) } else { argb(&th.text_primary, 20) }),
                        None,
                    );
                }
                draw_text(
                    dc,
                    st.fonts[4],
                    vis_r,
                    if item.visible { "显示" } else { "隐藏" },
                    colorref(if item.visible { &th.accent } else { &th.text_muted }),
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                st.hits.push(HitBox {
                    rect: vis_r,
                    action: HitAction::ToggleSidebarItem(item.id.clone()),
                });
                ry += s(27, dpi);
            }

            let edit_lay = rc(pr.left + s(14, dpi), pr.bottom - s(33, dpi), pw - s(28, dpi), s(24, dpi));
            if !g.is_null() {
                gp_round_rect(g, edit_lay, s(12, dpi) as f32, Some(argb(&th.accent, 255)), None);
            }
            draw_text(
                dc,
                st.fonts[4],
                edit_lay,
                "编辑布局文件",
                colorref(&th.accent_text),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            let active_lay_id = snap
                .plugins
                .iter()
                .find(|p| p.manifest.group.id() == "layout" && p.active)
                .map(|p| p.manifest.id.clone())
                .unwrap_or_else(|| "layout.cover".into());
            st.hits.push(HitBox {
                rect: edit_lay,
                action: HitAction::EditAnyPlugin(active_lay_id),
            });
        }
    }
}

unsafe fn save_window_bmp(hwnd: HWND, path: &Path) -> Result<(), String> {
    let mut rect = RECT::default();
    GetClientRect(hwnd, &mut rect);
    let w = (rect.right - rect.left).max(1);
    let h = (rect.bottom - rect.top).max(1);

    let hdc = GetDC(hwnd);
    let mem_dc = CreateCompatibleDC(hdc);

    let mut bmi: BITMAPINFO = std::mem::zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w;
    bmi.bmiHeader.biHeight = -h;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;

    let mut bits: *mut std::ffi::c_void = null_mut();
    let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    let old = SelectObject(mem_dc, dib as HGDIOBJ);

    STATE.with(|cell| {
        if let std::result::Result::Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                render_frame(hwnd, mem_dc, w, h, st);
            }
        }
    });

    let stride = (w as usize) * 4;
    let img_size = stride * (h as usize);
    let pixel_slice = std::slice::from_raw_parts(bits as *const u8, img_size);

    let file_size = (14 + 40 + img_size) as u32;
    let mut header = Vec::with_capacity(54);
    header.extend_from_slice(b"BM");
    header.extend_from_slice(&file_size.to_le_bytes());
    header.extend_from_slice(&0u32.to_le_bytes());
    header.extend_from_slice(&54u32.to_le_bytes());
    header.extend_from_slice(&40u32.to_le_bytes());
    header.extend_from_slice(&(w as i32).to_le_bytes());
    header.extend_from_slice(&(h as i32).to_le_bytes());
    header.extend_from_slice(&1u16.to_le_bytes());
    header.extend_from_slice(&32u16.to_le_bytes());
    header.extend_from_slice(&0u32.to_le_bytes());
    header.extend_from_slice(&(img_size as u32).to_le_bytes());
    header.extend_from_slice(&2835i32.to_le_bytes());
    header.extend_from_slice(&2835i32.to_le_bytes());
    header.extend_from_slice(&0u32.to_le_bytes());
    header.extend_from_slice(&0u32.to_le_bytes());

    let mut f = File::create(path).map_err(|e| e.to_string())?;
    f.write_all(&header).map_err(|e| e.to_string())?;
    for row in (0..h as usize).rev() {
        let start = row * stride;
        f.write_all(&pixel_slice[start..start + stride])
            .map_err(|e| e.to_string())?;
    }

    SelectObject(mem_dc, old);
    DeleteObject(dib as HGDIOBJ);
    DeleteDC(mem_dc);
    ReleaseDC(hwnd, hdc);
    std::result::Result::Ok(())
}

/// Spawn an external editor or shell dialog OUTSIDE any `STATE` RefCell borrow.
fn run_post_action(hwnd: HWND, action: PostAction) {
    match action {
        PostAction::TypeSearch => unsafe {
            let edit = STATE.with(|c| c.try_borrow().ok()?.as_ref().map(|st| st.search_hwnd));
            windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(edit.unwrap_or(hwnd));
        },
        PostAction::Own(what) => unsafe { own::run(hwnd, *what) },
        PostAction::RecordKey(scope, action) => unsafe { hotkeys::record(hwnd, scope, action) },
        PostAction::SleepTime => unsafe { settings::sleep_time(hwnd) },
        PostAction::AddCookie => unsafe { accounts::add_cookie(hwnd) },
        PostAction::SyncPort => unsafe { sync::port(hwnd) },
        PostAction::SyncName => unsafe { sync::rename(hwnd) },
        PostAction::SyncPick(kind) => unsafe { sync::pick(hwnd, kind) },
        PostAction::SyncPicture => unsafe { sync::picture(hwnd) },
        PostAction::SyncRelay => unsafe { sync::relay(hwnd) },
        PostAction::SyncConnect(code_only) => unsafe { sync::connect(hwnd, code_only) },
        PostAction::EditDislikes => unsafe { sync::dislikes(hwnd) },
        PostAction::Confirm(question) => unsafe { question.ask(hwnd) },
        PostAction::AcrcloudForm => unsafe { recognize::settings(hwnd) },
        PostAction::CopyText(text) => unsafe {
            if tray::copy(hwnd, &text) {
                if let Some(k) = tray::kernel() { k.lock().unwrap().set_notice(if text.starts_with("lxmusic://sync/") { "链接已复制，请只发给自己的设备".into() } else { format!("已复制「{text}」") }); }
                InvalidateRect(hwnd, null(), 0);
            }
        },
        PostAction::PickEffectFolder => unsafe {
            if let Some(path) = kit::pick_folder(hwnd, "选择包含 VST3 插件的文件夹") {
                tray::run(hwnd, KernelCommand::Vst3 { action: lx_contract::EffectAction::AddFolder { path } });
            }
        },
        PostAction::FilterEffects(clear) => unsafe { effects::look_for(hwnd, clear) },
        PostAction::SaveSound(room) => unsafe { sound::save(hwnd, room) },
        PostAction::SoundMenu(room) => unsafe { sound::menu(hwnd, room) },
        PostAction::LyricColor(key) => unsafe { settings::color(hwnd, key) },
        PostAction::LyricCode(key) => unsafe { settings::code(hwnd, key) },
        PostAction::LyricFont => unsafe { settings::font(hwnd, true) },
        PostAction::PlayerFont => unsafe { settings::font(hwnd, false) },
        PostAction::FontFile(lyric) => unsafe { settings::font_file(hwnd, lyric) },
        PostAction::CloudForm => unsafe { sync::cloud(hwnd) },
        PostAction::CloudMenu => unsafe { sync::cloud_menu(hwnd) },
        PostAction::DavFolder => unsafe {
            if let Some(cmd) = dav::prompt(hwnd) { tray::run(hwnd, cmd); }
        },
        PostAction::OpenInEditor(path) => {
            let _ = std::process::Command::new("notepad.exe").arg(&path).spawn();
        }
        PostAction::OpenFolder(dir) => {
            let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
        }
        PostAction::WebViewAgain => unsafe { embedded::try_again(hwnd) },
        PostAction::OpenUrl(url) => {
            // Not through `cmd`, which would run what follows an `&` in the address.
            if url.starts_with("https://") || url.starts_with("http://") {
                let _ = std::process::Command::new("rundll32.exe").args(["url.dll,FileProtocolHandler", &url]).spawn();
            } else if url == instance::DEFAULTS {
                let _ = std::process::Command::new("explorer.exe").arg(&url).spawn();
            }
        }
        PostAction::ImportLxOnline(url) => unsafe {
            tray::run(hwnd, KernelCommand::ImportLxSourceOnline { url });
        },
        PostAction::SourceImport => unsafe { sources::import(hwnd) },
        PostAction::AddMusic => unsafe { home::add_menu(hwnd) },
        PostAction::PluginMenu(id) => unsafe { hub::menu(hwnd, &id) },
        PostAction::PlazaMenu(choice) => unsafe { plaza::menu(hwnd, choice) },
        PostAction::SearchMenu => unsafe { search::menu(hwnd) },
        PostAction::AllowProgram(id) => unsafe { hub::allow(hwnd, &id) },
        PostAction::PluginLog(id) => unsafe { hub::log(hwnd, &id) },
        PostAction::NewPlugin(group) if lx_contract::has_starters(&group) => unsafe { hub::starters(hwnd, &group) },
        PostAction::NewPlugin(group) => unsafe { hub::create(hwnd, &group, "") },
        PostAction::NewPluginFrom(group, starter) => unsafe { hub::create(hwnd, &group, &starter) },
        PostAction::NewCategory(plugin) => unsafe { hub::new_category(hwnd, plugin) },
        PostAction::CategoryMenu(id) => unsafe { hub::category_menu(hwnd, &id) },
        PostAction::RenameCategory(id) => unsafe { hub::rename_category(hwnd, id) },
        PostAction::PickPlugins(id) => unsafe { hub::picking(hwnd, &id) },
        PostAction::PluginGuide => unsafe { hub::guide(hwnd) },
        PostAction::Back => unsafe { way::back(hwnd) },
        PostAction::Locate => unsafe { way::locate(hwnd) },
        PostAction::Market(what) => unsafe { market::act(hwnd, what) },
        PostAction::LayoutPresets => unsafe { arrange::presets(hwnd) },
        PostAction::SaveLayout => unsafe { arrange::save(hwnd) },
        PostAction::PartMenu(grip) => unsafe { arrange::menu(hwnd, grip) },
        PostAction::RenameNav(id) => unsafe { arrange::rename(hwnd, &id) },
        PostAction::Relocate(id) => unsafe { picked::relocate(hwnd, id) },
        PostAction::StageMenu => unsafe { stage::menu(hwnd) },
        PostAction::LyricTime => unsafe { stage::type_time(hwnd) },
        PostAction::LyricStep => unsafe { stage::type_step(hwnd) },
        PostAction::LyricSteps => unsafe { stage::step_menu(hwnd) },
        PostAction::LyricImport => unsafe { finder::import(hwnd) },
        PostAction::LyricCopy => unsafe { stage::copy(hwnd) },
        PostAction::Panel(what) => unsafe { panels::open(hwnd, what) },
        PostAction::PlayFrom(ms) => STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() { play_from(st, ms) }),
        PostAction::Settings(tab) => {
            STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() {
                (st.page, st.settings_tab, st.scroll_y, st.popover) = ("settings".into(), tab, 0, ActivePopover::None);
                st.settings_find.clear();
            });
            unsafe { InvalidateRect(hwnd, null(), 0) };
        }
        PostAction::SingVoice => {
            STATE.with(|c| c.borrow_mut().as_mut().map(sing::voice));
            unsafe { InvalidateRect(hwnd, null(), 0) };
        }
        PostAction::LyricWords => unsafe { finder::words(hwnd) },
        PostAction::LyricFile => unsafe { finder::import(hwnd) },
        PostAction::TrackMenu => unsafe {
            if let Some((x, y)) = STATE.with(|c| c.borrow().as_ref().and_then(|st| st.hover_pt)) {
                tray::track_menu(hwnd, x, y);
            }
        },
        PostAction::Key => unsafe { key::open(hwnd) },
        PostAction::Film => unsafe { video::from_bar(hwnd) },
        PostAction::FirstFilm => unsafe { video::first(hwnd) },
        PostAction::VideoMenu => unsafe { video::menu(hwnd) },
        PostAction::FullScreen => unsafe { video::toggle_full(hwnd) },
        PostAction::SourceMenu(id) => unsafe { sources::menu(hwnd, &id) },
        PostAction::SourceAddress(id) => unsafe { sources::address(hwnd, &id) },
        PostAction::SourceTest(id) => unsafe { sources::test(hwnd, id) },
        PostAction::SourceExport(id) => unsafe { sources::export(hwnd, id) },
        PostAction::SourceReport => unsafe { sources::report(hwnd) },
        PostAction::PickLxSourceJs => {
            if let Some(path) = unsafe {
                pick_single_file(
                    hwnd,
                    "选择落雪音乐自定义音源脚本 (.js)",
                    "落雪音源脚本 (*.js)\0*.js\0所有文件 (*.*)\0*.*\0\0",
                    false,
                    "js",
                )
            } {
                STATE.with(|cell| {
                    if let std::result::Result::Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let _ = st
                                .kernel
                                .lock()
                                .unwrap()
                                .execute(KernelCommand::ImportLxSourceScript { path });
                            st.page = "sources".into();
                            st.scroll_y = 0;
                        }
                    }
                });
                unsafe { InvalidateRect(hwnd, null(), 0); }
            }
        }
        PostAction::Find(to) => unsafe { find::open(hwnd, to, false) },
        PostAction::FindAll(to) => unsafe { find::open(hwnd, to, true) },
        PostAction::NewList => unsafe { lists::edit(hwnd) },
        PostAction::ListMenu(id) => unsafe { lists::menu(hwnd, &id) },
        PostAction::RenameList(id, old) => unsafe { lists::rename(hwnd, id, &old) },
        PostAction::ExportList(id, name) => unsafe { lists::export(hwnd, id, &name) },
        PostAction::AddFiles(list_id) => unsafe {
            let paths = lists::files(hwnd, "添加本地歌曲，可多选");
            if !paths.is_empty() {
                tray::run(hwnd, KernelCommand::Lists { action: lx_contract::ListsAction::AddFiles { list_id, paths } });
            }
        },
        PostAction::Collect => unsafe { picked::collect(hwnd) },
        PostAction::NewListOf(ids, take) => unsafe { picked::new_list(hwnd, ids, take) },
        PostAction::PlaceSongs(ids) => unsafe { picked::place(hwnd, ids) },
        PostAction::RemoveSongs(list, ids) => unsafe { picked::remove_songs(hwnd, &list, ids); },
        PostAction::PickSongs(ids) => unsafe { picked::pick(hwnd, ids) },
        PostAction::Picked(op) => unsafe { picked::act(hwnd, op) },
        PostAction::DownloadMenu => unsafe { transfers::page_menu(hwnd) },
        PostAction::RecordPlace => unsafe { settings::record_place(hwnd) },
        PostAction::RecordMenu => unsafe { settings::record_menu(hwnd) },
        PostAction::VoiceMenu => unsafe { sing::voice_menu(hwnd) },
        PostAction::SingSizes => unsafe { sing::sizes(hwnd) },
        PostAction::MicMenu => unsafe { settings::mic_menu(hwnd) },
        PostAction::RecordFormat => unsafe { transfers::pick_record_format(hwnd) },
        PostAction::DownloadPlace => unsafe { transfers::pick_place(hwnd) },
        PostAction::ThemeName => unsafe { themes::rename(hwnd) },
        PostAction::ThemePicture => unsafe { themes::pick_picture(hwnd) },
        PostAction::ThemeRemove => unsafe { themes::remove(hwnd) },
        PostAction::Proxy => unsafe { settings::proxy(hwnd) },
        PostAction::SongIndex => unsafe { settings::song_index(hwnd) },
        PostAction::ApiPort => unsafe { settings::api_port(hwnd) },
        PostAction::InstallMpv(then_use) => unsafe { settings::install_mpv(hwnd, then_use) },
        PostAction::MpvPath => unsafe { settings::mpv_path(hwnd) },
        PostAction::MpvArgs => unsafe { settings::mpv_args(hwnd) },
        PostAction::DownloadName => unsafe { transfers::pick_name(hwnd) },
        PostAction::DownloadFormat => unsafe { transfers::pick_format(hwnd) },
        PostAction::DownloadAs(ids) => unsafe { transfers::pick_quality(hwnd, ids) },
        PostAction::ConvertFiles => unsafe { transfers::convert_files(hwnd) },
        PostAction::ConvertTrack(id) => unsafe { transfers::convert_track(hwnd, id) },
        PostAction::Reveal(path) => transfers::reveal(&path),
        PostAction::LibraryMenu => unsafe { lists::library_menu(hwnd) },
        PostAction::Tools => unsafe { home::tools(hwnd) },
        PostAction::OpenListLink => unsafe { plaza::open_link(hwnd) },
        PostAction::AddSongs(ids) => unsafe { picked::add_to(hwnd, ids) },
        PostAction::PickLocalAudio => {
            let paths=unsafe{lists::files(hwnd, "导入本地音乐，可多选")};
            if !paths.is_empty(){
                unsafe{tray::run(hwnd,KernelCommand::ImportLocalPaths{paths,play:false});}
                STATE.with(|cell|if let Some(st)=cell.borrow_mut().as_mut(){st.page="library".into();st.scroll_y=0;});
            }
        }
        PostAction::ExportLrc => {
            if let Some(target_path) = unsafe {
                pick_single_file(
                    hwnd,
                    "导出 LRC 歌词文件",
                    "LRC 歌词 (*.lrc)\0*.lrc\0\0",
                    true,
                    "lrc",
                )
            } {
                STATE.with(|cell| {
                    if let std::result::Result::Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let _ = st
                                .kernel
                                .lock()
                                .unwrap()
                                .execute(KernelCommand::ExportCurrentLrc { target_path });
                        }
                    }
                });
                unsafe { InvalidateRect(hwnd, null(), 0); }
            }
        }
        PostAction::ExportBackup => unsafe { settings::save_lists(hwnd) },
        PostAction::SaveSettings => unsafe { settings::save_settings(hwnd) },
        PostAction::MoveIn => unsafe { settings::move_in(hwnd) },
        PostAction::ImportBackup => {
            let filter = "备份文件 (*.lxmc;*.json)\0*.lxmc;*.json\0所有文件 (*.*)\0*.*\0\0";
            if let Some(path) = unsafe { pick_single_file(hwnd, "导入歌单或设置", filter, false, "lxmc") } {
                unsafe { tray::run(hwnd, KernelCommand::Moving { action: lx_contract::MovingAction::File { path } }) };
            }
        }
    }
}

/// The line one scrolled to, or asked for: from there on, also when nothing played.
fn play_from(st: &mut UiState, ms: u64) {
    let mut k = st.kernel.lock().unwrap();
    let playing = k.snapshot("Windows").playback.playing;
    stage::play_line(ms, playing, |cmd| k.execute(cmd).is_ok());
    drop(k);
    st.stage.follow();
}

/// Runs a command and, when it worked, shows the page of its result.
unsafe fn run_on(st: &mut UiState, cmd: KernelCommand, page: &'static str) {
    let result = st.kernel.lock().unwrap().execute(cmd);
    if let Err(e) = result {
        st.kernel.lock().unwrap().set_notice(e);
        return;
    }
    if page == "search" {
        let snap = st.kernel.lock().unwrap().snapshot("");
        st.last_query = snap.last_search_query;
        st.search_source = snap.last_search_source;
        st.search_lists = snap.search_lists_mode;
        if !st.search_hwnd.is_null() {
            SetWindowTextW(st.search_hwnd, wide(&st.last_query).as_ptr());
        }
    }
    st.page = page.into();
    st.prev_page = page.into();
    st.scroll_y = 0;
}

unsafe fn pick_single_file(hwnd: HWND, title: &str, filter_with_nuls: &str, is_save: bool, def_ext: &str) -> Option<String> {
    pick_file_named(hwnd, title, filter_with_nuls, is_save, def_ext, "")
}
unsafe fn pick_file_named(hwnd: HWND, title: &str, filter_with_nuls: &str, is_save: bool, def_ext: &str, name: &str) -> Option<String> {
    let mut file_buf = vec![0u16; 4096];
    for (to, c) in file_buf.iter_mut().take(200).zip(name.encode_utf16()) {
        *to = c;
    }
    let filter_w: Vec<u16> = filter_with_nuls.split('\0').map(language::say).collect::<Vec<_>>().join("\0").encode_utf16().collect();
    let title_w = wide(&language::say(title));
    let ext_w = wide(def_ext);
    let mut ofn: OPENFILENAMEW = std::mem::zeroed();
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = hwnd;
    ofn.lpstrFilter = filter_w.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title_w.as_ptr();
    ofn.lpstrDefExt = ext_w.as_ptr();
    ofn.Flags = if is_save {
        OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR
    } else {
        OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
    };
    let ok = if is_save {
        GetSaveFileNameW(&mut ofn) != 0
    } else {
        GetOpenFileNameW(&mut ofn) != 0
    };
    if ok {
        let end = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
        if end > 0 {
            return Some(String::from_utf16_lossy(&file_buf[..end]));
        }
    }
    None
}

unsafe fn trigger_search_from_edit(parent: HWND) {
    STATE.with(|cell| {
        if let std::result::Result::Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                KillTimer(parent, search::TIMER);
                if let Some(word) = search::picked(st) {
                    SetWindowTextW(st.search_hwnd, wide(&word).as_ptr());
                }
                let query = get_search_text(st.search_hwnd);
                let trimmed = query.trim().to_string();
                st.page = "search".into();
                st.prev_page = "search".into();
                st.scroll_y = 0;
                st.popover = ActivePopover::None;
                st.last_query=trimmed.clone();
                if !trimmed.is_empty() {
                    let src = st.search_source.clone();
                    let lists = st.search_lists;
                    let _ = st
                        .kernel
                        .lock()
                        .unwrap()
                        .execute(KernelCommand::SearchOnline {
                            query: trimmed,
                            source: src,
                            search_lists: lists,
                        });
                }
            }
        }
    });
    InvalidateRect(parent, null(), 0);
}

unsafe fn submit_url_from_modal(parent: HWND) {
    let mut post: Option<PostAction> = None;
    STATE.with(|cell| {
        if let std::result::Result::Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                let url = get_search_text(st.url_hwnd);
                if url.trim().is_empty() {
                    st.kernel
                        .lock()
                        .unwrap()
                        .set_notice("请先输入以 https:// 或 http:// 开头的地址");
                } else {
                    st.popover = ActivePopover::None;
                    if !st.url_hwnd.is_null() {
                        ShowWindow(st.url_hwnd, SW_HIDE);
                    }
                    post = Some(PostAction::ImportLxOnline(url.trim().to_string()));
                }
            }
        }
    });
    InvalidateRect(parent, null(), 0);
    if let Some(act) = post {
        run_post_action(parent, act);
    }
}

unsafe extern "system" fn url_edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if search::usual_key(hwnd, msg, wparam) {
        return 0;
    }
    if msg == WM_KEYDOWN {
        if wparam == VK_RETURN as usize {
            let parent = GetParent(hwnd);
            submit_url_from_modal(parent);
            return 0;
        } else if wparam == VK_ESCAPE as usize {
            let parent = GetParent(hwnd);
            STATE.with(|cell| {
                if let std::result::Result::Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.popover = ActivePopover::None;
                    }
                }
            });
            ShowWindow(hwnd, SW_HIDE);
            InvalidateRect(parent, null(), 0);
            return 0;
        }
    }
    let orig = ORIG_URL_EDIT_PROC.with(|c| *c.borrow());
    if orig != 0 {
        let proc_fn: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
            std::mem::transmute(orig);
        CallWindowProcW(Some(proc_fn), hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

unsafe extern "system" fn edit_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_KEYDOWN && wparam == VK_RETURN as usize {
        let parent = GetParent(hwnd);
        trigger_search_from_edit(parent);
        windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(parent);
        return 0;
    }
    if search::usual_key(hwnd, msg, wparam) || msg == WM_KEYDOWN && search::key(GetParent(hwnd), wparam as u16) {
        return 0;
    }
    // A box of one line beeps at these.
    if msg == WM_CHAR && (wparam == 13 || wparam == 27) {
        return 0;
    }
    let orig = ORIG_EDIT_PROC.with(|c| *c.borrow());
    if orig != 0 {
        let proc_fn: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
            std::mem::transmute(orig);
        let done = CallWindowProcW(Some(proc_fn), hwnd, msg, wparam, lparam);
        if msg == WM_PAINT {
            search::hint(hwnd, SEARCH_BOX);
        }
        done
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCCALCSIZE => frame::size(hwnd, wparam, lparam),
        WM_NCHITTEST => frame::hit(hwnd, lparam),
        WM_NCMOUSEMOVE => {
            frame::moved(hwnd, wparam as u32);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        frame::LEFT => {
            frame::moved(hwnd, 0);
            0
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if frame::pressed(hwnd, wparam as u32, false) => 0,
        WM_NCLBUTTONUP if frame::pressed(hwnd, wparam as u32, true) => 0,
        WM_NCRBUTTONUP if wparam as u32 == HTCAPTION => {
            frame::menu(hwnd);
            0
        }
        embedded::EVENT => { embedded::dispatch(hwnd); 0 }
        motion::EVENT => {
            STATE.with(|cell| {
                if let std::result::Result::Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        motion::next(hwnd, st);
                    }
                }
            });
            0
        }
        system::EVENT => {system::event(hwnd,wparam,lparam);0}
        _ if system::renewed(msg) => 0,
        // 0x1800: a button of the taskbar preview.
        WM_COMMAND if wparam >> 16 & 0xffff == 0x1800 && system::clicked(hwnd, (wparam & 0xffff) as u32) => 0,
        tray::EVENT => {tray::clicked(hwnd,lparam as u32);0}
        _ if tray::restart(msg) => {tray::again(hwnd);0}
        WM_HOTKEY => {hotkeys::everywhere(hwnd,wparam);0}
        WM_RBUTTONUP if STATE.with(|c| c.borrow().as_ref().is_some_and(|st| st.arrange.on)) => 0,
        WM_RBUTTONUP => {tray::track_menu(hwnd,lparam as i16 as i32,(lparam >>16) as i16 as i32);0}
        WM_ERASEBKGND => 1,
        WM_COMMAND if wparam & 0xffff == SEARCH_EDIT_ID => {
            match (wparam >> 16) as u32 {
                EN_CHANGE => search::edited(hwnd, lparam as HWND),
                EN_KILLFOCUS => search::left(hwnd),
                _ => {}
            }
            0
        }
        WM_COMMAND if wparam & 0xffff == find::ID => {
            find::told(hwnd, (wparam >> 16) as u32);
            0
        }
        WM_TIMER if wparam == find::TIMER => {
            find::look(hwnd);
            0
        }
        WM_TIMER if wparam == instance::TIMER => {
            instance::gathered(hwnd);
            0
        }
        WM_TIMER if wparam == search::TIMER => {
            search::suggest(hwnd);
            0
        }
        WM_TIMER if wparam == queue::TIMER => {
            let held = STATE.with(|cell| cell.try_borrow_mut().ok().and_then(|mut st| st.as_mut().map(|st| st.queue.creep(st.dpi).or_else(|| reorder::creep(st)))));
            match held {
                Some(None) => _ = KillTimer(hwnd, queue::TIMER),
                Some(Some(true)) => _ = InvalidateRect(hwnd, null(), 0),
                _ => {}
            }
            0
        }
        WM_TIMER if wparam == GLIDE => {
            let done = STATE.with(|cell| cell.try_borrow_mut().ok().and_then(|mut st| st.as_mut().map(|st| glide(st))));
            if done == Some(true) {
                KillTimer(hwnd, GLIDE);
            }
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_TIMER => {
            let snap = STATE.with(|cell| canvas::tick(hwnd, cell.try_borrow_mut().ok()?.as_mut()?));
            system::bright(hwnd, snap.as_ref());
            if let Some(snap) = snap {
                system::follow(hwnd, &snap);
                let reach = tray::enabled(&snap, instance::ID);
                instance::follow(hwnd, snap.options.links && reach, snap.options.files && reach);
                tray::look(hwnd);
            }
            video::settle(hwnd);
            market::settle(hwnd);
            STATE.with(|cell| {
                if let std::result::Result::Ok(mut st) = cell.try_borrow_mut() {
                    if let Some(st) = st.as_mut() {
                        hint::rest(hwnd, st);
                    }
                }
            });
            let edit = STATE.with(|cell| {
                let mut cell = cell.try_borrow_mut().ok()?;
                let st = cell.as_mut()?;
                std::mem::take(&mut st.focus_search).then_some(st.search_hwnd)
            });
            if let Some(edit) = edit {
                windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(edit);
            }
            0
        }
        WM_SYSKEYDOWN if hotkeys::key(hwnd, wparam as u16, lparam & (1<<30) != 0) => 0,
        // Alt with the arrow, as in a browser, and the button at the side of a mouse.
        WM_SYSKEYDOWN if wparam == 0x25 => {
            way::back(hwnd);
            0
        }
        WM_APPCOMMAND if lparam >> 16 & 0xfff == 1 => {
            way::back(hwnd);
            1
        }
        // Alt with a letter beeps otherwise. Alt with space is the window menu.
        WM_SYSCHAR if wparam != 32 => 0,
        WM_KILLFOCUS => {
            hotkeys::stop(hwnd);
            effects::stop(hwnd);
            0
        }
        WM_CHAR if effects::typed(hwnd, wparam as u32) => 0,
        WM_IME_STARTCOMPOSITION => {
            effects::compose(hwnd);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN => {
            if effects::key(hwnd, wparam as u16) || hotkeys::key(hwnd, wparam as u16, lparam & (1<<30) != 0) {
                return 0;
            }
            let full = STATE.with(|c| c.try_borrow().is_ok_and(|g| g.as_ref().is_some_and(|st| st.screen.full.is_some() && st.popover == ActivePopover::None)));
            if wparam == VK_F11 as usize || (full && wparam == VK_ESCAPE as usize) {
                video::toggle_full(hwnd);
            } else if wparam == usize::from(b'A') && windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11) < 0 {
                if STATE.with(|c| c.borrow().as_ref().is_some_and(|st| ["library", "search", "home"].contains(&st.page.as_str()))) {
                    picked::act(hwnd, "all");
                }
            } else if wparam == VK_ESCAPE as usize {
                STATE.with(|cell| {
                    if let std::result::Result::Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.arrange.cancel() || st.split.cancel() || st.queue.cancel() || st.reorder.cancel() {
                                st.let_go = true;
                                ReleaseCapture();
                            } else if st.popover != ActivePopover::None {
                                st.popover = ActivePopover::None;
                            } else if st.arrange.on {
                                arrange::turn(st, false);
                            } else if st.queue.open {
                                st.queue.toggle(false);
                            } else if st.picked.active() {
                                st.picked.clear();
                            } else if st.page == "lyrics" {
                                st.page = st.prev_page.clone();
                            }
                        }
                    }
                });
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            STATE.with(|cell| {
                if let std::result::Result::Ok(guard) = cell.try_borrow() {
                    if let Some(st) = guard.as_ref() {
                        SetTextColor(hdc, st.edit_fg_color);
                        SetBkColor(hdc, st.edit_bg_color);
                        return st.edit_bg_brush as LRESULT;
                    }
                }
                0
            })
        }
        WM_LBUTTONDOWN => {
            hint::hide(hwnd);
            hotkeys::stop(hwnd);
            effects::stop(hwnd);
            find::elsewhere(hwnd);
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            if embedded::film::pointer(x, y, "tap") { return 0; }
            let held = STATE.with(|cell| cell.try_borrow_mut().ok().and_then(|mut guard| guard.as_mut().map(|st| { st.let_go = false; arrange::press(hwnd, st, x, y) || split::press(hwnd, st, x, y) || slide::press(hwnd, st, x, y) || queue::press(hwnd, st, x, y) || reorder::press(hwnd, st, x, y) })));
            if held == Some(true) {
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
            frame::grab(x, y);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CAPTURECHANGED => {
            // Another window took the mouse away in the middle of a drag.
            STATE.with(|cell| if let std::result::Result::Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(st) = guard.as_mut() { st.drag = None; st.arrange.cancel(); st.split.cancel(); st.queue.cancel(); st.reorder.cancel(); InvalidateRect(hwnd, null(), 0); }
            });
            0
        }
        WM_MOUSEMOVE => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            if frame::pull(hwnd, wparam & 1 != 0, x, y) {
                return 0;
            }
            embedded::film::pointer(x, y, "move");
            frame::moved(hwnd, 0);
            STATE.with(|cell| {
                if let std::result::Result::Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let over = |p: Option<(i32, i32)>| p.and_then(|(x, y)| st.hits.iter().rposition(|h| pt_in(&h.rect, x, y)));
                        if st.arrange.on || over(st.hover_pt) != over(Some((x, y))) {
                            InvalidateRect(hwnd, null(), 0);
                        }
                        st.hover_pt = Some((x, y));
                        if arrange::moved(st, x, y) || st.split.moved(y, st.dpi) || slide::moved(st, x, y) || st.queue.moved(y, st.dpi) || st.reorder.moved(y, st.dpi) {
                            InvalidateRect(hwnd, null(), 0);
                        }
                        if st.screen.moved_to(x, y) {
                            InvalidateRect(hwnd, null(), 0);
                        }
                    }
                }
            });
            0
        }
        WM_SETCURSOR => {
            if (lparam & 0xFFFF) as u32 == HTCLIENT {
                if STATE.with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(|st| st.split.holds() || st.popover == ActivePopover::None && st.hover_pt.is_some_and(|(x, y)| pt_in(&st.split.head, x, y))))) == Some(true) {
                    SetCursor(LoadCursorW(null_mut(), IDC_SIZENS));
                    return 1;
                }
                if let Some(kind) = STATE.with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().and_then(|st| st.hover_pt.filter(|(x, y)| !st.hits.iter().any(|h| pt_in(&h.rect, *x, *y))).and_then(|(x, y)| st.arrange.cursor(x, y))))) {
                    SetCursor(LoadCursorW(null_mut(), kind));
                    return 1;
                }
                let over_hit = STATE.with(|cell| {
                    if let std::result::Result::Ok(guard) = cell.try_borrow() {
                        if let Some(st) = guard.as_ref() {
                            if let Some((hx, hy)) = st.hover_pt {
                                return match st.hits.iter().rev().find(|hb| pt_in(&hb.rect, hx, hy)) {
                                    Some(HitBox { action: HitAction::Slide(_, slide::Slide::Bar(..)), .. }) => Some(false),
                                    Some(HitBox { action: HitAction::Picture, .. }) => if st.screen.controls() { Some(false) } else { None },
                                    hit => Some(hit.is_some()),
                                };
                            }
                        }
                    }
                    Some(false)
                });
                SetCursor(match over_hit {
                    Some(hand) => LoadCursorW(null_mut(), if hand { IDC_HAND } else { IDC_ARROW }),
                    None => null_mut(),
                });
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SETTINGCHANGE => {
            if let Some(kernel) = tray::kernel() {
                themes::tell(&kernel);
            }
            tray::look(hwnd);
            InvalidateRect(hwnd, null(), 0);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_COPYDATA => instance::received(hwnd, lparam) as isize,
        instance::EVENT => {
            match wparam {
                1 => tray::raise(hwnd),
                2 => tray::quit(hwnd),
                _ => instance::arrived(hwnd),
            }
            0
        }
        WM_DROPFILES => {
            let hdrop = wparam as HDROP;
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, null_mut(), 0);
            let mut paths = Vec::new();
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, null_mut(), 0);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    DragQueryFileW(hdrop, i, buf.as_mut_ptr(), len + 1);
                    paths.push(String::from_utf16_lossy(&buf[..len as usize]));
                }
            }
            DragFinish(hdrop);
            instance::open(hwnd, paths);
            0
        }
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rect = RECT::default();
            GetClientRect(hwnd, &mut rect);
            let w = (rect.right - rect.left).max(1);
            let h = (rect.bottom - rect.top).max(1);
            STATE.with(|cell| {
                if let std::result::Result::Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let live = st.live.take().is_some() && st.canvas.holds(w, h);
                        st.live_rest = 33;
                        st.still_until = None;
                        if motion::on(st) {
                            motion::paint(hdc, w, h, ps.rcPaint, st, |mem, st| {
                                let part = SaveDC(mem);
                                IntersectClipRect(mem, ps.rcPaint.left, ps.rcPaint.top, ps.rcPaint.right, ps.rcPaint.bottom);
                                bars::begin(st);
                            deck::begin(st);
                                render_frame(hwnd, mem, w, h, st);
                                bars::end(st);
                            deck::end(st);
                                RestoreDC(mem, part);
                            });
                            canvas::pace(hwnd, st);
                            return;
                        }
                        let mem = st.canvas.get(hdc, w, h);
                        let part = SaveDC(mem);
                        IntersectClipRect(mem, ps.rcPaint.left, ps.rcPaint.top, ps.rcPaint.right, ps.rcPaint.bottom);
                        if !(live && stage::quick(st, mem, ps.rcPaint)) {
                            bars::begin(st);
                            deck::begin(st);
                            render_frame(hwnd, mem, w, h, st);
                            bars::end(st);
                            deck::end(st);
                            // Below a message or the list of what plays only whole pictures will do.
                            if st.notice_until.is_some() || st.popover != ActivePopover::None || stage::below(st) {
                                st.live_rest = st.live_rest.max(33);
                            }
                        }
                        RestoreDC(mem, part);
                        GdiFlush();
                        BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
                        canvas::pace(hwnd, st);
                    }
                }
            });
            EndPaint(hwnd, &ps);
            embedded::commit(hwnd);
            0
        }
        WM_LBUTTONUP => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let (repaint, post_action): (bool, Option<PostAction>) = STATE.with(|cell| {
                let mut repaint = false;
                let mut post: Option<PostAction> = None;
                if let std::result::Result::Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if std::mem::take(&mut st.let_go) {
                            return (true, None);
                        }
                        if let Some(post) = arrange::release(st) {
                            return (true, post);
                        }
                        if split::release(st) || slide::release(st) || queue::release(st) || reorder::release(st) {
                            return (true, None);
                        }
                        let found = st
                            .hits
                            .iter()
                            .rev()
                            .find(|hb| pt_in(&hb.rect, x, y))
                            .map(|hb| hb.action.clone());
                        if let Some(act) = found {
                            repaint = true;
                            match act {
                                HitAction::Run(KernelCommand::Queue { action: lx_contract::QueueAction::Play { ref track_id, .. } | lx_contract::QueueAction::PlayLater { ref track_id } }) if !aimed(st, track_id, x, y) => {}
                                HitAction::Run(KernelCommand::Lists { action: lx_contract::ListsAction::Play { ref track_id, .. } }) if !track_id.is_empty() && !aimed(st, track_id, x, y) => {}
                                HitAction::Run(cmd) => {
                                    if matches!(cmd, KernelCommand::LyricFinder { action: lx_contract::LyricFinderAction::Open }) {
                                        st.popover = ActivePopover::None;
                                    }
                                    let _ = st.kernel.lock().unwrap().execute(cmd);
                                }
                                HitAction::RunOn(cmd, page) => run_on(st, cmd, page),
                                HitAction::Arrange(on) => arrange::turn(st, on),
                                HitAction::ArrangeUndo => arrange::undo(st),
                                HitAction::QueuePanel(open) => st.queue.toggle(open),
                                HitAction::RecognizeMic(mic) => st.recognize_mic = mic,
                                HitAction::Nothing => {}
                                HitAction::Later(action) => post = Some(action),
                                HitAction::CommentTab(newest) => {
                                    st.talk.newest = newest;
                                    st.scroll_y = 0;
                                }
                                HitAction::Categories => {
                                    st.categories = !st.categories;
                                    st.scroll_y = 0;
                                }
                                HitAction::PickCategory(cmd) => {
                                    st.categories = false;
                                    st.scroll_y = 0;
                                    let _ = st.kernel.lock().unwrap().execute(cmd);
                                }
                                HitAction::Picture => {
                                    st.popover = ActivePopover::None;
                                    if st.screen.click() {
                                        post = Some(PostAction::FullScreen);
                                    }
                                }
                                HitAction::PickEffectFolder => post = Some(PostAction::PickEffectFolder),
                                HitAction::FoldJobs => st.jobs_small = !st.jobs_small,
                                HitAction::FilterEffects(clear) => post = Some(PostAction::FilterEffects(clear)),
                                HitAction::SwitchPage(p) => {
                                    if p == "songlist" {
                                        plaza::open(st);
                                    }
                                    if let Some(side) = ["charts", "songlist"].into_iter().find(|side| *side == p) {
                                        st.found = side;
                                    }
                                    if p != "lyrics" {
                                        st.prev_page = p.clone();
                                    }
                                    st.page = p;
                                    st.scroll_y = 0;
                                    st.popover = ActivePopover::None;
                                }
                                HitAction::ToggleLyricsStage => {
                                    st.popover = ActivePopover::None;
                                    if st.page == "lyrics" {
                                        st.page = if st.prev_page.is_empty() || st.prev_page == "lyrics" {
                                            "home".into()
                                        } else {
                                            st.prev_page.clone()
                                        };
                                    } else {
                                        st.prev_page = st.page.clone();
                                        st.page = "lyrics".into();
                                    }
                                }
                                HitAction::SwitchPluginGroup(g) => {
                                    st.page = "plugins".into();
                                    st.plugin_group = g;
                                    st.plugin_query.clear();
                                    st.hub_pick = false;
                                    st.scroll_y = 0;
                                    st.popover = ActivePopover::None;
                                }
                                HitAction::SelectPlatform(pid) => {
                                    st.search_source = pid.clone();
                                    let q_box = get_search_text(st.search_hwnd);
                                    let q = if !q_box.trim().is_empty() {
                                        q_box.trim().to_string()
                                    } else {
                                        st.last_query.clone()
                                    };
                                    if !q.is_empty() {
                                        st.last_query = q.clone();
                                        let lists = st.search_lists;
                                        let _ = st.kernel.lock().unwrap().execute(KernelCommand::SearchOnline {
                                            query: q,
                                            source: pid,
                                            search_lists: lists,
                                        });
                                    }
                                    st.page = "search".into();
                                    st.prev_page = "search".into();
                                    st.scroll_y = 0;
                                }
                                HitAction::SetSearchType(lists) => {
                                    st.search_lists = lists;
                                    let q_box = get_search_text(st.search_hwnd);
                                    let q = if !q_box.trim().is_empty() {
                                        q_box.trim().to_string()
                                    } else {
                                        st.last_query.clone()
                                    };
                                    if !q.is_empty() {
                                        st.last_query = q.clone();
                                        let src = st.search_source.clone();
                                        let _ = st.kernel.lock().unwrap().execute(KernelCommand::SearchOnline {
                                            query: q,
                                            source: src,
                                            search_lists: lists,
                                        });
                                    }
                                    st.scroll_y = 0;
                                }
                                HitAction::QuickSearchKeyword(kw) => {
                                    search::close(st);
                                    if !st.search_hwnd.is_null() {
                                        SetWindowTextW(st.search_hwnd, wide(&kw).as_ptr());
                                    }
                                    st.last_query = kw.clone();
                                    let src = st.search_source.clone();
                                    let lists = st.search_lists;
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::SearchOnline {
                                        query: kw,
                                        source: src,
                                        search_lists: lists,
                                    });
                                    st.page = "search".into();
                                    st.prev_page = "search".into();
                                    st.scroll_y = 0;
                                }
                                HitAction::SelectChartTab(t) => {
                                    st.chart_tab = t;
                                    st.scroll_y = 0;
                                }
                                HitAction::OpenPlaylist(pid) => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::OpenPlaylist { playlist_id: pid });
                                    st.page = "library".into();
                                    st.prev_page = "library".into();
                                    st.scroll_y = 0;
                                }
                                HitAction::CreateQuickPlaylist => post=Some(PostAction::NewList),
                                HitAction::ListMenu(pid)=>post=Some(PostAction::ListMenu(pid)),
                                HitAction::ClearHistory=>{let _=st.kernel.lock().unwrap().execute(KernelCommand::ClearSearchHistory);}
                                HitAction::ClearSearch => {
                                    search::clear(st);
                                    post = Some(PostAction::TypeSearch);
                                }
                                HitAction::TriggerSearch => {
                                    let query = get_search_text(st.search_hwnd);
                                    let trimmed = query.trim().to_string();
                                    st.page = "search".into();
                                    st.prev_page = "search".into();
                                    st.scroll_y = 0;
                                    st.popover = ActivePopover::None;
                                    st.last_query=trimmed.clone();
                                    if !trimmed.is_empty() {
                                        let src = st.search_source.clone();
                                        let lists = st.search_lists;
                                        let _ = st.kernel.lock().unwrap().execute(KernelCommand::SearchOnline {
                                            query: trimmed,
                                            source: src,
                                            search_lists: lists,
                                        });
                                    }
                                }
                                HitAction::ApplyPreset(pid) => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::ApplyPreset { preset_id: pid });
                                }
                                HitAction::ActivatePlugin(pid) => {
                                    let mut kernel = st.kernel.lock().unwrap();
                                    if asks(&kernel.snapshot(""), &pid) {
                                        post = Some(PostAction::AllowProgram(pid));
                                    } else if pid == lx_contract::MPV_VIDEO {
                                        let missing = !kernel.snapshot("").mpv.found;
                                        let _ = kernel.execute(KernelCommand::ActivatePlugin { plugin_id: pid });
                                        post = missing.then_some(PostAction::InstallMpv(false));
                                    } else if pid != lx_contract::MPV_ENGINE || kernel.snapshot("").mpv.found {
                                        let _ = kernel.execute(KernelCommand::ActivatePlugin { plugin_id: pid });
                                    } else {
                                        post = Some(PostAction::InstallMpv(true));
                                    }
                                    drop(kernel);
                                    if matches!(st.popover, ActivePopover::SettingsEngine | ActivePopover::SettingsVideo(_)) {
                                        st.popover = ActivePopover::None;
                                    }
                                }
                                HitAction::TogglePlugin(pid) => {
                                    let mut kernel = st.kernel.lock().unwrap();
                                    if asks(&kernel.snapshot(""), &pid) {
                                        post = Some(PostAction::AllowProgram(pid));
                                    } else {
                                        let _ = kernel.execute(KernelCommand::TogglePlugin { plugin_id: pid });
                                    }
                                }
                                HitAction::EditAnyPlugin(pid) => {
                                    if let std::result::Result::Ok(full) =
                                        st.kernel.lock().unwrap().editable_file_for_user(&pid)
                                    {
                                        post = Some(PostAction::OpenInEditor(full));
                                    }
                                }
                                HitAction::PlayTrack(tid) => {
                                    // The mouse message tells which keys were held.
                                    const SHIFT: usize = 4;
                                    const CONTROL: usize = 8;
                                    let snap = st.kernel.lock().unwrap().snapshot("");
                                    let snap = if st.page == "home" { snap.at_home() } else { snap };
                                    if wparam & (SHIFT | CONTROL) != 0 || st.picked.active() {
                                        st.picked.click(&snap, &tid, wparam & SHIFT != 0);
                                        return (true, None);
                                    }
                                    if aimed(st, &tid, x, y) {
                                        let _ = st.kernel.lock().unwrap().execute(snap.play(&tid));
                                    }
                                }
                                HitAction::ToggleLike(tid) => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::ToggleLike { track_id: tid });
                                }
                                HitAction::DownloadTab(tab) => {
                                    st.download_tab = tab;
                                    st.scroll_y = 0;
                                }
                                HitAction::TogglePlay => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::TogglePlay);
                                }
                                HitAction::PrevTrack => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::PrevTrack);
                                }
                                HitAction::NextTrack => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::NextTrack);
                                }
                                HitAction::PlayFrom(ms) => play_from(st, ms),
                                HitAction::NextMode(_) => {
                                    let mut k = st.kernel.lock().unwrap();
                                    let snap = k.snapshot("Windows");
                                    let index = (snap.playback.active_mode_idx + 1) % snap.playback_modes.len().max(1);
                                    if k.execute(KernelCommand::SetPlaybackMode { index }).is_ok() {
                                        // The picture alone does not say it to everybody.
                                        k.set_notice(snap.playback_modes[index].clone());
                                    }
                                    st.popover = ActivePopover::None;
                                }
                                // Handled when the button went down.
                                HitAction::Slide(..) => {}
                                HitAction::SettingsTab(tab) => {
                                    st.settings_tab = tab;
                                    st.scroll_y = 0;
                                }
                                HitAction::SettingsMore(tab) => {
                                    let open = st.settings_more.len();
                                    st.settings_more.retain(|t| *t != tab);
                                    if st.settings_more.len() == open {
                                        st.settings_more.push(tab);
                                    }
                                }
                                HitAction::EffectsTab(vst) => {
                                    st.effects_vst = vst;
                                    st.scroll_y = 0;
                                }
                                HitAction::OpenDropdown(p, anchor) => {
                                    st.key_scroll = 0;
                                    if p == ActivePopover::Key {
                                        let _ = st.kernel.lock().unwrap().execute(key::command(lx_contract::SongKeyAction::Look));
                                    }
                                    if st.popover == p {
                                        st.popover = ActivePopover::None;
                                    } else {
                                        st.popover = p;
                                        st.popover_anchor = anchor;
                                    }
                                }
                                HitAction::ClosePopover => {
                                    st.popover = ActivePopover::None;
                                    if !st.url_hwnd.is_null() {
                                        ShowWindow(st.url_hwnd, SW_HIDE);
                                    }
                                }
                                HitAction::SetPlaybackMode(idx) => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::SetPlaybackMode { index: idx });
                                    st.popover = ActivePopover::None;
                                }
                                HitAction::SetSpeed(sp) => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::SetSpeed { speed_percent: sp });
                                    st.popover = ActivePopover::None;
                                }
                                HitAction::SetPreferredQuality(q) => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::SetPreferredQuality { quality: q });
                                    st.popover = ActivePopover::None;
                                }
                                HitAction::SetSleepTimerMinutes(mins) => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::SetSleepTimer { minutes: mins });
                                    st.popover = ActivePopover::None;
                                }
                                HitAction::SetActiveLxSource(sid) => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::SetActiveLxSource { source_id: sid });
                                    st.popover = ActivePopover::None;
                                }
                                HitAction::SetAudioDevice(dev) => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::SetAudioDevice { device: dev });
                                    st.popover = ActivePopover::None;
                                }
                                HitAction::SetAutoSkipOnError(en) => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::SetAutoSkipOnError { enabled: en });
                                }
                                HitAction::SetStartupAutoPlay(en) => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::SetStartupAutoPlay { enabled: en });
                                }
                                HitAction::ToggleDesktopLyrics => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::ToggleDesktopLyrics);
                                }
                                HitAction::SetTransportPos(pos) => {
                                    let _ = st.kernel.lock().unwrap().execute(build_layout_cmd(|c| c.transport_position = Some(pos)));
                                }
                                HitAction::SetSidebarPos(pos) => {
                                    let _ = st.kernel.lock().unwrap().execute(build_layout_cmd(|c| c.sidebar_position = Some(pos)));
                                }
                                HitAction::ToggleAudioBar(v) => {
                                    let _ = st.kernel.lock().unwrap().execute(build_layout_cmd(|c| c.show_audio_bar = Some(v)));
                                }
                                HitAction::ToggleChartsShelf(v) => {
                                    let _ = st.kernel.lock().unwrap().execute(build_layout_cmd(|c| c.show_charts_shelf = Some(v)));
                                }
                                HitAction::ToggleSidebarPlaylists(v) => {
                                    let _ = st.kernel.lock().unwrap().execute(build_layout_cmd(|c| c.show_sidebar_playlists = Some(v)));
                                }
                                HitAction::FontSize(n)=>{
                                    let mut k=st.kernel.lock().unwrap();
                                    if let Err(e)=k.execute(build_layout_cmd(|p|p.font_size=Some(n))){k.set_notice(e);}
                                }
                                HitAction::CycleDensity(cur) => {
                                    let (d, rh) = match cur.as_str() {
                                        "compact" => ("apple", 50),
                                        "apple" => ("relaxed", 60),
                                        _ => ("compact", 42),
                                    };
                                    let _ = st.kernel.lock().unwrap().execute(build_layout_cmd(|c| {
                                        c.row_height = Some(rh);
                                        c.density = Some(d.into());
                                    }));
                                }
                                HitAction::CycleSidebarWidth(cur) => {
                                    let next = if cur <= 205 { 224 } else if cur < 255 { 264 } else { 200 };
                                    let _ = st.kernel.lock().unwrap().execute(build_layout_cmd(|c| c.sidebar_width = Some(next)));
                                }
                                HitAction::ToggleSidebarItem(id) => {
                                    let _ = st.kernel.lock().unwrap().execute(build_layout_cmd(|c| c.toggle_sidebar_item = Some(id)));
                                }
                                HitAction::MoveSidebarItemUp(id) => {
                                    let _ = st.kernel.lock().unwrap().execute(build_layout_cmd(|c| c.move_sidebar_item_up = Some(id)));
                                }
                                HitAction::ReloadPlugins => {
                                    let _ = st.kernel.lock().unwrap().execute(KernelCommand::ReloadUserPlugins);
                                }
                                HitAction::OpenPluginsFolder => {
                                    let dir = st.kernel.lock().unwrap().plugins_dir().to_path_buf();
                                    post = Some(PostAction::OpenFolder(dir));
                                }
                                HitAction::OpenOnlineImportModal => {
                                    st.popover = ActivePopover::OnlineImportModal;
                                }
                                HitAction::PasteClipboardToUrl => {
                                    if !st.url_hwnd.is_null() {
                                        SetWindowTextW(st.url_hwnd, wide("").as_ptr());
                                        // WM_PASTE = 0x0302 pastes CF_UNICODETEXT directly into the Win32 EDIT control
                                        SendMessageW(st.url_hwnd, 0x0302, 0, 0);
                                    }
                                }
                                HitAction::SubmitOnlineLxSource => {
                                    let url = get_search_text(st.url_hwnd);
                                    if url.trim().is_empty() {
                                        st.kernel
                                            .lock()
                                            .unwrap()
                                            .set_notice("请先粘贴或输入以 https:// 或 http:// 开头的落雪 .js 音源链接");
                                    } else {
                                        st.popover = ActivePopover::None;
                                        if !st.url_hwnd.is_null() {
                                            ShowWindow(st.url_hwnd, SW_HIDE);
                                        }
                                        post = Some(PostAction::ImportLxOnline(url.trim().to_string()));
                                    }
                                }
                                HitAction::ImportLxSourcePicker => {
                                    st.popover = ActivePopover::None;
                                    if !st.url_hwnd.is_null() {
                                        ShowWindow(st.url_hwnd, SW_HIDE);
                                    }
                                    post = Some(PostAction::PickLxSourceJs);
                                }
                                HitAction::ExportBackupPicker => post = Some(PostAction::ExportBackup),
                                HitAction::ImportBackupPicker => post = Some(PostAction::ImportBackup),
                                HitAction::OpenWebUrl(url) => post = Some(PostAction::OpenUrl(url)),
                            }
                        } else if st.popover != ActivePopover::None {
                            st.popover = ActivePopover::None;
                            repaint = true;
                        }
                    }
                }
                (repaint, post)
            });
            if repaint {
                InvalidateRect(hwnd, null(), 0);
            }
            if let Some(act) = post_action {
                run_post_action(hwnd, act);
            }
            video::settle(hwnd);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as i16) as i32;
            STATE.with(|cell| {
                if let std::result::Result::Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let mut pt=POINT{x:lparam as i16 as i32,y:(lparam>>16) as i16 as i32};
                        ScreenToClient(hwnd,&mut pt);
                        if st.popover==ActivePopover::Key||panels::is(&st.popover){st.key_scroll=(st.key_scroll-delta/2).max(0);return;}
                        if st.queue.wheel(pt.x,pt.y,delta/2){return;}
                        if st.page=="plugins" && pt_in(&st.hub_region,pt.x,pt.y){st.hub_side=(st.hub_side-delta/2).max(0);return;}
                        if st.split.wheel(pt.x,pt.y,delta>0){return;}
                        if pt_in(&st.list_region,pt.x,pt.y){
                            st.list_offset=st.list_offset.saturating_add_signed((-delta/40) as isize);
                            return;
                        }
                        if pt_in(&st.side_region,pt.x,pt.y){return;}
                        if st.page=="lyrics" && st.stage.comments==(false,false,false){st.stage.wheel(delta/2);return;}
                        let amount=delta/2;
                        // Turning on goes on from where the page is heading.
                        let from=st.glide.filter(|g|g.1==st.scroll_y).map_or(st.scroll_y,|g|g.0);
                        st.glide=Some(((from-amount).max(0),st.scroll_y));
                        if !glide(st){SetTimer(hwnd,GLIDE,15,None);}
                    }
                }
            });
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(lparam as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(hwnd).max(96) as i32;
            info.ptMinTrackSize.x = s(1060,dpi).min(GetSystemMetrics(SM_CXSCREEN));
            info.ptMinTrackSize.y = s(600,dpi).min(GetSystemMetrics(SM_CYSCREEN)-48);
            0
        }
        WM_DPICHANGED => {
            let target = &*(lparam as *const RECT);
            SetWindowPos(hwnd,null_mut(),target.left,target.top,target.right-target.left,target.bottom-target.top,SWP_NOZORDER | SWP_NOACTIVATE);
            let new_dpi = (wparam & 0xFFFF) as i32;
            STATE.with(|cell| {
                if let std::result::Result::Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        for f in st.fonts {
                            DeleteObject(f as HGDIOBJ);
                        }
                        st.dpi = new_dpi.max(96);
                        st.fonts = create_fonts(st.dpi,st.font_size,st.font_weight,&st.font_family);
                        if !st.search_hwnd.is_null() {
                            SendMessageW(st.search_hwnd, WM_SETFONT, st.fonts[0] as usize, 1);
                        }
                        if !st.url_hwnd.is_null() {
                            SendMessageW(st.url_hwnd, WM_SETFONT, st.fonts[0] as usize, 1);
                        }
                        find::font(st.fonts[0]);
                    }
                }
            });
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_CLOSE if tray::stays(hwnd) => 0,
        WM_EXITSIZEMOVE => {
            tray::place(hwnd);
            0
        }
        WM_DESTROY => {
            embedded::close(hwnd);
            tray::place(hwnd);
            tray::remove(hwnd);
            tray::sync(hwnd,false);
            hotkeys::release(hwnd);
            system::end();
            desk::close();
            island::close();
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[derive(Default)]
struct LayoutPatch {
    font_size:Option<u32>,
    sidebar_width: Option<u32>,
    sidebar_position: Option<String>,
    row_height: Option<u32>,
    show_audio_bar: Option<bool>,
    show_charts_shelf: Option<bool>,
    show_platform_tabs: Option<bool>,
    show_sidebar_playlists: Option<bool>,
    transport_position: Option<String>,
    density: Option<String>,
    toggle_sidebar_item: Option<String>,
    move_sidebar_item_up: Option<String>,
    rename_sidebar_item: Option<(String, String)>,
}

fn build_layout_cmd(f: impl FnOnce(&mut LayoutPatch)) -> KernelCommand {
    let mut p = LayoutPatch::default();
    f(&mut p);
    KernelCommand::UpdateLayout {
        font_size:p.font_size,
        sidebar_width: p.sidebar_width,
        sidebar_position: p.sidebar_position,
        row_height: p.row_height,
        show_audio_bar: p.show_audio_bar,
        show_charts_shelf: p.show_charts_shelf,
        show_platform_tabs: p.show_platform_tabs,
        show_sidebar_playlists: p.show_sidebar_playlists,
        transport_position: p.transport_position,
        density: p.density,
        toggle_sidebar_item: p.toggle_sidebar_item,
        move_sidebar_item_up: p.move_sidebar_item_up,
        rename_sidebar_item: p.rename_sidebar_item,
    }
}

pub fn run(kernel: Arc<Mutex<Kernel>>, opts: Win32LaunchOptions) -> Result<(), String> {
    if let Some(ref preset_id) = opts.initial_preset {
        kernel.lock().unwrap().apply_preset(preset_id);
    }

    let mut initial_popover = ActivePopover::None;
    let mut initial_query = String::new();
    let (initial_page, initial_group) =
        if let Some(gid) = opts.initial_view.strip_prefix("group:") {
            ("plugins".to_string(), gid.to_string())
        } else if let Some(q) = opts.initial_view.strip_prefix("search-lists:") {
            initial_query = q.trim().to_string();
            ("search".to_string(), "theme".to_string())
        } else if let Some(q) = opts.initial_view.strip_prefix("search:") {
            initial_query = q.trim().to_string();
            ("search".to_string(), "theme".to_string())
        } else if opts.initial_view.starts_with("settings:") {
            ("settings".into(), "theme".to_string())
        } else if let Some(card) = opts.initial_view.strip_prefix("lyrics:") {
            initial_popover = if card == "time" { ActivePopover::LyricTime } else { ActivePopover::LyricLooks };
            ("lyrics".to_string(), "theme".to_string())
        } else if opts.initial_view == "popover:more" {
            initial_popover = ActivePopover::More;
            ("home".to_string(), "theme".to_string())
        } else if opts.initial_view == "popover:quality" {
            initial_popover = ActivePopover::Quality;
            ("home".to_string(), "theme".to_string())
        } else if opts.initial_view == "modal:online" {
            initial_popover = ActivePopover::OnlineImportModal;
            ("plugins".to_string(), "source".to_string())
        } else if opts.initial_view == "music" {
            ("home".to_string(), "theme".to_string())
        } else {
            (opts.initial_view.clone(), "theme".to_string())
        };

    themes::tell(&kernel);
    if initial_page == "songlist" {
        let _ = kernel.lock().unwrap().execute(plaza::command(None, None, None));
    }
    let init_search_src = {
        let s = kernel.lock().unwrap().snapshot("").last_search_source;
        if s.is_empty() { "wy".to_string() } else { s }
    };

    let initial_lists = opts.initial_view.starts_with("search-lists:");
    if !initial_query.is_empty() {
        let _ = kernel.lock().unwrap().execute(KernelCommand::SearchOnline {
            query: initial_query.clone(),
            source: init_search_src.clone(),
            search_lists: initial_lists,
        });
        if opts.screenshot_path.is_some() {
            for _ in 0..120 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                let snap = kernel.lock().unwrap().snapshot("");
                if !snap.catalog_loading {
                    break;
                }
            }
        }
    }

    unsafe {
        language::follow(&kernel.lock().unwrap().snapshot("").language);
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut gp_token: usize = 0;
        let gp_input = GdiplusStartupInput {
            GdiplusVersion: 1,
            DebugEventCallback: 0,
            SuppressBackgroundThread: 0,
            SuppressExternalCodecs: 0,
        };
        GdiplusStartup(&mut gp_token, &gp_input, null_mut());

        let hinst = GetModuleHandleW(null());
        let cls = wide(instance::CLASS);
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: tray::icon(32),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: cls.as_ptr(),
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            wide("LX Music").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            s(1220, windows_sys::Win32::UI::HiDpi::GetDpiForSystem() as i32).min(GetSystemMetrics(SM_CXSCREEN)),
            s(780, windows_sys::Win32::UI::HiDpi::GetDpiForSystem() as i32).min(GetSystemMetrics(SM_CYSCREEN)-48),
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        if hwnd.is_null() {
            return Err("创建主窗口失败".into());
        }
        frame::begin(hwnd);
        DragAcceptFiles(hwnd, 1);
        if opts.screenshot_path.is_none() {
            instance::mark(hwnd);
        }

        let dpi = (GetDpiForWindow(hwnd) as i32).max(96);
        let fonts = create_fonts(dpi,16,400,"");

        let is_screenshot = opts.screenshot_path.is_some();
        let (search_hwnd, url_hwnd) = if !is_screenshot {
            let eh = CreateWindowExW(
                0,
                wide("EDIT").as_ptr(),
                wide(&initial_query).as_ptr(),
                WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
                s(32, dpi),
                s(19, dpi),
                s(136, dpi),
                s(20, dpi),
                hwnd,
                SEARCH_EDIT_ID as HMENU,
                hinst,
                null(),
            );
            SendMessageW(eh, WM_SETFONT, fonts[0] as usize, 0);
            let orig = SetWindowLongPtrW(eh, GWLP_WNDPROC, edit_subclass_proc as *const () as isize);
            ORIG_EDIT_PROC.with(|c| *c.borrow_mut() = orig);

            let uh = CreateWindowExW(
                0,
                wide("EDIT").as_ptr(),
                wide("").as_ptr(),
                WS_CHILD | ES_AUTOHSCROLL as u32,
                0,
                0,
                s(360, dpi),
                s(20, dpi),
                hwnd,
                URL_EDIT_ID as HMENU,
                hinst,
                null(),
            );
            SendMessageW(uh, WM_SETFONT, fonts[0] as usize, 0);
            let orig_u =
                SetWindowLongPtrW(uh, GWLP_WNDPROC, url_edit_subclass_proc as *const () as isize);
            ORIG_URL_EDIT_PROC.with(|c| *c.borrow_mut() = orig_u);
            (eh, uh)
        } else {
            (null_mut(), null_mut())
        };

        STATE.with(|cell| {
            *cell.borrow_mut() = Some(UiState {
                kernel,
                page: initial_page,
                prev_page: "home".into(),
                catalog_view: None,
                found: "charts",
                plugin_group: initial_group,
                search_source: init_search_src,
                search_lists: initial_lists,
                last_query: initial_query,
                chart_tab: "all".into(),
                popover: initial_popover,
                key_scroll: 0,
                popover_anchor: RECT::default(),
                web_url: opts.web_url.clone(),
                dpi,
                list_region:RECT::default(),
                side_region:RECT::default(),
                split: Default::default(),
                tone: Default::default(),
                list_offset:0,
                effect_filter: String::new(),
                effect_typing: false,
                effects_vst: false,
                drag: None,
                scrolls: Default::default(),
                recognize_mic: false,
                pace: 0,
                focus_search: false,
                bars: Default::default(),
                deck: Default::default(),
                scroll_y: 0,
                glide: None,
                still: false,
                places: Default::default(),
                been: Vec::new(),
                locate: false,
                picked: Default::default(),
                hits: Vec::new(),
                font_size:16,
                font_weight:400,
                font_family:String::new(),
                fonts,
                search_hwnd,
                url_hwnd,
                settings_find: String::new(),
                settings_more: Vec::new(),
                settings_tab: lx_contract::settings::TABS.iter().find(|t| opts.initial_view.strip_prefix("settings:") == Some(t.0)).map_or("play", |t| t.0),
                searching: false,
                download_tab: "all",
                jobs_small: false,
                is_screenshot,
                edit_bg_brush: null_mut(),
                edit_bg_color: 0,
                edit_fg_color: 0,
                last_dark: None,
                backdrop: Default::default(),
                motion: Default::default(),
                hover_pt: None,
                hints: Vec::new(),
                hinted: None,
                meters: (vec![], std::time::Instant::now()),
                live: None,
                live_rest: 33,
                live_at: std::time::Instant::now(),
                still_until: None,
                notice: (None, std::time::Instant::now()),
                notice_until: None,
                stage: Default::default(),
                talk: Default::default(),
                search_box: Default::default(),
                controls: true,
                categories: false,
                screen: if is_screenshot { Default::default() } else { video::Screen::new(hwnd) },
                transport: RECT::default(),
                now: RECT::default(),
                arrange: Default::default(),
                queue: Default::default(),
                reorder: Default::default(),
                find: Default::default(),
                let_go: false,
                plugin_query: String::new(),
                hub_side: 0,
                hub_region: rc(0, 0, 0, 0),
                hub_cards: Vec::new(),
                hub_pick: false,
                canvas: Default::default(),
                look: None,
                drawn_ms: 0,
                drawn_at: None,
                covers_seen: 0,
            });
        });

        if let Some(ref shot_path) = opts.screenshot_path {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            UpdateWindow(hwnd);
            // Pictures and lists arrive while the page is drawn again and again.
            let until = std::time::Instant::now() + opts.screenshot_wait;
            while std::time::Instant::now() < until {
                save_window_bmp(hwnd, shot_path)?;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let res = save_window_bmp(hwnd, shot_path);
            DestroyWindow(hwnd);
            typography::clear();
            // Letter outlines belong to GDI+: freed after its end they would bring the program down.
            drop(STATE.with(|cell| cell.borrow_mut().take()));
            GdiplusShutdown(gp_token);
            return res;
        }

        SetTimer(hwnd, 1, 250, None);
        let (last, full) = picked::state().map_or((None, false), |s| (s.options.window, s.options.start_full));
        let hidden = opts.hidden && tray::hide(hwnd).is_ok();
        if !tray::put_back(hwnd, last, hidden) && !hidden {
            ShowWindow(hwnd, SW_SHOW);
        }
        if full && !hidden {
            video::toggle_full(hwnd);
        }
        UpdateWindow(hwnd);
        if hidden {
            // `taskkill` asks the first window of a program to close. GDI+ has a hidden one too, made by a thread
            // of its own, at times later than this one.
            SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        if opts.browser {
            tray::in_browser(hwnd);
        }
        instance::start(hwnd, opts.open);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        KillTimer(hwnd, 1);
        typography::clear();
        // Letter outlines belong to GDI+: freed after its end they would bring the program down.
        drop(STATE.with(|cell| cell.borrow_mut().take()));
        GdiplusShutdown(gp_token);
    }
    std::result::Result::Ok(())
}
