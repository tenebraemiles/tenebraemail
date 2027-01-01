#pragma once

#include <QObject>
#include <QPointer>
#include <QMenu>
#include <QSystemTrayIcon>
#include <memory>

class KStatusNotifierItem;

/// Cross-platform System Tray manager supporting:
/// - KDE Frameworks 6 `KStatusNotifierItem` on Linux / KDE Plasma
/// - `QSystemTrayIcon` (Qt6Widgets) fallback on Windows and non-KDE desktops
class TrayManager : public QObject {
    Q_OBJECT

    Q_PROPERTY(bool enabled READ enabled WRITE setEnabled NOTIFY enabledChanged)
    Q_PROPERTY(int unreadCount READ unreadCount WRITE setUnreadCount NOTIFY unreadCountChanged)

public:
    explicit TrayManager(QObject* parent = nullptr);
    ~TrayManager() override;

    bool enabled() const { return m_enabled; }
    void setEnabled(bool enabled);

    int unreadCount() const { return m_unreadCount; }
    void setUnreadCount(int count);

    Q_INVOKABLE void quitApplication();
    void showNotification(const QString& title, const QString& body);

signals:
    void enabledChanged();
    void unreadCountChanged();
    void toggleWindowRequested();
    void syncRequested();
    void composeRequested();
    void quitRequested();

private:
    void createTray();
    void destroyTray();
    void updateTrayVisuals();
    QMenu* buildContextMenu();

    bool m_enabled = false;
    int m_unreadCount = 0;

    QPointer<QMenu> m_menu;
#ifdef TENEBRAE_HAS_KF6_STATUSNOTIFIERITEM
    QPointer<KStatusNotifierItem> m_sni;
#endif
    QPointer<QSystemTrayIcon> m_qtTray;
};
