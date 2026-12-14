#pragma once

#include <stddef.h>

class PvWindow;

extern "C" {

struct PvRow {
    const char *name;
    const char *appid;
    const char *proton;
    const char *last_played;
    const char *size;
    const char *status;
};

struct PvHost {
    void *ctx;
    void (*on_refresh)(void *ctx);
    void (*on_link)(void *ctx);
    void (*on_prune)(void *ctx);
    void (*on_doctor)(void *ctx);
    void (*on_backup)(void *ctx);
    void (*on_delete)(void *ctx);
    void (*on_open_folder)(void *ctx, int row);
    void (*on_open_saves)(void *ctx, int row);
    void (*on_open_game)(void *ctx, int row);
    void (*on_filter)(void *ctx, const char *text);
    void (*on_hide_proton)(void *ctx, int hide);
    void (*on_library)(void *ctx, int index);
    void (*on_sort)(void *ctx, int column);
    void (*on_select)(void *ctx, int row);
    void (*on_backup_confirm)(void *ctx, const char *path);
    void (*on_delete_confirm)(void *ctx, const char *typed);
    void (*on_save_open)(void *ctx, const char *path);
    void (*on_poll)(void *ctx);
};

PvWindow *pv_open(PvHost host);
int pv_exec(PvWindow *win);
void pv_set_rows(PvWindow *win, const PvRow *rows, size_t count, int selected);
void pv_set_libraries(PvWindow *win, const char *const *names, size_t count, int index);
void pv_set_stats(
    PvWindow *win,
    const char *count,
    const char *hidden,
    const char *total,
    const char *selected);
void pv_set_actions_enabled(PvWindow *win, int enabled);
void pv_set_sort(PvWindow *win, int column, int descending);
void pv_show_message(PvWindow *win, const char *text, int timeout_ms);
void pv_show_doctor(PvWindow *win, const char *body);
void pv_show_saves(
    PvWindow *win,
    const char *heading,
    const char *const *lines,
    const char *const *paths,
    size_t count,
    const char *empty);
void pv_show_delete(PvWindow *win, const char *appid, const char *game, const char *saves);
void pv_show_backup(PvWindow *win, const char *path);
void pv_set_backup_error(PvWindow *win, const char *error);
void pv_set_delete_error(PvWindow *win, const char *error);
void pv_close_backup(PvWindow *win);
void pv_close_delete(PvWindow *win);
}
