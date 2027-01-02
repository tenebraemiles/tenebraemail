#include "kde_integration.h"
#include "rich_text_handler.h"
#include "tray_manager.h"

#include <QApplication>
#include <QColor>
#include <QDesktopServices>
#include <QDir>
#include <QFile>
#include <QFileDevice>
#include <QFileInfo>
#include <QGuiApplication>
#include <QIcon>
#include <QPalette>
#include <QPointer>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QSGRendererInterface>
#include <QSettings>
#include <QStandardPaths>
#include <QString>
#include <QStyle>
#include <QStyleFactory>
#include <QStyleHints>
#include <QTextStream>
#include <QUrl>
#include <QWidget>
#include <QWindow>
#include <QtGlobal>
#include <QtQml>
#if QT_CONFIG(vulkan) && __has_include(<vulkan/vulkan.h>)
#define TENEBRAE_HAS_QT_VULKAN 1
#include <QVulkanInstance>
#endif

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

#if defined(TENEBRAE_HAS_KF6_COLORSCHEME) && defined(TENEBRAE_HAS_KF6_CONFIGCORE)
#include <KColorScheme>
#include <KSharedConfig>
#endif

#ifdef TENEBRAE_HAS_KF6_NOTIFICATIONS
#include <KNotification>
#endif

namespace {
QtMessageHandler g_prev_qt_msg_handler = nullptr;
QPointer<TrayManager> g_tray_manager;
QString g_last_temp_scheme_path;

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

QIcon buildMultiSizeAppIcon() {
    QIcon multi;
    const QIcon svgIcon(QStringLiteral(":/icons/tenebraemail.svg"));
    if (!svgIcon.isNull()) {
        for (int sz : {16, 20, 24, 32, 48, 64, 128, 256}) {
            const QPixmap pm = svgIcon.pixmap(sz, sz);
            if (!pm.isNull()) {
                multi.addPixmap(pm);
            }
        }
    }
#ifdef Q_OS_WIN
    if (multi.isNull()) {
        const QString icoPath = QDir(QCoreApplication::applicationDirPath())
                                    .filePath(QStringLiteral("tenebraemail.ico"));
        if (QFileInfo::exists(icoPath)) {
            multi = QIcon(icoPath);
        }
    }
#endif
    if (!multi.isNull()) {
        return multi;
    }
    return svgIcon.isNull() ? QIcon::fromTheme(QStringLiteral("internet-mail")) : svgIcon;
}

QString rgbCsv(const QColor& c) {
    return QStringLiteral("%1,%2,%3").arg(c.red()).arg(c.green()).arg(c.blue());
}

void cleanupTempColorScheme() {
    if (!g_last_temp_scheme_path.isEmpty()) {
        QFile::remove(g_last_temp_scheme_path);
        g_last_temp_scheme_path.clear();
    }
}

QString writeDynamicKdeColorScheme(
    const QColor& cWindow,
    const QColor& cView,
    const QColor& cAlt,
    const QColor& cText,
    const QColor& cMuted,
    const QColor& cAccent,
    const QColor& cAccentText
) {
    const bool isDark = cWindow.lightnessF() < 0.5;
    const QColor cButton = isDark ? cAlt : cView;
    const QColor cButtonAlt = isDark ? cAlt.lighter(115) : cAlt;
    const QColor cHeaderBg = isDark ? cWindow.darker(108) : cWindow.darker(104);
    const QColor cPositive = isDark ? QColor(39, 174, 96) : QColor(39, 174, 96);
    const QColor cNeutral = isDark ? QColor(246, 116, 0) : QColor(246, 116, 0);
    const QColor cNegative = isDark ? QColor(218, 68, 83) : QColor(218, 68, 83);
    const QColor cVisited = isDark ? QColor(155, 89, 182) : QColor(155, 89, 182);

    // Store the dynamic color scheme inside the user-private CacheLocation rather than
    // world-writable TempLocation, and reuse a single fixed filename so KSharedConfig does
    // not accumulate cached config entries across theme switches.
    const QString baseDir = QStandardPaths::writableLocation(QStandardPaths::CacheLocation);
    const QString themeDirPath = QDir(baseDir).filePath(QStringLiteral("themes"));
    QDir().mkpath(themeDirPath);
#ifndef Q_OS_WIN
    QFile::setPermissions(
        themeDirPath,
        QFileDevice::ReadOwner | QFileDevice::WriteOwner | QFileDevice::ExeOwner);
#endif
    const QString nextPath = QDir(themeDirPath).filePath(QStringLiteral("active-theme.colors"));

    QFile f(nextPath);
    if (!f.open(QIODevice::WriteOnly | QIODevice::Truncate | QIODevice::Text)) {
        return QString();
    }
#ifndef Q_OS_WIN
    f.setPermissions(QFileDevice::ReadOwner | QFileDevice::WriteOwner);
#endif

    QTextStream out(&f);
    out << "[General]\n"
        << "ColorScheme=TenebraeActive\n"
        << "Name=TenebraeMail Active Theme\n"
        << "shadeSortColumn=true\n\n"
        << "[ColorEffects:Disabled]\n"
        << "Color=" << (isDark ? "56,56,56" : "200,200,200") << "\n"
        << "ColorAmount=0\n"
        << "ColorEffect=0\n"
        << "ContrastAmount=0.65\n"
        << "ContrastEffect=1\n"
        << "IntensityAmount=0.1\n"
        << "IntensityEffect=2\n\n"
        << "[ColorEffects:Inactive]\n"
        << "ChangeSelectionColor=true\n"
        << "Color=112,111,110\n"
        << "ColorAmount=0.025\n"
        << "ColorEffect=2\n"
        << "ContrastAmount=0.1\n"
        << "ContrastEffect=2\n"
        << "Enable=false\n"
        << "IntensityAmount=0\n"
        << "IntensityEffect=0\n\n";

    auto writeSection = [&](const char* section,
                            const QColor& bgNorm,
                            const QColor& bgAlt,
                            const QColor& fgNorm,
                            const QColor& fgInact) {
        out << "[" << section << "]\n"
            << "BackgroundAlternate=" << rgbCsv(bgAlt) << "\n"
            << "BackgroundNormal=" << rgbCsv(bgNorm) << "\n"
            << "DecorationFocus=" << rgbCsv(cAccent) << "\n"
            << "DecorationHover=" << rgbCsv(cAccent) << "\n"
            << "ForegroundActive=" << rgbCsv(cAccent) << "\n"
            << "ForegroundInactive=" << rgbCsv(fgInact) << "\n"
            << "ForegroundLink=" << rgbCsv(cAccent) << "\n"
            << "ForegroundNegative=" << rgbCsv(cNegative) << "\n"
            << "ForegroundNeutral=" << rgbCsv(cNeutral) << "\n"
            << "ForegroundNormal=" << rgbCsv(fgNorm) << "\n"
            << "ForegroundPositive=" << rgbCsv(cPositive) << "\n"
            << "ForegroundVisited=" << rgbCsv(cVisited) << "\n\n";
    };

    writeSection("Colors:Window", cWindow, cAlt, cText, cMuted);
    writeSection("Colors:View", cView, cAlt, cText, cMuted);
    writeSection("Colors:Button", cButton, cButtonAlt, cText, cMuted);
    writeSection("Colors:Selection", cAccent, cAccent.darker(110), cAccentText, cAccentText);
    writeSection("Colors:Tooltip", cAlt, cWindow, cText, cMuted);
    writeSection("Colors:Complementary", cWindow, cAlt, cText, cMuted);
    writeSection("Colors:Header", cHeaderBg, cWindow, cText, cMuted);
    writeSection("Colors:Header][Inactive", cWindow, cAlt, cText, cMuted);

    f.close();

    g_last_temp_scheme_path = nextPath;
#if defined(TENEBRAE_HAS_KF6_COLORSCHEME) && defined(TENEBRAE_HAS_KF6_CONFIGCORE)
    // Force KSharedConfig to reload our single reused scheme path cleanly in place.
    if (auto cfg = KSharedConfig::openConfig(nextPath)) {
        cfg->reparseConfiguration();
    }
#endif
    return nextPath;
}

QString locateBundledBreezeScheme(bool dark) {
    const QString fileName = dark
        ? QStringLiteral("BreezeDark.colors")
        : QStringLiteral("BreezeLight.colors");
    const QString appDir = QCoreApplication::applicationDirPath();
    const QStringList candidates = {
        QDir(appDir).filePath(QStringLiteral("data/color-schemes/") + fileName),
        QDir(appDir).filePath(QStringLiteral("../data/color-schemes/") + fileName),
        QStandardPaths::locate(
            QStandardPaths::GenericDataLocation,
            QStringLiteral("color-schemes/") + fileName)
    };
    for (const QString& path : candidates) {
        if (!path.isEmpty() && QFileInfo::exists(path)) {
            return path;
        }
    }
    return QString();
}

void applyPaletteToAppAndWidgets(const QPalette& pal) {
    QApplication::setPalette(pal);
    for (QWidget* w : QApplication::topLevelWidgets()) {
        if (!w) continue;
        w->setPalette(pal);
        if (auto* st = w->style()) {
            st->unpolish(w);
            st->polish(w);
        }
        w->update();
    }
    if (g_tray_manager) {
        g_tray_manager->applyPalette(pal);
    }
}

void applyWindowsSystemBreezeScheme() {
#ifdef Q_OS_WIN
    // Query Windows 11's actual Light/Dark preference and DWM AccentColor directly from
    // the registry so switching back to "System" from any custom theme is always exact.
    QSettings personalize(
        QStringLiteral("HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        QSettings::NativeFormat);
    const bool osDark = personalize.value(QStringLiteral("AppsUseLightTheme"), 1).toInt() == 0;

    QColor accent = osDark ? QColor(QStringLiteral("#3daee9")) : QColor(QStringLiteral("#0078d4"));
    QSettings dwm(
        QStringLiteral("HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\DWM"),
        QSettings::NativeFormat);
    if (dwm.contains(QStringLiteral("AccentColor"))) {
        const quint32 abgr = dwm.value(QStringLiteral("AccentColor")).toUInt();
        const int r = static_cast<int>(abgr & 0xFFu);
        const int g = static_cast<int>((abgr >> 8) & 0xFFu);
        const int b = static_cast<int>((abgr >> 16) & 0xFFu);
        const QColor winAccent(r, g, b);
        if (winAccent.isValid() && (r + g + b) > 30 && (r + g + b) < 735) {
            accent = winAccent;
        }
    }

    const qreal accentLum = 0.2126 * accent.redF() + 0.7152 * accent.greenF() + 0.0722 * accent.blueF();
    const QColor accentText = accentLum > 0.52 ? QColor(QStringLiteral("#111111")) : QColor(QStringLiteral("#ffffff"));

    const QColor cWindow = osDark ? QColor(QStringLiteral("#202020")) : QColor(QStringLiteral("#f3f3f3"));
    const QColor cView   = osDark ? QColor(QStringLiteral("#191919")) : QColor(QStringLiteral("#ffffff"));
    const QColor cAlt    = osDark ? QColor(QStringLiteral("#2b2b2b")) : QColor(QStringLiteral("#e8e8e8"));
    const QColor cText   = osDark ? QColor(QStringLiteral("#f3f3f3")) : QColor(QStringLiteral("#1a1a1a"));
    const QColor cMuted  = osDark ? QColor(QStringLiteral("#a0a0a0")) : QColor(QStringLiteral("#5f5f5f"));
    const QColor cButton = osDark ? cAlt : cView;

    if (auto* hints = QGuiApplication::styleHints()) {
        hints->setColorScheme(osDark ? Qt::ColorScheme::Dark : Qt::ColorScheme::Light);
    }

    const QString schemePath = writeDynamicKdeColorScheme(
        cWindow, cView, cAlt, cText, cMuted, accent, accentText);
    if (!schemePath.isEmpty()) {
        qApp->setProperty("KDE_COLOR_SCHEME_PATH", schemePath);
    }

    QPalette pal(cButton, cWindow);
#if defined(TENEBRAE_HAS_KF6_COLORSCHEME) && defined(TENEBRAE_HAS_KF6_CONFIGCORE)
    if (!schemePath.isEmpty()) {
        pal = KColorScheme::createApplicationPalette(KSharedConfig::openConfig(schemePath));
    }
#endif
    for (QPalette::ColorGroup grp : {QPalette::Active, QPalette::Inactive}) {
        pal.setColor(grp, QPalette::Window, cWindow);
        pal.setColor(grp, QPalette::WindowText, cText);
        pal.setColor(grp, QPalette::Base, cView);
        pal.setColor(grp, QPalette::AlternateBase, cAlt);
        pal.setColor(grp, QPalette::Text, cText);
        pal.setColor(grp, QPalette::PlaceholderText, cMuted);
        pal.setColor(grp, QPalette::Button, cButton);
        pal.setColor(grp, QPalette::ButtonText, cText);
        pal.setColor(grp, QPalette::BrightText, accentText);
        pal.setColor(grp, QPalette::Highlight, accent);
        pal.setColor(grp, QPalette::HighlightedText, accentText);
        pal.setColor(grp, QPalette::Link, accent);
        pal.setColor(grp, QPalette::ToolTipBase, cAlt);
        pal.setColor(grp, QPalette::ToolTipText, cText);
    }
    pal.setColor(QPalette::Disabled, QPalette::Window, cWindow);
    pal.setColor(QPalette::Disabled, QPalette::Base, cView);
    pal.setColor(QPalette::Disabled, QPalette::Button, cButton);
    pal.setColor(QPalette::Disabled, QPalette::Text, cMuted);
    pal.setColor(QPalette::Disabled, QPalette::ButtonText, cMuted);
    pal.setColor(QPalette::Disabled, QPalette::WindowText, cMuted);

    applyPaletteToAppAndWidgets(pal);
#endif
}

void configureHardwareAcceleration() {
    // Respect explicit user/environment override (e.g. QSG_RHI_BACKEND=vulkan|d3d11|opengl|software).
    if (!qEnvironmentVariableIsEmpty("QSG_RHI_BACKEND")) {
        return;
    }

    const QString platform = QGuiApplication::platformName();
    if (platform == QLatin1String("offscreen") || platform == QLatin1String("minimal")) {
        return;
    }

#ifdef Q_OS_WIN
    // On Windows, prefer Direct3D 11 for zero-copy ANGLE/DXGI texture sharing with QtWebEngine,
    // or Vulkan when compiled into Qt and Direct3D 11 is not preferred.
    QQuickWindow::setGraphicsApi(QSGRendererInterface::Direct3D11);
#elif defined(Q_OS_LINUX)
    // On Linux (Wayland & X11), prefer Vulkan hardware acceleration when compiled into Qt
    // and supported by a working GPU Vulkan ICD; fall back cleanly to OpenGL otherwise.
#ifdef TENEBRAE_HAS_QT_VULKAN
    QVulkanInstance vkProbe;
    if (vkProbe.create()) {
        vkProbe.destroy();
        QQuickWindow::setGraphicsApi(QSGRendererInterface::Vulkan);
        return;
    }
#endif
    QQuickWindow::setGraphicsApi(QSGRendererInterface::OpenGL);
#endif
}

QString graphicsBackendDisplayName() {
    switch (QQuickWindow::graphicsApi()) {
    case QSGRendererInterface::Direct3D11:
        return QStringLiteral("Direct3D 11 (Hardware Accelerated)");
    case QSGRendererInterface::Direct3D12:
        return QStringLiteral("Direct3D 12 (Hardware Accelerated)");
    case QSGRendererInterface::Vulkan:
        return QStringLiteral("Vulkan (Hardware Accelerated)");
    case QSGRendererInterface::OpenGL:
        return QStringLiteral("OpenGL (Hardware Accelerated)");
    case QSGRendererInterface::Metal:
        return QStringLiteral("Metal (Hardware Accelerated)");
    case QSGRendererInterface::Software:
        return QStringLiteral("Software Rasterizer");
    default:
        return QStringLiteral("Auto (GPU Hardware Accelerated)");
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
#ifdef Q_OS_WIN
    // On Windows, enable full GPU hardware acceleration (Direct3D11/ANGLE + GPU rasterization
    // + zero-copy textures) unless overridden via QTWEBENGINE_CHROMIUM_FLAGS.
    if (qEnvironmentVariableIsEmpty("QTWEBENGINE_CHROMIUM_FLAGS")) {
        qputenv("QTWEBENGINE_CHROMIUM_FLAGS",
                "--enable-gpu-rasterization --enable-zero-copy --ignore-gpu-blocklist");
    }
#else
    // On Linux/Wayland/NVIDIA, disabling Chromium's GPU process avoids GBM-to-Vulkan
    // fallback warnings and Wayland WebEngine glitches while saving memory.
    // Users can still override this explicitly via QTWEBENGINE_CHROMIUM_FLAGS.
    if (qEnvironmentVariableIsEmpty("QTWEBENGINE_CHROMIUM_FLAGS")) {
        qputenv("QTWEBENGINE_CHROMIUM_FLAGS", "--disable-gpu");
    }
#endif
    QtWebEngineQuick::initialize();
#endif
}

void tenebrae_init_kde_frameworks(const char* app_name, const char* version) {
    const QString qAppName = QString::fromUtf8(app_name ? app_name : "tenebraemail");
    const QString qVersion = QString::fromUtf8(version ? version : "0.4.6");

#ifdef TENEBRAE_HAS_KF6_BREEZEICONS
    BreezeIcons::initIcons();
#endif
#ifdef TENEBRAE_HAS_KF6_ICONTHEMES
    KIconTheme::initTheme();
#endif

    // Prefer native KDE desktop QQC2 style when available (Linux Plasma & KDE on Windows).
    if (qEnvironmentVariableIsEmpty("QT_QUICK_CONTROLS_STYLE")) {
        QQuickStyle::setStyle(QStringLiteral("org.kde.desktop"));
    }

#ifdef TENEBRAE_HAS_KF6_I18N
    KLocalizedString::setApplicationDomain(qAppName.toUtf8());
#endif

    const QIcon appIcon = buildMultiSizeAppIcon();

    // Register application metadata BEFORE calling QStandardPaths::CacheLocation so
    // dynamic theme files always resolve to the exact same private app cache directory.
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
    applyWindowsSystemBreezeScheme();
#endif

    QGuiApplication::setWindowIcon(appIcon);
    QObject::connect(QCoreApplication::instance(), &QCoreApplication::aboutToQuit, []() {
        cleanupTempColorScheme();
    });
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
    engine->rootContext()->setContextProperty(
        QStringLiteral("tenebraeGraphicsBackend"), graphicsBackendDisplayName());

    auto* tray = new TrayManager(engine);
    g_tray_manager = tray;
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
    configureHardwareAcceleration();
    tenebrae_init_kde_frameworks(app_name, version);

    QQmlApplicationEngine engine;
    tenebrae_attach_kde_qml_context(&engine);
    engine.load(QUrl(QString::fromUtf8(main_qml_url)));

    if (engine.rootObjects().isEmpty()) {
        return 1;
    }

    // Explicitly stamp the multi-size app icon onto every top-level QWindow so
    // Windows 11 taskbar and titlebar icons always render reliably.
    const QIcon winIcon = QGuiApplication::windowIcon();
    if (!winIcon.isNull()) {
        for (QObject* rootObj : engine.rootObjects()) {
            if (auto* win = qobject_cast<QWindow*>(rootObj)) {
                win->setIcon(winIcon);
            }
        }
    }

    return app.exec();
}

void tenebrae_send_kde_notification(const char* title, const char* body) {
    const QString qTitle = QString::fromUtf8(title ? title : "TenebraeMail");
    const QString qBody = QString::fromUtf8(body ? body : "");

#ifdef TENEBRAE_HAS_KF6_NOTIFICATIONS
    auto* notification = new KNotification(QStringLiteral("newMail"));
    notification->setTitle(qTitle);
    // KNotification renders a subset of HTML in notification text; escape untrusted
    // sender/subject content so remote mail headers cannot inject markup.
    notification->setText(qBody.toHtmlEscaped());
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

bool tenebrae_open_external_url(const char* url) {
    if (!url || !*url) {
        return false;
    }
    const QUrl parsed = QUrl::fromEncoded(QByteArray(url));
    if (!parsed.isValid()) {
        return false;
    }
    const QString scheme = parsed.scheme().toLower();
    if (scheme != QLatin1String("http")
        && scheme != QLatin1String("https")
        && scheme != QLatin1String("mailto")) {
        return false;
    }
    return QDesktopServices::openUrl(parsed);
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
        cleanupTempColorScheme();
#ifdef Q_OS_WIN
        applyWindowsSystemBreezeScheme();
#else
        if (auto* hints = QGuiApplication::styleHints()) {
            hints->setColorScheme(Qt::ColorScheme::Unknown);
        }
        qApp->setProperty("KDE_COLOR_SCHEME_PATH", QVariant());
        applyPaletteToAppAndWidgets(QPalette());
#endif
        return;
    }

    const QColor cWindow(QString::fromUtf8(window_bg ? window_bg : "#2a2e32"));
    const QColor cView(QString::fromUtf8(view_bg ? view_bg : "#1b1e20"));
    const QColor cAlt(QString::fromUtf8(alternate_bg ? alternate_bg : "#232629"));
    const QColor cText(QString::fromUtf8(text ? text : "#fcfcfc"));
    const QColor cMuted(QString::fromUtf8(muted_text ? muted_text : "#a1a9b1"));
    const QColor cAccent(QString::fromUtf8(accent ? accent : "#3daee9"));
    const QColor cAccentText(QString::fromUtf8(accent_text ? accent_text : "#ffffff"));
    const bool isDark = cWindow.lightnessF() < 0.5;
    const QColor cButton = isDark ? cAlt : cView;

    // Generate a complete KDE .colors scheme file and publish KDE_COLOR_SCHEME_PATH so
    // Breeze (breeze6.dll), Kirigami/qqc2-desktop-style (org.kde.desktop), KIconEngine,
    // and QMenu (system tray menu) all receive consistent Light/Dark colors.
    const QString schemePath = writeDynamicKdeColorScheme(
        cWindow, cView, cAlt, cText, cMuted, cAccent, cAccentText);
    if (!schemePath.isEmpty()) {
        qApp->setProperty("KDE_COLOR_SCHEME_PATH", schemePath);
    }

    if (auto* hints = QGuiApplication::styleHints()) {
        hints->setColorScheme(isDark ? Qt::ColorScheme::Dark : Qt::ColorScheme::Light);
    }

    QPalette pal(cButton, cWindow);
#if defined(TENEBRAE_HAS_KF6_COLORSCHEME) && defined(TENEBRAE_HAS_KF6_CONFIGCORE)
    if (!schemePath.isEmpty()) {
        pal = KColorScheme::createApplicationPalette(KSharedConfig::openConfig(schemePath));
    }
#endif

    for (QPalette::ColorGroup grp : {QPalette::Active, QPalette::Inactive}) {
        pal.setColor(grp, QPalette::Window, cWindow);
        pal.setColor(grp, QPalette::WindowText, cText);
        pal.setColor(grp, QPalette::Base, cView);
        pal.setColor(grp, QPalette::AlternateBase, cAlt);
        pal.setColor(grp, QPalette::Text, cText);
        pal.setColor(grp, QPalette::PlaceholderText, cMuted);
        pal.setColor(grp, QPalette::Button, cButton);
        pal.setColor(grp, QPalette::ButtonText, cText);
        pal.setColor(grp, QPalette::BrightText, cAccentText);
        pal.setColor(grp, QPalette::Highlight, cAccent);
        pal.setColor(grp, QPalette::HighlightedText, cAccentText);
        pal.setColor(grp, QPalette::Link, cAccent);
        pal.setColor(grp, QPalette::ToolTipBase, cAlt);
        pal.setColor(grp, QPalette::ToolTipText, cText);
    }
    pal.setColor(QPalette::Disabled, QPalette::Window, cWindow);
    pal.setColor(QPalette::Disabled, QPalette::Base, cView);
    pal.setColor(QPalette::Disabled, QPalette::Button, cButton);
    pal.setColor(QPalette::Disabled, QPalette::Text, cMuted);
    pal.setColor(QPalette::Disabled, QPalette::ButtonText, cMuted);
    pal.setColor(QPalette::Disabled, QPalette::WindowText, cMuted);

    applyPaletteToAppAndWidgets(pal);
}

} // extern "C"
