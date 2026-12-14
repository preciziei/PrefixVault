#include "window.h"

#include <QAction>
#include <QActionGroup>
#include <QApplication>
#include <QDialog>
#include <QFileDialog>
#include <QFontMetrics>
#include <QFrame>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QHelpEvent>
#include <QIcon>
#include <QLabel>
#include <QLineEdit>
#include <QMainWindow>
#include <QMenu>
#include <QMouseEvent>
#include <QPainter>
#include <QPlainTextEdit>
#include <QPushButton>
#include <QScrollArea>
#include <QSignalBlocker>
#include <QSizePolicy>
#include <QStandardItemModel>
#include <QStatusBar>
#include <QStyle>
#include <QStyledItemDelegate>
#include <QStyleOptionToolButton>
#include <QTabBar>
#include <QTabWidget>
#include <QTableView>
#include <QTimer>
#include <QToolButton>
#include <QToolTip>
#include <QVBoxLayout>

namespace {

enum class RowAction { None, Folder, Saves };

struct RowMetrics {
    int icon = 0;
    int gap = 0;
    int margin = 0;
    QSize button;
};

QString from_utf8(const char *text) {
    return QString::fromUtf8(text ? text : "");
}

QIcon theme_icon(const char *name, const char *fallback) {
    QIcon icon = QIcon::fromTheme(QString::fromLatin1(name));
    if (icon.isNull() && fallback) {
        icon = QIcon::fromTheme(QString::fromLatin1(fallback));
    }
    return icon;
}

RowMetrics row_metrics(const QStyle *style, const QFont &font, const QWidget *widget) {
    RowMetrics metrics;
    metrics.icon = style->pixelMetric(QStyle::PM_SmallIconSize, nullptr, widget);
    if (metrics.icon < 1) metrics.icon = 16;
    int gap = style->layoutSpacing(
        QSizePolicy::ToolButton, QSizePolicy::ToolButton, Qt::Horizontal, nullptr, widget);
    if (gap < 0) gap = style->pixelMetric(QStyle::PM_LayoutHorizontalSpacing, nullptr, widget);
    if (gap < 0) gap = style->pixelMetric(QStyle::PM_DefaultFrameWidth, nullptr, widget) * 2;
    metrics.gap = qMax(1, gap);
    metrics.margin = style->pixelMetric(QStyle::PM_HeaderMargin, nullptr, widget);
    if (metrics.margin < 1) {
        metrics.margin = style->pixelMetric(QStyle::PM_FocusFrameHMargin, nullptr, widget) + 2;
    }
    if (metrics.margin < 1) metrics.margin = metrics.gap;

    QStyleOptionToolButton option;
    option.font = font;
    option.iconSize = QSize(metrics.icon, metrics.icon);
    option.toolButtonStyle = Qt::ToolButtonIconOnly;
    option.state = QStyle::State_Enabled | QStyle::State_AutoRaise;
    metrics.button = style->sizeFromContents(QStyle::CT_ToolButton, &option, option.iconSize, widget);
    metrics.button.setWidth(qMax(metrics.button.width(), metrics.icon));
    metrics.button.setHeight(qMax(metrics.button.height(), metrics.icon));
    return metrics;
}

QRect action_rect(const QRect &cell, const RowMetrics &metrics, int slot_from_right) {
    const int width = metrics.button.width();
    const int height = metrics.button.height();
    const int x = cell.right() - metrics.margin - width - slot_from_right * (metrics.gap + width) + 1;
    const int y = cell.center().y() - height / 2;
    return QRect(x, y, width, height);
}

QRect saves_rect(const QRect &cell, const RowMetrics &metrics) {
    return action_rect(cell, metrics, 0);
}

QRect folder_rect(const QRect &cell, const RowMetrics &metrics) {
    return action_rect(cell, metrics, 1);
}

RowAction action_at(const QRect &cell, const RowMetrics &metrics, const QPoint &pos) {
    if (saves_rect(cell, metrics).contains(pos)) return RowAction::Saves;
    if (folder_rect(cell, metrics).contains(pos)) return RowAction::Folder;
    return RowAction::None;
}

void draw_action(
    QPainter *painter,
    const QRect &rect,
    const QIcon &icon,
    const RowMetrics &metrics,
    bool hover,
    bool pressed,
    const QWidget *widget) {
    QStyle *style = widget ? widget->style() : QApplication::style();
    QStyleOptionToolButton option;
    option.rect = rect;
    option.state = QStyle::State_Enabled | QStyle::State_AutoRaise;
    if (hover || pressed) option.state |= QStyle::State_MouseOver;
    if (pressed) option.state |= QStyle::State_Sunken;
    option.icon = icon;
    option.iconSize = QSize(metrics.icon, metrics.icon);
    option.toolButtonStyle = Qt::ToolButtonIconOnly;
    option.subControls = QStyle::SC_ToolButton;
    if (hover || pressed) option.activeSubControls = QStyle::SC_ToolButton;
    style->drawComplexControl(QStyle::CC_ToolButton, &option, painter, widget);
}

int row_height_for(const QFont &font, const QStyle *style, const QWidget *widget) {
    const RowMetrics metrics = row_metrics(style, font, widget);
    const int vmargin = qMax(1, style->pixelMetric(QStyle::PM_FocusFrameVMargin, nullptr, widget));
    return qMax(metrics.button.height(), QFontMetrics(font).height()) + vmargin * 2;
}

void clear_layout(QLayout *layout) {
    while (QLayoutItem *item = layout->takeAt(0)) {
        if (QWidget *widget = item->widget()) {
            widget->deleteLater();
        }
        if (QLayout *child = item->layout()) {
            clear_layout(child);
        }
        delete item;
    }
}

QToolButton *tool_button(const QString &text, const char *icon, const char *fallback) {
    auto *button = new QToolButton;
    button->setText(text);
    button->setToolTip(text);
    button->setIcon(theme_icon(icon, fallback));
    const int icon_px = button->style()->pixelMetric(QStyle::PM_LargeIconSize);
    button->setIconSize(QSize(qMax(1, icon_px), qMax(1, icon_px)));
    button->setToolButtonStyle(Qt::ToolButtonTextUnderIcon);
    button->setAutoRaise(false);
    button->setSizePolicy(QSizePolicy::Minimum, QSizePolicy::Minimum);
    return button;
}

QWidget *group_box(const QList<QToolButton *> &buttons) {
    auto *frame = new QFrame;
    frame->setFrameShape(QFrame::StyledPanel);
    auto *layout = new QHBoxLayout(frame);
    layout->setContentsMargins(8, 8, 8, 8);
    layout->setSpacing(4);
    for (QToolButton *button : buttons) {
        layout->addWidget(button);
    }
    return frame;
}

}  // namespace

class NameDelegate : public QStyledItemDelegate {
public:
    explicit NameDelegate(class PvWindow *window);

    void paint(QPainter *painter, const QStyleOptionViewItem &option, const QModelIndex &index)
        const override {
        QStyleOptionViewItem background = option;
        initStyleOption(&background, index);
        background.text.clear();
        background.icon = QIcon();
        background.features &= ~QStyleOptionViewItem::HasDisplay;

        const QWidget *widget = option.widget;
        QStyle *style = widget ? widget->style() : QApplication::style();
        style->drawControl(QStyle::CE_ItemViewItem, &background, painter, widget);

        const RowMetrics metrics = row_metrics(style, option.font, widget);
        const QRect folder = folder_rect(option.rect, metrics);
        const QRect saves = saves_rect(option.rect, metrics);
        const bool row_hovered = hover_index == index;
        const bool row_pressed = pressed_index == index;

        painter->save();
        painter->setClipRect(option.rect);
        draw_action(
            painter,
            folder,
            theme_icon("folder", "document-open"),
            metrics,
            row_hovered && hover_action == RowAction::Folder,
            row_pressed && pressed_action == RowAction::Folder,
            widget);
        draw_action(
            painter,
            saves,
            theme_icon("document-save", "media-floppy"),
            metrics,
            row_hovered && hover_action == RowAction::Saves,
            row_pressed && pressed_action == RowAction::Saves,
            widget);

        QRect text_rect = option.rect;
        text_rect.setLeft(option.rect.left() + metrics.margin);
        text_rect.setRight(folder.left() - metrics.gap);
        painter->setClipRect(text_rect.intersected(option.rect));
        QIcon icon = theme_icon("applications-games", "applications-other");
        if (!icon.isNull() && text_rect.width() >= metrics.icon) {
            const QRect icon_rect(
                text_rect.left(),
                text_rect.center().y() - metrics.icon / 2,
                metrics.icon,
                metrics.icon);
            icon.paint(painter, icon_rect);
            text_rect.setLeft(icon_rect.right() + metrics.gap);
        }
        if (text_rect.width() > 0) {
            painter->setPen(option.palette.color(
                option.state & QStyle::State_Selected ? QPalette::HighlightedText : QPalette::Text));
            painter->drawText(
                text_rect,
                Qt::AlignVCenter | Qt::AlignLeft,
                QFontMetrics(option.font).elidedText(
                    index.data(Qt::DisplayRole).toString(), Qt::ElideRight, text_rect.width()));
        }
        painter->restore();
    }

    bool editorEvent(
        QEvent *event,
        QAbstractItemModel *,
        const QStyleOptionViewItem &option,
        const QModelIndex &index) override;
    bool helpEvent(
        QHelpEvent *event,
        QAbstractItemView *view,
        const QStyleOptionViewItem &option,
        const QModelIndex &index) override;
    bool eventFilter(QObject *watched, QEvent *event) override;

private:
    void set_hover(const QModelIndex &index, RowAction action);
    void repaint_row(const QModelIndex &index);

    PvWindow *window;
    QPersistentModelIndex hover_index;
    RowAction hover_action = RowAction::None;
    QPersistentModelIndex pressed_index;
    RowAction pressed_action = RowAction::None;
};

class PvWindow : public QMainWindow {
public:
    explicit PvWindow(PvHost host);

    PvHost host;
    QStandardItemModel *model = nullptr;
    QTableView *table = nullptr;
    QToolButton *backup_button = nullptr;
    QToolButton *delete_button = nullptr;
    QMenu *filter_menu = nullptr;
    QAction *hide_action = nullptr;
    QActionGroup *library_group = nullptr;
    QList<QAction *> library_actions;
    QLabel *count_label = nullptr;
    QLabel *hidden_label = nullptr;
    QLabel *total_label = nullptr;
    QLabel *selected_label = nullptr;
    QDialog *doctor_dialog = nullptr;
    QPlainTextEdit *doctor_text = nullptr;
    QDialog *saves_dialog = nullptr;
    QLabel *saves_heading = nullptr;
    QLabel *saves_empty = nullptr;
    QVBoxLayout *saves_list = nullptr;
    QDialog *delete_dialog = nullptr;
    QLabel *delete_prompt = nullptr;
    QPlainTextEdit *delete_saves = nullptr;
    QLineEdit *delete_edit = nullptr;
    QLabel *delete_error = nullptr;
    QPushButton *delete_ok = nullptr;
    QString delete_appid;
    QDialog *backup_dialog = nullptr;
    QLineEdit *backup_edit = nullptr;
    QLabel *backup_error = nullptr;
    QTabWidget *tabs = nullptr;
    bool tools_collapsed = false;
    int tools_index = 0;

    void set_rows(const PvRow *rows, size_t count, int selected);
    void set_libraries(const char *const *names, size_t count, int index);
    void set_stats(const char *count, const char *hidden, const char *total, const char *selected);
    void set_actions_enabled(int enabled);
    void set_sort(int column, int descending);
    void show_message(const char *text, int timeout_ms);
    void show_doctor(const char *body);
    void show_saves(
        const char *heading,
        const char *const *lines,
        const char *const *paths,
        size_t count,
        const char *empty);
    void show_delete(const char *appid, const char *game, const char *saves);
    void show_backup(const char *path);
};

NameDelegate::NameDelegate(PvWindow *window) : QStyledItemDelegate(window), window(window) {}

void NameDelegate::repaint_row(const QModelIndex &index) {
    if (!index.isValid() || !window->table) return;
    if (QWidget *viewport = window->table->viewport()) {
        viewport->update(window->table->visualRect(index));
    }
}

void NameDelegate::set_hover(const QModelIndex &index, RowAction action) {
    if (hover_index == index && hover_action == action) return;
    const QModelIndex previous = hover_index;
    hover_index = index;
    hover_action = action;
    repaint_row(previous);
    repaint_row(index);
}

bool NameDelegate::editorEvent(
    QEvent *event,
    QAbstractItemModel *,
    const QStyleOptionViewItem &option,
    const QModelIndex &index) {
    if (event->type() != QEvent::MouseButtonRelease && event->type() != QEvent::MouseButtonDblClick
        && event->type() != QEvent::MouseButtonPress) {
        return false;
    }
    auto *mouse = static_cast<QMouseEvent *>(event);
    if (mouse->button() != Qt::LeftButton) return false;

    const QWidget *widget = option.widget;
    const QStyle *style = widget ? widget->style() : QApplication::style();
    const RowMetrics metrics = row_metrics(style, option.font, widget);
    const RowAction action = action_at(option.rect, metrics, mouse->position().toPoint());
    if (action == RowAction::None) {
        if (event->type() == QEvent::MouseButtonRelease && pressed_index == index) {
            const QModelIndex pressed = pressed_index;
            pressed_index = QModelIndex();
            pressed_action = RowAction::None;
            repaint_row(pressed);
        }
        return false;
    }
    if (event->type() == QEvent::MouseButtonPress) {
        pressed_index = index;
        pressed_action = action;
        repaint_row(index);
        return true;
    }
    if (event->type() == QEvent::MouseButtonRelease) {
        const bool same = pressed_index == index && pressed_action == action;
        pressed_index = QModelIndex();
        pressed_action = RowAction::None;
        repaint_row(index);
        if (same && action == RowAction::Folder && window->host.on_open_folder) {
            window->host.on_open_folder(window->host.ctx, index.row());
        }
        if (same && action == RowAction::Saves && window->host.on_open_saves) {
            window->host.on_open_saves(window->host.ctx, index.row());
        }
    }
    return true;
}

bool NameDelegate::helpEvent(
    QHelpEvent *event,
    QAbstractItemView *view,
    const QStyleOptionViewItem &option,
    const QModelIndex &index) {
    if (event->type() == QEvent::ToolTip) {
        const RowMetrics metrics = row_metrics(view->style(), option.font, view);
        const RowAction action = action_at(option.rect, metrics, event->pos());
        const char *tip = nullptr;
        if (action == RowAction::Folder) tip = "View folder";
        if (action == RowAction::Saves) tip = "View saves";
        if (tip) {
            QToolTip::showText(event->globalPos(), QString::fromUtf8(tip), view->viewport());
            return true;
        }
        QToolTip::hideText();
    }
    return QStyledItemDelegate::helpEvent(event, view, option, index);
}

bool NameDelegate::eventFilter(QObject *watched, QEvent *event) {
    QWidget *viewport = window->table ? window->table->viewport() : nullptr;
    if (viewport && watched == viewport) {
        if (event->type() == QEvent::Leave) {
            set_hover(QModelIndex(), RowAction::None);
        } else if (event->type() == QEvent::MouseMove) {
            auto *mouse = static_cast<QMouseEvent *>(event);
            const QPoint pos = mouse->position().toPoint();
            const QModelIndex index = window->table->indexAt(pos);
            if (!index.isValid() || index.column() != 0) {
                set_hover(QModelIndex(), RowAction::None);
            } else {
                const RowMetrics metrics =
                    row_metrics(window->table->style(), window->table->font(), window->table);
                set_hover(index, action_at(window->table->visualRect(index), metrics, pos));
            }
        }
    }
    return QStyledItemDelegate::eventFilter(watched, event);
}

PvWindow::PvWindow(PvHost host) : host(host) {
    setWindowTitle(QStringLiteral("PrefixVault"));
    resize(1100, 720);
    setMinimumSize(760, 480);

    auto *refresh = tool_button(QStringLiteral("Refresh"), "view-refresh", "view-refresh");
    backup_button = tool_button(QStringLiteral("Backup"), "document-save", "document-save-as");
    delete_button = tool_button(QStringLiteral("Delete"), "edit-delete", "user-trash");
    auto *link = tool_button(QStringLiteral("Link Named Folder"), "insert-link", "emblem-symbolic-link");
    auto *prune = tool_button(QStringLiteral("Prune"), "edit-clear", "edit-delete");
    auto *doctor = tool_button(QStringLiteral("Doctor"), "help-about", "dialog-information");
    backup_button->setEnabled(false);
    delete_button->setEnabled(false);

    tabs = new QTabWidget;
    auto *prefixes = new QWidget;
    auto *prefix_row = new QHBoxLayout(prefixes);
    prefix_row->setContentsMargins(8, 8, 8, 8);
    prefix_row->addWidget(group_box({refresh}));
    prefix_row->addWidget(group_box({backup_button, delete_button}));
    prefix_row->addStretch(1);
    auto *tools = new QWidget;
    auto *tools_row = new QHBoxLayout(tools);
    tools_row->setContentsMargins(8, 8, 8, 8);
    tools_row->addWidget(group_box({link, prune}));
    tools_row->addWidget(group_box({doctor}));
    tools_row->addStretch(1);
    tabs->addTab(prefixes, QStringLiteral("Prefixes"));
    tabs->addTab(tools, QStringLiteral("Tools"));
    if (auto *bar = tabs->findChild<QTabBar *>()) {
        connect(bar, &QTabBar::tabBarClicked, this, [this, bar](int index) {
            const bool collapse_now = index == this->tools_index && !this->tools_collapsed;
            this->tools_collapsed = collapse_now;
            this->tools_index = index;
            QWidget *page = this->tabs->widget(index);
            if (collapse_now) {
                if (page) {
                    page->setMaximumHeight(0);
                    page->hide();
                }
                const int bar_height = qMax(bar->height(), bar->sizeHint().height());
                this->tabs->setMaximumHeight(bar_height);
            } else {
                if (page) {
                    page->setMaximumHeight(QWIDGETSIZE_MAX);
                    page->show();
                }
                this->tabs->setMaximumHeight(QWIDGETSIZE_MAX);
            }
        });
    }

    auto *filter = new QToolButton;
    filter->setIcon(theme_icon("view-filter", "edit-find"));
    const int filter_icon = filter->style()->pixelMetric(QStyle::PM_SmallIconSize);
    filter->setIconSize(QSize(qMax(1, filter_icon), qMax(1, filter_icon)));
    filter->setToolTip(QStringLiteral("Filter"));
    filter->setPopupMode(QToolButton::InstantPopup);
    filter->setAutoRaise(true);
    filter_menu = new QMenu(filter);
    hide_action = filter_menu->addAction(QStringLiteral("Hide Proton prefixes"));
    hide_action->setCheckable(true);
    filter_menu->addSeparator();
    library_group = new QActionGroup(filter_menu);
    library_group->setExclusive(true);
    filter->setMenu(filter_menu);

    auto *search = new QLineEdit;
    search->setPlaceholderText(QStringLiteral("Filter by name or App ID"));
    search->setClearButtonEnabled(true);
    auto *search_row = new QHBoxLayout;
    search_row->setContentsMargins(8, 0, 8, 0);
    search_row->setSpacing(8);
    search_row->addWidget(filter);
    search_row->addWidget(search, 1);

    model = new QStandardItemModel(0, 6, this);
    model->setHorizontalHeaderLabels(
        {QStringLiteral("Game Name"),
         QStringLiteral("App ID"),
         QStringLiteral("Proton"),
         QStringLiteral("Last Played"),
         QStringLiteral("Size"),
         QStringLiteral("Status")});
    table = new QTableView;
    table->setModel(model);
    auto *names = new NameDelegate(this);
    table->setItemDelegateForColumn(0, names);
    table->setMouseTracking(true);
    table->viewport()->setMouseTracking(true);
    table->viewport()->installEventFilter(names);
    table->setSelectionBehavior(QAbstractItemView::SelectRows);
    table->setSelectionMode(QAbstractItemView::SingleSelection);
    table->setEditTriggers(QAbstractItemView::NoEditTriggers);
    table->setAlternatingRowColors(true);
    table->setShowGrid(false);
    table->setWordWrap(false);
    table->setSortingEnabled(false);
    table->verticalHeader()->setVisible(false);
    table->verticalHeader()->setDefaultSectionSize(
        row_height_for(table->font(), table->style(), table));
    table->horizontalHeader()->setStretchLastSection(false);
    table->horizontalHeader()->setSectionResizeMode(0, QHeaderView::Stretch);
    for (int column = 1; column < 6; ++column) {
        table->horizontalHeader()->setSectionResizeMode(column, QHeaderView::ResizeToContents);
    }
    table->horizontalHeader()->setSortIndicatorShown(true);
    table->horizontalHeader()->setSortIndicator(3, Qt::DescendingOrder);

    count_label = new QLabel;
    hidden_label = new QLabel;
    total_label = new QLabel;
    selected_label = new QLabel;
    selected_label->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Preferred);
    statusBar()->addPermanentWidget(count_label);
    statusBar()->addPermanentWidget(hidden_label);
    statusBar()->addPermanentWidget(total_label);
    statusBar()->addPermanentWidget(selected_label, 1);

    auto *central = new QWidget;
    auto *layout = new QVBoxLayout(central);
    layout->setContentsMargins(0, 0, 0, 0);
    layout->setSpacing(8);
    layout->addWidget(tabs);
    layout->addLayout(search_row);
    layout->addWidget(table, 1);
    setCentralWidget(central);

    doctor_dialog = new QDialog(this);
    doctor_dialog->setWindowTitle(QStringLiteral("Doctor"));
    doctor_dialog->resize(640, 480);
    doctor_text = new QPlainTextEdit;
    doctor_text->setReadOnly(true);
    auto *doctor_close = new QPushButton(QStringLiteral("Close"));
    auto *doctor_layout = new QVBoxLayout(doctor_dialog);
    doctor_layout->addWidget(doctor_text, 1);
    doctor_layout->addWidget(doctor_close, 0, Qt::AlignRight);

    saves_dialog = new QDialog(this);
    saves_dialog->setWindowTitle(QStringLiteral("Save folders"));
    saves_dialog->resize(640, 360);
    saves_heading = new QLabel;
    saves_heading->setWordWrap(true);
    saves_empty = new QLabel;
    saves_empty->setWordWrap(true);
    auto *saves_host = new QWidget;
    saves_list = new QVBoxLayout(saves_host);
    saves_list->setContentsMargins(0, 0, 0, 0);
    auto *saves_scroll = new QScrollArea;
    saves_scroll->setWidgetResizable(true);
    saves_scroll->setWidget(saves_host);
    auto *saves_close = new QPushButton(QStringLiteral("Close"));
    auto *saves_layout = new QVBoxLayout(saves_dialog);
    saves_layout->addWidget(saves_heading);
    saves_layout->addWidget(saves_empty);
    saves_layout->addWidget(saves_scroll, 1);
    saves_layout->addWidget(saves_close, 0, Qt::AlignRight);

    delete_dialog = new QDialog(this);
    delete_dialog->setWindowTitle(QStringLiteral("Delete prefix"));
    delete_dialog->resize(560, 360);
    delete_prompt = new QLabel;
    delete_prompt->setWordWrap(true);
    delete_saves = new QPlainTextEdit;
    delete_saves->setReadOnly(true);
    delete_edit = new QLineEdit;
    delete_error = new QLabel;
    delete_error->setWordWrap(true);
    auto *delete_cancel = new QPushButton(QStringLiteral("Cancel"));
    delete_ok = new QPushButton(QStringLiteral("Delete"));
    delete_ok->setEnabled(false);
    auto *delete_buttons = new QHBoxLayout;
    delete_buttons->addStretch(1);
    delete_buttons->addWidget(delete_cancel);
    delete_buttons->addWidget(delete_ok);
    auto *delete_layout = new QVBoxLayout(delete_dialog);
    delete_layout->addWidget(delete_prompt);
    delete_layout->addWidget(delete_saves, 1);
    delete_layout->addWidget(new QLabel(QStringLiteral("Type the App ID to confirm.")));
    delete_layout->addWidget(delete_edit);
    delete_layout->addWidget(delete_error);
    delete_layout->addLayout(delete_buttons);

    backup_dialog = new QDialog(this);
    backup_dialog->setWindowTitle(QStringLiteral("Backup prefix"));
    backup_dialog->resize(640, 180);
    backup_edit = new QLineEdit;
    backup_error = new QLabel;
    backup_error->setWordWrap(true);
    auto *browse = new QPushButton(QStringLiteral("Browse…"));
    auto *backup_cancel = new QPushButton(QStringLiteral("Cancel"));
    auto *backup_ok = new QPushButton(QStringLiteral("Save"));
    auto *backup_buttons = new QHBoxLayout;
    backup_buttons->addWidget(browse);
    backup_buttons->addStretch(1);
    backup_buttons->addWidget(backup_cancel);
    backup_buttons->addWidget(backup_ok);
    auto *backup_layout = new QVBoxLayout(backup_dialog);
    backup_layout->addWidget(new QLabel(QStringLiteral("Archive path")));
    backup_layout->addWidget(backup_edit);
    backup_layout->addWidget(backup_error);
    backup_layout->addLayout(backup_buttons);

    connect(refresh, &QToolButton::clicked, this, [this] {
        if (this->host.on_refresh) this->host.on_refresh(this->host.ctx);
    });
    connect(backup_button, &QToolButton::clicked, this, [this] {
        if (this->host.on_backup) this->host.on_backup(this->host.ctx);
    });
    connect(delete_button, &QToolButton::clicked, this, [this] {
        if (this->host.on_delete) this->host.on_delete(this->host.ctx);
    });
    connect(link, &QToolButton::clicked, this, [this] {
        if (this->host.on_link) this->host.on_link(this->host.ctx);
    });
    connect(prune, &QToolButton::clicked, this, [this] {
        if (this->host.on_prune) this->host.on_prune(this->host.ctx);
    });
    connect(doctor, &QToolButton::clicked, this, [this] {
        if (this->host.on_doctor) this->host.on_doctor(this->host.ctx);
    });
    connect(hide_action, &QAction::toggled, this, [this](bool checked) {
        if (this->host.on_hide_proton) this->host.on_hide_proton(this->host.ctx, checked ? 1 : 0);
    });
    connect(search, &QLineEdit::textChanged, this, [this](const QString &text) {
        if (!this->host.on_filter) return;
        const QByteArray utf8 = text.toUtf8();
        this->host.on_filter(this->host.ctx, utf8.constData());
    });
    connect(table->horizontalHeader(), &QHeaderView::sectionClicked, this, [this](int section) {
        if (this->host.on_sort) this->host.on_sort(this->host.ctx, section);
    });
    connect(
        table->selectionModel(),
        &QItemSelectionModel::currentRowChanged,
        this,
        [this](const QModelIndex &current, const QModelIndex &) {
            if (!this->host.on_select) return;
            this->host.on_select(this->host.ctx, current.isValid() ? current.row() : -1);
        });
    connect(table, &QTableView::doubleClicked, this, [this](const QModelIndex &index) {
        if (index.isValid() && this->host.on_open_folder) {
            this->host.on_open_folder(this->host.ctx, index.row());
        }
    });
    connect(doctor_close, &QPushButton::clicked, doctor_dialog, &QDialog::hide);
    connect(saves_close, &QPushButton::clicked, saves_dialog, &QDialog::hide);
    connect(delete_cancel, &QPushButton::clicked, delete_dialog, &QDialog::hide);
    connect(delete_edit, &QLineEdit::textChanged, this, [this](const QString &text) {
        delete_ok->setEnabled(!delete_appid.isEmpty() && text == delete_appid);
    });
    connect(delete_ok, &QPushButton::clicked, this, [this] {
        if (!this->host.on_delete_confirm) return;
        const QByteArray typed = delete_edit->text().toUtf8();
        this->host.on_delete_confirm(this->host.ctx, typed.constData());
    });
    connect(backup_cancel, &QPushButton::clicked, backup_dialog, &QDialog::hide);
    connect(browse, &QPushButton::clicked, this, [this] {
        const QString picked = QFileDialog::getSaveFileName(
            backup_dialog, QStringLiteral("Backup prefix"), backup_edit->text(), QStringLiteral("Archives (*.tar.gz)"));
        if (!picked.isEmpty()) backup_edit->setText(picked);
    });
    connect(backup_ok, &QPushButton::clicked, this, [this] {
        if (backup_edit->text().isEmpty() || !this->host.on_backup_confirm) return;
        const QByteArray path = backup_edit->text().toUtf8();
        this->host.on_backup_confirm(this->host.ctx, path.constData());
    });

    auto *timer = new QTimer(this);
    connect(timer, &QTimer::timeout, this, [this] {
        if (this->host.on_poll) this->host.on_poll(this->host.ctx);
    });
    timer->start(40);
    show();
}

void PvWindow::set_rows(const PvRow *rows, size_t count, int selected) {
    QSignalBlocker block(table->selectionModel());
    model->removeRows(0, model->rowCount());
    for (size_t i = 0; i < count; ++i) {
        const char *fields[] = {
            rows[i].name, rows[i].appid, rows[i].proton, rows[i].last_played, rows[i].size, rows[i].status,
        };
        QList<QStandardItem *> items;
        for (const char *field : fields) {
            auto *item = new QStandardItem(from_utf8(field));
            item->setEditable(false);
            items.append(item);
        }
        model->appendRow(items);
    }
    set_actions_enabled(selected >= 0 ? 1 : 0);
    if (selected >= 0 && selected < model->rowCount()) {
        table->selectRow(selected);
        table->scrollTo(model->index(selected, 0));
    }
}

void PvWindow::set_libraries(const char *const *names, size_t count, int index) {
    for (QAction *action : library_actions) {
        library_group->removeAction(action);
        filter_menu->removeAction(action);
        delete action;
    }
    library_actions.clear();
    for (size_t i = 0; i < count; ++i) {
        auto *action = filter_menu->addAction(from_utf8(names ? names[i] : nullptr));
        action->setCheckable(true);
        library_group->addAction(action);
        action->setChecked(static_cast<int>(i) == index);
        connect(action, &QAction::triggered, this, [this, i] {
            if (host.on_library) host.on_library(host.ctx, static_cast<int>(i));
        });
        library_actions.append(action);
    }
}

void PvWindow::set_stats(const char *count, const char *hidden, const char *total, const char *selected) {
    count_label->setText(from_utf8(count));
    hidden_label->setText(from_utf8(hidden));
    hidden_label->setVisible(hidden && hidden[0] != '\0');
    total_label->setText(from_utf8(total));
    selected_label->setText(from_utf8(selected));
}

void PvWindow::set_actions_enabled(int enabled) {
    const bool on = enabled != 0;
    backup_button->setEnabled(on);
    delete_button->setEnabled(on);
}

void PvWindow::set_sort(int column, int descending) {
    QSignalBlocker block(table->horizontalHeader());
    if (column < 0 || column >= model->columnCount()) return;
    table->horizontalHeader()->setSortIndicator(
        column, descending ? Qt::DescendingOrder : Qt::AscendingOrder);
}

void PvWindow::show_message(const char *text, int timeout_ms) {
    if (!text || text[0] == '\0') {
        statusBar()->clearMessage();
        return;
    }
    statusBar()->showMessage(from_utf8(text), timeout_ms);
}

void PvWindow::show_doctor(const char *body) {
    doctor_text->setPlainText(from_utf8(body));
    doctor_dialog->show();
    doctor_dialog->raise();
    doctor_dialog->activateWindow();
}

void PvWindow::show_saves(
    const char *heading,
    const char *const *lines,
    const char *const *paths,
    size_t count,
    const char *empty) {
    saves_heading->setText(from_utf8(heading));
    clear_layout(saves_list);
    saves_empty->setVisible(count == 0);
    saves_empty->setText(count == 0 ? from_utf8(empty) : QString());
    for (size_t i = 0; i < count; ++i) {
        auto *row = new QWidget;
        auto *layout = new QHBoxLayout(row);
        layout->setContentsMargins(0, 0, 0, 0);
        auto *label = new QLabel(from_utf8(lines ? lines[i] : nullptr));
        label->setTextInteractionFlags(Qt::TextSelectableByMouse);
        auto *open = new QPushButton(QStringLiteral("Open"));
        const QString path = from_utf8(paths ? paths[i] : nullptr);
        connect(open, &QPushButton::clicked, this, [this, path] {
            if (!host.on_save_open) return;
            const QByteArray utf8 = path.toUtf8();
            host.on_save_open(host.ctx, utf8.constData());
        });
        layout->addWidget(label, 1);
        layout->addWidget(open);
        saves_list->addWidget(row);
    }
    if (count > 0) saves_list->addStretch(1);
    saves_dialog->show();
    saves_dialog->raise();
    saves_dialog->activateWindow();
}

void PvWindow::show_delete(const char *appid, const char *game, const char *saves) {
    delete_appid = from_utf8(appid);
    delete_prompt->setText(
        QStringLiteral("Delete prefix %1 (%2)? This cannot be undone.").arg(delete_appid, from_utf8(game)));
    delete_saves->setPlainText(from_utf8(saves));
    delete_edit->clear();
    delete_edit->setPlaceholderText(delete_appid);
    delete_error->clear();
    delete_ok->setEnabled(false);
    delete_dialog->show();
    delete_dialog->raise();
    delete_dialog->activateWindow();
}

void PvWindow::show_backup(const char *path) {
    backup_edit->setText(from_utf8(path));
    backup_error->clear();
    backup_dialog->show();
    backup_dialog->raise();
    backup_dialog->activateWindow();
}

extern "C" {

static int g_argc = 1;
static char g_arg0[] = "prefixvault";
static char *g_argv[] = {g_arg0, nullptr};

PvWindow *pv_open(PvHost host) {
    if (!QApplication::instance()) {
        QApplication::setAttribute(Qt::AA_UseHighDpiPixmaps);
        new QApplication(g_argc, g_argv);
        QApplication::setApplicationName(QStringLiteral("PrefixVault"));
        QApplication::setDesktopFileName(QStringLiteral("io.github.preciziei.PrefixVault"));
    }
    return new PvWindow(host);
}

int pv_exec(PvWindow *) {
    return QApplication::exec();
}

void pv_set_rows(PvWindow *win, const PvRow *rows, size_t count, int selected) {
    if (win) win->set_rows(rows, count, selected);
}

void pv_set_libraries(PvWindow *win, const char *const *names, size_t count, int index) {
    if (win) win->set_libraries(names, count, index);
}

void pv_set_stats(PvWindow *win, const char *count, const char *hidden, const char *total, const char *selected) {
    if (win) win->set_stats(count, hidden, total, selected);
}

void pv_set_actions_enabled(PvWindow *win, int enabled) {
    if (win) win->set_actions_enabled(enabled);
}

void pv_set_sort(PvWindow *win, int column, int descending) {
    if (win) win->set_sort(column, descending);
}

void pv_show_message(PvWindow *win, const char *text, int timeout_ms) {
    if (win) win->show_message(text, timeout_ms);
}

void pv_show_doctor(PvWindow *win, const char *body) {
    if (win) win->show_doctor(body);
}

void pv_show_saves(
    PvWindow *win,
    const char *heading,
    const char *const *lines,
    const char *const *paths,
    size_t count,
    const char *empty) {
    if (win) win->show_saves(heading, lines, paths, count, empty);
}

void pv_show_delete(PvWindow *win, const char *appid, const char *game, const char *saves) {
    if (win) win->show_delete(appid, game, saves);
}

void pv_show_backup(PvWindow *win, const char *path) {
    if (win) win->show_backup(path);
}

void pv_set_backup_error(PvWindow *win, const char *error) {
    if (win) win->backup_error->setText(from_utf8(error));
}

void pv_set_delete_error(PvWindow *win, const char *error) {
    if (win) win->delete_error->setText(from_utf8(error));
}

void pv_close_backup(PvWindow *win) {
    if (win) win->backup_dialog->hide();
}

void pv_close_delete(PvWindow *win) {
    if (win) win->delete_dialog->hide();
}

}  // extern "C"
