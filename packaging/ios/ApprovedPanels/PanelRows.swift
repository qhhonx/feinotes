import SwiftUI

/// A row keeps related controls adjacent, then wraps whole groups when text no longer fits.
struct PropertyLine<L: View, R: View>: View {
  @ViewBuilder let left: L
  @ViewBuilder let right: R
  var body: some View {
    ViewThatFits(in: .horizontal) {
      HStack(spacing: 8) {
        left
        Spacer(minLength: 0)
        right
      }
      VStack(alignment: .leading, spacing: 4) {
        left
        right
      }
    }.frame(maxWidth: .infinity, alignment: .leading)
  }
}

extension VerticalAlignment {
  private enum NumericCenter: AlignmentID {
    static func defaultValue(in dimensions: ViewDimensions) -> CGFloat {
      dimensions[VerticalAlignment.center]
    }
  }
  static let numericCenter = VerticalAlignment(NumericCenter.self)
}

struct MinuteUnits: View {
  @ScaledMetric(relativeTo: .body) private var unitWidth: CGFloat = 44
  @Binding var seconds: Int
  var body: some View {
    HStack(spacing: 3) {
      ForEach(
        Array([("天", 86400, 999), ("时", 3600, 23), ("分", 60, 59), ("秒", 1, 59)].enumerated()),
        id: \.offset
      ) { i, unit in
        let value = Binding<Int>(
          get: { i == 0 ? seconds / unit.1 : seconds / unit.1 % (unit.2 + 1) },
          set: { next in
            let old = i == 0 ? seconds / unit.1 : seconds / unit.1 % (unit.2 + 1)
            seconds += (min(unit.2, max(0, next)) - old) * unit.1
          })
        VStack(spacing: 2) {
          IntegerEntry(title: unit.0, value: value, bounds: 0...unit.2).accessibilityIdentifier(
            "fei.object." + ["days", "hours", "minutes", "seconds"][i]
          )
          .alignmentGuide(.numericCenter) { $0[VerticalAlignment.center] }
          SecondaryCaption(PanelStrings.text(unit.0))
        }.frame(width: max(44, unitWidth))

      }
    }
  }
}

extension ApprovedPanel {
  func peerCommand(_ title: String, symbol: String? = nil, disclosure: Bool = false, action: @escaping () -> Void)
    -> some View
  {
    ActionTarget(action: action) {
      HStack(spacing: 4) {
        if let symbol { CommandSymbol(symbol) }
        FieldCaption(PanelStrings.text(title))
        if disclosure { DisclosureMark() }
      }.frame(maxWidth: .infinity)
    }.accessibilityLabel(PanelStrings.text(title))
  }

  func groupSurface<V: View>(@ViewBuilder _ content: () -> V) -> some View {
    HStack(spacing: 0) { content() }.background { GroupFill() }
  }
  func choiceRow(
    _ label: String, _ items: [String], _ selection: Binding<String>, expand: Bool = false
  ) -> some View {
    SegmentedChoice(label, items: items, value: selection).fixedSize(
      horizontal: !expand, vertical: true)
  }
  func axisValue(
    _ title: String, _ key: WritableKeyPath<PanelValues, Double>, _ bounds: ClosedRange<Double>
  ) -> some View {
    HStack(spacing: 5) {
      FieldCaption(PanelStrings.text(title)).fixedSize(horizontal: true, vertical: false)
      IntegerEntry(
        title: title + "度",
        value: Binding(
          get: { Int(v[keyPath: key]) }, set: { n in change { $0[keyPath: key] = Double(n) } }),
        bounds: Int(bounds.lowerBound)...Int(bounds.upperBound)
      ).frame(width: 58)
    }
  }
  func axisSlider(
    _ title: String, _ key: WritableKeyPath<PanelValues, Double>, _ bounds: ClosedRange<Double>
  ) -> some View {
    ElementSlider(
      title: title + "度滑块",
      value: Binding(get: { v[keyPath: key] }, set: { formDimension(key, $0, false) }),
      bounds: bounds,
      step: 1
    ) { editing in
      if !editing { formAction("resize-end") }
    }.frame(minWidth: 54, minHeight: 44)
  }
  @ViewBuilder func flatField(
    _ title: String, _ key: WritableKeyPath<PanelValues, String>, url: Bool = false
  ) -> some View {
    EntryField(PanelStrings.text(title), text: bind(key), kind: url ? .url : .text)
      .frame(minWidth: 65, minHeight: 44)
  }
  func propertyLabel(_ title: String) -> some View {
    FieldCaption(PanelStrings.text(title)).frame(width: labelColumn, alignment: .leading)
  }
  func fieldRow(
    _ label: String, _ title: String, _ key: WritableKeyPath<PanelValues, String>, url: Bool = false
  ) -> some View {
    HStack(spacing: 7) {
      propertyLabel(label)
      flatField(title, key, url: url).accessibilityIdentifier(ax(url ? "url" : "text"))

    }
  }
  func labeledActions<A: View>(_ label: String, @ViewBuilder actions: () -> A) -> some View {
    HStack(spacing: 5) {
      FieldCaption(PanelStrings.text(label)).frame(width: 48, alignment: .leading)
      strip { actions() }
    }
  }
}
