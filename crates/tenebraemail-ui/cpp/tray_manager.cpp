#include "tray_manager.h"

#include <QAction>
#include <QApplication>
#include <QCoreApplication>
#include <QGuiApplication>
#include <QIcon>
#include <QString>
#include <QTimer>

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

void TrayManager::showNotification(const QString& title, const QString& body) {
    if (QGuiApplication::platformName() == QStringLiteral("offscreen")) {
        return;
    }
    if (!QSystemTrayIcon::isSystemTrayAvailable()) {
        return;
    }

    const QIcon notifIcon = buildMultiSizeTrayIcon(QStringLiteral(":/icons/tenebraemail-tray-unread.svg"));
    const QIcon iconToUse = notifIcon.isNull()
        ? QIcon(QStringLiteral(":/icons/tenebraemail.svg"))
        : notifIcon;

    if (m_qtTray && m_qtTray->isVisible()) {
        m_qtTray->showMessage(title, body, iconToUse, 6000);
        return;
    }

    // Background tray is disabled: show a transient system tray notification
    // (on Windows 11 this appears as a native toast notification in Action Center).
    auto* tempTray = new QSystemTrayIcon(this);
    tempTray->setIcon(iconToUse);
    tempTray->show();
    tempTray->showMessage(title, body, iconToUse, 6000);
    connect(tempTray, &QSystemTrayIcon::messageClicked, this, [this, tempTray]() {
        emit toggleWindowRequested();
        tempTray->hide();
        tempTray->deleteLater();
    });
    QTimer::singleShot(8000, tempTray, [tempTray]() {
        tempTray->hide();
        tempTray->deleteLater();
    });
}

QMenu* TrayManager::buildContextMenu() {
    auto* menu = new QMenu();

    QIcon appIcon(QStringLiteral(":/icons/tenebraemail.svg"));
    if (appIcon.isNull()) {
        appIcon = QIcon::fromTheme(QStringLiteral("internet-mail"));
    }
    QAction* toggleAction = menu->addAction(
        appIcon,
        QStringLiteral("Show / Hide TenebraeMail"));
    connect(toggleAction, &QAction::triggered, this, &TrayManager::toggleWindowRequested);

    QAction* syncAction = menu->addAction(
        QIcon::fromTheme(QStringLiteral("view-refresh")),
        QStringLiteral("Check for New Mail"));
    connect(syncAction, &QAction::triggered, this, &TrayManager::syncRequested);

    QAction* composeAction = menu->addAction(
        QIcon::fromTheme(QStringLiteral("mail-message-new")),
        QStringLiteral("New Message"));
    connect(composeAction, &QAction::triggered, this, &TrayManager::composeRequested);

    menu->addSeparator();

    QAction* quitAction = menu->addAction(
        QIcon::fromTheme(QStringLiteral("application-exit")),
        QStringLiteral("Quit TenebraeMail"));
    connect(quitAction, &QAction::triggered, this, &TrayManager::quitRequested);

    return menu;
}

void TrayManager::createTray() {
    destroyTray();

    // Avoid spawning D-Bus/tray widgets when running headless offscreen tests.
    if (QGuiApplication::platformName() == QStringLiteral("offscreen")) {
        return;
    }

    m_menu = buildContextMenu();

    const QIcon normalIcon = buildMultiSizeTrayIcon(QStringLiteral(":/icons/tenebraemail-tray.svg"));
    const QIcon unreadIcon = buildMultiSizeTrayIcon(QStringLiteral(":/icons/tenebraemail-tray-unread.svg"));

#ifdef TENEBRAE_HAS_KF6_STATUSNOTIFIERITEM
    auto* sni = new KStatusNotifierItem(QStringLiteral("org.tenebraemail.app"), this);
    sni->setCategory(KStatusNotifierItem::Communications);
    sni->setTitle(QStringLiteral("TenebraeMail"));
    if (!normalIcon.isNull()) {
        sni->setIconByPixmap(normalIcon);
    } else {
        sni->setIconByName(QStringLiteral("org.tenebraemail.app"));
    }
    if (!unreadIcon.isNull()) {
        sni->setAttentionIconByPixmap(unreadIcon);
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
    if (QSystemTrayIcon::isSystemTrayAvailable()) {
        auto* tray = new QSystemTrayIcon(this);
        tray->setIcon(normalIcon.isNull() ? QIcon::fromTheme(QStringLiteral("internet-mail")) : normalIcon);
        tray->setContextMenu(m_menu);
        connect(tray, &QSystemTrayIcon::activated, this, [this](QSystemTrayIcon::ActivationReason reason) {
            if (reason == QSystemTrayIcon::Trigger || reason == QSystemTrayIcon::DoubleClick) {
                emit toggleWindowRequested();
            }
        });
        tray->show();
        m_qtTray = tray;
    }
#endif

    updateTrayVisuals();
}

void TrayManager::destroyTray() {
#ifdef TENEBRAE_HAS_KF6_STATUSNOTIFIERITEM
    if (m_sni) {
        m_sni->deleteLater();
        m_sni = nullptr;
    }
#endif
    if (m_qtTray) {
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
    const QIcon activeIcon = buildMultiSizeTrayIcon(
        m_unreadCount > 0
            ? QStringLiteral(":/icons/tenebraemail-tray-unread.svg")
            : QStringLiteral(":/icons/tenebraemail-tray.svg"));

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
