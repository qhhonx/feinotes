import SwiftUI

struct QuickCommand: Identifiable {
  let title: String
  let symbol: String?
  let enabled: Bool
  let selected: Bool?
  let mixed: Bool
  let action: () -> Void
  let id: String
  let redo: (() -> Void)?
  init(
    _ id: String, _ title: String, _ symbol: String? = nil, enabled: Bool = true,
    selected: Bool? = nil,
    mixed: Bool = false, redo: (() -> Void)? = nil,
    action: @escaping () -> Void
  ) {
    self.id = id
    self.redo = redo
    self.title = title
    self.symbol = symbol
    self.enabled = enabled
    self.selected = selected
    self.mixed = mixed
    self.action = action
  }
}

struct ApprovedQuickBar: View {
  let row: (leading: [QuickCommand], middle: [QuickCommand], trailing: [QuickCommand])
  let dockPosition: DockPosition
  let libraryAccent: Color
  func commandButton(_ c: QuickCommand) -> some View {
    DockItem(command: c)
  }
  var body: some View {
    let commands = row.leading + row.middle + row.trailing
    let width = commands.reduce(CGFloat.zero) { $0 + DockItem.width($1) }
    return CommandDock(width: width, position: dockPosition) {
      HStack(spacing: 0) {
        ForEach(row.leading) { commandButton($0) }
        OverflowRail {
          HStack(spacing: 0) { ForEach(row.middle) { commandButton($0) } }.scrollTargetLayout()
        }.id(row.middle.map(\.id)).scrollTargetBehavior(.viewAligned)
        ForEach(row.trailing) { commandButton($0) }
      }.tint(libraryAccent).accentColor(libraryAccent)
    }
  }
}

private struct DockItem: View {
  let command: QuickCommand
  @ScaledMetric(relativeTo: .body) var pointSize: CGFloat = 21
  static func width(_ c: QuickCommand) -> CGFloat {
    guard c.symbol == nil else { return 44 }
    return max(
      44,
      ceil(
        (c.title as NSString).size(withAttributes: [
          .font: UIFont.preferredFont(forTextStyle: .body)
        ]).width) + (c.selected != nil ? 20 : 12))
  }
  var body: some View {
    let c = command
    Group {
      if let symbol = c.symbol, let selected = c.selected {
        MarkButton(
          c.title, symbol: symbol,
          value: Binding(
            get: { c.mixed ? .mixed : selected ? .on : .off }, set: { _ in c.action() }))
      } else if let symbol = c.symbol {
        ElementAction(c.title, .icon(symbol), action: c.action)
      } else if let selected = c.selected {
        PresetButton(c.title, selected: selected, action: c.action)
      } else {
        ElementAction(c.title, c.title == "Aa" ? .format : .text, action: c.action)
      }
    }.environment(\.commandPointSize, min(28, max(21, pointSize)))
      .frame(width: Self.width(c), height: 44)
      .disabled(!c.enabled).accessibilityIdentifier(c.id)
      .contextMenu {
        if let redo = c.redo {
          Button(action: redo) {
            Label(NSLocalizedString("Redo", comment: ""), systemImage: "arrow.uturn.forward")
          }
        }
      }
  }
}
