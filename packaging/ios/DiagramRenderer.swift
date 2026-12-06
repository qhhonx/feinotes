import WebKit

private final class DiagramMessages: NSObject, WKScriptMessageHandler {
    typealias Receiver = @convention(c) (UnsafePointer<CChar>?) -> Void
    let receive: Receiver
    init(_ receive: @escaping Receiver) { self.receive = receive }
    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.frameInfo.isMainFrame, let value = message.body as? String else { return }
        value.withCString(receive)
    }
}

// GPUI creates, uses and releases the view on the UI thread. It has no visible host.
@MainActor @_cdecl("fei_diagram_open")
func feiDiagramOpen(_ html: UnsafePointer<CChar>, _ callback: @convention(c) (UnsafePointer<CChar>?) -> Void) -> UnsafeMutableRawPointer {
    let configuration = WKWebViewConfiguration()
    configuration.websiteDataStore = .nonPersistent()
    configuration.userContentController.add(DiagramMessages(callback), name: "qmd")
    let web = WKWebView(frame: CGRect(x: 0, y: 0, width: 1200, height: 800), configuration: configuration)
    web.loadHTMLString(String(cString: html), baseURL: nil)
    return Unmanaged.passRetained(web).toOpaque()
}

@MainActor @_cdecl("fei_diagram_run")
func feiDiagramRun(_ handle: UnsafeMutableRawPointer, _ script: UnsafePointer<CChar>) {
    Unmanaged<WKWebView>.fromOpaque(handle).takeUnretainedValue().evaluateJavaScript(String(cString: script))
}

@MainActor @_cdecl("fei_diagram_close")
func feiDiagramClose(_ handle: UnsafeMutableRawPointer) {
    let web = Unmanaged<WKWebView>.fromOpaque(handle).takeRetainedValue()
    web.configuration.userContentController.removeScriptMessageHandler(forName: "qmd")
    web.stopLoading()
}
