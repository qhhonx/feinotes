import SwiftUI
import UIKit

/// The retained rectangle is expressed in upright image coordinates (0...1).
public struct PhotoCropControl: View {
  let photo: UIImage
  @Binding var saved: CGRect
  @State private var draft: CGRect?
  @State private var start: CGRect?
  private let liveDraft: Bool
  public init(photo: UIImage, selection: Binding<CGRect>, liveDraft: Bool = false) {
    self.liveDraft = liveDraft
    if liveDraft { _draft = State(initialValue: selection.wrappedValue) }
    self.photo = photo
    _saved = selection
  }
  private func preview(_ region: CGRect) -> UIImage {
    guard let cg = photo.cgImage else { return photo }
    let rect = CGRect(
      x: region.minX * CGFloat(cg.width), y: region.minY * CGFloat(cg.height),
      width: region.width * CGFloat(cg.width), height: region.height * CGFloat(cg.height))
    return cg.cropping(to: rect.integral).map { UIImage(cgImage: $0) } ?? photo
  }
  public var body: some View {
    VStack(alignment: .leading, spacing: 8) {
      if let draft {
        GeometryReader { proxy in
          let size = proxy.size
          let rect = CGRect(
            x: draft.minX * size.width, y: draft.minY * size.height,
            width: draft.width * size.width, height: draft.height * size.height)
          ZStack(alignment: .topLeading) {
            Image(uiImage: photo).resizable().accessibilityHidden(true)
            Path { path in
              path.addRect(CGRect(origin: .zero, size: size))
              path.addRect(rect)
            }
            .fill(CropGrip.scrim, style: FillStyle(eoFill: true)).allowsHitTesting(false)
            Rectangle().fill(.clear).border(.white, width: 1).contentShape(Rectangle())
              .frame(width: rect.width, height: rect.height)
              .gesture(drag(nil, size: size)).accessibilityElement(children: .ignore)
              .accessibilityLabel("移动裁剪框").accessibilityIdentifier(
                "crop.move"
              )
              .accessibilityAction(named: "向左移动") {
                update(nil, origin: draft, dx: -0.03, dy: 0, size: size)
              }
              .accessibilityAction(named: "向右移动") {
                update(nil, origin: draft, dx: 0.03, dy: 0, size: size)
              }
              .accessibilityAction(named: "向上移动") {
                update(nil, origin: draft, dx: 0, dy: -0.03, size: size)
              }
              .accessibilityAction(named: "向下移动") {
                update(nil, origin: draft, dx: 0, dy: 0.03, size: size)
              }
              .offset(x: rect.minX, y: rect.minY)
            ForEach(CropGrip.Position.edges, id: \.self) { edge in
              let side = edge.rawValue
              let horizontal = side < 6
              CropGrip(edge)
                .frame(width: 44, height: 44).contentShape(Rectangle()).gesture(
                  drag(side, size: size)
                )
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(["左边缘", "右边缘", "上边缘", "下边缘"][side - 4])
                .accessibilityAdjustableAction { direction in
                  let delta: CGFloat =
                    (direction == .increment ? 1 : -1) * (side == 4 || side == 6 ? -0.03 : 0.03)
                  update(
                    side, origin: draft, dx: horizontal ? delta : 0, dy: horizontal ? 0 : delta,
                    size: size)
                }.accessibilityIdentifier("crop.edge.\(side)")
                .position(
                  x: horizontal ? (side == 4 ? rect.minX : rect.maxX) : rect.midX,
                  y: horizontal ? rect.midY : (side == 6 ? rect.minY : rect.maxY))
            }
            ForEach(CropGrip.Position.corners, id: \.self) { point in
              let corner = point.rawValue
              let right = corner % 2 == 1
              let bottom = corner >= 2
              CropGrip(point)
                .frame(width: 44, height: 44).contentShape(Rectangle()).gesture(
                  drag(corner, size: size)
                )
                .accessibilityElement(children: .ignore).accessibilityLabel(
                  ["左上角", "右上角", "左下角", "右下角"][corner]
                )
                .accessibilityAdjustableAction { direction in
                  let sign: CGFloat = direction == .increment ? 1 : -1
                  update(
                    corner, origin: draft, dx: (right ? sign : -sign) * 0.03,
                    dy: (bottom ? sign : -sign) * 0.03, size: size)
                }.accessibilityIdentifier("crop.corner.\(corner)")
                .position(x: right ? rect.maxX : rect.minX, y: bottom ? rect.maxY : rect.minY)
            }
          }
        }.aspectRatio(photo.size.width / photo.size.height, contentMode: .fit)
        if !liveDraft {
          HStack {
            Button("取消裁剪") {
              self.draft = nil
              start = nil
            }
            Spacer()
            Button("应用裁剪") {
              saved = draft
              self.draft = nil
              start = nil
            }
          }.frame(minHeight: 44)
        }
      } else {
        Image(uiImage: preview(saved)).resizable().scaledToFit().frame(
          maxWidth: .infinity, maxHeight: 250
        ).accessibilityLabel("裁剪预览")
        HStack {
          Button("调整裁剪框") {
            draft =
              saved == CGRect(x: 0, y: 0, width: 1, height: 1)
              ? CGRect(x: 0.12, y: 0.12, width: 0.76, height: 0.76) : saved
          }
          Spacer()
          Button("还原原图") { saved = CGRect(x: 0, y: 0, width: 1, height: 1) }.disabled(
            saved == CGRect(x: 0, y: 0, width: 1, height: 1))
        }.frame(minHeight: 44)
      }
    }.onChange(of: draft) { _, next in if liveDraft, let next { saved = next } }
  }
  private func drag(_ corner: Int?, size: CGSize) -> some Gesture {
    DragGesture(minimumDistance: 1, coordinateSpace: .global)
      .onChanged { event in
        guard let origin = start ?? draft else { return }
        start = origin
        update(
          corner, origin: origin, dx: event.translation.width / size.width,
          dy: event.translation.height / size.height, size: size)
      }.onEnded { _ in start = nil }
  }
  private func update(_ corner: Int?, origin: CGRect, dx: CGFloat, dy: CGFloat, size: CGSize) {
    guard let corner else {
      draft = CGRect(
        x: min(1 - origin.width, max(0, origin.minX + dx)),
        y: min(1 - origin.height, max(0, origin.minY + dy)), width: origin.width,
        height: origin.height)
      return
    }
    let w = min(1, 90 / size.width)
    let h = min(1, 90 / size.height)
    var l = origin.minX
    var r = origin.maxX
    var t = origin.minY
    var b = origin.maxY
    if [0, 2, 4].contains(corner) { l = min(r - w, max(0, l + dx)) }
    if [1, 3, 5].contains(corner) { r = max(l + w, min(1, r + dx)) }
    if [0, 1, 6].contains(corner) { t = min(b - h, max(0, t + dy)) }
    if [2, 3, 7].contains(corner) { b = max(t + h, min(1, b + dy)) }
    draft = CGRect(x: l, y: t, width: r - l, height: b - t)
  }
}

public struct CropGrip: View {
  public enum Position: Int {
    case topLeft, topRight, bottomLeft, bottomRight, left, right, top, bottom
    static let edges: [Self] = [.left, .right, .top, .bottom]
    static let corners: [Self] = [.topLeft, .topRight, .bottomLeft, .bottomRight]
  }
  public static let scrim = Color.black.opacity(0.58)
  let position: Position
  public init(_ position: Position) { self.position = position }
  public var body: some View {
    Group {
      switch position {
      case .left, .right: Capsule().fill(.white).frame(width: 4, height: 14)
      case .top, .bottom: Capsule().fill(.white).frame(width: 14, height: 4)
      default:
        Path { path in
          let right = position == .topRight || position == .bottomRight
          let bottom = position == .bottomLeft || position == .bottomRight
          path.move(to: CGPoint(x: right ? 2 : 12, y: 7))
          path.addLine(to: CGPoint(x: 7, y: 7))
          path.addLine(to: CGPoint(x: 7, y: bottom ? 2 : 12))
        }.stroke(.white, style: StrokeStyle(lineWidth: 4, lineCap: .round))
          .frame(width: 14, height: 14)
      }
    }.shadow(color: .black.opacity(0.65), radius: 1.5)
  }
}
