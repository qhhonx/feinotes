import SwiftUI
import UniformTypeIdentifiers

/// A projection of the selected document object. The editor owns document state and history.
struct PanelValues {
  var heading = "", list = "", alignment = "", indent = 0, marks: Set<String> = []
  var ink = "默认", fill = "无色", border = "默认", lastInk = "", lastFill = "", scope = "格"
  var name = "", url = "", mode = "", time = 0, date = Date(), color = Color.clear
  var notify = false, allDay = false, lead = "", action = "", language = "", wrap = false,
    fold = false
  var source = "", view = "", width = 0.0, height = 0.0, description = "", emoji = ""
  var crop = CGRect(x: 0, y: 0, width: 1, height: 1)
}

@MainActor final class PanelConnection: ObservableObject {
  typealias Menu = FeiEditorControls.Request
  typealias Action = Menu.Section.Action
  typealias ObjectRequest = FeiObjectForm.Request
  typealias Field = ObjectRequest.Field
  @Published var route: PanelRoute = .paragraph
  @Published var v = PanelValues()
  @Published var query = ""
  @Published var error: String?
  var menu: Menu?
  var object: ObjectRequest?
  @Published var canUndo = false
  var allowRemoveLink = false
  var canSave = true, editableLinkText = true
  var previousPage = false
  var subtitle: String?
  var photo: UIImage?
  var photoPath: String?
  @Published var attachmentsOnly = false
  var preview: (Action) -> Void = { _ in }
  var perform: (Action) -> Void = { _ in }
  var edit: (String, String) -> Void = { _, _ in }
  var objectAction: (String, String) -> Void = { _, _ in }
  var chooseEmoji: (String) -> Void = { _ in }
  var go: (PanelRoute) -> Void = { _ in }
  var back: () -> Void = {}, close: () -> Void = {}, save: () -> Void = {}, undo: () -> Void = {},
    resume: () -> Void = {}
  var height: (CGFloat) -> Void = { _ in }
  var widthChanged: (Int, Bool) -> Void = { _, _ in }
  @Published var palette: String?
  var paletteChanged: (String?) -> Void = { _ in }
  var viewportHeight: CGFloat = 600
  var actions: [Action] {
    guard let menu else { return [] }
    return menu.sections.filter {
      $0.hidden != true || $0.key.map(menu.reachablePages.contains) == true
    }.flatMap(\.actions) + (menu.toolbar ?? [])
  }
  func action(_ key: String) -> Action? {
    if menu?.panelNamespace == "block" {
      let types = [
        "text": "正文", "bullet": "无序列表", "ordered": "有序列表", "todo": "任务", "dash": "短划线列表",
        "heading1": "一级标题", "heading2": "二级标题", "heading3": "三级标题", "heading4": "四级标题",
        "heading5": "五级标题", "quote": "引用", "code": "代码块", "callout": "高亮块",
      ]
      let target =
        key.hasPrefix("align-")
        ? String(key.dropFirst(6))
        : types[key].map { "turn:" + $0 }
          ?? (key.hasPrefix("heading") ? "turn:标题 " + String(key.dropFirst(7)) : key)
      return actions.first { $0.key == target }
    }
    if menu?.panelNamespace == "insert", let item = actions.first(where: { $0.panel_kind == key }) {
      return item
    }
    let actual =
      menu?.panelNamespace == "table" && [.paragraph, .cellStyle].contains(route)
      ? "format:" + key : key
    return actions.first { $0.key == actual } ?? actions.first { $0.key == key }
  }
  func indexRoute(_ item: Action) -> PanelRoute? {
    let kind = item.panel_kind ?? item.key.components(separatedBy: ":").first ?? ""
    return [
      "image": .image, "video": .video, "audio": .audio, "pdf": .pdf, "file": .file,
      "file-preview": .file, "code": .code, "equation": .equation, "button": .button,
      "reminder": .reminder, "countdown": .timer, "board": .board, "quote": .quote,
      "divider": .divider, "database": .database, "subpages": .subpages, "callout": .callout,
      "columns": .columns, "table": .table,
    ][kind]
  }
  func run(_ key: String) { if let a = action(key), a.enabled { perform(a) } }
  func field(_ key: String) -> Field? { object?.fields.first { $0.key == key } }
  func value(_ key: String) -> String { field(key)?.value ?? "" }
  func swatch(_ f: Field.Option) -> Color? {
    guard let a = f.swatch, a.count == 4 else { return nil }
    return Color(
      .sRGB, red: Double(a[0]), green: Double(a[1]), blue: Double(a[2]), opacity: Double(a[3]))
  }
  static let headingKeys = ["正文": "text", "引用": "quote", "高亮块": "callout", "代码块": "code"]
    .merging(Dictionary(uniqueKeysWithValues: (1...9).map { ("标题 \($0)", "heading\($0)") })) {
      a, _ in a
    }
  static let listKeys = ["无序": "bullet", "编号": "ordered", "待办": "todo", "短横线": "dash"]
  static let alignKeys = ["左": "left", "中": "center", "右": "right"]
  static let inkKeys = [
    "默认": "none", "无色": "none", "灰": "gray", "红": "red", "橙": "orange", "黄": "yellow", "绿": "green",
    "蓝": "blue", "紫": "purple", "浅灰": "light-gray", "中灰": "medium-gray", "浅红": "light-red",
    "浅橙": "light-orange", "浅黄": "light-yellow", "浅绿": "light-green", "浅蓝": "light-blue",
    "浅紫": "light-purple",
  ]
  static let markerKeys = [
    "bold": "bold", "italic": "italic", "underline": "underline", "strikethrough": "strike",
    "chevron.left.forwardslash.chevron.right": "inline-code",
  ]
  func paletteKey(_ name: String) -> String {
    switch menu?.panelNamespace {
    case "layout": return name == "字色" ? "ink" : name == "边框" ? "stroke" : "fill"
    case "block": return "colors"
    case "table" where route == .cellStyle && name == "底色": return "cell-colors"
    default: return name == "字色" ? "text-colors" : "text-highlights"
    }
  }
  static let paletteTitles = [
    "ink": "字色", "stroke": "边框", "fill": "底色", "colors": "底色", "cell-colors": "底色",
    "text-colors": "字色", "text-highlights": "底色",
  ]
  func colorKey(_ key: WritableKeyPath<PanelValues, String>, _ name: String) -> String {
    var token = Self.inkKeys[name] ?? name
    let ns = menu?.panelNamespace
    if ns == "block" { return "block-color:" + token }
    if ns == "layout" && key == \.fill
      && ["red", "orange", "yellow", "green", "blue", "purple"].contains(token)
    {
      token = "medium-" + token
    }
    if ns == "layout" {
      return (key == \.border ? "stroke:" : key == \.ink ? "ink:" : "fill:") + token
    }
    if route == .cellStyle && key == \.fill { return "background-color:" + token }
    return (key == \.ink ? "text-color:" : "highlight:") + token
  }
  func refreshMenu(_ request: Menu, route: PanelRoute) {
    self.menu = request
    self.route = route
    subtitle = request.context.isEmpty ? nil : request.context
    var next = v
    func selected(_ key: String) -> Bool { action(key)?.checked == true }
    next.heading = Self.headingKeys.first(where: { selected($0.value) })?.key ?? ""
    next.list = Self.listKeys.first(where: { selected($0.value) })?.key ?? ""
    next.alignment = Self.alignKeys.first(where: { selected("align-" + $0.value) })?.key ?? ""
    next.scope =
      [("行", "select-row"), ("列", "select-column"), ("整表", "select-table")].first(where: {
        selected($0.1)
      })?.0 ?? "格"
    next.marks = []
    for (symbol, key) in Self.markerKeys {
      if selected(key) { next.marks.insert(symbol) }
      if action(key)?.mixed == true { next.marks.insert("mixed:" + symbol) }
    }
    for key in [\PanelValues.ink, \.fill, \.border] {
      let names = Self.inkKeys.keys.sorted()
      next[keyPath: key] =
        names.first { $0 != "无色" && $0 != "默认" && selected(colorKey(key, $0)) }
        ?? (key == \.fill ? "无色" : "默认")
    }
    v = next
  }
  func refreshObject(_ req: ObjectRequest, language: Bool = false) {
    object = req
    let kind: PanelRoute
    switch req.kind {
    case "countdown": kind = .timer
    case "image-crop": kind = .crop
    case "image": kind = .image
    case "reminder": kind = .reminder
    case "code": kind = language ? .language : .code
    case "button": kind = .button
    case "file-preview":
      let type = UTType(filenameExtension: ((req.file_name ?? "") as NSString).pathExtension)
      kind =
        type?.conforms(to: .movie) == true
        ? .video
        : type?.conforms(to: .audio) == true
          ? .audio : type?.conforms(to: .pdf) == true ? .pdf : .file
    default: kind = .equation
    }
    route = kind
    error = req.error
    previousPage = language
    var n = v
    n.name = value(kind == .button ? "text" : "caption")
    n.url = value("url")
    n.source = value("source")
    n.description = value("caption")
    n.action = field("action")?.options?.first { $0.value == value("action") }?.title ?? ""
    n.mode = value("mode") == "date" ? "日期" : "时长"
    n.notify = value("notify") == "true"
    n.allDay = value("whole") == "true"
    n.time = zip(["days", "hours", "minutes", "seconds"], [86400, 3600, 60, 1]).reduce(0) {
      $0 + (Int(value($1.0)) ?? 0) * $1.1
    }
    if let ms = Double(value(kind == .timer ? "end" : "when")) {
      n.date = Date(timeIntervalSince1970: ms / 1000)
    }
    n.lead = field("advance")?.options?.first(where: { $0.value == value("advance") })?.title ?? ""
    n.language = field("language")?.value_title ?? value("language")
    n.wrap = value("wrap") == "true"
    n.fold = value("folded") == "true"
    n.width = Double(value("width")) ?? 0
    n.height = Double(value("height")) ?? 0
    n.view = ["text": "文本", "card": "卡片", "preview": "预览"][value("view")] ?? ""
    n.alignment = Self.alignKeys.first { $0.value == value("alignment") }?.key ?? ""
    if let option = field("color")?.options?.first(where: { $0.value == value("color") }),
      let c = swatch(option)
    {
      n.color = c
    }
    if let s = field("color")?.swatch, s.count == 4 {
      n.color = Color(
        .sRGB, red: Double(s[0]), green: Double(s[1]), blue: Double(s[2]), opacity: Double(s[3]))
    }
    if let f = field("crop"), let rect = f.rect, rect.count == 4 {
      n.crop = CGRect(x: rect[0], y: rect[1], width: rect[2] - rect[0], height: rect[3] - rect[1])
      if photoPath != f.path {
        photoPath = f.path
        photo = f.path.flatMap { UIImage(contentsOfFile: $0) }
      }
    }
    v = n
  }
}

extension FeiEditorControls.Request {
  typealias Action = Section.Action
  var panelNamespace: String { namespace ?? "table" }
  var rootSections: [Section] { sections.filter { $0.hidden != true } }

  // Hidden sections are command payloads. Only a currently offered submenu can expose them.
  var reachablePages: Set<String> {
    var seen = Set<String>()
    var pending = (rootSections.flatMap(\.actions) + (toolbar ?? [])).filter(\.enabled).compactMap(
      \.submenu)
    while let page = pending.popLast() {
      guard seen.insert(page).inserted, let group = sections.first(where: { $0.key == page }) else {
        continue
      }
      pending += group.actions.filter(\.enabled).compactMap(\.submenu)
    }
    return seen
  }

  func panelSection(_ page: String) -> Section? {
    guard reachablePages.contains(page) else { return nil }
    return sections.first { $0.key == page && !$0.actions.isEmpty }
  }

  func supportsPanelPage(_ page: String) -> Bool {
    if page == "emoji" { return panelNamespace == "layout" && rootSections.flatMap(\.actions).contains { $0.key == "callout-emoji" && $0.enabled } }
    if ["structure", "cell-style"].contains(page) {
      return panelNamespace == "table" && !rootSections.isEmpty
    }
    return panelSection(page) != nil
  }

  func parentPage(of page: String) -> String? {
    sections.first {
      $0.hidden == true && $0.actions.contains { $0.submenu == page }
        && reachablePages.contains($0.key ?? "")
    }?.key
  }
}
