import QtQuick
import QtWebEngine

Item {
    id: root
    property var controller: null
    property string messageId: ""
    property string htmlContent: ""
    property color bodyBg: "#ffffff"
    property color bodyText: "#1b1e20"
    property color linkColor: "#3daee9"
    property bool darkCanvas: false
    property bool allowRemoteImages: false

    function colorCss(c) {
        return "rgb(" + Math.round(c.r * 255) + "," + Math.round(c.g * 255) + "," + Math.round(c.b * 255) + ")"
    }

    function openSafeUrl(rawUrl) {
        var s = rawUrl ? rawUrl.toString() : ""
        if (s.length === 0) return
        if (root.controller) {
            root.controller.openExternalUrl(s)
        } else if (/^(https?|mailto):/i.test(s)) {
            Qt.openUrlExternally(s)
        }
    }

    function buildDocument() {
        var bg = colorCss(bodyBg)
        var fg = colorCss(bodyText)
        var lnk = colorCss(linkColor)
        var csp = allowRemoteImages
            ? "default-src 'none'; img-src https: http: data: cid:; style-src 'unsafe-inline'; font-src data:;"
            : "default-src 'none'; img-src data: cid:; style-src 'unsafe-inline'; font-src data:;"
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
            + "<meta http-equiv=\"Content-Security-Policy\" content=\"" + csp + "\">"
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

    function fastHash(str) {
        var h = 2166136261
        for (var i = 0; i < str.length; i++) {
            h ^= str.charCodeAt(i)
            h = Math.imul(h, 16777619)
        }
        return (h >>> 0).toString(16)
    }

    property string _lastLoadedKey: ""

    function applyDocument(force) {
        if (!htmlContent || htmlContent.length === 0) {
            if (_lastLoadedKey !== "__empty__") {
                _lastLoadedKey = "__empty__"
                webView.loadHtml("", "about:blank")
            }
            return
        }
        var key = messageId + "|" + htmlContent.length + "|" + fastHash(htmlContent)
            + "|" + colorCss(bodyBg) + "|" + colorCss(bodyText) + "|" + colorCss(linkColor)
            + "|" + (darkCanvas ? "1" : "0") + "|" + (allowRemoteImages ? "1" : "0")
        if (!force && key === _lastLoadedKey) {
            return
        }
        _lastLoadedKey = key
        webView.loadHtml(root.buildDocument(), "about:blank")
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

    onMessageIdChanged: scheduleReload()
    onHtmlContentChanged: scheduleReload()
    onBodyBgChanged: scheduleReload()
    onBodyTextChanged: scheduleReload()
    onLinkColorChanged: scheduleReload()
    onDarkCanvasChanged: scheduleReload()
    onAllowRemoteImagesChanged: scheduleReload()
    Component.onCompleted: {
        if (htmlContent && htmlContent.length > 0) {
            root.applyDocument(true)
        }
    }

    // Off-the-record memory-bounded profile: zero disk cache/cookies for decrypted emails
    WebEngineProfile {
        id: mailViewerProfile
        offTheRecord: true
        httpCacheType: WebEngineProfile.MemoryHttpCache
        httpCacheMaximumSize: 16 * 1024 * 1024
        persistentCookiesPolicy: WebEngineProfile.NoPersistentCookies
        spellCheckEnabled: false
    }

    WebEngineView {
        id: webView
        anchors.fill: parent
        profile: mailViewerProfile
        backgroundColor: root.bodyBg

        // Hardened sandboxed email viewer: NO JS, NO plugins, NO localStorage, NO file access
        settings.javascriptEnabled: false
        settings.pluginsEnabled: false
        settings.localStorageEnabled: false
        settings.localContentCanAccessFileUrls: false
        settings.localContentCanAccessRemoteUrls: root.allowRemoteImages
        settings.autoLoadImages: true

        onNavigationRequested: function(request) {
            if (request.navigationType === WebEngineNavigationRequest.LinkClickedNavigation) {
                request.action = WebEngineNavigationRequest.IgnoreRequest
                root.openSafeUrl(request.url)
                return
            }
            var targetUrl = request.url ? request.url.toString() : ""
            if (targetUrl !== "about:blank" && targetUrl.indexOf("data:text/html") !== 0) {
                request.action = WebEngineNavigationRequest.IgnoreRequest
            }
        }

        onNewWindowRequested: function(request) {
            root.openSafeUrl(request.requestedUrl)
        }
    }
}
