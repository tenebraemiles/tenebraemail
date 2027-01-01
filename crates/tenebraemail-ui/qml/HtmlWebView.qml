import QtQuick
import QtWebEngine

Item {
    id: root
    property string htmlContent: ""
    property color bodyBg: "#ffffff"
    property color bodyText: "#1b1e20"
    property color linkColor: "#3daee9"
    property bool darkCanvas: false

    function colorHex(c) {
        return c.toString()
    }

    function buildDocument() {
        var bg = colorHex(bodyBg)
        var fg = colorHex(bodyText)
        var lnk = colorHex(linkColor)
        var themeCss = darkCanvas
            ? "html, body { color-scheme: dark; background: " + bg + " !important; background-color: " + bg + " !important; color: " + fg + " !important; }\n"
              + "body, div, section, article, main, header, footer, center, table, tbody, thead, tfoot, tr, td, th, p, span, li, ul, ol, blockquote, h1, h2, h3, h4, h5, h6, font, strong, b, em, i, small {"
              + "  background: transparent !important; background-color: transparent !important; color: " + fg + " !important; border-color: #3a3f4b !important; }\n"
              + "[bgcolor] { background: transparent !important; background-color: transparent !important; }\n"
              + "a, a * { color: " + lnk + " !important; }\n"
              + "pre, code { background-color: rgba(255,255,255,0.08) !important; border-radius: 4px; }\n"
            : "html, body { color-scheme: light; background: " + bg + " !important; background-color: " + bg + " !important; color: " + fg + " !important; }\n"
              + "a { color: " + lnk + "; }\n"

        return "<!doctype html><html><head><meta charset=\"utf-8\">"
            + "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">"
            + "<style>"
            + "html, body { margin: 0; padding: 16px 20px; font-family: system-ui, -apple-system, 'Noto Sans', sans-serif; "
            + "font-size: 14px; line-height: 1.55; word-wrap: break-word; overflow-wrap: anywhere; }\n"
            + "img { max-width: 100%; height: auto; }\n"
            + "table { max-width: 100%; border-collapse: collapse; }\n"
            + "blockquote { border-left: 3px solid " + lnk + "; margin: 8px 0; padding: 4px 12px; opacity: 0.9; }\n"
            + "pre { overflow-x: auto; padding: 10px; }\n"
            + themeCss
            + "</style></head><body>"
            + (htmlContent || "")
            + "</body></html>"
    }

    property string _lastLoadedDoc: ""

    function applyDocument(force) {
        var doc = root.buildDocument()
        if (!force && doc === _lastLoadedDoc) {
            return
        }
        _lastLoadedDoc = doc
        webView.loadHtml(doc, "about:blank")
    }

    function scheduleReload() {
        reloadTimer.restart()
    }

    Timer {
        id: reloadTimer
        interval: 40
        repeat: false
        onTriggered: root.applyDocument(false)
    }

    onHtmlContentChanged: scheduleReload()
    onBodyBgChanged: scheduleReload()
    onBodyTextChanged: scheduleReload()
    onLinkColorChanged: scheduleReload()
    onDarkCanvasChanged: scheduleReload()
    Component.onCompleted: {
        if (htmlContent && htmlContent.length > 0) {
            root.applyDocument(true)
        }
    }

    WebEngineView {
        id: webView
        anchors.fill: parent
        backgroundColor: root.bodyBg

        // Hardened sandboxed email viewer: NO JS, NO plugins, NO localStorage, NO file access
        settings.javascriptEnabled: false
        settings.pluginsEnabled: false
        settings.localStorageEnabled: false
        settings.localContentCanAccessFileUrls: false
        settings.localContentCanAccessRemoteUrls: true
        settings.autoLoadImages: true

        onNavigationRequested: function(request) {
            if (request.navigationType === WebEngineNavigationRequest.LinkClickedNavigation) {
                request.action = WebEngineNavigationRequest.IgnoreRequest
                Qt.openUrlExternally(request.url)
            }
        }

        onNewWindowRequested: function(request) {
            Qt.openUrlExternally(request.requestedUrl)
        }
    }
}
