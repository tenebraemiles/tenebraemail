#include "kirigami_fallback.h"

#include <QCoreApplication>
#include <QEvent>
#include <QGuiApplication>
#include <QIcon>
#include <QPainter>
#include <QPalette>
#include <QPixmap>
#include <QQuickItem>
#include <QQuickWindow>
#include <QUrl>
#include <QtMath>

// ---------------------------------------------------------------------------
// KirigamiThemeHub
// ---------------------------------------------------------------------------

KirigamiThemeHub::KirigamiThemeHub(QObject* parent) : QObject(parent) {
    if (auto* app = QCoreApplication::instance()) {
        app->installEventFilter(this);
    }
}

KirigamiThemeHub* KirigamiThemeHub::instance() {
    static KirigamiThemeHub* s_hub = nullptr;
    if (!s_hub) {
        s_hub = new KirigamiThemeHub(QCoreApplication::instance());
    }
    return s_hub;
}

void KirigamiThemeHub::notifyThemeChanged() {
    emit themeChanged();
}

bool KirigamiThemeHub::eventFilter(QObject* watched, QEvent* event) {
    if (event
        && (event->type() == QEvent::ApplicationPaletteChange
            || event->type() == QEvent::ApplicationFontChange)) {
        emit themeChanged();
    }
    return QObject::eventFilter(watched, event);
}

// ---------------------------------------------------------------------------
// KirigamiThemeAttached
// ---------------------------------------------------------------------------

KirigamiThemeAttached::KirigamiThemeAttached(QObject* parent) : QObject(parent) {
    auto* hub = KirigamiThemeHub::instance();
    connect(hub, &KirigamiThemeHub::themeChanged, this, &KirigamiThemeAttached::colorsChanged);
    connect(hub, &KirigamiThemeHub::themeChanged, this, &KirigamiThemeAttached::fontsChanged);

    if (auto* item = qobject_cast<QQuickItem*>(parent)) {
        connect(item, &QQuickItem::parentChanged, this, &KirigamiThemeAttached::colorsChanged);
        connect(item, &QQuickItem::windowChanged, this, &KirigamiThemeAttached::colorsChanged);
    }
}

void KirigamiThemeAttached::setInherit(bool v) {
    if (m_inherit == v) {
        return;
    }
    m_inherit = v;
    emit inheritChanged();
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

const KirigamiThemeAttached* KirigamiThemeAttached::parentTheme() const {
    QObject* cur = parent();
    if (!cur) {
        return nullptr;
    }

    if (auto* item = qobject_cast<QQuickItem*>(cur)) {
        QQuickItem* pItem = item->parentItem();
        while (pItem) {
            if (auto* att = qobject_cast<KirigamiThemeAttached*>(
                    qmlAttachedPropertiesObject<KirigamiTheme>(pItem, false))) {
                return att;
            }
            pItem = pItem->parentItem();
        }
        if (QQuickWindow* win = item->window()) {
            if (auto* att = qobject_cast<KirigamiThemeAttached*>(
                    qmlAttachedPropertiesObject<KirigamiTheme>(win, false))) {
                return att;
            }
        }
    }

    QObject* pObj = cur->parent();
    while (pObj) {
        if (auto* att = qobject_cast<KirigamiThemeAttached*>(
                qmlAttachedPropertiesObject<KirigamiTheme>(pObj, false))) {
            return att;
        }
        pObj = pObj->parent();
    }
    return nullptr;
}

QColor KirigamiThemeAttached::resolveColor(
    const QColor& local,
    bool hasLocal,
    QColor (KirigamiThemeAttached::*getter)() const,
    const QColor& paletteDefault
) const {
    if (hasLocal && local.isValid()) {
        return local;
    }
    if (m_inherit) {
        if (const auto* p = parentTheme()) {
            return (p->*getter)();
        }
    }
    return paletteDefault;
}

static bool isDarkPalette(const QPalette& pal) {
    return pal.color(QPalette::Window).lightnessF() < 0.5;
}

QColor KirigamiThemeAttached::backgroundColor() const {
    return resolveColor(
        m_bg, m_hasBg, &KirigamiThemeAttached::backgroundColor,
        QGuiApplication::palette().color(QPalette::Window));
}

void KirigamiThemeAttached::setBackgroundColor(const QColor& c) {
    if (m_hasBg && m_bg == c) return;
    m_hasBg = c.isValid();
    m_bg = c;
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

void KirigamiThemeAttached::resetBackgroundColor() {
    if (!m_hasBg) return;
    m_hasBg = false;
    m_bg = QColor();
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

QColor KirigamiThemeAttached::alternateBackgroundColor() const {
    return resolveColor(
        m_altBg, m_hasAltBg, &KirigamiThemeAttached::alternateBackgroundColor,
        QGuiApplication::palette().color(QPalette::AlternateBase));
}

void KirigamiThemeAttached::setAlternateBackgroundColor(const QColor& c) {
    if (m_hasAltBg && m_altBg == c) return;
    m_hasAltBg = c.isValid();
    m_altBg = c;
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

void KirigamiThemeAttached::resetAlternateBackgroundColor() {
    if (!m_hasAltBg) return;
    m_hasAltBg = false;
    m_altBg = QColor();
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

QColor KirigamiThemeAttached::textColor() const {
    return resolveColor(
        m_text, m_hasText, &KirigamiThemeAttached::textColor,
        QGuiApplication::palette().color(QPalette::WindowText));
}

void KirigamiThemeAttached::setTextColor(const QColor& c) {
    if (m_hasText && m_text == c) return;
    m_hasText = c.isValid();
    m_text = c;
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

void KirigamiThemeAttached::resetTextColor() {
    if (!m_hasText) return;
    m_hasText = false;
    m_text = QColor();
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

QColor KirigamiThemeAttached::disabledTextColor() const {
    const QPalette pal = QGuiApplication::palette();
    QColor fallback = pal.color(QPalette::Disabled, QPalette::Text);
    if (!fallback.isValid() || fallback == pal.color(QPalette::WindowText)) {
        fallback = pal.color(QPalette::PlaceholderText);
    }
    return resolveColor(
        m_disabledText, m_hasDisabledText, &KirigamiThemeAttached::disabledTextColor, fallback);
}

void KirigamiThemeAttached::setDisabledTextColor(const QColor& c) {
    if (m_hasDisabledText && m_disabledText == c) return;
    m_hasDisabledText = c.isValid();
    m_disabledText = c;
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

void KirigamiThemeAttached::resetDisabledTextColor() {
    if (!m_hasDisabledText) return;
    m_hasDisabledText = false;
    m_disabledText = QColor();
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

QColor KirigamiThemeAttached::highlightColor() const {
    return resolveColor(
        m_highlight, m_hasHighlight, &KirigamiThemeAttached::highlightColor,
        QGuiApplication::palette().color(QPalette::Highlight));
}

void KirigamiThemeAttached::setHighlightColor(const QColor& c) {
    if (m_hasHighlight && m_highlight == c) return;
    m_hasHighlight = c.isValid();
    m_highlight = c;
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

void KirigamiThemeAttached::resetHighlightColor() {
    if (!m_hasHighlight) return;
    m_hasHighlight = false;
    m_highlight = QColor();
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

QColor KirigamiThemeAttached::highlightedTextColor() const {
    return resolveColor(
        m_highlightedText, m_hasHighlightedText, &KirigamiThemeAttached::highlightedTextColor,
        QGuiApplication::palette().color(QPalette::HighlightedText));
}

void KirigamiThemeAttached::setHighlightedTextColor(const QColor& c) {
    if (m_hasHighlightedText && m_highlightedText == c) return;
    m_hasHighlightedText = c.isValid();
    m_highlightedText = c;
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

void KirigamiThemeAttached::resetHighlightedTextColor() {
    if (!m_hasHighlightedText) return;
    m_hasHighlightedText = false;
    m_highlightedText = QColor();
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

QColor KirigamiThemeAttached::positiveTextColor() const {
    const QColor def = isDarkPalette(QGuiApplication::palette())
        ? QColor(QStringLiteral("#2ecc71"))
        : QColor(QStringLiteral("#27ae60"));
    return resolveColor(m_positive, m_hasPositive, &KirigamiThemeAttached::positiveTextColor, def);
}

void KirigamiThemeAttached::setPositiveTextColor(const QColor& c) {
    if (m_hasPositive && m_positive == c) return;
    m_hasPositive = c.isValid();
    m_positive = c;
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

void KirigamiThemeAttached::resetPositiveTextColor() {
    if (!m_hasPositive) return;
    m_hasPositive = false;
    m_positive = QColor();
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

QColor KirigamiThemeAttached::neutralTextColor() const {
    const QColor def = isDarkPalette(QGuiApplication::palette())
        ? QColor(QStringLiteral("#f39c12"))
        : QColor(QStringLiteral("#f67400"));
    return resolveColor(m_neutral, m_hasNeutral, &KirigamiThemeAttached::neutralTextColor, def);
}

void KirigamiThemeAttached::setNeutralTextColor(const QColor& c) {
    if (m_hasNeutral && m_neutral == c) return;
    m_hasNeutral = c.isValid();
    m_neutral = c;
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

void KirigamiThemeAttached::resetNeutralTextColor() {
    if (!m_hasNeutral) return;
    m_hasNeutral = false;
    m_neutral = QColor();
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

QColor KirigamiThemeAttached::negativeTextColor() const {
    const QColor def = isDarkPalette(QGuiApplication::palette())
        ? QColor(QStringLiteral("#ed5a68"))
        : QColor(QStringLiteral("#da4453"));
    return resolveColor(m_negative, m_hasNegative, &KirigamiThemeAttached::negativeTextColor, def);
}

void KirigamiThemeAttached::setNegativeTextColor(const QColor& c) {
    if (m_hasNegative && m_negative == c) return;
    m_hasNegative = c.isValid();
    m_negative = c;
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

void KirigamiThemeAttached::resetNegativeTextColor() {
    if (!m_hasNegative) return;
    m_hasNegative = false;
    m_negative = QColor();
    emit colorsChanged();
    KirigamiThemeHub::instance()->notifyThemeChanged();
}

QFont KirigamiThemeAttached::defaultFont() const {
    return QGuiApplication::font();
}

QFont KirigamiThemeAttached::smallFont() const {
    QFont f = QGuiApplication::font();
    if (f.pointSizeF() > 0) {
        f.setPointSizeF(qMax(8.0, f.pointSizeF() * 0.85));
    } else if (f.pixelSize() > 0) {
        f.setPixelSize(qMax(10, qRound(f.pixelSize() * 0.85)));
    } else {
        f.setPointSize(9);
    }
    return f;
}

KirigamiThemeAttached* KirigamiTheme::qmlAttachedProperties(QObject* object) {
    return new KirigamiThemeAttached(object);
}

// ---------------------------------------------------------------------------
// KirigamiFormData
// ---------------------------------------------------------------------------

KirigamiFormDataAttached::KirigamiFormDataAttached(QObject* parent) : QObject(parent) {}

void KirigamiFormDataAttached::setLabel(const QString& label) {
    if (m_label == label) return;
    m_label = label;
    emit labelChanged();
}

void KirigamiFormDataAttached::setIsSection(bool section) {
    if (m_isSection == section) return;
    m_isSection = section;
    emit isSectionChanged();
}

KirigamiFormDataAttached* KirigamiFormData::qmlAttachedProperties(QObject* object) {
    return new KirigamiFormDataAttached(object);
}

// ---------------------------------------------------------------------------
// KirigamiUnits
// ---------------------------------------------------------------------------

KirigamiUnits::KirigamiUnits(QObject* parent)
    : QObject(parent), m_iconSizes(new KirigamiIconSizes(this)) {}

QObject* KirigamiUnits::formDataOf(QObject* target) const {
    if (!target) {
        return nullptr;
    }
    return qmlAttachedPropertiesObject<KirigamiFormData>(target, false);
}

// ---------------------------------------------------------------------------
// KirigamiIcon
// ---------------------------------------------------------------------------

KirigamiIcon::KirigamiIcon(QQuickItem* parent) : QQuickPaintedItem(parent) {
    setImplicitWidth(22);
    setImplicitHeight(22);
    setAntialiasing(true);
    setSmooth(true);
    connect(KirigamiThemeHub::instance(), &KirigamiThemeHub::themeChanged, this, [this]() {
        rebuildImage();
    });
    connect(this, &QQuickItem::parentChanged, this, [this]() { rebuildImage(); });
    connect(this, &QQuickItem::windowChanged, this, [this]() { rebuildImage(); });
}

void KirigamiIcon::setSource(const QVariant& src) {
    if (m_source == src) return;
    m_source = src;
    emit sourceChanged();
    rebuildImage();
}

void KirigamiIcon::setColor(const QColor& c) {
    if (m_color == c) return;
    m_color = c;
    emit colorChanged();
    rebuildImage();
}

void KirigamiIcon::setIsMask(bool m) {
    if (m_isMask == m) return;
    m_isMask = m;
    emit isMaskChanged();
    rebuildImage();
}

void KirigamiIcon::componentComplete() {
    QQuickPaintedItem::componentComplete();
    rebuildImage();
}

void KirigamiIcon::geometryChange(const QRectF& newGeometry, const QRectF& oldGeometry) {
    QQuickPaintedItem::geometryChange(newGeometry, oldGeometry);
    if (newGeometry.size() != oldGeometry.size()) {
        rebuildImage();
    }
}

void KirigamiIcon::rebuildImage() {
    const qreal w = width() > 0 ? width() : implicitWidth();
    const qreal h = height() > 0 ? height() : implicitHeight();
    const int side = qMax(1, qRound(qMin(w, h)));

    QIcon icon;
    bool isThemeIcon = false;

    if (m_source.canConvert<QIcon>() && m_source.typeId() == QMetaType::QIcon) {
        icon = m_source.value<QIcon>();
    } else {
        QString s;
        if (m_source.typeId() == QMetaType::QUrl) {
            const QUrl u = m_source.toUrl();
            if (u.scheme() == QLatin1String("qrc")) {
                s = QLatin1Char(':') + u.path();
            } else if (u.isLocalFile()) {
                s = u.toLocalFile();
            } else {
                s = u.toString();
            }
        } else {
            s = m_source.toString().trimmed();
        }

        if (!s.isEmpty()) {
            if (s.startsWith(QLatin1String("qrc:/"))) {
                icon = QIcon(QStringLiteral(":/") + s.mid(5));
            } else if (s.startsWith(QLatin1String(":/")) || s.startsWith(QLatin1Char('/'))) {
                icon = QIcon(s);
            } else if (s.startsWith(QLatin1String("file://"))) {
                icon = QIcon(QUrl(s).toLocalFile());
            } else {
                icon = QIcon::fromTheme(s);
                isThemeIcon = true;
            }
        }
    }

    QImage img;
    if (!icon.isNull()) {
        const qreal dpr = window() ? window()->effectiveDevicePixelRatio() : qApp->devicePixelRatio();
        const QPixmap pm = icon.pixmap(QSize(side, side), qMax<qreal>(1.0, dpr));
        if (!pm.isNull()) {
            img = pm.toImage().convertToFormat(QImage::Format_ARGB32_Premultiplied);
            const bool shouldTint =
                m_isMask || (m_color.isValid() && m_color.alpha() > 0) || isThemeIcon;
            if (shouldTint) {
                QColor tint = m_color;
                if (!tint.isValid() || tint.alpha() == 0) {
                    if (auto* att = qobject_cast<KirigamiThemeAttached*>(
                            qmlAttachedPropertiesObject<KirigamiTheme>(this, true))) {
                        tint = att->textColor();
                    } else {
                        tint = QGuiApplication::palette().color(QPalette::WindowText);
                    }
                }
                if (tint.isValid() && tint.alpha() > 0) {
                    QPainter p(&img);
                    p.setCompositionMode(QPainter::CompositionMode_SourceIn);
                    p.fillRect(img.rect(), tint);
                    p.end();
                }
            }
        }
    }

    {
        QMutexLocker lock(&m_imageMutex);
        m_cachedImage = img;
    }
    update();
}

void KirigamiIcon::paint(QPainter* painter) {
    if (!painter || width() <= 0 || height() <= 0) {
        return;
    }

    QImage img;
    {
        QMutexLocker lock(&m_imageMutex);
        img = m_cachedImage;
    }
    if (img.isNull()) {
        return;
    }

    const qreal side = qMin(width(), height());
    const qreal x = (width() - side) * 0.5;
    const qreal y = (height() - side) * 0.5;
    painter->setRenderHint(QPainter::Antialiasing, true);
    painter->setRenderHint(QPainter::SmoothPixmapTransform, true);
    painter->drawImage(QRectF(x, y, side, side), img);
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

void tenebrae_register_kirigami_fallback(QQmlEngine* /*engine*/) {
    static bool s_registered = false;
    if (s_registered) {
        return;
    }
    s_registered = true;

    constexpr const char* kUri = "org.kde.kirigami";
    constexpr int kMajor = 6;
    constexpr int kMinor = 0;

    qmlRegisterUncreatableType<KirigamiTheme>(
        kUri, kMajor, kMinor, "Theme",
        QStringLiteral("Kirigami.Theme is only available as an attached property"));
    qmlRegisterUncreatableType<KirigamiFormData>(
        kUri, kMajor, kMinor, "FormData",
        QStringLiteral("Kirigami.FormData is only available as an attached property"));
    qmlRegisterUncreatableType<KirigamiMessageType>(
        kUri, kMajor, kMinor, "MessageType",
        QStringLiteral("Kirigami.MessageType is an enum namespace"));
    qmlRegisterUncreatableType<KirigamiApplicationHeaderStyle>(
        kUri, kMajor, kMinor, "ApplicationHeaderStyle",
        QStringLiteral("Kirigami.ApplicationHeaderStyle is an enum namespace"));

    qmlRegisterSingletonType<KirigamiUnits>(
        kUri, kMajor, kMinor, "Units",
        [](QQmlEngine*, QJSEngine*) -> QObject* { return new KirigamiUnits(); });

    qmlRegisterType<KirigamiIcon>(kUri, kMajor, kMinor, "Icon");

    const struct {
        const char* name;
        const char* qrcPath;
    } qmlTypes[] = {
        {"Action", "qrc:/kirigami_fallback/Action.qml"},
        {"ApplicationWindow", "qrc:/kirigami_fallback/ApplicationWindow.qml"},
        {"FormLayout", "qrc:/kirigami_fallback/FormLayout.qml"},
        {"Heading", "qrc:/kirigami_fallback/Heading.qml"},
        {"InlineMessage", "qrc:/kirigami_fallback/InlineMessage.qml"},
        {"OverlayDrawer", "qrc:/kirigami_fallback/OverlayDrawer.qml"},
        {"Page", "qrc:/kirigami_fallback/Page.qml"},
        {"PlaceholderMessage", "qrc:/kirigami_fallback/PlaceholderMessage.qml"},
        {"SearchField", "qrc:/kirigami_fallback/SearchField.qml"},
        {"Separator", "qrc:/kirigami_fallback/Separator.qml"},
    };

    for (const auto& t : qmlTypes) {
        qmlRegisterType(QUrl(QString::fromUtf8(t.qrcPath)), kUri, kMajor, kMinor, t.name);
    }
}
