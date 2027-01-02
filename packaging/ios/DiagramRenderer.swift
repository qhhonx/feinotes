import CoreText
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

// Use the same Core Text line for measurement and the local display path.
// Core Text supplies each run's actual fallback font, including CJK glyphs.
@_cdecl("fei_mermaid_line")
func feiMermaidLine(_ text: UnsafePointer<CChar>, _ size: Double, _ flags: UInt8,
                    _ budget: Int, _ context: UnsafeMutableRawPointer?,
                    _ receive: @convention(c) (UnsafeMutableRawPointer, UnsafePointer<CChar>) -> Void) -> Double {
    let base = CTFontCreateWithName((flags & 4 == 0 ? "HelveticaNeue" : "Menlo-Regular") as CFString, size, nil)
    var traits: CTFontSymbolicTraits = []
    if flags & 1 != 0 { traits.insert(.boldTrait) }
    if flags & 2 != 0 { traits.insert(.italicTrait) }
    let font = traits.isEmpty ? base : CTFontCreateCopyWithSymbolicTraits(base, size, nil, traits, traits) ?? base
    let attributed = NSAttributedString(string: String(cString: text), attributes: [.font: font])
    let line = CTLineCreateWithAttributedString(attributed)
    let width = CTLineGetTypographicBounds(line, nil, nil, nil)
    guard let context else { return width }
    var path = ""
    guard let runs = CTLineGetGlyphRuns(line) as? [CTRun] else { return .nan }
    for run in runs {
        let attributes = CTRunGetAttributes(run) as NSDictionary
        guard let value = attributes[kCTFontAttributeName], CFGetTypeID(value as CFTypeRef) == CTFontGetTypeID() else { return .nan }
        let actual = value as! CTFont
        let count = CTRunGetGlyphCount(run)
        guard count > 0 else { continue }
        var glyphs = [CGGlyph](repeating: 0, count: count)
        var offsets = [CGPoint](repeating: .zero, count: count)
        CTRunGetGlyphs(run, CFRange(), &glyphs)
        CTRunGetPositions(run, CFRange(), &offsets)
        for (glyph, origin) in zip(glyphs, offsets) {
            guard let outline = CTFontCreatePathForGlyph(actual, glyph, nil) else { continue }
            outline.applyWithBlock { item in
                let points = item.pointee.points
                func point(_ i: Int) -> String {
                    let p = points[i]
                    return " \(Float(origin.x + p.x)) \(Float(-origin.y - p.y))"
                }
                switch item.pointee.type {
                case .moveToPoint: path += "M" + point(0)
                case .addLineToPoint: path += "L" + point(0)
                case .addQuadCurveToPoint: path += "Q" + point(0) + point(1)
                case .addCurveToPoint: path += "C" + point(0) + point(1) + point(2)
                case .closeSubpath: path += "Z"
                @unknown default: break
                }
            }
            if path.utf8.count > budget { return .nan }
        }
    }
    path.withCString { receive(context, $0) }
    return width
}
