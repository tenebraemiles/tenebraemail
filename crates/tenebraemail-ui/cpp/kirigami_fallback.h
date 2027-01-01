#pragma once

#include <QColor>
#include <QFont>
#include <QImage>
#include <QMutex>
#include <QObject>
#include <QQuickPaintedItem>
#include <QString>
#include <QVariant>
#include <QtQml>

class QQmlEngine;

/// Internal hub broadcasting application palette/font and Theme override changes.
class KirigamiThemeHub : public QObject {
    Q_OBJECT
public:
    static KirigamiThemeHub* instance();

    void notifyThemeChanged();

signals:
    void themeChanged();

protected:
    bool eventFilter(QObject* watched, QEvent* event) override;

private:
    explicit KirigamiThemeHub(QObject* parent = nullptr);
};

/// Attached object providing `Kirigami.Theme.*` properties with ancestor inheritance
/// and reactive QGuiApplication::palette() fallback.
class KirigamiThemeAttached : public QObject {
    Q_OBJECT

    Q_PROPERTY(bool inherit READ inherit WRITE setInherit NOTIFY inheritChanged)
    Q_PROPERTY(QColor backgroundColor READ backgroundColor WRITE setBackgroundColor RESET resetBackgroundColor NOTIFY colorsChanged)
    Q_PROPERTY(QColor alternateBackgroundColor READ alternateBackgroundColor WRITE setAlternateBackgroundColor RESET resetAlternateBackgroundColor NOTIFY colorsChanged)
    Q_PROPERTY(QColor textColor READ textColor WRITE setTextColor RESET resetTextColor NOTIFY colorsChanged)
    Q_PROPERTY(QColor disabledTextColor READ disabledTextColor WRITE setDisabledTextColor RESET resetDisabledTextColor NOTIFY colorsChanged)
    Q_PROPERTY(QColor highlightColor READ highlightColor WRITE setHighlightColor RESET resetHighlightColor NOTIFY colorsChanged)
    Q_PROPERTY(QColor highlightedTextColor READ highlightedTextColor WRITE setHighlightedTextColor RESET resetHighlightedTextColor NOTIFY colorsChanged)
    Q_PROPERTY(QColor positiveTextColor READ positiveTextColor WRITE setPositiveTextColor RESET resetPositiveTextColor NOTIFY colorsChanged)
    Q_PROPERTY(QColor neutralTextColor READ neutralTextColor WRITE setNeutralTextColor RESET resetNeutralTextColor NOTIFY colorsChanged)
    Q_PROPERTY(QColor negativeTextColor READ negativeTextColor WRITE setNegativeTextColor RESET resetNegativeTextColor NOTIFY colorsChanged)
    Q_PROPERTY(QFont defaultFont READ defaultFont NOTIFY fontsChanged)
    Q_PROPERTY(QFont smallFont READ smallFont NOTIFY fontsChanged)

public:
    explicit KirigamiThemeAttached(QObject* parent = nullptr);

    bool inherit() const { return m_inherit; }
    void setInherit(bool v);

    QColor backgroundColor() const;
    void setBackgroundColor(const QColor& c);
    void resetBackgroundColor();

    QColor alternateBackgroundColor() const;
    void setAlternateBackgroundColor(const QColor& c);
    void resetAlternateBackgroundColor();

    QColor textColor() const;
    void setTextColor(const QColor& c);
    void resetTextColor();

    QColor disabledTextColor() const;
    void setDisabledTextColor(const QColor& c);
    void resetDisabledTextColor();

    QColor highlightColor() const;
    void setHighlightColor(const QColor& c);
    void resetHighlightColor();

    QColor highlightedTextColor() const;
    void setHighlightedTextColor(const QColor& c);
    void resetHighlightedTextColor();

    QColor positiveTextColor() const;
    void setPositiveTextColor(const QColor& c);
    void resetPositiveTextColor();

    QColor neutralTextColor() const;
    void setNeutralTextColor(const QColor& c);
    void resetNeutralTextColor();

    QColor negativeTextColor() const;
    void setNegativeTextColor(const QColor& c);
    void resetNegativeTextColor();

    QFont defaultFont() const;
    QFont smallFont() const;

signals:
    void inheritChanged();
    void colorsChanged();
    void fontsChanged();

private:
    const KirigamiThemeAttached* parentTheme() const;
    QColor resolveColor(
        const QColor& local,
        bool hasLocal,
        QColor (KirigamiThemeAttached::*getter)() const,
        const QColor& paletteDefault
    ) const;

    bool m_inherit = true;
    bool m_hasBg = false;
    bool m_hasAltBg = false;
    bool m_hasText = false;
    bool m_hasDisabledText = false;
    bool m_hasHighlight = false;
    bool m_hasHighlightedText = false;
    bool m_hasPositive = false;
    bool m_hasNeutral = false;
    bool m_hasNegative = false;

    QColor m_bg;
    QColor m_altBg;
    QColor m_text;
    QColor m_disabledText;
    QColor m_highlight;
    QColor m_highlightedText;
    QColor m_positive;
    QColor m_neutral;
    QColor m_negative;
};

class KirigamiTheme : public QObject {
    Q_OBJECT
public:
    static KirigamiThemeAttached* qmlAttachedProperties(QObject* object);
};

QML_DECLARE_TYPEINFO(KirigamiTheme, QML_HAS_ATTACHED_PROPERTIES)

/// Attached object providing `Kirigami.FormData.label` and `Kirigami.FormData.isSection`.
class KirigamiFormDataAttached : public QObject {
    Q_OBJECT

    Q_PROPERTY(QString label READ label WRITE setLabel NOTIFY labelChanged)
    Q_PROPERTY(bool isSection READ isSection WRITE setIsSection NOTIFY isSectionChanged)

public:
    explicit KirigamiFormDataAttached(QObject* parent = nullptr);

    QString label() const { return m_label; }
    void setLabel(const QString& label);

    bool isSection() const { return m_isSection; }
    void setIsSection(bool section);

signals:
    void labelChanged();
    void isSectionChanged();

private:
    QString m_label;
    bool m_isSection = false;
};

class KirigamiFormData : public QObject {
    Q_OBJECT
public:
    static KirigamiFormDataAttached* qmlAttachedProperties(QObject* object);
};

QML_DECLARE_TYPEINFO(KirigamiFormData, QML_HAS_ATTACHED_PROPERTIES)

/// Icon sizes exposed as `Kirigami.Units.iconSizes.*`.
class KirigamiIconSizes : public QObject {
    Q_OBJECT
    Q_PROPERTY(int small READ small CONSTANT)
    Q_PROPERTY(int smallMedium READ smallMedium CONSTANT)
    Q_PROPERTY(int medium READ medium CONSTANT)
    Q_PROPERTY(int large READ large CONSTANT)
    Q_PROPERTY(int huge READ huge CONSTANT)
public:
    explicit KirigamiIconSizes(QObject* parent = nullptr) : QObject(parent) {}
    int small() const { return 16; }
    int smallMedium() const { return 22; }
    int medium() const { return 32; }
    int large() const { return 48; }
    int huge() const { return 64; }
};

/// Singleton providing `Kirigami.Units.*` spacing, gridUnit, iconSizes, and internal helpers.
class KirigamiUnits : public QObject {
    Q_OBJECT
    Q_PROPERTY(int smallSpacing READ smallSpacing CONSTANT)
    Q_PROPERTY(int largeSpacing READ largeSpacing CONSTANT)
    Q_PROPERTY(int gridUnit READ gridUnit CONSTANT)
    Q_PROPERTY(QObject* iconSizes READ iconSizes CONSTANT)

public:
    explicit KirigamiUnits(QObject* parent = nullptr);

    int smallSpacing() const { return 4; }
    int largeSpacing() const { return 8; }
    int gridUnit() const { return 18; }
    QObject* iconSizes() const { return m_iconSizes; }

    /// Internal helper used by FormLayout.qml to read Kirigami.FormData attached to a child item.
    Q_INVOKABLE QObject* formDataOf(QObject* target) const;

private:
    KirigamiIconSizes* m_iconSizes;
};

/// Enum holder for `Kirigami.MessageType.*`.
class KirigamiMessageType : public QObject {
    Q_OBJECT
public:
    enum MessageType {
        Information = 0,
        Positive = 1,
        Warning = 2,
        Error = 3
    };
    Q_ENUM(MessageType)
};

/// Enum holder for `Kirigami.ApplicationHeaderStyle.*`.
class KirigamiApplicationHeaderStyle : public QObject {
    Q_OBJECT
public:
    enum Status {
        Auto = 0,
        Breadcrumb = 1,
        Titles = 2,
        ToolBar = 3,
        None = 4
    };
    Q_ENUM(Status)
};

/// Pure Qt6 fallback for `Kirigami.Icon` supporting theme icon names, qrc/file URLs,
/// HiDPI rendering, and automatic monochrome tinting against `Kirigami.Theme.textColor`.
class KirigamiIcon : public QQuickPaintedItem {
    Q_OBJECT
    Q_PROPERTY(QVariant source READ source WRITE setSource NOTIFY sourceChanged)
    Q_PROPERTY(QColor color READ color WRITE setColor NOTIFY colorChanged)
    Q_PROPERTY(bool isMask READ isMask WRITE setIsMask NOTIFY isMaskChanged)

public:
    explicit KirigamiIcon(QQuickItem* parent = nullptr);

    QVariant source() const { return m_source; }
    void setSource(const QVariant& src);

    QColor color() const { return m_color; }
    void setColor(const QColor& c);

    bool isMask() const { return m_isMask; }
    void setIsMask(bool m);

    void paint(QPainter* painter) override;

protected:
    void componentComplete() override;
    void geometryChange(const QRectF& newGeometry, const QRectF& oldGeometry) override;

signals:
    void sourceChanged();
    void colorChanged();
    void isMaskChanged();

private:
    void rebuildImage();

    QVariant m_source;
    QColor m_color;
    bool m_isMask = false;
    mutable QMutex m_imageMutex;
    QImage m_cachedImage;
};

/// Registers the built-in Qt 6 compatibility implementation of `org.kde.kirigami`.
/// Only called at runtime when native Kirigami 6 is not installed in Qt's QML import paths.
void tenebrae_register_kirigami_fallback(QQmlEngine* engine);
