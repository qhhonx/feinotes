import SwiftUI

public enum HandlePosition: Equatable {
  case free(CGPoint)
  case left(CGFloat)
  case right(CGFloat)
}

/// The host owns normalized coordinates, so the sample can be mounted in a changing editor column.
public struct MoveHandle: View {
  @Binding var position: HandlePosition
  @State private var start: CGPoint?
  @State private var dragging: CGPoint?
  @Namespace private var space
  let allowsDocking: Bool
  public init(position: Binding<HandlePosition>, allowsDocking: Bool = true) {
    _position = position
    self.allowsDocking = allowsDocking
  }
  public var body: some View {
    GeometryReader { geo in
      let area = geo.size
      let dx = max(1, area.width - 44)
      let dy = max(1, area.height - 44)
      let normalized: CGPoint = {
        switch position {
        case .free(let p): return p
        case .left(let y): return CGPoint(x: 0, y: y)
        case .right(let y): return CGPoint(x: 1, y: y)
        }
      }()
      let point = dragging ?? CGPoint(x: 22 + dx * normalized.x, y: 22 + dy * normalized.y)
      let label = isDocked ? "展开把手" : "移动把手"
      ZStack(alignment: .topLeading) {
        Color.clear
        ZStack {
          RoundedRectangle(cornerRadius: 14).fill(.background)
            .shadow(color: .black.opacity(0.10), radius: 2, y: 1)
          if isDocked && dragging == nil {
            Image(systemName: normalized.x == 0 ? "chevron.right" : "chevron.left")
          } else {
            Grid(horizontalSpacing: 3, verticalSpacing: 3) {
              ForEach(0..<3) { _ in
                GridRow {
                  Circle().frame(width: 3, height: 3)
                  Circle().frame(width: 3, height: 3)
                }
              }
            }
          }
        }.frame(width: 44, height: 44).contentShape(Rectangle())
          .gesture(
            DragGesture(minimumDistance: 0, coordinateSpace: .named(space))
              .onChanged { event in
                if start == nil { start = point }
                guard let start else { return }
                dragging = CGPoint(
                  x: min(22 + dx, max(22, start.x + event.translation.width)),
                  y: min(22 + dy, max(22, start.y + event.translation.height)))
              }.onEnded { event in
                defer {
                  start = nil
                  dragging = nil
                }
                if hypot(event.translation.width, event.translation.height) < 5 {
                  position = .free(CGPoint(x: 0.5, y: 0.5))
                  return
                }
                let y = ((dragging?.y ?? point.y) - 22) / dy
                if allowsDocking && event.location.x < 30 {
                  position = .left(y)
                } else if allowsDocking && event.location.x > area.width - 30 {
                  position = .right(y)
                } else {
                  position = .free(CGPoint(x: ((dragging?.x ?? point.x) - 22) / dx, y: y))
                }
              }
          )
          .accessibilityElement(children: .ignore).accessibilityLabel(label).accessibilityAddTraits(
            .isButton
          )
          .accessibilityAction { position = .free(CGPoint(x: 0.5, y: 0.5)) }
          .accessibilityActions {
            if allowsDocking {
              Button("靠左") { position = .left(normalized.y) }
              Button("靠右") { position = .right(normalized.y) }
            }
          }
          .accessibilityAction(named: "恢复") { position = .free(CGPoint(x: 0.5, y: 0.5)) }
          .position(point)
      }.coordinateSpace(name: space)
    }
  }
  var isDocked: Bool {
    if case .free = position { return false }
    return true
  }
}

public struct ResizeHandle: View {
  public enum Axis { case horizontal, corner }
  let axis: Axis
  let changed: (CGSize) -> Void
  let ended: () -> Void
  let adjust: (Int) -> Void
  @GestureState private var active = false
  public init(
    _ axis: Axis, changed: @escaping (CGSize) -> Void, ended: @escaping () -> Void,
    adjust: @escaping (Int) -> Void
  ) {
    self.axis = axis
    self.changed = changed
    self.ended = ended
    self.adjust = adjust
  }
  public var body: some View {
    Group {
      if axis == .horizontal {
        Capsule().frame(width: 4, height: 12)
      } else {
        Image(systemName: "arrow.down.right").font(.caption.weight(.bold))
      }
    }.foregroundStyle(.tint).frame(width: 44, height: 44)
      .background { if active { Circle().fill(.tint.opacity(0.12)) } }
      .contentShape(Rectangle())
      .gesture(
        DragGesture(minimumDistance: 1, coordinateSpace: .global)
          .updating($active) { _, state, _ in state = true }
          .onChanged { event in
            changed(
              CGSize(
                width: event.translation.width,
                height: axis == .horizontal ? 0 : event.translation.height))
          }.onEnded { _ in ended() }
      )
      .accessibilityElement(children: .ignore).accessibilityLabel(
        axis == .horizontal ? "调整宽度" : "调整裁剪尺寸"
      )
      .accessibilityAdjustableAction { direction in
        switch direction {
        case .increment: adjust(1)
        case .decrement: adjust(-1)
        @unknown default: break
        }
      }
  }
}
