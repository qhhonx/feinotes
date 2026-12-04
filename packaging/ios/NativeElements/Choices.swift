import SwiftUI

public struct SegmentedChoice: View {
  let title: String, items: [String]
  @Binding var value: String
  @Environment(\.dynamicTypeSize) private var size
  public init(_ title: String, items: [String], value: Binding<String>) {
    self.title = title
    self.items = items
    _value = value
  }
  public var body: some View {
    if size.isAccessibilitySize {
      ChoiceMenu(title, options: items, selection: $value)
    } else {
      Picker(title, selection: $value) { ForEach(items, id: \.self) { Text(PanelStrings.text($0)).tag($0) } }
        .pickerStyle(.segmented).frame(minHeight: 44)
    }
  }
}

public struct StyleRail: View {
  let items: [String]
  @Binding var selected: String
  let allowed: (String) -> Bool
  public init(_ items: [String], selection: Binding<String>, allowed: @escaping (String) -> Bool = { _ in true }) {
    self.allowed = allowed
    self.items = items
    _selected = selection
  }
  public var body: some View {
    ScrollViewReader { reader in
      OverflowRail {
        HStack(spacing: 4) {
          ForEach(items, id: \.self) { name in
            PresetButton(PanelStrings.text(name), selected: selected == name, font: paragraphStyleFont(name)) {
              selected = name
            }.disabled(!allowed(name)).id(name)
          }
        }.scrollTargetLayout()
      }.scrollTargetBehavior(.viewAligned).onAppear { reader.scrollTo(selected, anchor: .center) }
    }
  }
}

public struct PropertySwitch: View {
  let label: String
  @Binding var enabled: Bool
  public init(_ label: String, isOn: Binding<Bool>) {
    self.label = label
    _enabled = isOn
  }
  public var body: some View { Toggle(label, isOn: $enabled).frame(minHeight: 44) }
}

public struct CheckChoice: View {
  let name: String, checked: Bool, action: () -> Void
  public init(_ name: String, checked: Bool, action: @escaping () -> Void) {
    self.name = name
    self.checked = checked
    self.action = action
  }
  public var body: some View {
    Button(action: action) {
      HStack {
        Text(name).foregroundStyle(.primary)
        Spacer()
        Image(systemName: "checkmark").foregroundStyle(.tint).opacity(checked ? 1 : 0)
      }.frame(minHeight: 44).contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityAddTraits(checked ? .isSelected : [])
  }
}

public enum Pigment: Equatable {
  case none, mixed
  case color(Color)
}

public struct PigmentSwatch: View {
  let title: String, pigment: Pigment, chosen: Bool, action: () -> Void
  @Environment(\.displayScale) private var scale
  public init(_ title: String, pigment: Pigment, chosen: Bool, action: @escaping () -> Void) {
    self.title = title
    self.pigment = pigment
    self.chosen = chosen
    self.action = action
  }
  public var body: some View {
    Button(action: action) {
      ZStack {
        Circle().fill(Color(uiColor: .systemBackground))
        switch pigment {
        case .none: Image(systemName: "circle.slash").foregroundStyle(.secondary)
        case .mixed: Image(systemName: "circle.lefthalf.filled").foregroundStyle(.secondary)
        case .color(let color): Circle().fill(color)
        }
        Circle().strokeBorder(.primary.opacity(0.35), lineWidth: 1 / scale)
        if chosen {
          Circle().strokeBorder(.primary, lineWidth: 1.5).padding(-3)
          Image(systemName: "checkmark").font(.system(size: 9, weight: .bold))
            .foregroundStyle(Color(uiColor: .systemBackground)).padding(2)
            .background(.primary, in: Circle()).offset(x: 9, y: 9)
        }
      }.frame(width: 23, height: 23).frame(width: 44, height: 44).contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityLabel(title).accessibilityAddTraits(
      chosen ? .isSelected : [])
  }
}

public struct MinutePresets: View {
  @Binding var seconds: Int
  let minutes: [Int]
  public init(seconds: Binding<Int>, minutes: [Int] = [5, 15, 30]) {
    _seconds = seconds
    self.minutes = minutes
  }
  public var body: some View {
    HStack(spacing: 4) {
      ForEach(minutes, id: \.self) { n in
        let on = seconds == n * 60
        Button {
          seconds = n * 60
        } label: {
          Text("\(n) 分").font(.subheadline.weight(on ? .semibold : .regular)).monospacedDigit()
            .padding(.horizontal, 8).frame(minHeight: 32)
            .background { if on { Capsule().fill(.tint.opacity(0.14)) } }
            .frame(minWidth: 44, minHeight: 44).contentShape(Rectangle())
        }.buttonStyle(.plain).foregroundStyle(on ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
          .accessibilityAddTraits(on ? .isSelected : [])
      }
    }
  }
}

public struct PresetButton: View {
  let title: String, selected: Bool, font: Font, action: () -> Void
  public init(
    _ title: String, selected: Bool, font: Font = .subheadline, action: @escaping () -> Void
  ) {
    self.title = title
    self.selected = selected
    self.font = font
    self.action = action
  }
  public var body: some View {
    Button(action: action) {
      Text(title).font(font).fixedSize(horizontal: true, vertical: true).padding(.horizontal, 10)
        .frame(minHeight: 32)
        .foregroundStyle(selected ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary))
        .background(
          selected ? AnyShapeStyle(.tint.opacity(0.14)) : AnyShapeStyle(.quaternary), in: Capsule()
        )
        .frame(minWidth: 44, minHeight: 44).contentShape(Rectangle())
    }.buttonStyle(.plain).accessibilityAddTraits(selected ? .isSelected : [])
  }
}

public func paragraphStyleFont(_ value: String) -> Font {
  switch value {
  case "标题 1": .title3.bold()
  case "标题 2": .headline.bold()
  case "标题 3", "标题 6": .subheadline.weight(.semibold)
  case "标题 4": .headline.weight(.semibold)
  case "标题 5": .callout.weight(.semibold)
  case "标题 7": .subheadline.weight(.medium)
  case "标题 8", "标题 9": .footnote.weight(.medium)
  default: .subheadline
  }
}
