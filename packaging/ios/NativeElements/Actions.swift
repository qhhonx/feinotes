import SwiftUI

/// Independent visual and hit geometries for icon and short-text commands.
public struct ElementAction: View {
  public enum Content {
    case icon(String)
    case text, format
    case label(String)
  }
  let title: String
  let content: Content
  let role: ButtonRole?
  let action: () -> Void
  public init(
    _ title: String, _ content: Content, role: ButtonRole? = nil, action: @escaping () -> Void
  ) {
    self.title = title
    self.content = content
    self.role = role
    self.action = action
  }
  public var body: some View {
    ActionTarget(role: role, action: action) {
      Group {
        switch content {
        case .icon(let symbol):
          CommandSymbol(symbol)
        case .format: FormatLetter()
        case .text: Text(title)
        case .label(let symbol): Label(title, systemImage: symbol)
        }
      }.foregroundStyle(role == .destructive ? Color.red : .primary)
        .padding(.horizontal, 4)
    }.accessibilityLabel(title)
  }
}

public enum MarkValue: String, CaseIterable {
  case off = "关"
  case on = "开"
  case mixed = "混合"
}

public struct MarkButton: View {
  let title: String, symbol: String
  @Binding var value: MarkValue
  public init(_ title: String, symbol: String, value: Binding<MarkValue>) {
    self.title = title
    self.symbol = symbol
    _value = value
  }
  public var body: some View {
    Button {
      value = value == .on ? .off : .on
    } label: {
      CommandSymbol(symbol, weight: value == .on ? .semibold : .regular)
        .foregroundStyle(value == .on ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
        .frame(minWidth: 32, minHeight: 32)
        .background {
          if value == .on { MarkFill() }
          if value == .mixed { GroupFill() }
        }
        .frame(minWidth: 44, minHeight: 44).contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityLabel(title).accessibilityValue(value.rawValue)
      .accessibilityAddTraits(value == .on ? .isSelected : [])
  }
}

public struct ChoiceMenu: View {
  let title: String, options: [String]
  @Binding var selected: String
  public init(_ title: String, options: [String], selection: Binding<String>) {
    self.title = title
    self.options = options
    _selected = selection
  }
  public var body: some View {
    ElementMenu(title) {
      Picker(title, selection: $selected) {
        ForEach(options, id: \.self) { Text($0).tag($0) }
      }
    }.accessibilityValue(selected)
  }
}

public enum EndAction: String {
  case back = "返回"
  case close = "关闭"
  case cancel = "取消"
  case commit = "完成"
  var symbol: String {
    switch self {
    case .back: "chevron.backward"
    case .close, .cancel: "xmark"
    case .commit: "checkmark"
    }
  }
  public func button(action: @escaping () -> Void) -> some View {
    ElementAction(rawValue, .icon(symbol), action: action)
  }
}

public struct ElementSymbol: View {
  let name: String
  let accessory: Bool
  public init(_ name: String, accessory: Bool = false) {
    self.name = name
    self.accessory = accessory
  }
  public var body: some View {
    Image(systemName: name).font(accessory ? .caption.weight(.medium) : .body).accessibilityHidden(
      true)
  }
}

public struct ElementHeading: View {
  let text: String, group: Bool
  public init(_ text: String, group: Bool = false) {
    self.text = text
    self.group = group
  }
  public var body: some View {
    Text(text).font(group ? .subheadline.weight(.medium) : .headline).accessibilityAddTraits(
      .isHeader)
  }
}

public struct UnitLabel: View {
  let label: String, value: String, unit: String
  public init(_ label: String, value: String, unit: String) {
    self.label = label
    self.value = value
    self.unit = unit
  }
  public var body: some View {
    LabeledContent {
      HStack(alignment: .firstTextBaseline, spacing: 4) {
        Text(value).monospacedDigit()
        Text(unit).font(.footnote).foregroundStyle(.secondary)
      }
    } label: {
      Text(label).font(.subheadline)
    }.accessibilityElement(children: .combine)
  }
}

public struct StatusLabel: View {
  let text: String, badge: Bool
  public init(_ text: String, badge: Bool = false) {
    self.text = text
    self.badge = badge
  }
  public var body: some View {
    if badge {
      Text(text).font(.caption).padding(.horizontal, 6).padding(.vertical, 2)
        .background(.quaternary, in: RoundedRectangle(cornerRadius: 5))
    } else {
      Text(text).font(.footnote).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
    }
  }
}

public struct NumericReadout: View {
  let value: String?, prominent: Bool, mixed: Bool
  public init(_ value: String?, prominent: Bool = false, mixed: Bool = false) {
    self.value = value
    self.prominent = prominent
    self.mixed = mixed
  }
  public var body: some View {
    Text(mixed ? "—" : value ?? "—").font(prominent ? .title2 : .body).monospacedDigit()
      .accessibilityLabel(mixed ? "多个值" : value ?? "未设置")
  }
}

public struct EmojiChoice: View {
  @Binding var emoji: String
  let options: [String]
  public init(_ emoji: Binding<String>, options: [String]) {
    _emoji = emoji
    self.options = options
  }
  public var body: some View {
    Menu {
      Picker("表情", selection: $emoji) { ForEach(options, id: \.self) { Text($0).tag($0) } }
    } label: {
      Text(emoji).font(.title3).frame(minWidth: 44, minHeight: 44)
    }
    .accessibilityLabel("更换表情").accessibilityValue(emoji)
  }
}

public struct ElementMenu<Items: View>: View {
  let title: String, items: Items
  public init(_ title: String, @ViewBuilder items: () -> Items) {
    self.title = title
    self.items = items()
  }
  public var body: some View {
    Menu {
      items
    } label: {
      HStack(spacing: 4) {
        Text(title)
        Image(systemName: "chevron.down").font(.caption.weight(.medium))
      }.frame(minWidth: 44, minHeight: 44)
    }
  }
}

/// A composed label keeps the same tap size and system press behaviour as an element action.
public struct ActionTarget<Label: View>: View {
  let role: ButtonRole?, action: () -> Void, label: Label
  public init(
    role: ButtonRole? = nil, action: @escaping () -> Void, @ViewBuilder label: () -> Label
  ) {
    self.role = role
    self.action = action
    self.label = label()
  }
  public var body: some View {
    Button(role: role, action: action) {
      label.frame(minWidth: 44, minHeight: 44).contentShape(Rectangle())
    }.buttonStyle(.plain)
  }
}
