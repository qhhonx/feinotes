import SwiftUI

public struct DurationFields: View {
  @Binding var seconds: Int
  @State private var drafts: [String]
  @FocusState private var focus: Int?
  private let units = ["天", "时", "分", "秒"]
  private let limits = [999, 23, 59, 59]
  private let factors = [86400, 3600, 60, 1]
  public init(seconds: Binding<Int>) {
    _seconds = seconds
    _drafts = State(initialValue: Self.parts(seconds.wrappedValue))
  }
  static func parts(_ value: Int) -> [String] {
    [value / 86400, value / 3600 % 24, value / 60 % 60, value % 60].map { String($0) }
  }
  var invalidIndex: Int? {
    drafts.indices.first { i in
      !drafts[i].isEmpty && !(Int(drafts[i]).map { (0...limits[i]).contains($0) } ?? false)
    }
  }
  func publish() {
    guard invalidIndex == nil else { return }
    seconds = zip(drafts, factors).reduce(0) { $0 + (Int($1.0) ?? 0) * $1.1 }
  }
  public var body: some View {
    VStack(alignment: .leading, spacing: 4) {
      HStack(spacing: 6) {
        ForEach(units.indices, id: \.self) { i in
          VStack {
            Text(units[i]).font(.caption).foregroundStyle(.secondary)
            TextField("0", text: $drafts[i]).keyboardType(.numberPad).monospacedDigit()
              .multilineTextAlignment(.center).textFieldStyle(.roundedBorder).frame(minHeight: 44)
              .accessibilityLabel(units[i]).focused($focus, equals: i)
          }
        }
      }
      if let i = invalidIndex { InlineIssue("\(units[i])请输入 0–\(limits[i])", error: true) }
      if let index = focus {
        HStack {
          Spacer()
          Button(index < 3 ? "下一项" : "完成输入") {
            if invalidIndex == nil { focus = index < 3 ? index + 1 : nil }
          }.frame(minHeight: 44).disabled(invalidIndex != nil)
        }
      }
      HStack(spacing: 6) {
        ForEach([5, 15, 30], id: \.self) { n in
          let active = invalidIndex == nil && seconds == n * 60
          Button("\(n) 分") {
            focus = nil
            seconds = n * 60
            drafts = Self.parts(seconds)
          }.buttonStyle(.bordered).tint(active ? Color.accentColor : .secondary)
            .accessibilityAddTraits(active ? .isSelected : []).frame(minHeight: 44)
        }
      }
    }.onChange(of: drafts) { _, _ in publish() }
      .onChange(of: seconds) { _, v in
        if focus == nil && invalidIndex == nil { drafts = Self.parts(v) }
      }.onChange(of: focus) { _, next in
        if next == nil && invalidIndex == nil { drafts = Self.parts(seconds) }
      }
  }
}

public struct DimensionPair: View {
  @Binding var width: Int
  @Binding var height: Int
  let ratio: Double?
  @State private var previous: CGSize?
  @State private var beforeEdit: CGSize?
  public init(width: Binding<Int>, height: Binding<Int>, lockedRatio: Double? = nil) {
    _width = width
    _height = height
    ratio = lockedRatio.flatMap { (0.05...20.0).contains($0) ? $0 : nil }
  }
  func axis(_ horizontal: Bool) -> some View {
    let limits = 48...960
    let bounds =
      ratio.map { r in
        let scale = horizontal ? r : 1 / r
        let low = min(960, max(48, Int(ceil(48 * min(scale, 20)))))
        let high = min(960, max(low, Int(floor(960 * min(scale, 20)))))
        return low...high
      } ?? limits
    let binding = Binding<Int>(
      get: { horizontal ? width : height },
      set: { next in
        guard next != (horizontal ? width : height) else { return }
        if beforeEdit == nil { beforeEdit = CGSize(width: width, height: height) }
        if horizontal {
          width = next
          if let ratio { height = Int((Double(next) / ratio).rounded()) }
        } else {
          height = next
          if let ratio { width = Int((Double(next) * ratio).rounded()) }
        }
      })
    return PrecisionSlider(
      horizontal ? "宽度" : "高度", unit: "pt", value: binding, range: bounds,
      editingEnded: { beforeEdit = nil }
    ) {
      _, _ in
      if let beforeEdit { previous = beforeEdit }
      beforeEdit = nil
    }
  }
  public var body: some View {
    VStack(alignment: .leading) {
      Label(ratio == nil ? "宽高独立" : "锁定比例", systemImage: ratio == nil ? "lock.open" : "lock")
        .font(.caption).foregroundStyle(.secondary)
      axis(true)
      axis(false)
      HStack {
        Text("\(width) × \(height) pt").monospacedDigit().accessibilityIdentifier("dimensions")
        Spacer()
        Button("撤销") {
          if let previous {
            width = Int(previous.width)
            height = Int(previous.height)
            self.previous = nil
          }
        }.disabled(previous == nil)
      }.frame(minHeight: 44)
    }
  }
}
