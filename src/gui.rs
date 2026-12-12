use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use steamcompat::{
    cmp_numeric_id, dir_kb, doctor_report, human_kb, is_nonsteam_id, open_in_file_manager,
    save_hits, Engine, EngineOptions, PrefixInfo, NO_SAVES,
};

use crate::cli::format_doctor_text;

slint::include_modules!();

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
    busy: bool,
    current: Option<usize>,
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
    Busy(bool),
    Reload,
}

pub fn run(dir: Option<PathBuf>, offline: bool) -> i32 {
    if !display_present() {
        eprintln!("steamcompat: no graphical display detected");
        return 1;
    }
    let ui = match MainWindow::new() {
        Ok(ui) => ui,
        Err(err) => {
            eprintln!("steamcompat: {err}");
            return 1;
        }
    };
    let text_dialog = match TextDialog::new() {
        Ok(dialog) => dialog,
        Err(err) => {
            eprintln!("steamcompat: {err}");
            return 1;
        }
    };
    let delete_dialog = match DeleteDialog::new() {
        Ok(dialog) => dialog,
        Err(err) => {
            eprintln!("steamcompat: {err}");
            return 1;
        }
    };
    let saves_dialog = match SavesDialog::new() {
        Ok(dialog) => dialog,
        Err(err) => {
            eprintln!("steamcompat: {err}");
            return 1;
        }
    };
    let backup_dialog = match BackupDialog::new() {
        Ok(dialog) => dialog,
        Err(err) => {
            eprintln!("steamcompat: {err}");
            return 1;
        }
    };

    let model: Rc<VecModel<PrefixRow>> = Rc::new(VecModel::from(Vec::new()));
    ui.set_rows(ModelRc::from(model.clone()));
    ui.set_offline(offline);
    ui.set_sort_column(3);
    ui.set_library_names(ModelRc::from(Rc::new(VecModel::from(vec![
        SharedString::from("All Libraries"),
    ]))));

    let (tx, rx) = mpsc::channel::<Update>();
    let state = Rc::new(RefCell::new(GuiState {
        generation: 0,
        rows: Vec::new(),
        filter: String::new(),
        library_index: 0,
        libraries: vec![None],
        sort_col: 3,
        sort_desc: true,
        offline,
        busy: false,
        current: None,
    }));
    let pending_delete: Rc<RefCell<Option<PrefixInfo>>> = Rc::new(RefCell::new(None));
    let pending_backup: Rc<RefCell<Option<PrefixInfo>>> = Rc::new(RefCell::new(None));

    let tx_poll = tx.clone();
    let rx = Rc::new(RefCell::new(rx));
    let poll = slint::Timer::default();
    let state_poll = state.clone();
    let model_poll = model.clone();
    let ui_poll = ui.as_weak();
    let rx_poll = rx.clone();
    poll.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(40),
        move || {
            let mut batch = Vec::new();
            {
                let receiver = rx_poll.borrow();
                while let Ok(update) = receiver.try_recv() {
                    batch.push(update);
                }
            }
            if batch.is_empty() {
                return;
            }
            let Some(ui) = ui_poll.upgrade() else {
                return;
            };
            for update in batch {
                apply_update(&ui, &state_poll, &model_poll, &tx_poll, update);
            }
        },
    );

    wire_actions(
        &ui,
        &text_dialog,
        &delete_dialog,
        &saves_dialog,
        &backup_dialog,
        &state,
        &model,
        &pending_delete,
        &pending_backup,
        tx.clone(),
        dir.clone(),
    );

    let kick = slint::Timer::default();
    let tx_kick = tx.clone();
    let state_kick = state.clone();
    kick.start(
        slint::TimerMode::SingleShot,
        Duration::from_millis(0),
        move || {
            start_load(&state_kick, &tx_kick, dir.clone());
        },
    );

    if ui.run().is_err() {
        eprintln!("steamcompat: the window closed unexpectedly");
        return 1;
    }
    0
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

#[allow(clippy::too_many_arguments)]
fn wire_actions(
    ui: &MainWindow,
    text_dialog: &TextDialog,
    delete_dialog: &DeleteDialog,
    saves_dialog: &SavesDialog,
    backup_dialog: &BackupDialog,
    state: &Rc<RefCell<GuiState>>,
    model: &Rc<VecModel<PrefixRow>>,
    pending_delete: &Rc<RefCell<Option<PrefixInfo>>>,
    pending_backup: &Rc<RefCell<Option<PrefixInfo>>>,
    tx: Sender<Update>,
    _dir: Option<PathBuf>,
) {
    let state_f = state.clone();
    let model_f = model.clone();
    let ui_f = ui.as_weak();
    ui.on_filter_edited(move |text| {
        state_f.borrow_mut().filter = text.to_string();
        state_f.borrow_mut().current = None;
        if let Some(ui) = ui_f.upgrade() {
            ui.set_current_row(-1);
            rebuild_view(&ui, &state_f, &model_f);
        }
    });

    let state_l = state.clone();
    let model_l = model.clone();
    let ui_l = ui.as_weak();
    ui.on_library_selected(move |index| {
        let index = usize::try_from(index).unwrap_or(0);
        {
            let mut state = state_l.borrow_mut();
            if index < state.libraries.len() {
                state.library_index = index;
            }
            state.current = None;
        }
        if let Some(ui) = ui_l.upgrade() {
            ui.set_current_row(-1);
            rebuild_view(&ui, &state_l, &model_l);
        }
    });

    let state_o = state.clone();
    let tx_o = tx.clone();
    ui.on_offline_toggled(move |offline| {
        state_o.borrow_mut().offline = offline;
        start_load(&state_o, &tx_o, None);
    });

    let state_r = state.clone();
    let tx_r = tx.clone();
    ui.on_refresh(move || start_load(&state_r, &tx_r, None));

    let state_s = state.clone();
    let model_s = model.clone();
    let ui_s = ui.as_weak();
    ui.on_sort_clicked(move |column| {
        {
            let mut state = state_s.borrow_mut();
            if state.sort_col == column {
                state.sort_desc = !state.sort_desc;
            } else {
                state.sort_col = column;
                state.sort_desc = matches!(column, 3 | 4);
            }
            state.current = None;
        }
        if let Some(ui) = ui_s.upgrade() {
            ui.set_sort_column(column);
            ui.set_current_row(-1);
            rebuild_view(&ui, &state_s, &model_s);
        }
    });

    let state_row = state.clone();
    let ui_row = ui.as_weak();
    ui.on_row_clicked(move |index| {
        let index = usize::try_from(index).unwrap_or(0);
        state_row.borrow_mut().current = Some(index);
        if let Some(ui) = ui_row.upgrade() {
            ui.set_current_row(index as i32);
        }
    });

    let ui_open = ui.as_weak();
    let state_open = state.clone();
    let model_open = model.clone();
    ui.on_open_prefix(move || {
        let Some(info) = selected_info(&state_open, &model_open) else {
            return;
        };
        if let Err(err) = open_in_file_manager(&info.path) {
            if let Some(ui) = ui_open.upgrade() {
                ui.set_status_text(err.message.into());
            }
        }
    });

    let saves = saves_dialog.as_weak();
    let state_saves = state.clone();
    let model_saves = model.clone();
    let ui_saves = ui.as_weak();
    ui.on_open_saves(move || {
        let Some(info) = selected_info(&state_saves, &model_saves) else {
            return;
        };
        let hits = save_hits(&info.library, &info.appid);
        let Some(dialog) = saves.upgrade() else {
            return;
        };
        if hits.is_empty() {
            dialog.set_paths(ModelRc::from(Rc::new(VecModel::from(
                Vec::<SharedString>::new(),
            ))));
            dialog.set_empty_text(NO_SAVES.into());
        } else {
            let lines: Vec<SharedString> = hits
                .iter()
                .map(|hit| {
                    SharedString::from(format!("{}  {}", human_kb(hit.kb), hit.path.display()))
                })
                .collect();
            dialog.set_paths(ModelRc::from(Rc::new(VecModel::from(lines))));
        }
        if let Some(ui) = ui_saves.upgrade() {
            ui.set_status_text(format!("Saves for {}", info.name).into());
        }
        let _ = dialog.show();
    });

    let saves_open = saves_dialog.as_weak();
    saves_dialog.on_open(move |text| {
        let path = path_from_save_line(&text);
        if let Err(err) = open_in_file_manager(Path::new(&path)) {
            if let Some(dialog) = saves_open.upgrade() {
                dialog.set_empty_text(err.message.into());
            }
        }
    });
    let saves_close = saves_dialog.as_weak();
    saves_dialog.on_closed(move || {
        if let Some(dialog) = saves_close.upgrade() {
            let _ = dialog.hide();
        }
    });

    let backup = backup_dialog.as_weak();
    let pending_b = pending_backup.clone();
    let state_b = state.clone();
    let model_b = model.clone();
    ui.on_do_backup(move || {
        let Some(info) = selected_info(&state_b, &model_b) else {
            return;
        };
        let name = default_backup_path(&info);
        *pending_b.borrow_mut() = Some(info);
        if let Some(dialog) = backup.upgrade() {
            dialog.set_path(name.into());
            dialog.set_error(SharedString::default());
            let _ = dialog.show();
        }
    });

    let backup_browse = backup_dialog.as_weak();
    backup_dialog.on_browse(move || {
        let Some(dialog) = backup_browse.upgrade() else {
            return;
        };
        let current = PathBuf::from(dialog.get_path().to_string());
        if let Some(picked) = browse_save(&current) {
            dialog.set_path(picked.display().to_string().into());
        }
    });
    let backup_cancel = backup_dialog.as_weak();
    backup_dialog.on_cancel(move || {
        if let Some(dialog) = backup_cancel.upgrade() {
            let _ = dialog.hide();
        }
    });
    let backup_ok = backup_dialog.as_weak();
    let pending_ok = pending_backup.clone();
    let state_ok = state.clone();
    let tx_ok = tx.clone();
    let ui_ok = ui.as_weak();
    backup_dialog.on_confirm(move || {
        let Some(dialog) = backup_ok.upgrade() else {
            return;
        };
        let Some(info) = pending_ok.borrow().clone() else {
            return;
        };
        let dest = PathBuf::from(dialog.get_path().to_string());
        let offline = state_ok.borrow().offline;
        match write_backup_file(&info, &dest, offline) {
            Ok(message) => {
                let _ = dialog.hide();
                if let Some(ui) = ui_ok.upgrade() {
                    ui.set_status_text(message.into());
                }
            }
            Err(message) => dialog.set_error(message.into()),
        }
        let _ = &tx_ok;
    });

    let delete = delete_dialog.as_weak();
    let pending_d = pending_delete.clone();
    let state_d = state.clone();
    let model_d = model.clone();
    let ui_d = ui.as_weak();
    ui.on_do_delete(move || {
        let Some(info) = selected_info(&state_d, &model_d) else {
            return;
        };
        if let Err(err) = Engine::load(EngineOptions {
            dir_flag: Some(info.library.clone()),
            offline: true,
        })
        .assert_deletable(&info.library, &info.appid)
        {
            if let Some(ui) = ui_d.upgrade() {
                ui.set_status_text(err.message.into());
            }
            return;
        }
        let hits = save_hits(&info.library, &info.appid);
        let saves = if hits.is_empty() {
            NO_SAVES.to_string()
        } else {
            hits.iter()
                .map(|hit| format!("{}  {}", human_kb(hit.kb), hit.path.display()))
                .collect::<Vec<_>>()
                .join("\n")
        };
        *pending_d.borrow_mut() = Some(info.clone());
        if let Some(dialog) = delete.upgrade() {
            dialog.set_appid(info.appid.into());
            dialog.set_game(info.name.into());
            dialog.set_saves(saves.into());
            dialog.set_typed(SharedString::default());
            dialog.set_error(SharedString::default());
            let _ = dialog.show();
        }
    });
    let delete_cancel = delete_dialog.as_weak();
    delete_dialog.on_cancel(move || {
        if let Some(dialog) = delete_cancel.upgrade() {
            let _ = dialog.hide();
        }
    });
    let delete_ok = delete_dialog.as_weak();
    let pending_del = pending_delete.clone();
    let state_del = state.clone();
    let tx_del = tx.clone();
    delete_dialog.on_confirm(move || {
        let Some(dialog) = delete_ok.upgrade() else {
            return;
        };
        let Some(info) = pending_del.borrow().clone() else {
            return;
        };
        if dialog.get_typed().as_str() != info.appid {
            dialog.set_error("confirmation did not match; nothing deleted".into());
            return;
        }
        match delete_one(&info) {
            Ok(message) => {
                let _ = dialog.hide();
                let _ = tx_del.send(Update::Status(message));
                start_load(&state_del, &tx_del, None);
            }
            Err(message) => dialog.set_error(message.into()),
        }
    });

    let text = text_dialog.as_weak();
    let state_doc = state.clone();
    ui.on_do_doctor(move || {
        let (dir, offline) = {
            let state = state_doc.borrow();
            (selected_library(&state), state.offline)
        };
        match doctor_report(&EngineOptions {
            dir_flag: dir,
            offline,
        }) {
            Ok(report) => {
                if let Some(dialog) = text.upgrade() {
                    let mut body = format_doctor_text(&report, false);
                    if !report.ok {
                        body.push_str("\nDoctor reported a problem.\n");
                    }
                    dialog.set_heading("Doctor".into());
                    dialog.set_body(body.into());
                    let _ = dialog.show();
                }
            }
            Err(err) => {
                if let Some(dialog) = text.upgrade() {
                    dialog.set_heading("Doctor".into());
                    dialog.set_body(err.message.into());
                    let _ = dialog.show();
                }
            }
        }
    });
    let text_close = text_dialog.as_weak();
    text_dialog.on_closed(move || {
        if let Some(dialog) = text_close.upgrade() {
            let _ = dialog.hide();
        }
    });

    let state_link = state.clone();
    let tx_link = tx.clone();
    ui.on_link_named(move || {
        let (dir, offline) = {
            let state = state_link.borrow();
            (selected_library(&state), state.offline)
        };
        let tx = tx_link.clone();
        std::thread::spawn(move || {
            let message = match link_libraries(dir, offline) {
                Ok(message) => message,
                Err(message) => message,
            };
            let _ = tx.send(Update::Status(message));
            let _ = tx.send(Update::Reload);
        });
    });

    let state_prune = state.clone();
    let tx_prune = tx.clone();
    ui.on_do_prune(move || {
        let (dir, offline) = {
            let state = state_prune.borrow();
            (selected_library(&state), state.offline)
        };
        let tx = tx_prune.clone();
        std::thread::spawn(move || {
            let message = match prune_libraries(dir, offline) {
                Ok(message) => message,
                Err(message) => message,
            };
            let _ = tx.send(Update::Status(message));
            let _ = tx.send(Update::Reload);
        });
    });
}

fn start_load(state: &Rc<RefCell<GuiState>>, tx: &Sender<Update>, prefer: Option<PathBuf>) {
    let (generation, offline, prefer) = {
        let mut state = state.borrow_mut();
        state.generation = state.generation.wrapping_add(1);
        state.busy = true;
        let prefer = prefer.or_else(|| selected_library(&state));
        (state.generation, state.offline, prefer)
    };
    let _ = tx.send(Update::Busy(true));
    let _ = tx.send(Update::Status("Loading…".to_string()));
    let tx = tx.clone();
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
        let _ = tx.send(Update::Busy(false));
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
            error: engine.load_error().map(str::to_string).or_else(|| {
                Some(
                    "could not find a Steam compatdata directory. Pass --dir or set STEAMCOMPAT_DIR."
                        .to_string(),
                )
            }),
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

fn apply_update(
    ui: &MainWindow,
    state: &Rc<RefCell<GuiState>>,
    model: &Rc<VecModel<PrefixRow>>,
    tx: &Sender<Update>,
    update: Update,
) {
    match update {
        Update::Status(text) => ui.set_status_text(text.into()),
        Update::Busy(busy) => state.borrow_mut().busy = busy,
        Update::Size {
            generation,
            key,
            kb,
        } => {
            if state.borrow().generation != generation {
                return;
            }
            {
                let mut state = state.borrow_mut();
                if let Some(row) = state.rows.iter_mut().find(|row| row_key(&row.info) == key) {
                    row.kb = Some(kb);
                    row.size = human_kb(kb);
                }
            }
            rebuild_view(ui, state, model);
        }
        Update::Loaded {
            generation,
            rows,
            libraries,
            warnings,
            error,
            prefer,
        } => {
            if state.borrow().generation != generation {
                return;
            }
            let names = library_labels(&libraries);
            {
                let mut state = state.borrow_mut();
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
                state.current = None;
            }
            ui.set_library_names(ModelRc::from(Rc::new(VecModel::from(names))));
            ui.set_library_index(state.borrow().library_index as i32);
            ui.set_current_row(-1);
            rebuild_view(ui, state, model);
            let status = if let Some(error) = error {
                error
            } else {
                let count = state.borrow().rows.len();
                let mut text = format!("{count} prefixes");
                if let Some(warning) = warnings.first() {
                    text.push_str(" — ");
                    text.push_str(warning);
                }
                text
            };
            ui.set_status_text(status.into());
            spawn_sizes(state, tx);
        }
        Update::Reload => start_load(state, tx, None),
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

fn spawn_sizes(state: &Rc<RefCell<GuiState>>, tx: &Sender<Update>) {
    let generation = state.borrow().generation;
    let jobs: Vec<(String, PathBuf)> = state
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
        let tx = tx.clone();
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

fn rebuild_view(ui: &MainWindow, state: &Rc<RefCell<GuiState>>, model: &Rc<VecModel<PrefixRow>>) {
    let view = {
        let state = state.borrow();
        let mut rows: Vec<&RowData> = state
            .rows
            .iter()
            .filter(|row| library_matches(&state, &row.info.library))
            .filter(|row| filter_matches(&state.filter, &row.info))
            .collect();
        sort_rows(&mut rows, state.sort_col, state.sort_desc);
        rows.iter().map(|row| to_slint(row)).collect::<Vec<_>>()
    };
    model.set_vec(view);
    let _ = ui;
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

fn sort_rows(rows: &mut [&RowData], column: i32, desc: bool) {
    rows.sort_by(|left, right| {
        let ordering = match column {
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
        };
        if desc {
            ordering.reverse()
        } else {
            ordering
        }
    });
}

fn to_slint(row: &RowData) -> PrefixRow {
    PrefixRow {
        name: row.info.name.as_str().into(),
        appid: row.info.appid.as_str().into(),
        proton: row.info.proton_label.as_str().into(),
        last_played: row.info.last_played_label.as_str().into(),
        size: row.size.as_str().into(),
        status: status_of(&row.info).into(),
        path: row.info.path.display().to_string().into(),
        library: row.info.library.display().to_string().into(),
    }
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

fn library_labels(libraries: &[PathBuf]) -> Vec<SharedString> {
    let mut names = vec![SharedString::from("All Libraries")];
    for path in libraries {
        names.push(SharedString::from(path.display().to_string()));
    }
    names
}

fn selected_library(state: &GuiState) -> Option<PathBuf> {
    match state.libraries.get(state.library_index) {
        Some(Some(path)) => Some(path.clone()),
        _ => None,
    }
}

fn selected_info(state: &Rc<RefCell<GuiState>>, model: &VecModel<PrefixRow>) -> Option<PrefixInfo> {
    let index = state.borrow().current?;
    let visible = model.row_data(index)?;
    let library = PathBuf::from(visible.library.to_string());
    let appid = visible.appid.to_string();
    state
        .borrow()
        .rows
        .iter()
        .find(|row| row.info.library == library && row.info.appid == appid)
        .map(|row| row.info.clone())
}

fn path_from_save_line(text: &str) -> String {
    let trimmed = text.trim();
    trimmed
        .split_once("  ")
        .map(|(_, path)| path.trim().to_string())
        .unwrap_or_else(|| trimmed.to_string())
}

fn default_backup_path(info: &PrefixInfo) -> String {
    let stem = steamcompat::fallback_name("x");
    let _ = stem;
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

#[cfg(target_os = "linux")]
fn browse_save(suggested: &Path) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new().set_title("Backup prefix");
    if let Some(name) = suggested.file_name() {
        dialog = dialog.set_file_name(name.to_string_lossy());
    }
    if let Some(parent) = suggested.parent() {
        if parent.is_dir() {
            dialog = dialog.set_directory(parent);
        }
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| dialog.save_file()))
        .ok()
        .flatten()
}

#[cfg(not(target_os = "linux"))]
fn browse_save(_suggested: &Path) -> Option<PathBuf> {
    None
}
