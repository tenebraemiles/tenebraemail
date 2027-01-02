#include "rich_text_handler.h"

#include <QFont>
#include <QTextBlockFormat>
#include <QTextCharFormat>
#include <QTextListFormat>
#include <QUrl>

RichTextHandler::RichTextHandler(QObject* parent) : QObject(parent) {}

void RichTextHandler::setDocument(QQuickTextDocument* doc) {
    if (m_document == doc) {
        return;
    }
    m_document = doc;
    emit documentChanged();
    emit formatChanged();
}

void RichTextHandler::setCursorPosition(int pos) {
    if (m_cursorPosition == pos) {
        return;
    }
    m_cursorPosition = pos;
    emit cursorPositionChanged();
    emit formatChanged();
}

void RichTextHandler::setSelectionStart(int pos) {
    if (m_selectionStart == pos) {
        return;
    }
    m_selectionStart = pos;
    emit selectionStartChanged();
}

void RichTextHandler::setSelectionEnd(int pos) {
    if (m_selectionEnd == pos) {
        return;
    }
    m_selectionEnd = pos;
    emit selectionEndChanged();
    emit formatChanged();
}

QTextDocument* RichTextHandler::textDocument() const {
    return m_document ? m_document->textDocument() : nullptr;
}

QTextCursor RichTextHandler::activeCursor() const {
    QTextDocument* doc = textDocument();
    if (!doc) {
        return QTextCursor();
    }
    const int maxPos = qMax(0, doc->characterCount() - 1);
    QTextCursor cursor(doc);
    if (m_selectionStart != m_selectionEnd) {
        cursor.setPosition(qBound(0, m_selectionStart, maxPos));
        cursor.setPosition(qBound(0, m_selectionEnd, maxPos), QTextCursor::KeepAnchor);
    } else {
        cursor.setPosition(qBound(0, m_cursorPosition, maxPos));
    }
    return cursor;
}

void RichTextHandler::mergeCharFormat(const QTextCharFormat& fmt) {
    QTextCursor cursor = activeCursor();
    if (cursor.isNull()) {
        return;
    }
    if (!cursor.hasSelection()) {
        cursor.select(QTextCursor::WordUnderCursor);
    }
    cursor.mergeCharFormat(fmt);
    emit formatChanged();
}

bool RichTextHandler::bold() const {
    QTextCursor c = activeCursor();
    return !c.isNull() && c.charFormat().fontWeight() >= QFont::Bold;
}

bool RichTextHandler::italic() const {
    QTextCursor c = activeCursor();
    return !c.isNull() && c.charFormat().fontItalic();
}

bool RichTextHandler::underline() const {
    QTextCursor c = activeCursor();
    return !c.isNull() && c.charFormat().fontUnderline();
}

bool RichTextHandler::strikeOut() const {
    QTextCursor c = activeCursor();
    return !c.isNull() && c.charFormat().fontStrikeOut();
}

QString RichTextHandler::fontFamily() const {
    QTextCursor c = activeCursor();
    if (c.isNull()) {
        return QStringLiteral("Sans Serif");
    }
    const QString fam = c.charFormat().font().family();
    return fam.isEmpty() ? QStringLiteral("Sans Serif") : fam;
}

int RichTextHandler::fontSize() const {
    QTextCursor c = activeCursor();
    if (c.isNull()) {
        return 11;
    }
    const qreal pts = c.charFormat().fontPointSize();
    return pts > 0 ? qRound(pts) : 11;
}

QColor RichTextHandler::textColor() const {
    QTextCursor c = activeCursor();
    if (c.isNull()) {
        return QColor(Qt::black);
    }
    return c.charFormat().foreground().color();
}

void RichTextHandler::toggleBold() {
    QTextCharFormat fmt;
    fmt.setFontWeight(bold() ? QFont::Normal : QFont::Bold);
    mergeCharFormat(fmt);
}

void RichTextHandler::toggleItalic() {
    QTextCharFormat fmt;
    fmt.setFontItalic(!italic());
    mergeCharFormat(fmt);
}

void RichTextHandler::toggleUnderline() {
    QTextCharFormat fmt;
    fmt.setFontUnderline(!underline());
    mergeCharFormat(fmt);
}

void RichTextHandler::toggleStrikeOut() {
    QTextCharFormat fmt;
    fmt.setFontStrikeOut(!strikeOut());
    mergeCharFormat(fmt);
}

void RichTextHandler::setFontFamily(const QString& family) {
    QTextCharFormat fmt;
    fmt.setFontFamilies({family});
    mergeCharFormat(fmt);
}

void RichTextHandler::setFontSize(int size) {
    if (size < 6 || size > 72) {
        return;
    }
    QTextCharFormat fmt;
    fmt.setFontPointSize(size);
    mergeCharFormat(fmt);
}

void RichTextHandler::setTextColor(const QColor& color) {
    QTextCharFormat fmt;
    fmt.setForeground(color);
    mergeCharFormat(fmt);
}

void RichTextHandler::setHighlightColor(const QColor& color) {
    QTextCharFormat fmt;
    if (color.alpha() == 0) {
        fmt.clearBackground();
    } else {
        fmt.setBackground(color);
    }
    mergeCharFormat(fmt);
}

void RichTextHandler::setAlignment(int qtAlignment) {
    QTextCursor cursor = activeCursor();
    if (cursor.isNull()) {
        return;
    }
    QTextBlockFormat bfmt;
    bfmt.setAlignment(static_cast<Qt::Alignment>(qtAlignment));
    cursor.mergeBlockFormat(bfmt);
    emit formatChanged();
}

void RichTextHandler::insertBulletList() {
    QTextCursor cursor = activeCursor();
    if (cursor.isNull()) {
        return;
    }
    QTextListFormat lfmt;
    lfmt.setStyle(QTextListFormat::ListDisc);
    cursor.createList(lfmt);
}

void RichTextHandler::insertNumberedList() {
    QTextCursor cursor = activeCursor();
    if (cursor.isNull()) {
        return;
    }
    QTextListFormat lfmt;
    lfmt.setStyle(QTextListFormat::ListDecimal);
    cursor.createList(lfmt);
}

void RichTextHandler::insertBlockquote() {
    QTextCursor cursor = activeCursor();
    if (cursor.isNull()) {
        return;
    }
    QTextBlockFormat bfmt = cursor.blockFormat();
    bfmt.setLeftMargin(bfmt.leftMargin() > 0 ? 0 : 20);
    cursor.setBlockFormat(bfmt);
    QTextCharFormat cfmt;
    cfmt.setFontItalic(true);
    cursor.mergeCharFormat(cfmt);
}

void RichTextHandler::insertLink(const QString& url, const QString& label) {
    QTextCursor cursor = activeCursor();
    const QString trimmed = url.trimmed();
    if (cursor.isNull() || trimmed.isEmpty()) {
        return;
    }
    QUrl parsed = QUrl(trimmed);
    if (parsed.scheme().isEmpty()) {
        parsed = QUrl(QStringLiteral("https://") + trimmed);
    }
    const QString scheme = parsed.scheme().toLower();
    if (!parsed.isValid()
        || (scheme != QLatin1String("http")
            && scheme != QLatin1String("https")
            && scheme != QLatin1String("mailto"))) {
        return;
    }
    const QString safeUrl = QString::fromUtf8(parsed.toEncoded()).toHtmlEscaped();
    const QString text = label.trimmed().isEmpty() ? trimmed.toHtmlEscaped() : label.trimmed().toHtmlEscaped();
    cursor.insertHtml(QStringLiteral("<a href=\"%1\">%2</a> ").arg(safeUrl, text));
}

void RichTextHandler::insertHorizontalRule() {
    QTextCursor cursor = activeCursor();
    if (cursor.isNull()) {
        return;
    }
    cursor.insertHtml(QStringLiteral("<hr><p></p>"));
}

void RichTextHandler::insertInlineCode() {
    QTextCharFormat fmt;
    fmt.setFontFamilies({QStringLiteral("Monospace")});
    fmt.setBackground(QColor(QStringLiteral("#22888888")));
    mergeCharFormat(fmt);
}

void RichTextHandler::clearFormatting() {
    QTextCursor cursor = activeCursor();
    if (cursor.isNull()) {
        return;
    }
    if (!cursor.hasSelection()) {
        cursor.select(QTextCursor::WordUnderCursor);
    }
    cursor.setCharFormat(QTextCharFormat());
    emit formatChanged();
}

void RichTextHandler::insertHtmlAtCursor(const QString& html) {
    QTextCursor cursor = activeCursor();
    if (cursor.isNull()) {
        return;
    }
    cursor.insertHtml(html);
}

QString RichTextHandler::getHtml() const {
    QTextDocument* doc = textDocument();
    return doc ? doc->toHtml() : QString();
}

QString RichTextHandler::getPlainText() const {
    QTextDocument* doc = textDocument();
    return doc ? doc->toPlainText() : QString();
}

void RichTextHandler::setHtmlContent(const QString& html) {
    if (QTextDocument* doc = textDocument()) {
        doc->setHtml(html);
        doc->clearUndoRedoStacks();
        doc->setModified(false);
    }
}

void RichTextHandler::setPlainContent(const QString& text) {
    if (QTextDocument* doc = textDocument()) {
        doc->setPlainText(text);
        doc->clearUndoRedoStacks();
        doc->setModified(false);
    }
}

void RichTextHandler::undo() {
    if (QTextDocument* doc = textDocument()) {
        doc->undo();
    }
}

void RichTextHandler::redo() {
    if (QTextDocument* doc = textDocument()) {
        doc->redo();
    }
}
