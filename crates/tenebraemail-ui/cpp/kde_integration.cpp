#include "kde_integration.h"
#include "rich_text_handler.h"
#include "tray_manager.h"

#include <QApplication>
#include <QColor>
#include <QGuiApplication>
#include <QPalette>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QStandardPaths>
#include <QString>
#include <QStyleFactory>
#include <QIcon>
#include <QUrl>
#include <QtGlobal>
#include <QtQml>

#ifdef TENEBRAE_HAS_QT_WEBENGINE
#include <QtWebEngineQuick>
#endif

#ifdef TENEBRAE_HAS_KF6_COREADDONS
#include <KAboutData>
#endif

#ifdef TENEBRAE_HAS_KF6_I18N
#include <KLocalizedString>
#endif

#ifdef TENEBRAE_HAS_KF6_I18NQML
#include <KLocalizedQmlContext>
#endif

#ifdef TENEBRAE_HAS_KF6_BREEZEICONS
#include <breezeicons.h>
#endif

#ifdef TENEBRAE_HAS_KF6_ICONTHEMES
#include <KIconTheme>
#endif

#ifdef TENEBRAE_HAS_KF6_NOTIFICATIONS
#include <KNotification>
#endif

namespace {
QtMessageHandler g_prev_qt_msg_handler = nullptr;

void tenebrae_qt_message_handler(
    QtMsgType type,
    const QMessageLogContext& context,
    const QString& msg
) {
    // QtWebEngine 6.12 emits this benign uncategorized warning when Chromium is
    // intentionally launched with --disable-gpu (since GPUInfo is never initialized).
    if (type == QtWarningMsg
        && msg == QLatin1String("GPUInfo not initialized on GpuInfoUpdate")) {
        return;
    }
    if (g_prev_qt_msg_handler) {
        g_prev_qt_msg_handler(type, context, msg);
    }
}
} // namespace

extern "C" {

void tenebrae_pre_init_qt(void) {
    if (!g_prev_qt_msg_handler) {
        g_prev_qt_msg_handler = qInstallMessageHandler(tenebrae_qt_message_handler);
    }
#ifdef TENEBRAE_HAS_KF6_ICONTHEMES
    // Must be called before constructing QApplication so KIconEngine and the
    // Breeze icon theme initialize cleanly on Windows and non-Plasma desktops.
    KIconTheme::initTheme();
#endif
#ifdef TENEBRAE_HAS_QT_WEBENGINE
    // Static HTML email viewing has JS/plugins disabled and does not need Chromium's
    // GPU/GBM/Vulkan process. Disabling Chromium GPU avoids GBM-to-Vulkan fallback
    // warnings and NVIDIA/Wayland WebEngine glitches while saving memory.
    // Users can still override this explicitly via QTWEBENGINE_CHROMIUM_FLAGS.
    if (qEnvironmentVariableIsEmpty("QTWEBENGINE_CHROMIUM_FLAGS")) {
        qputenv("QTWEBENGINE_CHROMIUM_FLAGS", "--disable-gpu");
    }
    QtWebEngineQuick::initialize();
#endif
}

void tenebrae_init_kde_frameworks(const char* app_name, const char* version) {
    const QString qAppName = QString::fromUtf8(app_name ? app_name : "tenebraemail");
    const QString qVersion = QString::fromUtf8(version ? version : "0.4.4");

#ifdef TENEBRAE_HAS_KF6_BREEZEICONS
    BreezeIcons::initIcons();
#endif
#ifdef TENEBRAE_HAS_KF6_ICONTHEMES
    KIconTheme::initTheme();
#endif
#ifdef Q_OS_WIN
    // Use the bundled KDE Breeze widget style on Windows so org.kde.desktop
    // (qqc2-desktop-style) matches KDE Plasma's native look across all themes.
    if (qEnvironmentVariableIsEmpty("QT_STYLE_OVERRIDE")
        && QStyleFactory::keys().contains(QStringLiteral("breeze"), Qt::CaseInsensitive)) {
        QApplication::setStyle(QStringLiteral("breeze"));
    }
    if (QIcon::themeName().isEmpty() || QIcon::themeName() == QLatin1String("hicolor")) {
        QIcon::setThemeName(QStringLiteral("breeze"));
    }
#endif

    // Prefer native KDE desktop QQC2 style when available (Linux Plasma & KDE on Windows).
    if (qEnvironmentVariableIsEmpty("QT_QUICK_CONTROLS_STYLE")) {
        QQuickStyle::setStyle(QStringLiteral("org.kde.desktop"));
    }

#ifdef TENEBRAE_HAS_KF6_I18N
    KLocalizedString::setApplicationDomain(qAppName.toUtf8());
#endif

    const QIcon appIcon(QStringLiteral(":/icons/tenebraemail.svg"));

#ifdef TENEBRAE_HAS_KF6_COREADDONS
    KAboutData aboutData(
        qAppName,
        QStringLiteral("TenebraeMail"),
        qVersion,
        QStringLiteral("Lightweight, secure Rust mail client with KDE Frameworks integration and encrypted local cache"),
        KAboutLicense::GPL_V3,
        QStringLiteral("Copyright (c) TenebraeMail Contributors")
    );
    aboutData.setOrganizationDomain("tenebraemail.org");
    aboutData.setProgramLogo(appIcon);
    if (!QStandardPaths::locate(
            QStandardPaths::ApplicationsLocation,
            QStringLiteral("org.tenebraemail.app.desktop"))
             .isEmpty()) {
        aboutData.setDesktopFileName(QStringLiteral("org.tenebraemail.app"));
    }
    KAboutData::setApplicationData(aboutData);
#else
    QCoreApplication::setApplicationName(QStringLiteral("TenebraeMail"));
    QCoreApplication::setApplicationVersion(qVersion);
    QCoreApplication::setOrganizationDomain(QStringLiteral("tenebraemail.org"));
#endif

    QGuiApplication::setWindowIcon(appIcon.isNull() ? QIcon::fromTheme(QStringLiteral("internet-mail")) : appIcon);
}

void tenebrae_attach_kde_qml_context(void* qml_engine_ptr) {
    // Register C++ QTextDocument-backed RichTextHandler for the full-featured mail composer.
    qmlRegisterType<RichTextHandler>("org.tenebraemail.richtext", 1, 0, "RichTextHandler");

    if (!qml_engine_ptr) {
        return;
    }
    auto* engine = static_cast<QQmlApplicationEngine*>(qml_engine_ptr);

#ifdef TENEBRAE_HAS_KF6_I18NQML
    auto* ctx = new KLocalizedQmlContext(engine);
    engine->rootContext()->setContextObject(ctx);
    QQmlEngine::setContextForObject(ctx, engine->rootContext());
#endif

#ifdef TENEBRAE_HAS_KF6_COREADDONS
    engine->rootContext()->setContextProperty(QStringLiteral("tenebraeKf6Enabled"), true);
#else
    engine->rootContext()->setContextProperty(QStringLiteral("tenebraeKf6Enabled"), false);
#endif

#ifdef TENEBRAE_HAS_QT_WEBENGINE
    engine->rootContext()->setContextProperty(QStringLiteral("tenebraeWebEngineEnabled"), true);
#else
    engine->rootContext()->setContextProperty(QStringLiteral("tenebraeWebEngineEnabled"), false);
#endif

    auto* tray = new TrayManager(engine);
    engine->rootContext()->setContextProperty(QStringLiteral("tenebraeTray"), tray);
}

int tenebrae_run_qt_app(
    int argc,
    char** argv,
    const char* app_name,
    const char* version,
    const char* main_qml_url
) {
    tenebrae_pre_init_qt();

    QApplication app(argc, argv);
    tenebrae_init_kde_frameworks(app_name, version);

    QQmlApplicationEngine engine;
    tenebrae_attach_kde_qml_context(&engine);
    engine.load(QUrl(QString::fromUtf8(main_qml_url)));

    if (engine.rootObjects().isEmpty()) {
        return 1;
    }
    return app.exec();
}

void tenebrae_send_kde_notification(const char* title, const char* body) {
    const QString qTitle = QString::fromUtf8(title ? title : "TenebraeMail");
    const QString qBody = QString::fromUtf8(body ? body : "");

#ifdef TENEBRAE_HAS_KF6_NOTIFICATIONS
    auto* notification = new KNotification(QStringLiteral("newMail"));
    notification->setTitle(qTitle);
    notification->setText(qBody);
    const QIcon notifIcon(QStringLiteral(":/icons/tenebraemail-tray-unread.svg"));
    if (!notifIcon.isNull()) {
        notification->setPixmap(notifIcon.pixmap(64, 64));
    } else {
        notification->setIconName(QStringLiteral("org.tenebraemail.app"));
    }
    notification->setComponentName(QStringLiteral("tenebraemail"));
    notification->sendEvent();
#else
    Q_UNUSED(qTitle);
    Q_UNUSED(qBody);
#endif
}

bool tenebrae_has_kf6(void) {
#ifdef TENEBRAE_HAS_KF6_COREADDONS
    return true;
#else
    return false;
#endif
}

void tenebrae_apply_palette(
    bool follow_system,
    const char* window_bg,
    const char* view_bg,
    const char* alternate_bg,
    const char* text,
    const char* muted_text,
    const char* accent,
    const char* accent_text
) {
    if (follow_system) {
        QGuiApplication::setPalette(QPalette());
        return;
    }

    QPalette pal;
    const QColor cWindow(QString::fromUtf8(window_bg ? window_bg : "#2a2e32"));
    const QColor cView(QString::fromUtf8(view_bg ? view_bg : "#1b1e20"));
    const QColor cAlt(QString::fromUtf8(alternate_bg ? alternate_bg : "#232629"));
    const QColor cText(QString::fromUtf8(text ? text : "#fcfcfc"));
    const QColor cMuted(QString::fromUtf8(muted_text ? muted_text : "#a1a9b1"));
    const QColor cAccent(QString::fromUtf8(accent ? accent : "#3daee9"));
    const QColor cAccentText(QString::fromUtf8(accent_text ? accent_text : "#ffffff"));

    pal.setColor(QPalette::Window, cWindow);
    pal.setColor(QPalette::WindowText, cText);
    pal.setColor(QPalette::Base, cView);
    pal.setColor(QPalette::AlternateBase, cAlt);
    pal.setColor(QPalette::Text, cText);
    pal.setColor(QPalette::PlaceholderText, cMuted);
    pal.setColor(QPalette::Button, cAlt);
    pal.setColor(QPalette::ButtonText, cText);
    pal.setColor(QPalette::BrightText, cAccentText);
    pal.setColor(QPalette::Highlight, cAccent);
    pal.setColor(QPalette::HighlightedText, cAccentText);
    pal.setColor(QPalette::Link, cAccent);
    pal.setColor(QPalette::ToolTipBase, cAlt);
    pal.setColor(QPalette::ToolTipText, cText);
    pal.setColor(QPalette::Disabled, QPalette::Text, cMuted);
    pal.setColor(QPalette::Disabled, QPalette::ButtonText, cMuted);
    pal.setColor(QPalette::Disabled, QPalette::WindowText, cMuted);

    QGuiApplication::setPalette(pal);
}

} // extern "C"
