// SPDX-FileCopyrightText: 2026 Reedman27
// SPDX-License-Identifier: LGPL-3.0-or-later
// Qt WebEngine window for Rustcord. Policy (navigation rules, settings, themes, plugins, mods,
// presence) lives in Rust; this file only owns the windows, profile and Qt plumbing.
// No Q_OBJECT classes, so no moc step is needed.
#include <QApplication>
#include <QCheckBox>
#include <QCloseEvent>
#include <QColorDialog>
#include <QComboBox>
#include <QDesktopServices>
#include <QDialog>
#include <QDialogButtonBox>
#include <QDir>
#include <QDoubleSpinBox>
#include <QFileDialog>
#include <QFileInfo>
#include <QFontDatabase>
#include <QFormLayout>
#include <QGridLayout>
#include <QGroupBox>
#include <QHBoxLayout>
#include <QIcon>
#include <QInputDialog>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QMap>
#include <QMenu>
#include <QMessageBox>
#include <QPainter>
#include <QPixmap>
#include <QPlainTextEdit>
#include <QPointer>
#include <QProcess>
#include <QPushButton>
#include <QRegularExpression>
#include <QScrollArea>
#include <QShortcut>
#include <QSignalBlocker>
#include <QSplitter>
#include <QStackedWidget>
#include <QStandardPaths>
#include <QSystemTrayIcon>
#include <QTimer>
#include <QUrl>
#include <QVBoxLayout>
#include <QWebEngineDownloadRequest>
#include <QWebEngineFullScreenRequest>
#include <QWebEngineNotification>
#include <QWebEnginePage>
#include <QWebEngineProfile>
#include <QWebEngineScript>
#include <QWebEngineScriptCollection>
#include <QWebEngineSettings>
#include <QWebEngineView>
#include <functional>
#include <memory>
#include <thread>
#include <unistd.h>
#if QT_VERSION >= QT_VERSION_CHECK(6, 7, 0)
#include <QWebEngineDesktopMediaRequest>
#endif

extern "C" {
struct RcConfig {
    const char *start_url;
    const char *profile_dir;
    const char *chromium_flags;
    const char *mod_script;  // empty = none
    const char *theme_script;  // empty = none
    const char *plugin_start_script;  // empty = none
    const char *plugin_ready_script;  // empty = none
    const char *spellcheck_languages;  // comma separated
    const unsigned char *icon_png;
    unsigned long icon_len;
    int x, y, w, h;
    int has_pos, maximized, start_minimized, tray, close_to_tray, sandbox, open_settings;
    int spellcheck, devtools, csp_bypass_active;
    double zoom;
};
// Implemented in Rust.
int rc_nav_allowed(const char *url);
void rc_open_external(const char *url);
void rc_save_window(int x, int y, int w, int h, int maximized);
int rc_notify(const char *title, const char *body);
void rc_window_active(int active);
char *rc_call(const char *request);
void rc_string_free(char *s);
}

namespace {

QString g_modScript;
bool g_closeToTray = false;
bool g_devtools = false;
bool g_cspBypass = false;
double g_zoom = 1.0;
QSystemTrayIcon *g_tray = nullptr;
bool g_quitting = false;
QIcon g_icon;
QWebEngineProfile *g_profile = nullptr;

const QString kGuardOpen = "if(/(^|\\.)discord\\.com$/.test(location.hostname)){";

bool navAllowed(const QUrl &u) {
    return rc_nav_allowed(u.toString(QUrl::FullyEncoded).toUtf8().constData()) != 0;
}

void openExternal(const QUrl &u) {
    rc_open_external(u.toString(QUrl::FullyEncoded).toUtf8().constData());
}

bool isDiscordHost(const QUrl &u) {
    return u.scheme() == "https" && (u.host() == "discord.com" || u.host().endsWith(".discord.com"));
}

// ---------------------------------------------------------------------------------------
// Rust backend calls (rustcord_core::control): JSON request in, JSON reply out.

QString takeString(char *p) {
    if (!p) return QString();
    QString s = QString::fromUtf8(p);
    rc_string_free(p);
    return s;
}

QJsonObject call(const QJsonObject &req) {
    QByteArray in = QJsonDocument(req).toJson(QJsonDocument::Compact);
    QJsonObject r = QJsonDocument::fromJson(takeString(rc_call(in.constData())).toUtf8()).object();
    if (r.isEmpty()) r = {{"ok", false}, {"error", "no reply"}};
    return r;
}

// Run a request that may download on a worker thread; `done` runs on the GUI thread.
void callAsync(const QJsonObject &req, std::function<void(const QJsonObject &)> done) {
    QByteArray in = QJsonDocument(req).toJson(QJsonDocument::Compact);
    std::thread([in, done]() {
        QString out = takeString(rc_call(in.constData()));
        QMetaObject::invokeMethod(qApp, [out, done] {
            QJsonObject r = QJsonDocument::fromJson(out.toUtf8()).object();
            if (r.isEmpty()) r = {{"ok", false}, {"error", "no reply"}};
            done(r);
        }, Qt::QueuedConnection);
    }).detach();
}

// ---------------------------------------------------------------------------------------
// Browser windows

class View;
class Page : public QWebEnginePage {
public:
    QPointer<QWebEngineView> owner;
    Page(QWebEngineProfile *p, QObject *parent) : QWebEnginePage(p, parent) {
        connect(this, &QWebEnginePage::featurePermissionRequested, this,
                [this](const QUrl &origin, QWebEnginePage::Feature f) { onPermission(origin, f); });
#if QT_VERSION >= QT_VERSION_CHECK(6, 7, 0)
        // Screen-share picker (Qt 6.7+). Not compiled or run in my test environment (Qt 6.4).
        connect(this, &QWebEnginePage::desktopMediaRequested, this,
                [this](const QWebEngineDesktopMediaRequest &req) {
                    QStringList names;
                    QList<QModelIndex> idx;
                    QList<bool> screen;
                    QAbstractListModel *sm = req.screensModel(), *wm = req.windowsModel();
                    for (int i = 0; i < sm->rowCount(); ++i) {
                        names << "Screen: " + sm->data(sm->index(i, 0)).toString();
                        idx << sm->index(i, 0);
                        screen << true;
                    }
                    for (int i = 0; i < wm->rowCount(); ++i) {
                        names << "Window: " + wm->data(wm->index(i, 0)).toString();
                        idx << wm->index(i, 0);
                        screen << false;
                    }
                    bool ok = false;
                    QString pick = names.isEmpty() ? QString()
                        : QInputDialog::getItem(owner ? owner->window() : nullptr, "Share your screen",
                                                "Choose what to share:", names, 0, false, &ok);
                    int n = names.indexOf(pick);
                    if (!ok || n < 0) req.cancel();
                    else if (screen[n]) req.selectScreen(idx[n]);
                    else req.selectWindow(idx[n]);
                });
#endif
        connect(this, &QWebEnginePage::fullScreenRequested, this,
                [this](QWebEngineFullScreenRequest r) {
                    r.accept();
                    QWidget *w = owner ? owner->window() : nullptr;
                    if (!w) return;
                    if (r.toggleOn()) w->showFullScreen(); else w->showNormal();
                });
    }

    bool acceptNavigationRequest(const QUrl &url, NavigationType, bool isMainFrame) override {
        if (!isMainFrame) return true;
        if (navAllowed(url)) return true;
        openExternal(url);
        return false;
    }

    QWebEnginePage *createWindow(WebWindowType type) override;

private:
    void onPermission(const QUrl &origin, Feature f) {
        bool media = f == MediaAudioCapture || f == MediaVideoCapture ||
                     f == MediaAudioVideoCapture || f == DesktopVideoCapture ||
                     f == DesktopAudioVideoCapture || f == Notifications;
        if (media && isDiscordHost(origin))
            setFeaturePermission(origin, f, PermissionGrantedByUser);
        else
            setFeaturePermission(origin, f, PermissionDeniedByUser);
    }
};

class View : public QWebEngineView {
public:
    bool main;
    View(QWebEngineProfile *p, bool isMain) : QWebEngineView(), main(isMain) {
        Page *pg = new Page(p, this);
        pg->owner = this;
        setPage(pg);
        setAttribute(Qt::WA_DeleteOnClose, !isMain);
        setWindowIcon(g_icon);
        setZoomFactor(g_zoom);
        installShortcuts();
    }

    void saveState() {
        if (!main) return;
        bool max = isMaximized();
        QRect g = max ? normalGeometry() : geometry();
        rc_save_window(g.x(), g.y(), g.width(), g.height(), max ? 1 : 0);
    }

    QWebEngineView *popup();

protected:
    void closeEvent(QCloseEvent *e) override {
        if (main) {
            saveState();
            if (g_closeToTray && g_tray && g_tray->isVisible() && !g_quitting) {
                hide();
                e->ignore();
                return;
            }
            g_quitting = true;
            QApplication::quit();
        }
        QWebEngineView::closeEvent(e);
    }

    QWebEngineView *createWindow(QWebEnginePage::WebWindowType) override { return popup(); }

private:
    void installShortcuts();
};

QPointer<View> g_main;

QList<View *> allViews() {
    QList<View *> out;
    for (QWidget *w : QApplication::topLevelWidgets())
        if (View *v = dynamic_cast<View *>(w)) out << v;
    return out;
}

QWebEnginePage *Page::createWindow(WebWindowType type) {
    (void)type;
    View *v = static_cast<View *>(owner.data());
    QWebEngineView *w = v ? v->popup() : nullptr;
    return w ? w->page() : nullptr;
}

// Discord pop-outs open about:blank then navigate in-app; other targets go to the browser
// (acceptNavigationRequest sends them out) and the empty window closes itself.
QWebEngineView *View::popup() {
    View *pop = new View(g_profile, false);
    pop->resize(800, 600);
    pop->show();
    QPointer<View> guard(pop);
    QTimer::singleShot(4000, pop, [guard]() {
        if (!guard) return;
        QString u = guard->url().toString();
        if (u.isEmpty() || (u == "about:blank" && guard->title().isEmpty())) guard->close();
    });
    return pop;
}

// ---------------------------------------------------------------------------------------
// Scripts: theme, user plugins (replaceable at runtime), mod client (startup only)

void putScript(const QString &name, const QString &src, QWebEngineScript::InjectionPoint ip) {
    QWebEngineScriptCollection *col = g_profile->scripts();
    for (const QWebEngineScript &old : col->find(name)) col->remove(old);
    if (src.isEmpty()) return;
    QWebEngineScript sc;
    sc.setName(name);
    sc.setSourceCode(kGuardOpen + src + "\n}");
    sc.setInjectionPoint(ip);
    sc.setWorldId(QWebEngineScript::MainWorld);
    sc.setRunsOnSubFrames(false);
    col->insert(sc);
}

void setZoom(double z) {
    g_zoom = qBound(0.5, z, 3.0);
    for (View *v : allViews()) v->setZoomFactor(g_zoom);
}

// Rebuild the theme CSS from settings and apply it to every open window now, and to the
// pages loaded later. Returns a status line for the settings window.
QString applyThemesLive() {
    QJsonObject r = call({{"op", "css"}});
    if (!r["ok"].toBool()) return "Could not build the theme: " + r["error"].toString();
    QString script = r["script"].toString();
    putScript("rustcord-theme", script, QWebEngineScript::DocumentReady);
    for (View *v : allViews()) v->page()->runJavaScript(kGuardOpen + script + "\n}");
    setZoom(r["zoom"].toDouble(1.0));
    if (r["needs_bypass"].toBool() && !g_cspBypass)
        return "Applied. Online theme assets load after a restart (the CSP bypass starts at launch).";
    return "Applied to the open window.";
}

// Plugins run when a page loads, so they take effect on the next reload.
void refreshPluginScripts() {
    QJsonObject r = call({{"op", "plugin_scripts"}});
    if (!r["ok"].toBool()) return;
    putScript("rustcord-plugins-start", r["start"].toString(), QWebEngineScript::DocumentCreation);
    putScript("rustcord-plugins-ready", r["ready"].toString(), QWebEngineScript::DocumentReady);
}

void reloadDiscord() {
    if (g_main) g_main->reload();
}

QPointer<QWebEngineView> g_devtoolsView;
void openDevTools() {
    if (!g_devtools || !g_main) return;
    if (!g_devtoolsView) {
        QWebEngineView *dv = new QWebEngineView;
        dv->setAttribute(Qt::WA_DeleteOnClose);
        dv->setWindowTitle("Rustcord developer tools");
        dv->setWindowIcon(g_icon);
        dv->resize(1000, 700);
        g_main->page()->setDevToolsPage(dv->page());
        g_devtoolsView = dv;
    }
    g_devtoolsView->show();
    g_devtoolsView->raise();
    g_devtoolsView->activateWindow();
}

// Save the zoom so it survives a restart (same validation as `config set zoom`).
void persistZoom() {
    call({{"op", "apply"}, {"key", "zoom"}, {"value", QString::number(g_zoom, 'f', 2)}});
}

// Restart: a tiny shell waits for this process to exit (the single-instance socket must be
// free), then starts the same executable again.
void restartApp() {
    QString exe = QCoreApplication::applicationFilePath();
    QString pid = QString::number(getpid());
    QProcess::startDetached("/bin/sh", {"-c",
        "i=0; while kill -0 \"$1\" 2>/dev/null && [ $i -lt 150 ]; do sleep 0.2; i=$((i+1)); done; exec \"$0\"",
        exe, pid});
    g_quitting = true;
    if (g_main) g_main->saveState();
    QApplication::quit();
}

void showSettings(const QString &page = QString());
void openEditor(QWidget *parent, const QString &kind, const QString &name, const QString &title,
                std::function<void(const QString &)> saved);

void View::installShortcuts() {
    auto add = [this](const QKeySequence &k, std::function<void()> f) {
        QShortcut *s = new QShortcut(k, this);
        QObject::connect(s, &QShortcut::activated, this, f);
    };
    add(QKeySequence("Ctrl+,"), [] { showSettings(); });
    add(QKeySequence("Ctrl+R"), [this] { reload(); });
    add(QKeySequence("F5"), [this] { reload(); });
    add(QKeySequence("Ctrl+Shift+R"), [this] { triggerPageAction(QWebEnginePage::ReloadAndBypassCache); });
    add(QKeySequence("Ctrl+="), [] { setZoom(g_zoom + 0.1); persistZoom(); });
    add(QKeySequence("Ctrl++"), [] { setZoom(g_zoom + 0.1); persistZoom(); });
    add(QKeySequence("Ctrl+-"), [] { setZoom(g_zoom - 0.1); persistZoom(); });
    add(QKeySequence("Ctrl+0"), [] { setZoom(1.0); persistZoom(); });
    add(QKeySequence("Ctrl+Shift+I"), [] { openDevTools(); });
    add(QKeySequence("F12"), [] { openDevTools(); });
}

// ---------------------------------------------------------------------------------------
// Settings window. Generated from the field list Rust provides; every change is validated and
// saved by Rust (the same code as `rustcord-qt config set`), so this file holds no policy.

QPointer<QDialog> g_settings;
QPointer<QListWidget> g_settingsNav;

QString fmtSize(qint64 n) {
    if (n < 1024) return QString::number(n) + " B";
    if (n < 1024 * 1024) return QString::number(n / 1024.0, 'f', 1) + " KB";
    return QString::number(n / 1024.0 / 1024.0, 'f', 1) + " MB";
}

QLabel *wrapLabel(const QString &t) {
    QLabel *l = new QLabel(t);
    l->setWordWrap(true);
    l->setTextInteractionFlags(Qt::TextSelectableByMouse);
    return l;
}

QLabel *helpLabel(const QString &t) {
    QLabel *l = wrapLabel(t);
    QFont f = l->font();
    f.setPointSizeF(f.pointSizeF() * 0.9);
    l->setFont(f);
    l->setForegroundRole(QPalette::PlaceholderText);
    return l;
}

void openFolder(const QString &dir) {
    QDir().mkpath(dir);
    QDesktopServices::openUrl(QUrl::fromLocalFile(dir));
}

// Shared bottom bar of the settings window.
struct Status {
    QPointer<QLabel> label;
    QPointer<QPushButton> restart;
    void ok(const QString &t) {
        if (label) label->setText(t);
    }
    void err(const QString &t) {
        if (label) label->setText("<b>Not saved:</b> " + t.toHtmlEscaped());
    }
    void needRestart(const QString &t) {
        ok(t);
        if (restart) restart->show();
    }
};

// Save one generated field. Live fields are applied to the running window at once.
bool applyField(std::shared_ptr<Status> st, const QString &key, const QString &value, bool live) {
    QJsonObject r = call({{"op", "apply"}, {"key", key}, {"value", value}});
    if (!r["ok"].toBool()) {
        st->err(r["error"].toString());
        return false;
    }
    if (key == "devtools") g_devtools = value == "on";
    if (key == "close_to_tray") g_closeToTray = value == "on";
    if (live) st->ok("Saved. " + applyThemesLive());
    else st->needRestart("Saved. This one applies after you restart Rustcord.");
    return true;
}

QWidget *fieldWidget(const QJsonObject &f, std::shared_ptr<Status> st) {
    QString key = f["key"].toString(), kind = f["kind"].toString(), value = f["value"].toString();
    bool live = f["live"].toBool();
    auto prev = std::make_shared<QString>(value);
    if (kind == "bool") {
        QCheckBox *cb = new QCheckBox(f["label"].toString());
        cb->setObjectName(key);
        cb->setChecked(value == "on");
        QObject::connect(cb, &QCheckBox::toggled, cb, [cb, key, st, live](bool on) {
            if (!applyField(st, key, on ? "on" : "off", live)) {
                QSignalBlocker b(cb);
                cb->setChecked(!on);
            }
        });
        return cb;
    }
    if (kind == "choice") {
        QComboBox *cbx = new QComboBox;
        cbx->setObjectName(key);
        for (const QJsonValue &o : f["options"].toArray()) cbx->addItem(o.toString());
        cbx->setCurrentText(value);
        QObject::connect(cbx, &QComboBox::currentTextChanged, cbx, [cbx, key, st, live, prev](const QString &t) {
            if (applyField(st, key, t, live)) { *prev = t; return; }
            QSignalBlocker b(cbx);
            cbx->setCurrentText(*prev);
        });
        return cbx;
    }
    if (kind == "number") {
        QJsonArray o = f["options"].toArray();
        QDoubleSpinBox *sp = new QDoubleSpinBox;
        sp->setObjectName(key);
        sp->setRange(o.at(0).toString().toDouble(), o.at(1).toString().toDouble());
        sp->setSingleStep(o.at(2).toString().toDouble());
        sp->setDecimals(2);
        sp->setKeyboardTracking(false);
        sp->setValue(value.toDouble());
        QObject::connect(sp, &QDoubleSpinBox::valueChanged, sp, [sp, key, st, live, prev](double v) {
            QString t = QString::number(v, 'f', 2);
            if (applyField(st, key, t, live)) { *prev = t; return; }
            QSignalBlocker b(sp);
            sp->setValue(prev->toDouble());
        });
        return sp;
    }
    if (kind == "color") {
        QWidget *w = new QWidget;
        QHBoxLayout *h = new QHBoxLayout(w);
        h->setContentsMargins(0, 0, 0, 0);
        QPushButton *swatch = new QPushButton;
        swatch->setObjectName(key);
        QPushButton *clear = new QPushButton("Default");
        auto show = [swatch](const QString &v) {
            if (v == "none") {
                swatch->setText("Not set");
                swatch->setStyleSheet("");
            } else {
                QColor c(v);
                swatch->setText(v);
                swatch->setStyleSheet(QString("background:%1;color:%2;").arg(c.name(),
                                      c.lightness() > 140 ? "#000" : "#fff"));
            }
        };
        show(value);
        QObject::connect(swatch, &QPushButton::clicked, swatch, [swatch, key, st, live, prev, show] {
            QColor start = *prev == "none" ? QColor("#5865f2") : QColor(*prev);
            QColor c = QColorDialog::getColor(start, swatch->window(), "Accent color");
            if (!c.isValid()) return;
            QString t = c.name(QColor::HexRgb);
            if (applyField(st, key, t, live)) { *prev = t; show(t); }
        });
        QObject::connect(clear, &QPushButton::clicked, clear, [key, st, live, prev, show] {
            if (applyField(st, key, "none", live)) { *prev = "none"; show("none"); }
        });
        h->addWidget(swatch, 1);
        h->addWidget(clear);
        return w;
    }
    if (kind == "list") {
        QWidget *w = new QWidget;
        QVBoxLayout *v = new QVBoxLayout(w);
        v->setContentsMargins(0, 0, 0, 0);
        QPlainTextEdit *ed = new QPlainTextEdit;
        ed->setObjectName(key);
        ed->setPlaceholderText("One per line");
        ed->setTabChangesFocus(true);
        QStringList lines;
        for (const QJsonValue &x : QJsonDocument::fromJson(value.toUtf8()).array()) lines << x.toString();
        ed->setPlainText(lines.join("\n"));
        ed->setFixedHeight(qMax(70, ed->fontMetrics().lineSpacing() * 4 + 16));
        QPushButton *save = new QPushButton("Save list");
        save->setEnabled(false);
        QObject::connect(ed, &QPlainTextEdit::textChanged, save, [save] { save->setEnabled(true); });
        QObject::connect(save, &QPushButton::clicked, save, [ed, save, key, st, live] {
            QJsonArray arr;
            for (const QString &l : ed->toPlainText().split('\n'))
                if (!l.trimmed().isEmpty()) arr.append(l.trimmed());
            if (applyField(st, key, QString::fromUtf8(QJsonDocument(arr).toJson(QJsonDocument::Compact)), live))
                save->setEnabled(false);
        });
        v->addWidget(ed);
        QHBoxLayout *h = new QHBoxLayout;
        h->addStretch(1);
        h->addWidget(save);
        v->addLayout(h);
        return w;
    }
    if (kind == "path") {
        QWidget *w = new QWidget;
        QHBoxLayout *h = new QHBoxLayout(w);
        h->setContentsMargins(0, 0, 0, 0);
        QLineEdit *le = new QLineEdit(value == "none" ? QString() : value);
        le->setObjectName(key);
        le->setReadOnly(true);
        le->setPlaceholderText("Not set");
        QPushButton *browse = new QPushButton("Choose…");
        QPushButton *clear = new QPushButton("Clear");
        QObject::connect(browse, &QPushButton::clicked, browse, [le, key, st, live] {
            QString p = QFileDialog::getOpenFileName(le->window(), "Choose a userscript build", QDir::homePath(),
                                                     "Userscripts (*.user.js *.js);;All files (*)");
            if (!p.isEmpty() && applyField(st, key, p, live)) le->setText(p);
        });
        QObject::connect(clear, &QPushButton::clicked, clear, [le, key, st, live] {
            if (applyField(st, key, "none", live)) le->clear();
        });
        h->addWidget(le, 1);
        h->addWidget(browse);
        h->addWidget(clear);
        return w;
    }
    QLineEdit *le = new QLineEdit(value);
    le->setObjectName(key);
    QObject::connect(le, &QLineEdit::editingFinished, le, [le, key, st, live, prev] {
        QString t = le->text().trimmed();
        if (t == *prev) return;
        if (applyField(st, key, t, live)) { *prev = t; return; }
        QSignalBlocker b(le);
        le->setText(*prev);
    });
    return le;
}

// Asks before discarding unsaved edits, whichever way the dialog is closed (Close button,
// Escape, or the window manager's close). No Q_OBJECT needed for these overrides.
class EditorDialog : public QDialog {
public:
    std::function<bool()> canClose;
    using QDialog::QDialog;
    void reject() override {
        if (!canClose || canClose()) QDialog::reject();
    }

protected:
    void closeEvent(QCloseEvent *e) override {
        if (canClose && !canClose()) { e->ignore(); return; }
        QDialog::closeEvent(e);
    }
};

// Built-in editor for themes, quick.css and plugins. `kind` is theme, quick or plugin.
void openEditor(QWidget *parent, const QString &kind, const QString &name, const QString &title,
                std::function<void(const QString &)> saved) {
    QJsonObject r = kind == "quick" ? call({{"op", "quick_read"}})
                  : call({{"op", kind + "_read"}, {"name", name}});
    if (!r["ok"].toBool()) {
        QMessageBox::warning(parent, "Rustcord", r["error"].toString());
        return;
    }
    EditorDialog *dlg = new EditorDialog(parent);
    dlg->setAttribute(Qt::WA_DeleteOnClose);
    dlg->setObjectName("rustcord-editor");
    dlg->setWindowTitle(title);
    QVBoxLayout *v = new QVBoxLayout(dlg);
    QPlainTextEdit *ed = new QPlainTextEdit(r["text"].toString());
    ed->setObjectName("editor-text");
    ed->setFont(QFontDatabase::systemFont(QFontDatabase::FixedFont));
    ed->setLineWrapMode(QPlainTextEdit::NoWrap);
    ed->setTabStopDistance(ed->fontMetrics().horizontalAdvance(' ') * 2);
    v->addWidget(ed, 1);
    QLabel *note = helpLabel(kind == "plugin"
        ? "Plugins run with full access to your Discord session. Save, then reload Discord (Ctrl+R) to run the new code."
        : "Saving applies the CSS to the open window right away.");
    v->addWidget(note);
    QDialogButtonBox *bb = new QDialogButtonBox;
    QPushButton *save = bb->addButton(kind == "plugin" ? "Save and reload Discord" : "Save and apply",
                                      QDialogButtonBox::AcceptRole);
    save->setObjectName("editor-save");
    QPushButton *close = bb->addButton(QDialogButtonBox::Close);
    v->addWidget(bb);
    auto dirty = std::make_shared<bool>(false);
    QObject::connect(ed, &QPlainTextEdit::textChanged, dlg, [dlg, title, dirty] {
        *dirty = true;
        dlg->setWindowTitle(title + " *");
    });
    QObject::connect(save, &QPushButton::clicked, dlg, [=] {
        QJsonObject req = kind == "quick" ? QJsonObject{{"op", "quick_write"}, {"text", ed->toPlainText()}}
                        : QJsonObject{{"op", kind + "_write"}, {"name", name}, {"text", ed->toPlainText()}};
        QJsonObject w = call(req);
        if (!w["ok"].toBool()) {
            note->setText("<b>Not saved:</b> " + w["error"].toString().toHtmlEscaped());
            return;
        }
        *dirty = false;
        dlg->setWindowTitle(title);
        QString msg;
        if (kind == "plugin") {
            refreshPluginScripts();
            reloadDiscord();
            msg = "Saved. Discord reloaded.";
        } else {
            msg = "Saved. " + applyThemesLive();
        }
        note->setText(msg);
        if (saved) saved(msg);
    });
    dlg->canClose = [dlg, dirty] {
        if (!*dirty) return true;
        if (QMessageBox::question(dlg, "Rustcord", "Discard unsaved changes?") != QMessageBox::Yes) return false;
        *dirty = false;  // asked once; reject() and closeEvent() may both run
        return true;
    };
    QObject::connect(close, &QPushButton::clicked, dlg, &QDialog::reject);
    new QShortcut(QKeySequence(QKeySequence::Save), dlg, [save] { save->click(); });
    dlg->resize(820, 640);
    dlg->show();
}

// A checkable list with a fixed height that grows with content.
QListWidget *makeList(const QString &name) {
    QListWidget *l = new QListWidget;
    l->setObjectName(name);
    l->setMinimumHeight(160);
    l->setMaximumHeight(280);
    l->setAlternatingRowColors(true);
    l->setWordWrap(true);
    l->setSelectionMode(QAbstractItemView::SingleSelection);
    return l;
}

QString describe(const QJsonObject &t, bool showRunAt = false) {
    QJsonObject m = t["meta"].toObject();
    QString title = m["name"].toString().isEmpty() ? t["name"].toString() : m["name"].toString();
    QString line = title;
    if (!m["version"].toString().isEmpty()) line += "  v" + m["version"].toString();
    if (!m["author"].toString().isEmpty()) line += "  by " + m["author"].toString();
    if (t["remote"].toBool()) line += "  • online assets";
    if (showRunAt && t["run_at"].toString() == "document-start") line += "  • runs before Discord";
    if (!m["description"].toString().isEmpty()) line += "\n" + m["description"].toString();
    return line;
}

QString selectedName(QListWidget *l) {
    QListWidgetItem *it = l->currentItem();
    return it ? it->data(Qt::UserRole).toString() : QString();
}

QWidget *themesPanel(std::shared_ptr<Status> st) {
    QGroupBox *box = new QGroupBox("Installed themes");
    QVBoxLayout *v = new QVBoxLayout(box);
    v->addWidget(helpLabel("Tick a theme to turn it on. Enabled themes apply from top to bottom, so the lowest one "
                           "wins where two disagree. Every change applies to the open window right away. "
                           "BetterDiscord and Vencord themes (.theme.css) work as they are."));
    QListWidget *list = makeList("theme-list");
    v->addWidget(list);

    auto reload = std::make_shared<std::function<void(const QString &)>>();
    *reload = [list](const QString &select) {
        QJsonObject r = call({{"op", "themes"}});
        QSignalBlocker b(list);
        list->clear();
        for (const QJsonValue &tv : r["themes"].toArray()) {
            QJsonObject t = tv.toObject();
            QListWidgetItem *it = new QListWidgetItem(describe(t), list);
            it->setData(Qt::UserRole, t["name"].toString());
            it->setFlags(it->flags() | Qt::ItemIsUserCheckable);
            it->setCheckState(t["enabled"].toBool() ? Qt::Checked : Qt::Unchecked);
            QString tip = "File: themes/" + t["name"].toString() + ".css (" +
                          fmtSize(t["size"].toInteger()) + ")";
            if (!t["source_url"].toString().isEmpty()) tip += "\nFrom: " + t["source_url"].toString();
            it->setToolTip(tip);
            if (t["name"].toString() == select) list->setCurrentItem(it);
        }
        if (list->count() == 0) {
            QListWidgetItem *it = new QListWidgetItem("No themes yet. Install one from a link, import a file, "
                                                      "add the starter themes or create your own.", list);
            it->setFlags(Qt::NoItemFlags);
        }
    };
    (*reload)(QString());
    QObject::connect(list, &QListWidget::itemChanged, list, [st, reload](QListWidgetItem *it) {
        QString name = it->data(Qt::UserRole).toString();
        bool on = it->checkState() == Qt::Checked;
        QJsonObject r = call({{"op", "theme_enable"}, {"name", name}, {"on", on}});
        if (!r["ok"].toBool()) st->err(r["error"].toString());
        else st->ok(QString("%1 %2. ").arg(name, on ? "enabled" : "disabled") + applyThemesLive());
        QTimer::singleShot(0, [reload, name] { (*reload)(name); });
    });

    QGridLayout *g = new QGridLayout;
    auto btn = [&](const QString &text, const QString &obj, int row, int col) {
        QPushButton *b = new QPushButton(text);
        b->setObjectName(obj);
        g->addWidget(b, row, col);
        return b;
    };
    QPushButton *edit = btn("Edit…", "theme-edit", 0, 0);
    QPushButton *up = btn("Move up", "theme-up", 0, 1);
    QPushButton *down = btn("Move down", "theme-down", 0, 2);
    QPushButton *update = btn("Update", "theme-update", 0, 3);
    QPushButton *del = btn("Delete", "theme-delete", 0, 4);
    QPushButton *link = btn("Install from link…", "theme-install", 1, 0);
    QPushButton *import = btn("Import file…", "theme-import", 1, 1);
    QPushButton *create = btn("New theme", "theme-new", 1, 2);
    QPushButton *starters = btn("Add starter themes", "theme-starters", 1, 3);
    QPushButton *folder = btn("Open folder", "theme-folder", 1, 4);
    v->addLayout(g);

    auto need = [list, st]() -> QString {
        QString n = selectedName(list);
        if (n.isEmpty()) st->ok("Select a theme first.");
        return n;
    };
    QObject::connect(edit, &QPushButton::clicked, list, [list, need, st, reload] {
        QString n = need();
        if (n.isEmpty()) return;
        openEditor(list->window(), "theme", n, "Theme: " + n, [st, reload, n](const QString &m) {
            st->ok(m);
            (*reload)(n);
        });
    });
    auto move = [need, st, reload](int delta) {
        QString n = need();
        if (n.isEmpty()) return;
        QJsonObject r = call({{"op", "theme_move"}, {"name", n}, {"delta", delta}});
        if (!r["ok"].toBool()) { st->err(r["error"].toString()); return; }
        st->ok("Order changed. " + applyThemesLive());
        (*reload)(n);
    };
    QObject::connect(up, &QPushButton::clicked, list, [move] { move(-1); });
    QObject::connect(down, &QPushButton::clicked, list, [move] { move(1); });
    QObject::connect(update, &QPushButton::clicked, list, [need, st, reload, update] {
        QString n = need();
        if (n.isEmpty()) return;
        update->setEnabled(false);
        st->ok("Downloading " + n + "…");
        QPointer<QPushButton> ub(update);
        callAsync({{"op", "theme_update"}, {"name", n}}, [st, reload, n, ub](const QJsonObject &r) {
            if (ub) ub->setEnabled(true);
            if (!r["ok"].toBool()) { st->err(r["error"].toString()); return; }
            st->ok(r["changed"].toBool() ? n + " updated. " + applyThemesLive() : n + " is already up to date.");
            (*reload)(n);
        });
    });
    QObject::connect(del, &QPushButton::clicked, list, [list, need, st, reload] {
        QString n = need();
        if (n.isEmpty()) return;
        if (QMessageBox::question(list->window(), "Delete theme", "Delete the theme file " + n + ".css?") != QMessageBox::Yes)
            return;
        QJsonObject r = call({{"op", "theme_delete"}, {"name", n}});
        if (!r["ok"].toBool()) { st->err(r["error"].toString()); return; }
        st->ok(n + " deleted. " + applyThemesLive());
        (*reload)(QString());
    });
    QObject::connect(link, &QPushButton::clicked, list, [list, st, reload, link] {
        bool ok = false;
        QString url = QInputDialog::getText(list->window(), "Install theme from link",
            "https link to a .css file (a GitHub file page works too):", QLineEdit::Normal, QString(), &ok).trimmed();
        if (!ok || url.isEmpty()) return;
        link->setEnabled(false);
        st->ok("Downloading…");
        QPointer<QPushButton> lb(link);
        callAsync({{"op", "theme_install_url"}, {"url", url}}, [st, reload, lb](const QJsonObject &r) {
            if (lb) lb->setEnabled(true);
            if (!r["ok"].toBool()) { st->err(r["error"].toString()); return; }
            QString n = r["name"].toString();
            call({{"op", "theme_enable"}, {"name", n}, {"on", true}});
            st->ok("Installed and enabled " + n + ". " + applyThemesLive());
            (*reload)(n);
        });
    });
    QObject::connect(import, &QPushButton::clicked, list, [list, st, reload] {
        QString p = QFileDialog::getOpenFileName(list->window(), "Import theme", QDir::homePath(),
                                                 "CSS themes (*.css);;All files (*)");
        if (p.isEmpty()) return;
        QJsonObject r = call({{"op", "theme_import_file"}, {"path", p}});
        if (!r["ok"].toBool()) { st->err(r["error"].toString()); return; }
        st->ok("Imported as " + r["name"].toString() + ". Tick it to turn it on.");
        (*reload)(r["name"].toString());
    });
    QObject::connect(create, &QPushButton::clicked, list, [list, st, reload] {
        QJsonObject r = call({{"op", "theme_new"}});
        if (!r["ok"].toBool()) { st->err(r["error"].toString()); return; }
        QString n = r["name"].toString();
        (*reload)(n);
        openEditor(list->window(), "theme", n, "Theme: " + n, [st, reload, n](const QString &m) {
            st->ok(m);
            (*reload)(n);
        });
    });
    QObject::connect(starters, &QPushButton::clicked, list, [st, reload] {
        QJsonObject r = call({{"op", "theme_starters"}});
        if (!r["ok"].toBool()) { st->err(r["error"].toString()); return; }
        int n = r["written"].toArray().size();
        st->ok(n ? QString("Added %1 starter theme(s). Tick one to try it.").arg(n) : "The starter themes are already there.");
        (*reload)(QString());
    });
    QObject::connect(folder, &QPushButton::clicked, list, [] {
        openFolder(call({{"op", "info"}})["themes_dir"].toString());
    });
    return box;
}

QWidget *quickCssPanel(std::shared_ptr<Status> st) {
    QGroupBox *box = new QGroupBox("Quick CSS");
    QVBoxLayout *v = new QVBoxLayout(box);
    v->addWidget(helpLabel("Your own CSS, applied after every theme. Handy for small fixes."));
    QPushButton *b = new QPushButton("Edit Quick CSS…");
    b->setObjectName("quickcss-edit");
    QObject::connect(b, &QPushButton::clicked, b, [b, st] {
        openEditor(b->window(), "quick", QString(), "Quick CSS", [st](const QString &m) { st->ok(m); });
    });
    QHBoxLayout *h = new QHBoxLayout;
    h->addWidget(b);
    h->addStretch(1);
    v->addLayout(h);
    return box;
}

QWidget *modsPanel(std::shared_ptr<Status> st) {
    QGroupBox *box = new QGroupBox("Vencord and Equicord builds");
    QVBoxLayout *v = new QVBoxLayout(box);
    v->addWidget(helpLabel("Rustcord runs the projects' official userscript builds, so their plugins and themes work "
                           "as in the browser extension. Install a build, then pick it under Client mod above and "
                           "restart. The download's SHA-256 is recorded and checked on every start; updates are "
                           "manual. Plugins that need Vesktop's native layer are unavailable."));
    QGridLayout *g = new QGridLayout;
    v->addLayout(g);
    auto refresh = std::make_shared<std::function<void()>>();
    QPointer<QGroupBox> guard(box);
    *refresh = [g, st, refresh, guard] {
        if (!guard) return;
        while (QLayoutItem *it = g->takeAt(0)) {
            delete it->widget();
            delete it;
        }
        QJsonObject r = call({{"op", "mods_status"}});
        int row = 0;
        for (const QJsonValue &cv : r["clients"].toArray()) {
            QJsonObject c = cv.toObject();
            QString name = c["name"].toString();
            QString title = name == "vencord" ? "Vencord" : "Equicord";
            QString state = c["installed"].toBool()
                ? QString("installed, %1, sha256 %2…").arg(fmtSize(c["size"].toInteger()), c["sha256"].toString().left(12))
                : QString("not installed");
            if (r["enabled"].toString() == name) state += " • enabled";
            QLabel *l = wrapLabel("<b>" + title + "</b>: " + state);
            QPushButton *b = new QPushButton(c["installed"].toBool() ? "Update" : "Install");
            b->setObjectName("mods-install-" + name);
            QObject::connect(b, &QPushButton::clicked, b, [b, name, title, st, refresh] {
                b->setEnabled(false);
                st->ok("Downloading " + title + "…");
                callAsync({{"op", "mods_install"}, {"client", name}}, [st, refresh, title](const QJsonObject &r) {
                    if (!r["ok"].toBool()) st->err(r["error"].toString());
                    else st->needRestart(title + " installed. Select it under Client mod and restart.");
                    (*refresh)();
                });
            });
            g->addWidget(l, row, 0);
            g->addWidget(b, row, 1);
            ++row;
        }
        g->setColumnStretch(0, 1);
    };
    (*refresh)();
    return box;
}

QWidget *pluginsPanel(std::shared_ptr<Status> st) {
    QGroupBox *box = new QGroupBox("Rustcord plugins");
    QVBoxLayout *v = new QVBoxLayout(box);
    QLabel *warn = wrapLabel("<b>Plugins can read everything Discord can, including your login.</b> Only enable code "
                             "you wrote or have read. Never install a plugin someone sends you to “unlock” "
                             "something. Plugins are JavaScript files in the plugins folder; changes apply when "
                             "Discord reloads (Ctrl+R).");
    v->addWidget(warn);
    QListWidget *list = makeList("plugin-list");
    v->addWidget(list);
    auto reload = std::make_shared<std::function<void(const QString &)>>();
    *reload = [list](const QString &select) {
        QJsonObject r = call({{"op", "plugins"}});
        QSignalBlocker b(list);
        list->clear();
        for (const QJsonValue &pv : r["plugins"].toArray()) {
            QJsonObject p = pv.toObject();
            QListWidgetItem *it = new QListWidgetItem(describe(p, true), list);
            it->setData(Qt::UserRole, p["name"].toString());
            it->setFlags(it->flags() | Qt::ItemIsUserCheckable);
            it->setCheckState(p["enabled"].toBool() ? Qt::Checked : Qt::Unchecked);
            it->setToolTip("File: plugins/" + p["name"].toString() + ".js (" + fmtSize(p["size"].toInteger()) + ")");
            if (p["name"].toString() == select) list->setCurrentItem(it);
        }
        if (list->count() == 0) {
            QListWidgetItem *it = new QListWidgetItem("No plugins. Create one or import a .js file.", list);
            it->setFlags(Qt::NoItemFlags);
        }
    };
    (*reload)(QString());
    QObject::connect(list, &QListWidget::itemChanged, list, [list, st, reload](QListWidgetItem *it) {
        QString name = it->data(Qt::UserRole).toString();
        bool on = it->checkState() == Qt::Checked;
        if (on && QMessageBox::warning(list->window(), "Enable plugin",
                "Enable “" + name + "”?\n\nIt will run inside Discord with full access to your account. "
                "Only continue if you trust this code.", QMessageBox::Yes | QMessageBox::Cancel,
                QMessageBox::Cancel) != QMessageBox::Yes) {
            QTimer::singleShot(0, [reload, name] { (*reload)(name); });
            return;
        }
        QJsonObject r = call({{"op", "plugin_enable"}, {"name", name}, {"on", on}});
        if (!r["ok"].toBool()) st->err(r["error"].toString());
        else {
            refreshPluginScripts();
            st->ok(name + (on ? " enabled." : " disabled.") + " Reload Discord (Ctrl+R) to apply.");
        }
        QTimer::singleShot(0, [reload, name] { (*reload)(name); });
    });
    QHBoxLayout *h = new QHBoxLayout;
    auto btn = [&](const QString &t, const QString &obj) {
        QPushButton *b = new QPushButton(t);
        b->setObjectName(obj);
        h->addWidget(b);
        return b;
    };
    QPushButton *create = btn("New plugin", "plugin-new");
    QPushButton *import = btn("Import file…", "plugin-import");
    QPushButton *edit = btn("Edit…", "plugin-edit");
    QPushButton *del = btn("Delete", "plugin-delete");
    QPushButton *folder = btn("Open folder", "plugin-folder");
    QPushButton *rl = btn("Reload Discord", "plugin-reload");
    v->addLayout(h);
    auto need = [list, st]() -> QString {
        QString n = selectedName(list);
        if (n.isEmpty()) st->ok("Select a plugin first.");
        return n;
    };
    auto edit_ = [list, st, reload](const QString &n) {
        openEditor(list->window(), "plugin", n, "Plugin: " + n, [st, reload, n](const QString &m) {
            st->ok(m);
            (*reload)(n);
        });
    };
    QObject::connect(create, &QPushButton::clicked, list, [st, reload, edit_] {
        QJsonObject r = call({{"op", "plugin_new"}});
        if (!r["ok"].toBool()) { st->err(r["error"].toString()); return; }
        (*reload)(r["name"].toString());
        edit_(r["name"].toString());
    });
    QObject::connect(import, &QPushButton::clicked, list, [list, st, reload] {
        QString p = QFileDialog::getOpenFileName(list->window(), "Import plugin", QDir::homePath(),
                                                 "JavaScript (*.js);;All files (*)");
        if (p.isEmpty()) return;
        QJsonObject r = call({{"op", "plugin_import_file"}, {"path", p}});
        if (!r["ok"].toBool()) { st->err(r["error"].toString()); return; }
        st->ok("Imported as " + r["name"].toString() + " (off). Read it with Edit before you enable it.");
        (*reload)(r["name"].toString());
    });
    QObject::connect(edit, &QPushButton::clicked, list, [need, edit_] {
        QString n = need();
        if (!n.isEmpty()) edit_(n);
    });
    QObject::connect(del, &QPushButton::clicked, list, [list, need, st, reload] {
        QString n = need();
        if (n.isEmpty()) return;
        if (QMessageBox::question(list->window(), "Delete plugin", "Delete the plugin file " + n + ".js?") != QMessageBox::Yes)
            return;
        QJsonObject r = call({{"op", "plugin_delete"}, {"name", n}});
        if (!r["ok"].toBool()) { st->err(r["error"].toString()); return; }
        refreshPluginScripts();
        st->ok(n + " deleted. Reload Discord (Ctrl+R) to unload it.");
        (*reload)(QString());
    });
    QObject::connect(folder, &QPushButton::clicked, list, [] {
        openFolder(call({{"op", "info"}})["plugins_dir"].toString());
    });
    QObject::connect(rl, &QPushButton::clicked, list, [st] {
        reloadDiscord();
        st->ok("Discord reloaded.");
    });
    return box;
}

QWidget *gamesPanel(std::shared_ptr<Status> st) {
    QGroupBox *box = new QGroupBox("Game detection");
    QVBoxLayout *v = new QVBoxLayout(box);
    v->addWidget(helpLabel("Downloads Discord's list of known games from discord.com. Needed once for "
                           "“Detect running games”; run it again now and then for new games."));
    QPushButton *b = new QPushButton("Download game list");
    b->setObjectName("games-update");
    QObject::connect(b, &QPushButton::clicked, b, [b, st] {
        b->setEnabled(false);
        st->ok("Downloading the game list…");
        QPointer<QPushButton> bp(b);
        callAsync({{"op", "games_update"}}, [st, bp](const QJsonObject &r) {
            if (bp) bp->setEnabled(true);
            if (!r["ok"].toBool()) st->err(r["error"].toString());
            else st->needRestart(QString("Saved %1 known games. Restart to use the new list.").arg(r["count"].toInteger()));
        });
    });
    QHBoxLayout *h = new QHBoxLayout;
    h->addWidget(b);
    h->addStretch(1);
    v->addLayout(h);
    return box;
}

QWidget *aboutPage() {
    QJsonObject info = call({{"op", "info"}});
    QWidget *w = new QWidget;
    QVBoxLayout *v = new QVBoxLayout(w);
    QLabel *title = new QLabel("<h2>Rustcord " + info["version"].toString().toHtmlEscaped() + "</h2>");
    v->addWidget(title);
    v->addWidget(wrapLabel("A Linux desktop client for the official Discord web app, written in Rust. "
                           "Not affiliated with or endorsed by Discord."));
    v->addWidget(wrapLabel(QString("Qt %1 • Chromium via Qt WebEngine • LGPL-3.0-or-later").arg(qVersion())));
    QGroupBox *box = new QGroupBox("Folders");
    QFormLayout *f = new QFormLayout(box);
    auto row = [f](const QString &label, const QString &path) {
        QWidget *rw = new QWidget;
        QHBoxLayout *h = new QHBoxLayout(rw);
        h->setContentsMargins(0, 0, 0, 0);
        QLineEdit *le = new QLineEdit(path);
        le->setReadOnly(true);
        QPushButton *b = new QPushButton("Open");
        QObject::connect(b, &QPushButton::clicked, b, [path] { openFolder(path); });
        h->addWidget(le, 1);
        h->addWidget(b);
        f->addRow(label, rw);
    };
    row("Settings", info["config_dir"].toString());
    row("Themes", info["themes_dir"].toString());
    row("Plugins", info["plugins_dir"].toString());
    row("Data", info["data_dir"].toString());
    v->addWidget(box);
    QGroupBox *keys = new QGroupBox("Keyboard shortcuts");
    QVBoxLayout *kv = new QVBoxLayout(keys);
    kv->addWidget(wrapLabel("Ctrl+, settings • Ctrl+R / F5 reload • Ctrl+Shift+R reload without cache • "
                            "Ctrl+= / Ctrl+- / Ctrl+0 zoom • Ctrl+Shift+I / F12 developer tools (if allowed "
                            "under Advanced) • Ctrl+S in an editor saves"));
    v->addWidget(keys);
    QPushButton *site = new QPushButton("Project page");
    QObject::connect(site, &QPushButton::clicked, site, [] { openExternal(QUrl("https://github.com/Reedman27/rustcord")); });
    QHBoxLayout *h = new QHBoxLayout;
    h->addWidget(site);
    h->addStretch(1);
    v->addLayout(h);
    v->addStretch(1);
    return w;
}

void showSettings(const QString &page) {
    auto select = [page] {
        if (!g_settingsNav || page.isEmpty()) return;
        for (int i = 0; i < g_settingsNav->count(); ++i)
            if (g_settingsNav->item(i)->text() == page) g_settingsNav->setCurrentRow(i);
    };
    if (g_settings) {
        select();
        g_settings->show();
        g_settings->raise();
        g_settings->activateWindow();
        return;
    }
    QJsonObject r = call({{"op", "fields"}});
    QDialog *dlg = new QDialog(g_main ? g_main.data() : nullptr);
    g_settings = dlg;
    dlg->setObjectName("rustcord-settings");
    dlg->setAttribute(Qt::WA_DeleteOnClose);
    dlg->setWindowTitle("Rustcord settings");
    dlg->setWindowIcon(g_icon);

    QVBoxLayout *outer = new QVBoxLayout(dlg);
    QHBoxLayout *mid = new QHBoxLayout;
    outer->addLayout(mid, 1);
    QListWidget *nav = new QListWidget;
    nav->setObjectName("settings-nav");
    nav->setFixedWidth(170);
    nav->setFrameShape(QFrame::NoFrame);
    nav->setStyleSheet("QListWidget#settings-nav::item{padding:7px 10px;}");
    QFont nf = nav->font();
    nf.setPointSizeF(nf.pointSizeF() * 1.05);
    nav->setFont(nf);
    g_settingsNav = nav;
    QStackedWidget *stack = new QStackedWidget;
    mid->addWidget(nav);
    mid->addWidget(stack, 1);

    auto st = std::make_shared<Status>();
    QLabel *status = new QLabel("Changes are saved as you make them.");
    status->setObjectName("settings-status");
    status->setWordWrap(true);
    status->setTextFormat(Qt::RichText);
    st->label = status;
    QPushButton *restart = new QPushButton("Restart now");
    restart->setObjectName("settings-restart");
    restart->hide();
    st->restart = restart;
    QObject::connect(restart, &QPushButton::clicked, restart, [] { restartApp(); });

    // One scrollable column per page, filled with generated groups and custom panels.
    QMap<QString, QVBoxLayout *> cols;
    QMap<QString, QFormLayout *> groups;
    for (const QJsonValue &pv : r["pages"].toArray()) {
        QString page = pv.toString();
        QScrollArea *scroll = new QScrollArea;
        scroll->setWidgetResizable(true);
        scroll->setFrameShape(QFrame::NoFrame);
        QWidget *body = new QWidget;
        QVBoxLayout *col = new QVBoxLayout(body);
        QLabel *h = new QLabel("<h2>" + page.toHtmlEscaped() + "</h2>");
        col->addWidget(h);
        scroll->setWidget(body);
        stack->addWidget(scroll);
        nav->addItem(page);
        cols[page] = col;
    }
    // Custom panels that come before the generated fields of their page.
    if (cols.contains("Themes")) {
        cols["Themes"]->addWidget(themesPanel(st));
        cols["Themes"]->addWidget(quickCssPanel(st));
    }
    for (const QJsonValue &fv : r["fields"].toArray()) {
        QJsonObject f = fv.toObject();
        QString page = f["page"].toString(), group = f["group"].toString();
        if (!cols.contains(page)) continue;
        QString gk = page + "/" + group;
        if (!groups.contains(gk)) {
            QGroupBox *box = new QGroupBox(group);
            QFormLayout *form = new QFormLayout(box);
            form->setFieldGrowthPolicy(QFormLayout::ExpandingFieldsGrow);
            form->setRowWrapPolicy(QFormLayout::WrapLongRows);
            cols[page]->addWidget(box);
            groups[gk] = form;
        }
        QFormLayout *form = groups[gk];
        QWidget *w = fieldWidget(f, st);
        QString help = f["help"].toString();
        if (f["kind"].toString() == "bool") {
            form->addRow(w);
        } else {
            form->addRow(f["label"].toString() + ":", w);
        }
        if (!help.isEmpty()) {
            w->setToolTip(help);
            form->addRow(helpLabel(help));
        }
    }
    // Custom panels that come after.
    if (cols.contains("Plugins")) {
        cols["Plugins"]->addWidget(modsPanel(st));
        cols["Plugins"]->addWidget(pluginsPanel(st));
    }
    if (cols.contains("Rich Presence")) cols["Rich Presence"]->addWidget(gamesPanel(st));
    for (QVBoxLayout *col : cols) col->addStretch(1);
    stack->addWidget(aboutPage());
    nav->addItem("About");
    QObject::connect(nav, &QListWidget::currentRowChanged, stack, &QStackedWidget::setCurrentIndex);
    nav->setCurrentRow(0);

    QHBoxLayout *bottom = new QHBoxLayout;
    bottom->addWidget(status, 1);
    bottom->addWidget(restart);
    QPushButton *close = new QPushButton("Close");
    QObject::connect(close, &QPushButton::clicked, dlg, &QDialog::close);
    bottom->addWidget(close);
    outer->addLayout(bottom);
    dlg->resize(900, 640);
    select();
    dlg->show();
}

void showMain() {
    if (!g_main) return;
    g_main->showNormal();
    g_main->raise();
    g_main->activateWindow();
}

}  // namespace

extern "C" {

int rc_qt_run(int argc, char **argv, const RcConfig *c) {
    qputenv("QTWEBENGINE_CHROMIUM_FLAGS", c->chromium_flags);
    if (!c->sandbox) qputenv("QTWEBENGINE_DISABLE_SANDBOX", "1");
    // X11 WM_CLASS = ("rustcord", "Rustcord"), the same as the CEF build, so window manager
    // rules (Window Maker attributes) and StartupWMClass=rustcord work for both.
    qputenv("RESOURCE_NAME", "rustcord");
    QCoreApplication::setAttribute(Qt::AA_ShareOpenGLContexts);
    QApplication app(argc, argv);
    QApplication::setApplicationName("Rustcord");
    QApplication::setOrganizationName("rustcord");
    QApplication::setDesktopFileName("rustcord");
    QApplication::setQuitOnLastWindowClosed(false);

    QPixmap pm;
    pm.loadFromData(c->icon_png, (uint)c->icon_len, "PNG");
    g_icon = QIcon(pm);
    app.setWindowIcon(g_icon);
    g_modScript = QString::fromUtf8(c->mod_script);
    g_closeToTray = c->close_to_tray != 0;
    g_devtools = c->devtools != 0;
    g_cspBypass = c->csp_bypass_active != 0;
    g_zoom = c->zoom > 0 ? c->zoom : 1.0;

    QString dir = QString::fromUtf8(c->profile_dir);
    QDir().mkpath(dir);
    g_profile = new QWebEngineProfile("rustcord", &app);
    g_profile->setPersistentStoragePath(dir + "/qt-data");
    g_profile->setCachePath(dir + "/qt-cache");
    g_profile->setPersistentCookiesPolicy(QWebEngineProfile::ForcePersistentCookies);
    g_profile->setHttpCacheType(QWebEngineProfile::DiskHttpCache);
    // Present as plain Chromium: drop the QtWebEngine token from the user agent.
    QString ua = g_profile->httpUserAgent();
    ua.replace(QRegularExpression(" QtWebEngine/[0-9.]+"), "");
    g_profile->setHttpUserAgent(ua);
    // Spell checking needs Chromium .bdic dictionaries (QTWEBENGINE_DICTIONARIES_PATH or
    // <Qt data>/qtwebengine_dictionaries); without them Qt logs a warning and checks nothing.
    g_profile->setSpellCheckLanguages(QString::fromUtf8(c->spellcheck_languages).split(',', Qt::SkipEmptyParts));
    g_profile->setSpellCheckEnabled(c->spellcheck != 0);

    QWebEngineSettings *s = g_profile->settings();
    s->setAttribute(QWebEngineSettings::PlaybackRequiresUserGesture, false);
    s->setAttribute(QWebEngineSettings::FullScreenSupportEnabled, true);
    s->setAttribute(QWebEngineSettings::ScreenCaptureEnabled, true);
    s->setAttribute(QWebEngineSettings::JavascriptCanOpenWindows, true);
    s->setAttribute(QWebEngineSettings::JavascriptCanAccessClipboard, true);

    // Order matters at document creation: the mod client first, then plugins that run
    // before Discord (so they can use Vencord's APIs if present).
    putScript("rustcord-mod", g_modScript, QWebEngineScript::DocumentCreation);
    putScript("rustcord-plugins-start", QString::fromUtf8(c->plugin_start_script), QWebEngineScript::DocumentCreation);
    putScript("rustcord-theme", QString::fromUtf8(c->theme_script), QWebEngineScript::DocumentReady);
    putScript("rustcord-plugins-ready", QString::fromUtf8(c->plugin_ready_script), QWebEngineScript::DocumentReady);

    // Notifications: Rust filters per server and delivers them (D-Bus or portal).
    g_profile->setNotificationPresenter([](std::unique_ptr<QWebEngineNotification> n) {
        n->show();
        int r = rc_notify(n->title().toUtf8().constData(), n->message().toUtf8().constData());
        if (r < 0 && g_tray) g_tray->showMessage(n->title(), n->message(), g_icon);
    });
    QObject::connect(&app, &QGuiApplication::applicationStateChanged, [](Qt::ApplicationState st) {
        rc_window_active(st == Qt::ApplicationActive ? 1 : 0);
    });

    // Downloads go to the user's Downloads folder without overwriting existing files.
    QObject::connect(g_profile, &QWebEngineProfile::downloadRequested, [](QWebEngineDownloadRequest *d) {
        QString base = QStandardPaths::writableLocation(QStandardPaths::DownloadLocation);
        QDir().mkpath(base);
        QString name = d->downloadFileName().isEmpty() ? "download" : d->downloadFileName();
        QFileInfo fi(name);
        QString path = base + "/" + fi.fileName();
        for (int i = 1; QFileInfo::exists(path); ++i)
            path = base + "/" + fi.completeBaseName() + QString(" (%1)").arg(i) +
                   (fi.suffix().isEmpty() ? "" : "." + fi.suffix());
        d->setDownloadDirectory(QFileInfo(path).absolutePath());
        d->setDownloadFileName(QFileInfo(path).fileName());
        d->accept();
    });

    View *v = new View(g_profile, true);
    g_main = v;
    v->setWindowTitle("Rustcord");
    v->resize(c->w, c->h);
    if (c->has_pos) v->move(c->x, c->y);
    QObject::connect(v->page(), &QWebEnginePage::titleChanged, v, [v](const QString &t) {
        v->setWindowTitle(t.isEmpty() ? "Rustcord" : t);
    });
    v->load(QUrl(QString::fromUtf8(c->start_url)));
    v->setMinimumSize(940, 500);
    if (c->start_minimized) v->showMinimized();
    else if (c->maximized) v->showMaximized();
    else v->show();

    if (c->tray && QSystemTrayIcon::isSystemTrayAvailable()) {
        g_tray = new QSystemTrayIcon(g_icon, &app);
        QMenu *menu = new QMenu();
        menu->addAction("Show Rustcord", [] { showMain(); });
        menu->addAction("Reload Discord", [] { reloadDiscord(); });
        menu->addSeparator();
        menu->addAction("Settings…", [] { showSettings(); });
        menu->addAction("Themes…", [] { showSettings("Themes"); });
        menu->addAction("Plugins…", [] { showSettings("Plugins"); });
        menu->addAction("Edit Quick CSS…", [] {
            openEditor(nullptr, "quick", QString(), "Quick CSS", nullptr);
        });
        menu->addSeparator();
        menu->addAction("Restart", [] { restartApp(); });
        menu->addAction("Quit", [] {
            g_quitting = true;
            if (g_main) g_main->saveState();
            QApplication::quit();
        });
        g_tray->setContextMenu(menu);
        g_tray->setToolTip("Rustcord");
        QObject::connect(g_tray, &QSystemTrayIcon::activated, [](QSystemTrayIcon::ActivationReason r) {
            if (r == QSystemTrayIcon::Trigger) showMain();
        });
        g_tray->show();
    }

    if (c->open_settings) QTimer::singleShot(0, [] { showSettings(); });

    int rc = app.exec();
    delete g_devtoolsView.data();
    delete g_main.data();
    return rc;
}

// Tray icon with the unread count drawn on it, plus a per-server tooltip. Thread-safe.
void rc_qt_set_badge(int total, const char *tooltip) {
    QString tip = QString::fromUtf8(tooltip);
    QMetaObject::invokeMethod(qApp, [total, tip] {
        if (!g_tray) return;
        QIcon icon = g_icon;
        if (total > 0) {
            QPixmap pm = g_icon.pixmap(64, 64);
            QPainter p(&pm);
            p.setRenderHint(QPainter::Antialiasing);
            p.setBrush(QColor(0xed, 0x42, 0x45));
            p.setPen(Qt::NoPen);
            p.drawEllipse(QRect(26, 0, 38, 38));
            p.setPen(Qt::white);
            QFont f = p.font();
            f.setBold(true);
            f.setPixelSize(total > 9 ? 22 : 28);
            p.setFont(f);
            p.drawText(QRect(26, 0, 38, 38), Qt::AlignCenter, total > 99 ? "99" : QString::number(total));
            p.end();
            icon = QIcon(pm);
        }
        g_tray->setIcon(icon);
        g_tray->setToolTip(tip);
    }, Qt::QueuedConnection);
}

// Thread-safe: called from the single-instance thread.
void rc_qt_show() {
    QMetaObject::invokeMethod(qApp, [] { showMain(); }, Qt::QueuedConnection);
}
void rc_qt_show_settings() {
    QMetaObject::invokeMethod(qApp, [] { showSettings(); }, Qt::QueuedConnection);
}
void rc_qt_open(const char *url) {
    QString u = QString::fromUtf8(url);
    QMetaObject::invokeMethod(qApp, [u] {
        if (g_main) g_main->load(QUrl(u));
        showMain();
    }, Qt::QueuedConnection);
}
}
