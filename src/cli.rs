use clap::{error::ContextKind, error::ContextValue, ArgAction, Parser, Subcommand};
use serde_json::{json, Value};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};

use prefixvault::{
    clear_cache, cmp_numeric_id, dir_kb, doctor_report, human_kb, library_rows,
    open_in_file_manager, CacheClear, DoctorReport, Engine, EngineOptions, Error, PrefixInfo,
    SaveHit, NO_SAVES, VERSION,
};

const USAGE: &str = "\
Usage: prefixvault [options] [<command>] [args]

Manage Steam compatdata (Proton prefixes) with real game names.

Commands:
  list                 List prefixes (default; Proton, last played, recent first)
  libraries            Prefix counts for every discovered compatdata directory
  link                 List prefixes and create named symlinks
  prune                Remove stale named symlinks
  find QUERY           Match a partial game name or App ID
  path QUERY           Print one prefix path
  open QUERY           Open one prefix in the file manager
  size [QUERY]         Show disk usage, largest first
  saves QUERY          Show save directories in one prefix
  orphans              Prefixes whose game is not installed here
  backup QUERY [DEST]  Archive one prefix as a tar.gz
  remove QUERY         Delete one prefix (asks first)
  doctor               Check paths and dependencies
  cache clear          Delete the cached Steam names
  gui                  Open the desktop interface

Options:
  -d, --dir PATH       Compatdata directory (overrides auto-detect)
  --offline            Do not contact the Steam Store API
  -s, --sizes          Add a size column to list and link
  --json               JSON for list and doctor (an error on other commands)
  -y, --yes            Delete without typing the App ID
  -h, --help           Show this help
  -V, --version        Print version

Options may be placed before or after the command.

With no --dir and no PREFIXVAULT_DIR, every existing compatdata library
is listed together. --dir or PREFIXVAULT_DIR selects one directory.
STEAMCOMPAT_DIR is still read when PREFIXVAULT_DIR is unset.
libraries always prints every discovered candidate.

An exact App ID match wins over partial matches. Names come from
appmanifest_APPID.acf in this library and then other libraries, AppName
in steamapps/shortcuts.vdf, the local cache, then the Steam Store API.
Non-Steam shortcut names come from shortcuts.vdf. Unknown Store names in
one list are one request. Cached names older than a week are refreshed.
--offline uses the cache at any age.

list reads each prefix's version file and LastPlayed from
userdata/<id>/config/localconfig.vdf. One library is one table, recent
first. saves prints game folders under pfx/drive_c/users/steamuser
(Documents, Saved Games, and a game folder inside AppData). remove and
backup print those same paths.

Environment:
  PREFIXVAULT_DIR      Default compatdata directory
  STEAMCOMPAT_DIR      Used when PREFIXVAULT_DIR is unset
  XDG_CACHE_HOME       Cache root (default: ~/.cache)
  PREFIXVAULT_HYPERLINKS
                       Folder links: 1 on, 0 off (default: on in a terminal)
  STEAMCOMPAT_HYPERLINKS
                       Used when PREFIXVAULT_HYPERLINKS is unset
";

#[derive(Parser, Debug)]
#[command(
    name = "prefixvault",
    disable_help_flag = true,
    disable_version_flag = true,
    disable_help_subcommand = true,
    infer_long_args = false,
    infer_subcommands = false
)]
struct Cli {
    #[arg(short = 'd', long = "dir", global = true, value_name = "PATH")]
    dir: Option<PathBuf>,
    #[arg(long = "offline", global = true, action = ArgAction::SetTrue)]
    offline: bool,
    #[arg(short = 'y', long = "yes", global = true, action = ArgAction::SetTrue)]
    yes: bool,
    #[arg(short = 's', long = "sizes", global = true, action = ArgAction::SetTrue)]
    sizes: bool,
    #[arg(long = "json", global = true, action = ArgAction::SetTrue)]
    json: bool,
    #[arg(short = 'h', long = "help", global = true, action = ArgAction::SetTrue)]
    help: bool,
    #[arg(short = 'V', long = "version", global = true, action = ArgAction::SetTrue)]
    version: bool,
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand, Debug)]
#[command(disable_help_flag = true, disable_version_flag = true)]
enum Cmd {
    List,
    Libraries,
    Link,
    Prune,
    Find {
        query: String,
    },
    Path {
        query: String,
    },
    Open {
        query: String,
    },
    Size {
        query: Option<String>,
    },
    Saves {
        query: String,
    },
    Orphans,
    Backup {
        query: String,
        dest: Option<PathBuf>,
    },
    Remove {
        query: String,
    },
    Doctor,
    Cache {
        #[command(subcommand)]
        action: Option<CacheCmd>,
    },
    Gui,
}

#[derive(Subcommand, Debug)]
#[command(disable_help_flag = true, disable_version_flag = true)]
enum CacheCmd {
    Clear,
}

struct Parsed {
    dir: Option<PathBuf>,
    offline: bool,
    yes: bool,
    sizes: bool,
    json: bool,
    command: Option<Cmd>,
}

pub fn entry() -> i32 {
    let parsed = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => return clap_exit(err),
    };
    if parsed.help {
        print!("{USAGE}");
        return 0;
    }
    if parsed.version {
        println!("prefixvault {VERSION}");
        return 0;
    }
    if parsed.json && !json_allowed(&parsed.command) {
        eprintln!("prefixvault: --json is only valid with list and doctor");
        return 1;
    }
    if matches!(parsed.command, Some(Cmd::Gui)) {
        return crate::gui::run(parsed.dir, parsed.offline);
    }
    let parsed = Parsed {
        dir: parsed.dir,
        offline: parsed.offline,
        yes: parsed.yes,
        sizes: parsed.sizes,
        json: parsed.json,
        command: parsed.command,
    };
    let links = links_enabled();
    match execute(parsed, links) {
        Ok(code) => code,
        Err(err) => fail(err, links),
    }
}

fn json_allowed(command: &Option<Cmd>) -> bool {
    matches!(command, None | Some(Cmd::List) | Some(Cmd::Doctor))
}

fn execute(parsed: Parsed, links: bool) -> Result<i32, Error> {
    let opts = EngineOptions {
        dir_flag: parsed.dir,
        offline: parsed.offline,
    };
    match parsed.command {
        Some(Cmd::Gui) => Ok(0),
        Some(Cmd::Cache { action: None }) => Err(Error::new("usage: prefixvault cache clear")),
        Some(Cmd::Cache {
            action: Some(CacheCmd::Clear),
        }) => {
            match clear_cache()? {
                CacheClear::Removed(path) => println!("Removed {}", path.display()),
                CacheClear::Missing(path) => println!("No cache at {}", path.display()),
            }
            Ok(0)
        }
        Some(Cmd::Libraries) => {
            for_libraries(links)?;
            Ok(0)
        }
        Some(Cmd::Doctor) | None if parsed.json && matches!(parsed.command, Some(Cmd::Doctor)) => {
            let report = doctor_report(&opts)?;
            println!("{}", format_doctor_json(&report));
            Ok(if report.ok { 0 } else { 1 })
        }
        Some(Cmd::Doctor) => {
            let report = doctor_report(&opts)?;
            print!("{}", format_doctor_text(&report, links));
            Ok(if report.ok { 0 } else { 1 })
        }
        command => {
            let mut engine = Engine::open(opts)?;
            engine.prefetch();
            for warning in engine.take_warnings() {
                eprintln!("prefixvault: {warning}");
            }
            match command {
                None | Some(Cmd::List) => {
                    cmd_list(&mut engine, parsed.sizes, parsed.json, links)?;
                    Ok(0)
                }
                Some(Cmd::Link) => {
                    cmd_link(&mut engine, parsed.sizes, links)?;
                    Ok(0)
                }
                Some(Cmd::Prune) => {
                    cmd_prune(&mut engine)?;
                    Ok(0)
                }
                Some(Cmd::Find { query }) => {
                    cmd_find(&mut engine, &query, parsed.sizes, links)?;
                    Ok(0)
                }
                Some(Cmd::Path { query }) => {
                    let located = engine.resolve_one(&query)?;
                    println!("{}", located.library.join(&located.id).display());
                    Ok(0)
                }
                Some(Cmd::Open { query }) => {
                    let located = engine.resolve_one(&query)?;
                    open_in_file_manager(&located.library.join(&located.id))?;
                    Ok(0)
                }
                Some(Cmd::Size { query }) => {
                    cmd_size(&mut engine, query.as_deref(), links)?;
                    Ok(0)
                }
                Some(Cmd::Saves { query }) => {
                    let located = engine.resolve_one(&query)?;
                    print_saves(&engine.saves(&located.library, &located.id), links, false);
                    Ok(0)
                }
                Some(Cmd::Orphans) => {
                    cmd_orphans(&mut engine, parsed.sizes, links)?;
                    Ok(0)
                }
                Some(Cmd::Backup { query, dest }) => {
                    cmd_backup(&mut engine, &query, dest.as_deref(), links)?;
                    Ok(0)
                }
                Some(Cmd::Remove { query }) => {
                    cmd_remove(&mut engine, &query, parsed.yes, links)?;
                    Ok(0)
                }
                Some(Cmd::Doctor)
                | Some(Cmd::Libraries)
                | Some(Cmd::Cache { .. })
                | Some(Cmd::Gui) => Ok(0),
            }
        }
    }
}

fn for_libraries(links: bool) -> Result<(), Error> {
    println!("PREFIXES | COMPATDATA");
    for row in library_rows()? {
        let text = row.path.display().to_string();
        println!("{:<8} | {}", row.prefixes, osc8(&text, &row.path, links));
    }
    Ok(())
}

fn cmd_list(engine: &mut Engine, sizes: bool, json_output: bool, links: bool) -> Result<(), Error> {
    if json_output {
        println!("{}", format_list_json(engine, sizes));
        return Ok(());
    }
    let selected = engine.selected().to_vec();
    let total = selected.len();
    for (index, compat) in selected.iter().enumerate() {
        if !engine.usable(compat) {
            continue;
        }
        open_section(index, total, compat, links);
        print_header(sizes);
        let ids = engine.sorted_ids(compat);
        for id in ids {
            let info = engine.describe(compat, &id, sizes);
            print_row(&info, sizes, links);
        }
    }
    Ok(())
}

fn cmd_link(engine: &mut Engine, sizes: bool, links: bool) -> Result<(), Error> {
    let selected = engine.selected().to_vec();
    let total = selected.len();
    for (index, compat) in selected.iter().enumerate() {
        let link_dir = engine.prepare_link_dir(compat)?;
        open_section(index, total, compat, links);
        print_header(sizes);
        let ids = engine.app_ids(compat);
        for id in ids {
            let info = engine.describe(compat, &id, sizes);
            print_row(&info, sizes, links);
            engine.remove_links_to(compat, &id)?;
            for warning in engine.place_link(compat, &id, &info.name)? {
                eprintln!("prefixvault: {warning}");
            }
        }
        for path in engine.prune(compat)? {
            println!("{}", path.display());
        }
        println!();
        let text = link_dir.display().to_string();
        println!("Shortcuts created in: {}", osc8(&text, &link_dir, links));
    }
    Ok(())
}

fn cmd_prune(engine: &mut Engine) -> Result<(), Error> {
    let selected = engine.selected().to_vec();
    for compat in &selected {
        if !engine.usable(compat) {
            continue;
        }
        for path in engine.prune(compat)? {
            println!("{}", path.display());
        }
    }
    Ok(())
}

fn cmd_find(engine: &mut Engine, query: &str, sizes: bool, links: bool) -> Result<(), Error> {
    let matches = engine.collect(query)?;
    let selected = engine.selected().to_vec();
    if selected.len() <= 1 {
        print_header(sizes);
        for located in &matches {
            let info = engine.describe(&located.library, &located.id, sizes);
            print_row(&info, sizes, links);
        }
        return Ok(());
    }
    let total = selected.len();
    for (index, compat) in selected.iter().enumerate() {
        if !engine.usable(compat) {
            continue;
        }
        open_section(index, total, compat, links);
        print_header(sizes);
        for located in matches.iter().filter(|item| &item.library == compat) {
            let info = engine.describe(&located.library, &located.id, sizes);
            print_row(&info, sizes, links);
        }
    }
    Ok(())
}

fn cmd_size(engine: &mut Engine, query: Option<&str>, links: bool) -> Result<(), Error> {
    let wide = engine.selected().len() > 1;
    print_size_header(wide);
    if let Some(query) = query {
        let located = engine.resolve_one(query)?;
        let mut info = engine.describe(&located.library, &located.id, false);
        info.kb = Some(dir_kb(&info.path));
        print_size_row(&info, wide, links);
        return Ok(());
    }
    let selected = engine.selected().to_vec();
    let mut rows = Vec::new();
    for compat in &selected {
        if !engine.usable(compat) {
            continue;
        }
        for id in engine.app_ids(compat) {
            let path = compat.join(&id);
            rows.push((dir_kb(&path), id, compat.clone()));
        }
    }
    rows.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| cmp_numeric_id(&left.1, &right.1))
            .then_with(|| left.2.cmp(&right.2))
    });
    for (kb, id, compat) in rows {
        let mut info = engine.describe(&compat, &id, false);
        info.kb = Some(kb);
        print_size_row(&info, wide, links);
    }
    Ok(())
}

fn cmd_orphans(engine: &mut Engine, sizes: bool, links: bool) -> Result<(), Error> {
    let selected = engine.selected().to_vec();
    let total = selected.len();
    let mut found = false;
    for (index, compat) in selected.iter().enumerate() {
        if !engine.usable(compat) {
            continue;
        }
        open_section(index, total, compat, links);
        print_header(sizes);
        for id in engine.app_ids(compat) {
            if engine.is_orphan(compat, &id) {
                found = true;
                let info = engine.describe(compat, &id, sizes);
                print_row(&info, sizes, links);
            }
        }
    }
    if !found {
        eprintln!("No orphaned prefixes.");
    }
    Ok(())
}

fn cmd_backup(
    engine: &mut Engine,
    query: &str,
    dest: Option<&Path>,
    links: bool,
) -> Result<(), Error> {
    let located = engine.resolve_one(query)?;
    let dest = dest.unwrap_or_else(|| Path::new("."));
    let out = engine.prepare_backup(&located.library, &located.id, dest)?;
    print_saves(&engine.saves(&located.library, &located.id), links, true);
    engine.write_backup(&located.library, &located.id, &out)?;
    println!("{}", out.display());
    Ok(())
}

fn cmd_remove(engine: &mut Engine, query: &str, yes: bool, links: bool) -> Result<(), Error> {
    let located = engine.resolve_one(query)?;
    let _real = engine.assert_deletable(&located.library, &located.id)?;
    print_saves(&engine.saves(&located.library, &located.id), links, true);
    if !yes {
        if !io::stdin().is_terminal() {
            return Err(Error::new(format!(
                "refusing to delete prefix {} without --yes when stdin is not a terminal",
                located.id
            )));
        }
        eprint!(
            "Delete prefix {} ({})? Type the App ID to confirm: ",
            located.id, located.name
        );
        let _ = io::stderr().flush();
        let mut answer = String::new();
        let _ = io::stdin().read_line(&mut answer);
        if answer.ends_with('\n') {
            answer.pop();
        }
        if answer.ends_with('\r') {
            answer.pop();
        }
        if answer != located.id {
            return Err(Error::new("confirmation did not match; nothing deleted"));
        }
    }
    let removed = engine.delete_prefix(&located.library, &located.id)?;
    println!("Removed {}", removed.display());
    Ok(())
}

fn print_header(sizes: bool) {
    if sizes {
        println!(
            "{:<12} | {:<8} | {:<18} | {:<11} | GAME NAME",
            "APP ID", "SIZE", "PROTON", "LAST PLAYED"
        );
        println!(
            "{:<12}-+-{:<8}-+-{:<18}-+-{:<11}-+----------------------------------------",
            "------------", "--------", "------------------", "-----------"
        );
    } else {
        println!(
            "{:<12} | {:<18} | {:<11} | GAME NAME",
            "APP ID", "PROTON", "LAST PLAYED"
        );
        println!(
            "{:<12}-+-{:<18}-+-{:<11}-+----------------------------------------",
            "------------", "------------------", "-----------"
        );
    }
}

fn print_size_header(wide: bool) {
    if wide {
        println!("{:<12} | {:<8} | GAME NAME | LIBRARY", "APP ID", "SIZE");
        println!(
            "{:<12}-+-{:<8}-+------------------------------------------+-----------------------------------------",
            "------------",
            "--------"
        );
    } else {
        println!("{:<12} | {:<8} | GAME NAME", "APP ID", "SIZE");
        println!(
            "{:<12}-+-{:<8}-+----------------------------------------",
            "------------", "--------"
        );
    }
}

fn print_row(info: &PrefixInfo, sizes: bool, links: bool) {
    let id_cell = osc8(&format!("{:<12}", info.appid), &info.path, links);
    if sizes {
        let kb = info.kb.unwrap_or(0);
        println!(
            "{id_cell} | {:<8} | {:<18} | {:<11} | {}",
            human_kb(kb),
            info.proton_label,
            info.last_played_label,
            info.name
        );
    } else {
        println!(
            "{id_cell} | {:<18} | {:<11} | {}",
            info.proton_label, info.last_played_label, info.name
        );
    }
}

fn print_size_row(info: &PrefixInfo, wide: bool, links: bool) {
    let id_cell = osc8(&format!("{:<12}", info.appid), &info.path, links);
    let human = human_kb(info.kb.unwrap_or(0));
    if wide {
        let library = info.library.display().to_string();
        println!(
            "{id_cell} | {:<8} | {} | {}",
            human,
            info.name,
            osc8(&library, &info.library, links)
        );
    } else {
        println!("{id_cell} | {:<8} | {}", human, info.name);
    }
}

fn open_section(index: usize, total: usize, compat: &Path, links: bool) {
    if total > 1 {
        if index > 0 {
            println!();
        }
        let text = compat.display().to_string();
        println!("{}", osc8(&text, compat, links));
    }
}

fn print_saves(hits: &[SaveHit], links: bool, to_stderr: bool) {
    let emit = |line: String| {
        if to_stderr {
            eprintln!("{line}");
        } else {
            println!("{line}");
        }
    };
    if hits.is_empty() {
        emit(NO_SAVES.to_string());
        return;
    }
    for hit in hits {
        let text = hit.path.display().to_string();
        emit(format!(
            "{:>8}  {}  {}",
            human_kb(hit.kb),
            hit.label,
            osc8(&text, &hit.path, links)
        ));
    }
}

fn format_list_json(engine: &mut Engine, sizes: bool) -> String {
    let selected = engine.selected().to_vec();
    let mut items = Vec::new();
    for compat in &selected {
        if !engine.usable(compat) {
            continue;
        }
        let ids = engine.sorted_ids(compat);
        for id in ids {
            let info = engine.describe(compat, &id, sizes);
            items.push(prefix_json(&info, sizes));
        }
    }
    Value::Array(items).to_string()
}

fn prefix_json(info: &PrefixInfo, sizes: bool) -> Value {
    let played = match info.last_played {
        Some(ts) => json!(ts),
        None => Value::Null,
    };
    let mut value = json!({
        "appid": info.appid,
        "name": info.name,
        "path": info.path.display().to_string(),
        "library": info.library.display().to_string(),
        "proton": info.proton,
        "last_played": played,
    });
    if sizes {
        if let Some(map) = value.as_object_mut() {
            map.insert("kb".to_string(), json!(info.kb.unwrap_or(0)));
        }
    }
    value
}

pub(crate) fn format_doctor_text(report: &DoctorReport, links: bool) -> String {
    let mut out = String::new();
    let mut line = |text: String| {
        out.push_str(&text);
        out.push('\n');
    };
    line(format!("prefixvault {}", report.version));
    line("jq: ok (built-in)".to_string());
    line("curl: ok".to_string());
    line("tar: ok".to_string());
    line("candidates:".to_string());
    let mut found_any = false;
    for candidate in &report.candidates {
        if candidate.exists {
            found_any = true;
            let text = candidate.path.display().to_string();
            line(format!(
                "  found ({} prefixes) {}",
                candidate.prefixes,
                osc8(&text, &candidate.path, links)
            ));
        } else {
            line(format!("  missing {}", candidate.path.display()));
        }
    }
    if !found_any {
        line("  (none found)".to_string());
    }
    match report.selected.len() {
        0 => {
            line("active compatdata: not found".to_string());
            if let Some(dir) = &report.dir_flag {
                line(format!("  --dir {}", dir.display()));
            } else if let Some(dir) = &report.env_dir {
                let name = report.env_var.as_deref().unwrap_or("PREFIXVAULT_DIR");
                line(format!("  {name} {}", dir.display()));
            }
        }
        1 => {
            let compat = &report.selected[0];
            let steamapps = compat.parent().unwrap_or(compat);
            let named = steamapps.join("compatdata_named");
            let compat_text = compat.display().to_string();
            let steam_text = steamapps.display().to_string();
            let named_text = named.display().to_string();
            line(format!(
                "active compatdata: {}",
                osc8(&compat_text, compat, links)
            ));
            line(format!(
                "steamapps: {}",
                osc8(&steam_text, steamapps, links)
            ));
            line(format!("named links: {}", osc8(&named_text, &named, links)));
        }
        _ => {
            line("active compatdata:".to_string());
            for path in &report.selected {
                let text = path.display().to_string();
                line(format!("  {}", osc8(&text, path, links)));
            }
        }
    }
    if !report.selected.is_empty() {
        let stats = &report.stats;
        line(format!(
            "prefixes: {} (installed {}, orphaned {}, non-steam {}, shared {})",
            stats.total, stats.installed, stats.orphaned, stats.non_steam, stats.shared
        ));
        if stats.link_dirs == 0 {
            line("named symlinks: directory not created".to_string());
        } else {
            line(format!(
                "named symlinks: {} managed, {} other entries",
                stats.managed_links, stats.other_entries
            ));
        }
    }
    line(format!("cache: {}", report.cache_path.display()));
    line(format!(
        "cache writable: {}",
        if report.cache_writable { "yes" } else { "no" }
    ));
    if report.cache_file_exists {
        line(format!("cache entries: {}", report.cache_entries));
    }
    line(format!(
        "mode: {}",
        if report.offline { "offline" } else { "online" }
    ));
    out
}

pub(crate) fn format_doctor_json(report: &DoctorReport) -> String {
    let libraries: Vec<Value> = report
        .candidates
        .iter()
        .map(|candidate| {
            json!({
                "path": candidate.path.display().to_string(),
                "prefixes": candidate.prefixes,
                "selected": candidate.selected,
            })
        })
        .collect();
    json!({
        "version": report.version,
        "jq": {"ok": true, "version": "built-in"},
        "curl": {"ok": true},
        "tar": {"ok": true},
        "libraries": libraries,
        "prefixes": {
            "total": report.stats.total,
            "installed": report.stats.installed,
            "orphaned": report.stats.orphaned,
            "non_steam": report.stats.non_steam,
            "shared": report.stats.shared,
        },
        "symlinks": {
            "managed": report.stats.managed_links,
            "other": report.stats.other_entries,
        },
        "cache": {
            "path": report.cache_path.display().to_string(),
            "writable": report.cache_writable,
            "entries": report.cache_entries,
        },
        "offline": report.offline,
    })
    .to_string()
}

fn fail(err: Error, links: bool) -> i32 {
    eprintln!("prefixvault: {}", err.message);
    for located in &err.matches {
        let path = located.library.join(&located.id);
        let text = path.display().to_string();
        eprintln!("  {}  {}", osc8(&text, &path, links), located.name);
    }
    1
}

fn links_enabled() -> bool {
    let value = std::env::var("PREFIXVAULT_HYPERLINKS")
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| {
            std::env::var("STEAMCOMPAT_HYPERLINKS")
                .ok()
                .filter(|value| !value.is_empty())
        });
    if let Some(value) = value {
        match value.as_str() {
            "0" | "off" | "false" | "no" => return false,
            "1" | "on" | "true" | "yes" => return true,
            _ => {}
        }
    }
    if !io::stdout().is_terminal() {
        return false;
    }
    matches!(
        std::env::var("TERM"),
        Ok(term) if !term.is_empty() && term != "dumb"
    )
}

fn file_uri(path: &str) -> String {
    const SAFE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789._~/-";
    let mut out = String::from("file://");
    for byte in path.bytes() {
        if SAFE.contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn osc8(text: &str, path: &Path, links: bool) -> String {
    if !links || text.contains('\u{1b}') || text.contains('\u{7}') || !path.is_dir() {
        return text.to_string();
    }
    let uri = file_uri(&path.display().to_string());
    format!("\u{1b}]8;;{uri}\u{1b}\\{text}\u{1b}]8;;\u{1b}\\")
}

fn clap_exit(err: clap::Error) -> i32 {
    use clap::error::ErrorKind;
    match err.kind() {
        ErrorKind::DisplayHelp => {
            print!("{USAGE}");
            0
        }
        ErrorKind::DisplayVersion => {
            println!("prefixvault {VERSION}");
            0
        }
        ErrorKind::InvalidSubcommand => {
            let name = context_string(&err, ContextKind::InvalidSubcommand)
                .unwrap_or_else(|| "unknown".to_string());
            eprintln!("prefixvault: unknown command: {name}");
            1
        }
        ErrorKind::UnknownArgument => {
            let name = context_string(&err, ContextKind::InvalidArg).unwrap_or_else(|| {
                context_string(&err, ContextKind::InvalidValue).unwrap_or_default()
            });
            if name.starts_with('-') {
                eprintln!("prefixvault: unknown option: {name}");
            } else if name.is_empty() {
                eprintln!("prefixvault: {err}");
            } else {
                eprintln!("prefixvault: unknown command: {name}");
            }
            1
        }
        _ => {
            let rendered = err.to_string();
            let first = rendered.lines().next().unwrap_or("invalid arguments");
            let first = first.trim_start_matches("error:").trim();
            if first.contains("--dir") && first.contains("value") {
                eprintln!("prefixvault: --dir requires a path");
            } else {
                eprintln!("prefixvault: {first}");
            }
            1
        }
    }
}

fn context_string(err: &clap::Error, kind: ContextKind) -> Option<String> {
    match err.get(kind)? {
        ContextValue::String(text) => Some(text.to_string()),
        ContextValue::Strings(items) => items.first().map(|item| item.to_string()),
        _ => None,
    }
}
