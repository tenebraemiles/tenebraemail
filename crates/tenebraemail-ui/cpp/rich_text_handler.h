#pragma once

#include <QColor>
#include <QObject>
#include <QPointer>
#include <QQuickTextDocument>
#include <QString>
#include <QTextCursor>
#include <QTextDocument>

/// C++ QTextDocument / QTextCursor bridge enabling full desktop-grade rich text editing
/// inside a QML TextArea (Bold, Italic, Underline, Strikethrough, Font, Size, Colors,
/// Alignment, Lists, Blockquotes, Links, Inline Code, Horizontal Rule, Clear Formatting).
class RichTextHandler : public QObject {
    Q_OBJECT

    Q_PROPERTY(QQuickTextDocument* document READ document WRITE setDocument NOTIFY documentChanged)
    Q_PROPERTY(int cursorPosition READ cursorPosition WRITE setCursorPosition NOTIFY cursorPositionChanged)
    Q_PROPERTY(int selectionStart READ selectionStart WRITE setSelectionStart NOTIFY selectionStartChanged)
    Q_PROPERTY(int selectionEnd READ selectionEnd WRITE setSelectionEnd NOTIFY selectionEndChanged)

    Q_PROPERTY(bool bold READ bold NOTIFY formatChanged)
    Q_PROPERTY(bool italic READ italic NOTIFY formatChanged)
    Q_PROPERTY(bool underline READ underline NOTIFY formatChanged)
    Q_PROPERTY(bool strikeOut READ strikeOut NOTIFY formatChanged)
    Q_PROPERTY(QString fontFamily READ fontFamily NOTIFY formatChanged)
    Q_PROPERTY(int fontSize READ fontSize NOTIFY formatChanged)
    Q_PROPERTY(QColor textColor READ textColor NOTIFY formatChanged)

public:
    explicit RichTextHandler(QObject* parent = nullptr);

    QQuickTextDocument* document() const { return m_document; }
    void setDocument(QQuickTextDocument* doc);

    int cursorPosition() const { return m_cursorPosition; }
    void setCursorPosition(int pos);

    int selectionStart() const { return m_selectionStart; }
    void setSelectionStart(int pos);

    int selectionEnd() const { return m_selectionEnd; }
    void setSelectionEnd(int pos);

    bool bold() const;
    bool italic() const;
    bool underline() const;
    bool strikeOut() const;
    QString fontFamily() const;
    int fontSize() const;
    QColor textColor() const;

    Q_INVOKABLE void toggleBold();
    Q_INVOKABLE void toggleItalic();
    Q_INVOKABLE void toggleUnderline();
    Q_INVOKABLE void toggleStrikeOut();
    Q_INVOKABLE void setFontFamily(const QString& family);
    Q_INVOKABLE void setFontSize(int size);
    Q_INVOKABLE void setTextColor(const QColor& color);
    Q_INVOKABLE void setHighlightColor(const QColor& color);
    Q_INVOKABLE void setAlignment(int qtAlignment);
    Q_INVOKABLE void insertBulletList();
    Q_INVOKABLE void insertNumberedList();
    Q_INVOKABLE void insertBlockquote();
    Q_INVOKABLE void insertLink(const QString& url, const QString& label);
    Q_INVOKABLE void insertHorizontalRule();
    Q_INVOKABLE void insertInlineCode();
    Q_INVOKABLE void clearFormatting();
    Q_INVOKABLE void insertHtmlAtCursor(const QString& html);
    Q_INVOKABLE QString getHtml() const;
    Q_INVOKABLE QString getPlainText() const;
    Q_INVOKABLE void setHtmlContent(const QString& html);
    Q_INVOKABLE void setPlainContent(const QString& text);
    Q_INVOKABLE void undo();
    Q_INVOKABLE void redo();

signals:
    void documentChanged();
    void cursorPositionChanged();
    void selectionStartChanged();
    void selectionEndChanged();
    void formatChanged();

private:
    QTextDocument* textDocument() const;
    QTextCursor activeCursor() const;
    void mergeCharFormat(const QTextCharFormat& fmt);

    QPointer<QQuickTextDocument> m_document;
    int m_cursorPosition = 0;
    int m_selectionStart = 0;
    int m_selectionEnd = 0;
};
