#include "tray_manager.h"

#include <QAction>
#include <QApplication>
#include <QCoreApplication>
#include <QIcon>
#include <QString>
#include <QStyle>

#ifdef TENEBRAE_HAS_KF6_STATUSNOTIFIERITEM
#include <KStatusNotifierItem>
#endif

namespace {
// Pre-rasterizes an SVG resource at standard KDE/Windows tray & HiDPI sizes so
// D-Bus StatusNotifierItem receives crisp pixmaps instead of an empty availableSizes() list.
QIcon buildMultiSizeTrayIcon(const QString& resourcePath) {
    const QIcon svgIcon(resourcePath);
    if (svgIcon.isNull()) {
        return QIcon();
    }
    QIcon multi;
    for (int sz : {16, 22, 24, 32, 48, 64}) {
        const QPixmap pm = svgIcon.pixmap(sz, sz);
        if (!pm.isNull()) {
            multi.addPixmap(pm);
        }
    }
    return multi.isNull() ? svgIcon : multi;
}
} // namespace

TrayManager::TrayManager(QObject* parent) : QObject(parent) {}

TrayManager::~TrayManager() {
    destroyTray();
}

void TrayManager::setEnabled(bool enabled) {
    if (m_enabled == enabled) {
        return;
    }
    m_enabled = enabled;
    QApplication::setQuitOnLastWindowClosed(!m_enabled);

    if (m_enabled) {
        createTray();
    } else {
        destroyTray();
    }
    emit enabledChanged();
}

void TrayManager::setUnreadCount(int count) {
    if (m_unreadCount == count) {
        return;
    }
    m_unreadCount = count;
    updateTrayVisuals();
    emit unreadCountChanged();
}

void TrayManager::quitApplication() {
    destroyTray();
    QApplication::setQuitOnLastWindowClosed(true);
    QCoreApplication::quit();
}

void TrayManager::applyPalette(const QPalette& palette) {
    if (!m_menu) {
        return;
    }
    const QColor bg = palette.color(QPalette::Window);
    const QColor fg = palette.color(QPalette::WindowText);
    const QColor accent = palette.color(QPalette::Highlight);
    const QColor accentText = palette.color(QPalette::HighlightedText);
    const QString paletteKey = QStringLiteral("%1|%2|%3|%4")
        .arg(bg.name(), fg.name(), accent.name(), accentText.name());
    if (paletteKey == m_lastPaletteKey) {
        return;
    }
    m_lastPaletteKey = paletteKey;

    m_menu->setPalette(palette);
#ifdef Q_OS_WIN
    const bool isDark = bg.lightnessF() < 0.5;
    const QColor border = isDark ? bg.lighter(155) : bg.darker(125);
    const QColor hoverBg = isDark
        ? QColor(accent.red(), accent.green(), accent.blue(), 190)
        : accent;
    const QString qss = QStringLiteral(
        "QMenu {"
        "  background-color: %1;"
        "  color: %2;"
        "  border: 1px solid %3;"
        "  border-radius: 6px;"
        "  padding: 4px;"
        "}"
        "QMenu::item {"
        "  padding: 6px 24px 6px 10px;"
        "  margin: 1px 2px;"
        "  border-radius: 4px;"
        "  background-color: transparent;"
        "  color: %2;"
        "}"
        "QMenu::item:selected {"
        "  background-color: %4;"
        "  color: %5;"
        "}"
        "QMenu::separator {"
        "  height: 1px;"
        "  background: %3;"
        "  margin: 4px 8px;"
        "}"
        "QMenu::icon {"
        "  padding-left: 6px;"
        "}")
        .arg(bg.name(), fg.name(), border.name(),
             hoverBg.name(QColor::HexArgb), accentText.name());
    m_menu->setStyleSheet(qss);
#endif
    if (auto* st = m_menu->style()) {
        st->unpolish(m_menu);
        st->polish(m_menu);
    }
    if (m_syncAction) {
        m_syncAction->setIcon(QIcon::fromTheme(QStringLiteral("view-refresh")));
    }
    if (m_composeAction) {
        m_composeAction->setIcon(QIcon::fromTheme(QStringLiteral("mail-message-new")));
    }
    if (m_quitAction) {
        m_quitAction->setIcon(QIcon::fromTheme(QStringLiteral("application-exit")));
    }
    m_menu->update();
}

QMenu* TrayManager::buildContextMenu() {
    auto* menu = new QMenu();
    menu->setPalette(QApplication::palette());

    QIcon appIcon = buildMultiSizeTrayIcon(QStringLiteral(":/icons/tenebraemail.svg"));
    if (appIcon.isNull()) {
        appIcon = QIcon::fromTheme(QStringLiteral("internet-mail"));
    }
    QAction* toggleAction = menu->addAction(
        appIcon,
        QStringLiteral("Show / Hide TenebraeMail"));
    connect(toggleAction, &QAction::triggered, this, &TrayManager::toggleWindowRequested);

    m_syncAction = menu->addAction(
        QIcon::fromTheme(QStringLiteral("view-refresh")),
        QStringLiteral("Check for New Mail"));
    connect(m_syncAction, &QAction::triggered, this, &TrayManager::syncRequested);

    m_composeAction = menu->addAction(
        QIcon::fromTheme(QStringLiteral("mail-message-new")),
        QStringLiteral("New Message"));
    connect(m_composeAction, &QAction::triggered, this, &TrayManager::composeRequested);

    menu->addSeparator();

    m_quitAction = menu->addAction(
        QIcon::fromTheme(QStringLiteral("application-exit")),
        QStringLiteral("Quit TenebraeMail"));
    connect(m_quitAction, &QAction::triggered, this, &TrayManager::quitRequested);

    connect(menu, &QMenu::aboutToShow, this, [this]() {
        applyPalette(QApplication::palette());
    });

    return menu;
}

void TrayManager::createTray() {
    destroyTray();

    // Avoid spawning D-Bus/tray widgets when running headless offscreen tests.
    if (QGuiApplication::platformName() == QStringLiteral("offscreen")) {
        return;
    }

#ifndef TENEBRAE_HAS_KF6_STATUSNOTIFIERITEM
    if (!QSystemTrayIcon::isSystemTrayAvailable()) {
        return;
    }
#endif

    m_lastPaletteKey.clear();
    m_menu = buildContextMenu();
    applyPalette(QApplication::palette());

    if (m_normalIcon.isNull()) {
        m_normalIcon = buildMultiSizeTrayIcon(QStringLiteral(":/icons/tenebraemail-tray.svg"));
    }
    if (m_unreadIcon.isNull()) {
        m_unreadIcon = buildMultiSizeTrayIcon(QStringLiteral(":/icons/tenebraemail-tray-unread.svg"));
    }

#ifdef TENEBRAE_HAS_KF6_STATUSNOTIFIERITEM
    auto* sni = new KStatusNotifierItem(QStringLiteral("org.tenebraemail.app"), this);
    sni->setCategory(KStatusNotifierItem::Communications);
    sni->setTitle(QStringLiteral("TenebraeMail"));
    if (!m_normalIcon.isNull()) {
        sni->setIconByPixmap(m_normalIcon);
    } else {
        sni->setIconByName(QStringLiteral("org.tenebraemail.app"));
    }
    if (!m_unreadIcon.isNull()) {
        sni->setAttentionIconByPixmap(m_unreadIcon);
    } else {
        sni->setAttentionIconByName(QStringLiteral("mail-unread-new"));
    }
    sni->setStandardActionsEnabled(false);
    sni->setContextMenu(m_menu);
    connect(sni, &KStatusNotifierItem::activateRequested, this, [this](bool, const QPoint&) {
        emit toggleWindowRequested();
    });
    m_sni = sni;
#else
    auto* tray = new QSystemTrayIcon(this);
    tray->setIcon(m_normalIcon.isNull() ? QIcon::fromTheme(QStringLiteral("internet-mail")) : m_normalIcon);
    tray->setContextMenu(m_menu);
    connect(tray, &QSystemTrayIcon::activated, this, [this](QSystemTrayIcon::ActivationReason reason) {
        if (reason == QSystemTrayIcon::Trigger || reason == QSystemTrayIcon::DoubleClick) {
            emit toggleWindowRequested();
        }
    });
    tray->show();
    m_qtTray = tray;
#endif

    updateTrayVisuals();
}

void TrayManager::destroyTray() {
    m_lastPaletteKey.clear();
#ifdef TENEBRAE_HAS_KF6_STATUSNOTIFIERITEM
    if (m_sni) {
        m_sni->setContextMenu(nullptr);
        m_sni->deleteLater();
        m_sni = nullptr;
    }
#endif
    if (m_qtTray) {
        m_qtTray->setContextMenu(nullptr);
        m_qtTray->hide();
        m_qtTray->deleteLater();
        m_qtTray = nullptr;
    }
    if (m_menu) {
        m_menu->deleteLater();
        m_menu = nullptr;
    }
}

void TrayManager::updateTrayVisuals() {
    const QString subtitle = m_unreadCount > 0
        ? QStringLiteral("%1 unread message(s)").arg(m_unreadCount)
        : QStringLiteral("No unread messages");
    const QIcon& activeIcon = m_unreadCount > 0 ? m_unreadIcon : m_normalIcon;

#ifdef TENEBRAE_HAS_KF6_STATUSNOTIFIERITEM
    if (m_sni) {
        m_sni->setStatus(
            m_unreadCount > 0 ? KStatusNotifierItem::NeedsAttention : KStatusNotifierItem::Active);
        if (!activeIcon.isNull()) {
            m_sni->setToolTip(activeIcon, QStringLiteral("TenebraeMail"), subtitle);
        } else {
            m_sni->setToolTip(QStringLiteral("org.tenebraemail.app"), QStringLiteral("TenebraeMail"), subtitle);
        }
    }
#endif
    if (m_qtTray) {
        if (!activeIcon.isNull()) {
            m_qtTray->setIcon(activeIcon);
        }
        m_qtTray->setToolTip(QStringLiteral("TenebraeMail — %1").arg(subtitle));
    }
}
