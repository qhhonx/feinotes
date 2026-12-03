import SwiftUI

public struct WorkIndicator: View {
  let label: String, progress: Double?
  public init(_ label: String, progress: Double? = nil) {
    self.label = label
    self.progress = progress
  }
  public var body: some View {
    if let progress {
      ProgressView(value: progress, total: 1) {
        HStack {
          Text(label)
          Spacer()
          Text(progress.formatted(.percent.precision(.fractionLength(0)))).monospacedDigit()
        }
      }
    } else {
      HStack(spacing: 8) {
        ProgressView().controlSize(.small)
        Text(label)
      }.accessibilityElement(children: .combine)
    }
  }
}

public struct ElementGroup<Content: View>: View {
  let content: Content
  public init(@ViewBuilder content: () -> Content) { self.content = content() }
  public var body: some View {
    HStack(spacing: 4) { content }.padding(.horizontal, 8)
      .background(Color(uiColor: .secondarySystemFill), in: RoundedRectangle(cornerRadius: 12))
  }
}

public struct FloatingSurface<Content: View>: View {
  @Environment(\.accessibilityReduceTransparency) private var opaque
  let content: Content
  public init(@ViewBuilder content: () -> Content) { self.content = content() }
  @ViewBuilder public var body: some View {
    let surface = content.padding(.horizontal, 14).frame(minHeight: 44)
    if opaque {
      surface.background(Color(uiColor: .secondarySystemBackground), in: Capsule())
    } else if #available(iOS 26.0, *) {
      surface.glassEffect(.regular, in: .capsule)
    } else {
      surface.background(.regularMaterial, in: Capsule())
    }
  }
}

public struct OverflowRail<Content: View>: View {
  let content: Content
  @State private var rect = CGRect.zero
  @State private var width: CGFloat = 0
  @Namespace private var space
  public init(@ViewBuilder content: () -> Content) { self.content = content() }
  public var body: some View {
    ScrollView(.horizontal) {
      content.onGeometryChange(for: CGRect.self) {
        $0.frame(in: .named(space))
      } action: {
        rect = $0
      }
    }.coordinateSpace(name: space).scrollIndicators(.hidden)
      .onGeometryChange(for: CGFloat.self) {
        $0.size.width
      } action: {
        width = $0
      }
      .mask {
        HStack(spacing: 0) {
          LinearGradient(
            colors: [rect.minX < -1 ? .clear : .black, .black], startPoint: .leading,
            endPoint: .trailing
          ).frame(width: 10)
          Color.black
          LinearGradient(
            colors: [.black, rect.maxX > width + 1 ? .clear : .black], startPoint: .leading,
            endPoint: .trailing
          ).frame(width: 10)
        }
      }
  }
}

public struct SelectionOutline<Content: View>: View {
  let selected: Bool, content: Content
  @Environment(\.colorSchemeContrast) var contrast
  public init(selected: Bool, @ViewBuilder content: () -> Content) {
    self.selected = selected
    self.content = content()
  }
  public var body: some View {
    content.padding(.horizontal, 10).frame(minHeight: 44)
      .background { if selected { RoundedRectangle(cornerRadius: 7).fill(.tint.opacity(0.12)) } }
      .overlay {
        if selected {
          RoundedRectangle(cornerRadius: 7).strokeBorder(
            .tint, lineWidth: contrast == .increased ? 2 : 1)
        }
      }.accessibilityAddTraits(selected ? .isSelected : [])
  }
}
