import SwiftUI

public struct FormatGlyph: Hashable {
  public let name: String
  let symbol: String
  public init(_ name: String, _ symbol: String) {
    self.name = name
    self.symbol = symbol
  }
}

/// A command group supplies its own selection and availability rules.
public struct FormatGlyphGroup: View {
  let glyphs: [FormatGlyph]
  let selected: Set<String>
  let disabled: Set<String>
  let action: (String) -> Void
  public init(
    _ glyphs: [FormatGlyph], selected: Set<String> = [], disabled: Set<String> = [],
    action: @escaping (String) -> Void
  ) {
    self.glyphs = glyphs
    self.selected = selected
    self.disabled = disabled
    self.action = action
  }
  public var body: some View {
    LazyVGrid(
      columns: [GridItem(.adaptive(minimum: 56, maximum: 80), spacing: 4)], alignment: .leading,
      spacing: 8
    ) {
      ForEach(glyphs, id: \.self) { glyph in
        let active = selected.contains(glyph.name)
        Button {
          action(glyph.name)
        } label: {
          VStack(spacing: 3) {
            Image(systemName: glyph.symbol).font(.body.weight(active ? .semibold : .regular))
              .frame(width: 38, height: 32)
              .background {
                if active { RoundedRectangle(cornerRadius: 8).fill(.tint.opacity(0.14)) }
              }
            Text(glyph.name).font(.caption).multilineTextAlignment(.center)
          }.frame(maxWidth: .infinity, minHeight: 50).contentShape(Rectangle())
        }.buttonStyle(.plain).foregroundStyle(
          active ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary)
        )
        .accessibilityLabel(glyph.name).accessibilityAddTraits(active ? .isSelected : [])
        .disabled(disabled.contains(glyph.name))
      }
    }
  }
}

public enum Ink: String, CaseIterable {
  case automatic = "默认"
  case none = "无色"
  case indigo = "靛蓝"
  case red = "朱红"
  case yellow = "浅黄"
  case mint = "薄荷"
  public var color: Color {
    switch self {
    case .automatic: .primary
    case .none: .clear
    case .indigo: .indigo
    case .red: .red
    case .yellow: .yellow.opacity(0.42)
    case .mint: .mint.opacity(0.38)
    }
  }
}

public struct PairedInkPicker: View {
  @Binding var ink: Ink
  @Binding var fill: Ink
  public init(ink: Binding<Ink>, fill: Binding<Ink>) {
    _ink = ink
    _fill = fill
  }
  public var body: some View {
    VStack(alignment: .leading) {
      colors("字色", choices: [.automatic, .indigo, .red], selection: $ink)
      colors("底色", choices: [.none, .yellow, .mint], selection: $fill)
    }
  }
  func colors(_ title: String, choices: [Ink], selection: Binding<Ink>) -> some View {
    HStack {
      Text(title).font(.subheadline)
      ForEach(choices, id: \.self) { value in
        PigmentSwatch(
          title + "·" + value.rawValue, pigment: value == .none ? .none : .color(value.color),
          chosen: selection.wrappedValue == value
        ) {
          selection.wrappedValue = value
        }
      }
      Spacer(minLength: 0)
      Text(selection.wrappedValue.rawValue).font(.caption).foregroundStyle(.secondary)
    }
  }
}

public struct SearchableChoices: View {
  let items: [String]
  @Binding var selected: String
  @State private var query = ""
  public init(_ items: [String], selected: Binding<String>) {
    self.items = items
    _selected = selected
  }
  var matches: [String] { items.filter { query.isEmpty || $0.localizedStandardContains(query) } }
  public var body: some View {
    VStack(alignment: .leading, spacing: 6) {
      Text("当前 · " + selected).font(.subheadline).fixedSize(horizontal: false, vertical: true)
      ElementSearchField("筛选语言", text: $query).frame(height: 44)
      if matches.isEmpty {
        InlineIssue("没有匹配的语言", error: false)
        Button("清除搜索") { query = "" }.frame(minHeight: 44)
      } else {
        ScrollViewReader { reader in
          ScrollView {
            VStack(spacing: 0) {
              ForEach(matches, id: \.self) { item in
                CheckChoice(item, checked: selected == item) { selected = item }
                  .id(item)
                if item != matches.last { Divider() }
              }
            }.padding(.horizontal, 8)
          }.frame(height: 212)
            .onAppear { reader.scrollTo(selected, anchor: .center) }
            .onChange(of: query) { _, next in
              if let target = next.isEmpty ? selected : matches.first {
                reader.scrollTo(target, anchor: .top)
              }
            }
        }
      }
    }
  }
}
