import SwiftUI

enum PanelRoute: String, CaseIterable, Identifiable {
  case paragraph = "段落格式"
  case selection = "选区格式"
  case insert = "插入"
  case slash = "斜杠候选"
  case blocks = "块操作"
  case range = "连续块"
  case table = "正文表格"
  case structure = "表格结构"
  case cellStyle = "单元格样式"
  case timer = "倒计时"
  case reminder = "日期提醒"
  case link = "文字链接"
  case button = "文内按钮"
  case code = "代码块"
  case language = "代码语言"
  case equation = "行内公式"
  case image = "图片属性"
  case crop = "图片裁剪"
  case video = "视频属性"
  case audio = "音频属性"
  case pdf = "PDF 属性"
  case file = "普通附件"
  case emoji = "更换表情"
  case callout = "高亮块"
  case columns = "分栏布局"
  case quote = "引用"
  case divider = "分隔线"
  case subpages = "子页面列表"
  case board = "嵌入画板"
  case database = "嵌入数据表"
  case index = "文内对象索引"
  case attachments = "附件索引"
  case find = "正文查找与替换"
  case tools = "编辑快捷栏"
  var id: Self { self }
  var family: String {
    switch self {
    case .paragraph, .selection, .insert, .slash, .blocks, .range, .tools: "文字与插入"
    case .quote, .divider, .subpages, .board, .database: "共用块操作"
    case .table, .structure, .cellStyle, .callout, .emoji, .columns:
      "结构与容器"
    case .timer, .reminder, .link, .button, .code, .language, .equation: "内文对象"
    case .image, .crop, .video, .audio, .pdf, .file: "图片与附件"
    default: "查找与导航"
    }
  }
  var draft: Bool { [.timer, .link, .button, .crop].contains(self) }
  var contextOnly: Bool { self == .tools }
}
enum SwatchList {
  static let names = [
    "默认", "浅灰", "灰", "棕", "橙", "黄", "绿", "蓝", "紫", "红", "粉", "浅黄", "浅绿", "浅蓝", "浅紫", "无色",
  ]
  static func color(_ v: String) -> Color {
    switch v {
    case "默认": .primary
    case "无色": .clear
    case "灰": .gray
    case "浅灰": .gray.opacity(0.32)
    case "棕": .brown
    case "橙": .orange
    case "黄": .yellow
    case "绿": .green
    case "蓝": .blue
    case "紫": .purple
    case "红": .red
    case "粉": .pink
    case "浅红": .red.opacity(0.32)
    case "浅橙": .orange.opacity(0.32)
    case "中灰": .gray.opacity(0.64)
    case "浅黄": .yellow.opacity(0.38)
    case "浅绿": .green.opacity(0.33)
    case "浅蓝": .blue.opacity(0.32)
    default: .purple.opacity(0.32)
    }
  }
}

extension PanelRoute {
  var indexSymbol: String {
    switch self {
    case .table, .database: "tablecells"
    case .timer: "timer"
    case .reminder: "calendar"
    case .link: "link"
    case .button: "rectangle.and.hand.point.up.left"
    case .image: "photo"
    case .video: "film"
    case .pdf: "doc.richtext"
    case .file: "doc"
    case .audio: "waveform"
    case .code: "curlybraces"
    case .equation: "function"
    case .callout: "lightbulb"
    case .columns: "rectangle.split.2x1"
    case .quote: "text.quote"
    case .divider: "minus"
    case .subpages: "list.bullet.rectangle"
    case .board: "scribble.variable"
    default: "paragraphsign"
    }
  }
}
