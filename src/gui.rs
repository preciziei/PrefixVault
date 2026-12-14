use std::cell::RefCell;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use prefixvault::{
    cmp_numeric_id, dir_kb, doctor_report, human_kb, is_nonsteam_id, missing_compat_message,
    open_in_file_manager, save_hits, Engine, EngineOptions, PrefixInfo, NO_SAVES,
};

use crate::cli::format_doctor_text;

#[repr(C)]
struct PvRow {
    name: *const c_char,
    appid: *const c_char,
    proton: *const c_char,
    last_played: *const c_char,
    size: *const c_char,
    status: *const c_char,
}

#[repr(C)]
struct PvHost {
    ctx: *mut c_void,
    on_refresh: Option<extern "C" fn(*mut c_void)>,
    on_link: Option<extern "C" fn(*mut c_void)>,
    on_prune: Option<extern "C" fn(*mut c_void)>,
    on_doctor: Option<extern "C" fn(*mut c_void)>,
    on_backup: Option<extern "C" fn(*mut c_void)>,
    on_delete: Option<extern "C" fn(*mut c_void)>,
    on_open_folder: Option<extern "C" fn(*mut c_void, c_int)>,
    on_open_saves: Option<extern "C" fn(*mut c_void, c_int)>,
    on_open_game: Option<extern "C" fn(*mut c_void, c_int)>,
    on_filter: Option<extern "C" fn(*mut c_void, *const c_char)>,
    on_hide_proton: Option<extern "C" fn(*mut c_void, c_int)>,
    on_library: Option<extern "C" fn(*mut c_void, c_int)>,
    on_sort: Option<extern "C" fn(*mut c_void, c_int)>,
    on_select: Option<extern "C" fn(*mut c_void, c_int)>,
    on_backup_confirm: Option<extern "C" fn(*mut c_void, *const c_char)>,
    on_delete_confirm: Option<extern "C" fn(*mut c_void, *const c_char)>,
    on_save_open: Option<extern "C" fn(*mut c_void, *const c_char)>,
    on_poll: Option<extern "C" fn(*mut c_void)>,
}

#[repr(C)]
struct PvWindow {
    _private: [u8; 0],
}

extern "C" {
    fn pv_open(host: PvHost) -> *mut PvWindow;
    fn pv_exec(win: *mut PvWindow) -> c_int;
    fn pv_set_rows(win: *mut PvWindow, rows: *const PvRow, count: usize, selected: c_int);
    fn pv_set_libraries(
        win: *mut PvWindow,
        names: *const *const c_char,
        count: usize,
        index: c_int,
    );
    fn pv_set_stats(
        win: *mut PvWindow,
        count: *const c_char,
        hidden: *const c_char,
        total: *const c_char,
        selected: *const c_char,
    );
    fn pv_set_actions_enabled(win: *mut PvWindow, enabled: c_int);
    fn pv_set_sort(win: *mut PvWindow, column: c_int, descending: c_int);
    fn pv_show_message(win: *mut PvWindow, text: *const c_char, timeout_ms: c_int);
    fn pv_show_doctor(win: *mut PvWindow, body: *const c_char);
    fn pv_show_saves(
        win: *mut PvWindow,
        heading: *const c_char,
        lines: *const *const c_char,
        paths: *const *const c_char,
        count: usize,
        empty: *const c_char,
    );
    fn pv_show_delete(
        win: *mut PvWindow,
        appid: *const c_char,
        game: *const c_char,
        saves: *const c_char,
    );
    fn pv_show_backup(win: *mut PvWindow, path: *const c_char);
    fn pv_set_backup_error(win: *mut PvWindow, error: *const c_char);
    fn pv_set_delete_error(win: *mut PvWindow, error: *const c_char);
    fn pv_close_backup(win: *mut PvWindow);
    fn pv_close_delete(win: *mut PvWindow);
}

struct RowData {
    info: PrefixInfo,
    size: String,
    kb: Option<u64>,
}

struct GuiState {
    generation: u64,
    rows: Vec<RowData>,
    filter: String,
    library_index: usize,
    libraries: Vec<Option<PathBuf>>,
    sort_col: i32,
    sort_desc: bool,
    offline: bool,
    hide_proton: bool,
    current_key: Option<String>,
}

struct App {
    state: RefCell<GuiState>,
    tx: Sender<Update>,
    rx: Receiver<Update>,
    win: *mut PvWindow,
    pending_delete: RefCell<Option<PrefixInfo>>,
    pending_backup: RefCell<Option<PrefixInfo>>,
}

enum Update {
    Loaded {
        generation: u64,
        rows: Vec<RowData>,
        libraries: Vec<PathBuf>,
        warnings: Vec<String>,
        error: Option<String>,
        prefer: Option<PathBuf>,
    },
    Size {
        generation: u64,
        key: String,
        kb: u64,
    },
    Status(String),
    Reload,
}

pub fn run(dir: Option<PathBuf>, offline: bool) -> i32 {
    if !display_present() {
        eprintln!("prefixvault: no graphical display detected");
        return 1;
    }
    let (tx, rx) = mpsc::channel();
    let app = Box::new(App {
        state: RefCell::new(GuiState {
            generation: 0,
            rows: Vec::new(),
            filter: String::new(),
            library_index: 0,
            libraries: vec![None],
            sort_col: 3,
            sort_desc: true,
            offline,
            hide_proton: false,
            current_key: None,
        }),
        tx,
        rx,
        win: std::ptr::null_mut(),
        pending_delete: RefCell::new(None),
        pending_backup: RefCell::new(None),
    });
    let ctx = Box::into_raw(app);
    let host = PvHost {
        ctx: ctx.cast(),
        on_refresh: Some(on_refresh),
        on_link: Some(on_link),
        on_prune: Some(on_prune),
        on_doctor: Some(on_doctor),
        on_backup: Some(on_backup),
        on_delete: Some(on_delete),
        on_open_folder: Some(on_open_folder),
        on_open_saves: Some(on_open_saves),
        on_open_game: Some(on_open_game),
        on_filter: Some(on_filter),
        on_hide_proton: Some(on_hide_proton),
        on_library: Some(on_library),
        on_sort: Some(on_sort),
        on_select: Some(on_select),
        on_backup_confirm: Some(on_backup_confirm),
        on_delete_confirm: Some(on_delete_confirm),
        on_save_open: Some(on_save_open),
        on_poll: Some(on_poll),
    };
    // SAFETY: `host` pointers stay valid until `ctx` is dropped after the event loop.
    let win = unsafe { pv_open(host) };
    if win.is_null() {
        eprintln!("prefixvault: could not open the window");
        // SAFETY: `ctx` came from `Box::into_raw` and has not been freed.
        drop(unsafe { Box::from_raw(ctx) });
        return 1;
    }
    // SAFETY: `ctx` is the only pointer to this box, and the event loop has not started.
    unsafe { (*ctx).win = win };
    show_message(unsafe { &*ctx }, "Loading…", 0);
    // SAFETY: the event loop has not started, so no callback is using `ctx`.
    start_load(unsafe { &*ctx }, dir);
    // SAFETY: `win` was returned by `pv_open` and stays alive for `pv_exec`.
    let code = unsafe { pv_exec(win) };
    // SAFETY: callbacks have stopped; `ctx` is still the unique owner.
    drop(unsafe { Box::from_raw(ctx) });
    code
}

fn display_present() -> bool {
    #[cfg(target_os = "macos")]
    {
        true
    }
    #[cfg(not(target_os = "macos"))]
    {
        fn set_nonempty(key: &str) -> bool {
            std::env::var_os(key).is_some_and(|value| !value.is_empty())
        }
        set_nonempty("DISPLAY") || set_nonempty("WAYLAND_DISPLAY")
    }
}

fn with_app(ctx: *mut c_void, f: impl FnOnce(&App)) {
    if ctx.is_null() {
        return;
    }
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: `ctx` is the `App` box created in `run` and freed only after `pv_exec`.
        f(unsafe { &*ctx.cast::<App>() });
    }));
}

extern "C" fn on_refresh(ctx: *mut c_void) {
    with_app(ctx, |app| start_load(app, None));
}

extern "C" fn on_link(ctx: *mut c_void) {
    with_app(ctx, |app| {
        let (dir, offline) = {
            let state = app.state.borrow();
            (selected_library(&state), state.offline)
        };
        let tx = app.tx.clone();
        std::thread::spawn(move || {
            let message = link_libraries(dir, offline).unwrap_or_else(|err| err);
            let _ = tx.send(Update::Status(message));
            let _ = tx.send(Update::Reload);
        });
    });
}

extern "C" fn on_prune(ctx: *mut c_void) {
    with_app(ctx, |app| {
        let (dir, offline) = {
            let state = app.state.borrow();
            (selected_library(&state), state.offline)
        };
        let tx = app.tx.clone();
        std::thread::spawn(move || {
            let message = prune_libraries(dir, offline).unwrap_or_else(|err| err);
            let _ = tx.send(Update::Status(message));
            let _ = tx.send(Update::Reload);
        });
    });
}

extern "C" fn on_doctor(ctx: *mut c_void) {
    with_app(ctx, |app| {
        let (dir, offline) = {
            let state = app.state.borrow();
            (selected_library(&state), state.offline)
        };
        let body = match doctor_report(&EngineOptions {
            dir_flag: dir,
            offline,
        }) {
            Ok(report) => {
                let mut body = format_doctor_text(&report, false);
                if !report.ok {
                    body.push_str("\nDoctor reported a problem.\n");
                }
                body
            }
            Err(err) => err.message,
        };
        let text = cstring(&body);
        // SAFETY: `text` is alive for the call, and Qt copies it before returning.
        unsafe { pv_show_doctor(app.win, text.as_ptr()) };
    });
}

extern "C" fn on_backup(ctx: *mut c_void) {
    with_app(ctx, |app| {
        let Some(info) = selected_info(app) else {
            return;
        };
        let path = default_backup_path(&info);
        *app.pending_backup.borrow_mut() = Some(info);
        let text = cstring(&path);
        unsafe { pv_show_backup(app.win, text.as_ptr()) };
    });
}

extern "C" fn on_delete(ctx: *mut c_void) {
    with_app(ctx, |app| {
        let Some(info) = selected_info(app) else {
            return;
        };
        if let Err(err) = Engine::load(EngineOptions {
            dir_flag: Some(info.library.clone()),
            offline: true,
        })
        .assert_deletable(&info.library, &info.appid)
        {
            show_message(app, &err.message, 8000);
            return;
        }
        let hits = save_hits(&info.library, &info.appid);
        let saves = if hits.is_empty() {
            NO_SAVES.to_string()
        } else {
            hits.iter()
                .map(|hit| format!("{}  {}", human_kb(hit.kb), hit.label))
                .collect::<Vec<_>>()
                .join("\n")
        };
        *app.pending_delete.borrow_mut() = Some(info.clone());
        let appid = cstring(&info.appid);
        let game = cstring(&info.name);
        let saves = cstring(&saves);
        unsafe { pv_show_delete(app.win, appid.as_ptr(), game.as_ptr(), saves.as_ptr()) };
    });
}

extern "C" fn on_open_folder(ctx: *mut c_void, row: c_int) {
    with_app(ctx, |app| {
        let Some(info) = info_at(app, row) else {
            return;
        };
        if let Err(err) = open_in_file_manager(&info.path) {
            show_message(app, &err.message, 8000);
        }
    });
}

extern "C" fn on_open_game(ctx: *mut c_void, row: c_int) {
    with_app(ctx, |app| {
        let Some(info) = info_at(app, row) else {
            return;
        };
        let engine = Engine::load(EngineOptions {
            dir_flag: None,
            offline: true,
        });
        let Some(path) = engine.game_dir(&info.library, &info.appid) else {
            show_message(app, "No game folder for this prefix.", 8000);
            return;
        };
        if let Err(err) = open_in_file_manager(&path) {
            show_message(app, &err.message, 8000);
        }
    });
}

extern "C" fn on_open_saves(ctx: *mut c_void, row: c_int) {
    with_app(ctx, |app| {
        let Some(info) = info_at(app, row) else {
            return;
        };
        let hits = save_hits(&info.library, &info.appid);
        let heading = format!("Saves for {}", info.name);
        let lines: Vec<String> = hits
            .iter()
            .map(|hit| format!("{}  {}", human_kb(hit.kb), hit.label))
            .collect();
        let paths: Vec<String> = hits
            .iter()
            .map(|hit| hit.path.display().to_string())
            .collect();
        let heading = cstring(&heading);
        let line_owned: Vec<CString> = lines.iter().map(|line| cstring(line)).collect();
        let path_owned: Vec<CString> = paths.iter().map(|path| cstring(path)).collect();
        let line_ptrs: Vec<*const c_char> = line_owned.iter().map(|text| text.as_ptr()).collect();
        let path_ptrs: Vec<*const c_char> = path_owned.iter().map(|text| text.as_ptr()).collect();
        let empty = cstring(NO_SAVES);
        unsafe {
            pv_show_saves(
                app.win,
                heading.as_ptr(),
                line_ptrs.as_ptr(),
                path_ptrs.as_ptr(),
                line_ptrs.len(),
                empty.as_ptr(),
            );
        }
    });
}

extern "C" fn on_filter(ctx: *mut c_void, text: *const c_char) {
    with_app(ctx, |app| {
        app.state.borrow_mut().filter = from_c(text);
        sync_view(app);
    });
}

extern "C" fn on_hide_proton(ctx: *mut c_void, hide: c_int) {
    with_app(ctx, |app| {
        app.state.borrow_mut().hide_proton = hide != 0;
        sync_view(app);
    });
}

extern "C" fn on_library(ctx: *mut c_void, index: c_int) {
    with_app(ctx, |app| {
        if index >= 0 {
            let mut state = app.state.borrow_mut();
            let index = index as usize;
            if index < state.libraries.len() {
                state.library_index = index;
            }
        }
        sync_view(app);
    });
}

extern "C" fn on_sort(ctx: *mut c_void, column: c_int) {
    with_app(ctx, |app| {
        {
            let mut state = app.state.borrow_mut();
            if state.sort_col == column {
                state.sort_desc = !state.sort_desc;
            } else {
                state.sort_col = column;
                state.sort_desc = matches!(column, 3 | 4);
            }
        }
        sync_view(app);
    });
}

extern "C" fn on_select(ctx: *mut c_void, row: c_int) {
    with_app(ctx, |app| {
        let key = info_at(app, row).map(|info| row_key(&info));
        app.state.borrow_mut().current_key = key;
        sync_chrome(app);
    });
}

extern "C" fn on_backup_confirm(ctx: *mut c_void, path: *const c_char) {
    with_app(ctx, |app| {
        let Some(info) = app.pending_backup.borrow().clone() else {
            return;
        };
        let dest = PathBuf::from(from_c(path));
        let offline = app.state.borrow().offline;
        match write_backup_file(&info, &dest, offline) {
            Ok(message) => {
                unsafe { pv_close_backup(app.win) };
                show_message(app, &message, 8000);
            }
            Err(message) => {
                let text = cstring(&message);
                unsafe { pv_set_backup_error(app.win, text.as_ptr()) };
            }
        }
    });
}

extern "C" fn on_delete_confirm(ctx: *mut c_void, typed: *const c_char) {
    with_app(ctx, |app| {
        let Some(info) = app.pending_delete.borrow().clone() else {
            return;
        };
        if from_c(typed) != info.appid {
            let text = cstring("confirmation did not match; nothing deleted");
            unsafe { pv_set_delete_error(app.win, text.as_ptr()) };
            return;
        }
        match delete_one(&info) {
            Ok(message) => {
                unsafe { pv_close_delete(app.win) };
                show_message(app, &message, 8000);
                start_load(app, None);
            }
            Err(message) => {
                let text = cstring(&message);
                unsafe { pv_set_delete_error(app.win, text.as_ptr()) };
            }
        }
    });
}

extern "C" fn on_save_open(ctx: *mut c_void, path: *const c_char) {
    with_app(ctx, |app| {
        if let Err(err) = open_in_file_manager(Path::new(&from_c(path))) {
            show_message(app, &err.message, 8000);
        }
    });
}

extern "C" fn on_poll(ctx: *mut c_void) {
    with_app(ctx, |app| {
        let mut batch = Vec::new();
        while let Ok(update) = app.rx.try_recv() {
            batch.push(update);
        }
        for update in batch {
            apply_update(app, update);
        }
    });
}

fn start_load(app: &App, prefer: Option<PathBuf>) {
    let (generation, offline, prefer) = {
        let mut state = app.state.borrow_mut();
        state.generation = state.generation.wrapping_add(1);
        let prefer = prefer.or_else(|| selected_library(&state));
        (state.generation, state.offline, prefer)
    };
    show_message(app, "Loading…", 0);
    let tx = app.tx.clone();
    std::thread::spawn(move || {
        let loaded = load_rows(offline);
        let _ = tx.send(Update::Loaded {
            generation,
            rows: loaded.rows,
            libraries: loaded.libraries,
            warnings: loaded.warnings,
            error: loaded.error,
            prefer,
        });
    });
}

struct LoadResult {
    rows: Vec<RowData>,
    libraries: Vec<PathBuf>,
    warnings: Vec<String>,
    error: Option<String>,
}

fn load_rows(offline: bool) -> LoadResult {
    let mut engine = Engine::load(EngineOptions {
        dir_flag: None,
        offline,
    });
    if engine.selected().is_empty() {
        return LoadResult {
            rows: Vec::new(),
            libraries: Vec::new(),
            warnings: Vec::new(),
            error: engine
                .load_error()
                .map(str::to_string)
                .or_else(|| Some(missing_compat_message().to_string())),
        };
    }
    engine.prefetch();
    let warnings = engine.take_warnings();
    let libraries = engine.selected().to_vec();
    let rows = engine
        .prefixes(false)
        .into_iter()
        .map(|info| RowData {
            info,
            size: "…".to_string(),
            kb: None,
        })
        .collect::<Vec<_>>();
    LoadResult {
        rows,
        libraries,
        warnings,
        error: None,
    }
}

fn apply_update(app: &App, update: Update) {
    match update {
        Update::Status(text) => show_message(app, &text, 8000),
        Update::Size {
            generation,
            key,
            kb,
        } => {
            if app.state.borrow().generation != generation {
                return;
            }
            if let Some(row) = app
                .state
                .borrow_mut()
                .rows
                .iter_mut()
                .find(|row| row_key(&row.info) == key)
            {
                row.kb = Some(kb);
                row.size = human_kb(kb);
            }
            sync_view(app);
        }
        Update::Loaded {
            generation,
            rows,
            libraries,
            warnings,
            error,
            prefer,
        } => {
            if app.state.borrow().generation != generation {
                return;
            }
            {
                let mut state = app.state.borrow_mut();
                state.rows = rows;
                state.libraries = std::iter::once(None)
                    .chain(libraries.iter().cloned().map(Some))
                    .collect();
                if let Some(prefer) = prefer.as_ref() {
                    if let Some(index) = libraries.iter().position(|path| same_dir(path, prefer)) {
                        state.library_index = index + 1;
                    }
                }
                if state.library_index >= state.libraries.len() {
                    state.library_index = 0;
                }
            }
            push_libraries(app);
            sync_view(app);
            if let Some(error) = error {
                show_message(app, &error, 0);
            } else if let Some(warning) = warnings.first() {
                show_message(app, warning, 8000);
            } else {
                show_message(app, "", 0);
            }
            spawn_sizes(app);
        }
        Update::Reload => start_load(app, None),
    }
}

fn spawn_sizes(app: &App) {
    let generation = app.state.borrow().generation;
    let jobs: Vec<(String, PathBuf)> = app
        .state
        .borrow()
        .rows
        .iter()
        .map(|row| (row_key(&row.info), row.info.path.clone()))
        .collect();
    if jobs.is_empty() {
        return;
    }
    let queue = std::sync::Arc::new(std::sync::Mutex::new(jobs));
    let workers = queue.lock().map(|jobs| jobs.len().clamp(1, 4)).unwrap_or(1);
    for _ in 0..workers {
        let queue = std::sync::Arc::clone(&queue);
        let tx = app.tx.clone();
        std::thread::spawn(move || loop {
            let next = queue.lock().ok().and_then(|mut jobs| jobs.pop());
            let Some((key, path)) = next else {
                break;
            };
            let kb = dir_kb(&path);
            let _ = tx.send(Update::Size {
                generation,
                key,
                kb,
            });
        });
    }
}

fn sync_view(app: &App) {
    let (indices, selected, sort_col, sort_desc) = {
        let state = app.state.borrow();
        let indices = visible_indices(&state);
        let selected = state.current_key.as_ref().and_then(|key| {
            indices
                .iter()
                .position(|index| row_key(&state.rows[*index].info) == *key)
        });
        (indices, selected, state.sort_col, state.sort_desc)
    };
    if selected.is_none() {
        app.state.borrow_mut().current_key = None;
    }
    push_rows(
        app,
        &indices,
        selected.map(|index| index as c_int).unwrap_or(-1),
    );
    push_stats(app, &indices);
    if !app.win.is_null() {
        unsafe { pv_set_sort(app.win, sort_col, if sort_desc { 1 } else { 0 }) };
    }
}

fn sync_chrome(app: &App) {
    let indices = visible_indices(&app.state.borrow());
    push_stats(app, &indices);
    let enabled = app.state.borrow().current_key.is_some();
    if !app.win.is_null() {
        unsafe { pv_set_actions_enabled(app.win, if enabled { 1 } else { 0 }) };
    }
}

fn push_rows(app: &App, indices: &[usize], selected: c_int) {
    if app.win.is_null() {
        return;
    }
    let state = app.state.borrow();
    let owned: Vec<[CString; 6]> = indices
        .iter()
        .map(|index| {
            let row = &state.rows[*index];
            [
                cstring(&row.info.name),
                cstring(&row.info.appid),
                cstring(&row.info.proton_label),
                cstring(&row.info.last_played_label),
                cstring(&row.size),
                cstring(status_of(&row.info)),
            ]
        })
        .collect();
    let rows: Vec<PvRow> = owned
        .iter()
        .map(|fields| PvRow {
            name: fields[0].as_ptr(),
            appid: fields[1].as_ptr(),
            proton: fields[2].as_ptr(),
            last_played: fields[3].as_ptr(),
            size: fields[4].as_ptr(),
            status: fields[5].as_ptr(),
        })
        .collect();
    unsafe { pv_set_rows(app.win, rows.as_ptr(), rows.len(), selected) };
}

fn push_libraries(app: &App) {
    if app.win.is_null() {
        return;
    }
    let state = app.state.borrow();
    let names: Vec<String> = state
        .libraries
        .iter()
        .map(|path| match path {
            None => "All libraries".to_string(),
            Some(path) => path.display().to_string(),
        })
        .collect();
    let owned: Vec<CString> = names.iter().map(|name| cstring(name)).collect();
    let ptrs: Vec<*const c_char> = owned.iter().map(|name| name.as_ptr()).collect();
    let index = state.library_index as c_int;
    unsafe { pv_set_libraries(app.win, ptrs.as_ptr(), ptrs.len(), index) };
}

fn push_stats(app: &App, indices: &[usize]) {
    if app.win.is_null() {
        return;
    }
    let state = app.state.borrow();
    let mut total = 0u64;
    let mut pending = false;
    for index in indices {
        match state.rows[*index].kb {
            Some(kb) => total = total.saturating_add(kb),
            None => pending = true,
        }
    }
    let total_text = if indices.is_empty() || pending {
        "Total …".to_string()
    } else {
        format!("Total {}", human_kb(total))
    };
    let hidden = hidden_proton_count(&state);
    let hidden_text = if state.hide_proton {
        format!("{hidden} Proton hidden")
    } else {
        String::new()
    };
    let selected_text = selected_summary(&state, indices);
    let count_text = format!("{} prefixes", indices.len());
    let count = cstring(&count_text);
    let hidden = cstring(&hidden_text);
    let total = cstring(&total_text);
    let selected = cstring(&selected_text);
    unsafe {
        pv_set_stats(
            app.win,
            count.as_ptr(),
            hidden.as_ptr(),
            total.as_ptr(),
            selected.as_ptr(),
        );
    }
}

fn visible_indices(state: &GuiState) -> Vec<usize> {
    let mut indices: Vec<usize> = state
        .rows
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            library_matches(state, &row.info.library)
                && filter_matches(&state.filter, &row.info)
                && !(state.hide_proton && is_proton_prefix(&row.info.name))
        })
        .map(|(index, _)| index)
        .collect();
    indices.sort_by(|left, right| {
        let ordering = cmp_rows(&state.rows[*left], &state.rows[*right], state.sort_col);
        if state.sort_desc {
            ordering.reverse()
        } else {
            ordering
        }
    });
    indices
}

fn hidden_proton_count(state: &GuiState) -> usize {
    if !state.hide_proton {
        return 0;
    }
    state
        .rows
        .iter()
        .filter(|row| {
            library_matches(state, &row.info.library)
                && filter_matches(&state.filter, &row.info)
                && is_proton_prefix(&row.info.name)
        })
        .count()
}

fn library_matches(state: &GuiState, library: &Path) -> bool {
    match state.libraries.get(state.library_index) {
        Some(Some(path)) => path == library,
        _ => true,
    }
}

fn filter_matches(filter: &str, info: &PrefixInfo) -> bool {
    if filter.is_empty() {
        return true;
    }
    let needle = filter.to_lowercase();
    info.name.to_lowercase().contains(&needle) || info.appid.to_lowercase().contains(&needle)
}

fn is_proton_prefix(name: &str) -> bool {
    name.trim().to_lowercase().starts_with("proton")
}

fn cmp_rows(left: &RowData, right: &RowData, column: i32) -> std::cmp::Ordering {
    match column {
        0 => left
            .info
            .name
            .to_lowercase()
            .cmp(&right.info.name.to_lowercase()),
        1 => cmp_numeric_id(&left.info.appid, &right.info.appid),
        2 => left.info.proton_label.cmp(&right.info.proton_label),
        4 => left.kb.unwrap_or(0).cmp(&right.kb.unwrap_or(0)),
        5 => status_of(&left.info).cmp(status_of(&right.info)),
        _ => left
            .info
            .last_played
            .unwrap_or(0)
            .cmp(&right.info.last_played.unwrap_or(0))
            .then_with(|| cmp_numeric_id(&left.info.appid, &right.info.appid)),
    }
}

fn selected_summary(state: &GuiState, indices: &[usize]) -> String {
    let Some(key) = state.current_key.as_ref() else {
        return String::new();
    };
    let Some(index) = indices
        .iter()
        .find(|index| row_key(&state.rows[**index].info) == *key)
    else {
        return String::new();
    };
    let row = &state.rows[*index];
    format!(
        "{} · {} · Proton {} · {} · {}",
        row.info.name, row.info.appid, row.info.proton_label, row.info.last_played_label, row.size
    )
}

fn info_at(app: &App, index: c_int) -> Option<PrefixInfo> {
    if index < 0 {
        return None;
    }
    let state = app.state.borrow();
    let indices = visible_indices(&state);
    let row = indices.get(index as usize)?;
    Some(state.rows[*row].info.clone())
}

fn selected_info(app: &App) -> Option<PrefixInfo> {
    let state = app.state.borrow();
    let key = state.current_key.as_ref()?;
    state
        .rows
        .iter()
        .find(|row| row_key(&row.info) == *key)
        .map(|row| row.info.clone())
}

fn status_of(info: &PrefixInfo) -> &'static str {
    if info.appid == "0" {
        "Shared"
    } else if is_nonsteam_id(&info.appid) {
        "Shortcut"
    } else if info.orphan {
        "Orphan"
    } else {
        "Installed"
    }
}

fn row_key(info: &PrefixInfo) -> String {
    format!("{}\t{}", info.library.display(), info.appid)
}

fn selected_library(state: &GuiState) -> Option<PathBuf> {
    match state.libraries.get(state.library_index) {
        Some(Some(path)) => Some(path.clone()),
        _ => None,
    }
}

fn same_dir(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

fn show_message(app: &App, text: &str, timeout_ms: c_int) {
    if app.win.is_null() {
        return;
    }
    let text = cstring(text);
    unsafe { pv_show_message(app.win, text.as_ptr(), timeout_ms) };
}

fn cstring(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_else(|_| CString::new("").expect("empty"))
}

fn from_c(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: Qt passes a NUL-terminated UTF-8 buffer that stays valid for the callback.
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

fn default_backup_path(info: &PrefixInfo) -> String {
    let file = backup_name(&info.name, &info.appid);
    let dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    dir.join(file).display().to_string()
}

fn backup_name(name: &str, id: &str) -> String {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let safe = name.replace(' ', "_");
    let filtered: String = safe
        .chars()
        .filter(|ch| ch.is_alphanumeric() || "_.()-".contains(*ch))
        .collect();
    let stem = if filtered.is_empty() {
        "prefix".to_string()
    } else {
        filtered
    };
    format!("{stem}-{id}-{stamp}.tar.gz")
}

fn write_backup_file(info: &PrefixInfo, dest: &Path, offline: bool) -> Result<String, String> {
    let mut engine = Engine::open(EngineOptions {
        dir_flag: Some(info.library.clone()),
        offline,
    })
    .map_err(|err| err.message)?;
    let out = engine
        .prepare_backup(&info.library, &info.appid, dest)
        .map_err(|err| err.message)?;
    engine
        .write_backup(&info.library, &info.appid, &out)
        .map_err(|err| err.message)?;
    let hits = save_hits(&info.library, &info.appid);
    let mut message = format!("Wrote {}", out.display());
    if hits.is_empty() {
        message.push_str(". ");
        message.push_str(NO_SAVES);
    }
    Ok(message)
}

fn delete_one(info: &PrefixInfo) -> Result<String, String> {
    let engine = Engine::open(EngineOptions {
        dir_flag: Some(info.library.clone()),
        offline: true,
    })
    .map_err(|err| err.message)?;
    let removed = engine
        .delete_prefix(&info.library, &info.appid)
        .map_err(|err| err.message)?;
    Ok(format!("Removed {}", removed.display()))
}

fn link_libraries(dir: Option<PathBuf>, offline: bool) -> Result<String, String> {
    let mut engine = Engine::open(EngineOptions {
        dir_flag: dir,
        offline,
    })
    .map_err(|err| err.message)?;
    engine.prefetch();
    let warnings = engine.take_warnings();
    let selected = engine.selected().to_vec();
    for compat in &selected {
        engine.prepare_link_dir(compat).map_err(|err| err.message)?;
        let ids = engine.app_ids(compat);
        for id in ids {
            let info = engine.describe(compat, &id, false);
            engine
                .remove_links_to(compat, &id)
                .map_err(|err| err.message)?;
            engine
                .place_link(compat, &id, &info.name)
                .map_err(|err| err.message)?;
        }
        let _ = engine.prune(compat).map_err(|err| err.message)?;
    }
    let mut message = format!("Linked named folders in {} libraries", selected.len());
    if let Some(warning) = warnings.first() {
        message.push_str(" — ");
        message.push_str(warning);
    }
    Ok(message)
}

fn prune_libraries(dir: Option<PathBuf>, offline: bool) -> Result<String, String> {
    let mut engine = Engine::open(EngineOptions {
        dir_flag: dir,
        offline,
    })
    .map_err(|err| err.message)?;
    engine.prefetch();
    let selected = engine.selected().to_vec();
    let mut removed = 0usize;
    for compat in &selected {
        removed += engine.prune(compat).map_err(|err| err.message)?.len();
    }
    Ok(format!("Pruned {removed} stale symlinks"))
}

#[cfg(test)]
mod tests {
    use super::is_proton_prefix;

    #[test]
    fn proton_prefix_names() {
        assert!(is_proton_prefix("Proton 11.0"));
        assert!(is_proton_prefix("Proton Hotfix"));
        assert!(is_proton_prefix("  proton experimental"));
        assert!(!is_proton_prefix("Dying Light 2"));
        assert!(!is_proton_prefix("My Proton Game"));
    }
}
