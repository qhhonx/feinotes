import UIKit
import SwiftUI

@MainActor
private final class FeiCropHandle: UIView {
    var adjust: ((CGFloat) -> Void)?

    override func accessibilityIncrement() { adjust?(1) }
    override func accessibilityDecrement() { adjust?(-1) }
}

// UIKit supplies gestures; the shared editor computes and commits the crop.
@MainActor
final class FeiImageCrop: UIView {
    private let imageView = UIImageView()
    private let maskLayer = CAShapeLayer()
    private let borderLayer = CAShapeLayer()
    private let hint = UILabel()
    private var handles: [(UIView,Int,Int)] = []
    private var rect: [CGFloat] = [0,0,1,1]
    private var path: String?
    var hasSourceImage: Bool { imageView.image != nil }
    private weak var scrollOwner: UIScrollView?
    override func didMoveToWindow() {
        super.didMoveToWindow()
        var ancestor = superview
        while let view = ancestor, !(view is UIScrollView) { ancestor = view.superview }
        guard let owner = ancestor as? UIScrollView,scrollOwner !== owner else { return }
        scrollOwner = owner
        for (handle,_,_) in handles {
            for gesture in handle.gestureRecognizers ?? [] { owner.panGestureRecognizer.require(toFail:gesture) }
        }
    }
    private let send: (String,String) -> Void
    private var imageRect: CGRect {
        guard let size = imageView.image?.size,size.width > 0,size.height > 0 else { return .zero }
        let top = hasSourceImage ? 22 : hintHeight + 30
        let area = bounds.inset(by: UIEdgeInsets(top: top,left: 22,bottom: 22,right: 22))
        guard area.width > 0,area.height > 0 else { return .zero }
        let scale = min(min(320,area.width)/size.width,area.height/size.height)
        return CGRect(x: area.midX-size.width*scale/2,y: area.midY-size.height*scale/2,width: size.width*scale,height: size.height*scale)
    }
    var minimumCanvasHeight: CGFloat { hintHeight + 132 }
    private var hintHeight: CGFloat {
        ceil(hint.sizeThatFits(CGSize(width: max(1,bounds.width - 24),height: .greatestFiniteMagnitude)).height)
    }
    private func localized(_ chinese: String,_ english: String) -> String {
        EditorHost.active?.navigationCoordinator?.localized(chinese,english) ?? english
    }
    init(send: @escaping (String,String) -> Void) {
        self.send = send
        super.init(frame: .zero)
        accessibilityIdentifier = "fei.image.crop"
        imageView.contentMode = .scaleAspectFit
        addSubview(imageView)
        maskLayer.fillColor = UIColor.black.withAlphaComponent(0.58).cgColor
        maskLayer.fillRule = .evenOdd
        layer.addSublayer(maskLayer)
        borderLayer.fillColor = UIColor.clear.cgColor
        borderLayer.strokeColor = UIColor.white.cgColor
        borderLayer.lineWidth = 1
        layer.addSublayer(borderLayer)
        hint.font = .preferredFont(forTextStyle: .footnote)
        hint.textColor = .secondaryLabel
        hint.textAlignment = .center
        hint.adjustsFontForContentSizeCategory = true
        hint.numberOfLines = 0
        hint.accessibilityIdentifier = "fei.image.crop.instructions"
        addSubview(hint)
        let grips = [
            (-1,-1,"左上角","Top left corner"), (0,-1,"上边缘","Top edge"), (1,-1,"右上角","Top right corner"),
            (-1,0,"左边缘","Left edge"), (0,0,"移动裁剪框","Move crop box"), (1,0,"右边缘","Right edge"),
            (-1,1,"左下角","Bottom left corner"), (0,1,"下边缘","Bottom edge"), (1,1,"右下角","Bottom right corner"),
        ]
        for (x,y,chinese,english) in grips {
            let view = FeiCropHandle()
            view.accessibilityIdentifier = x == 0 && y == 0 ? "fei.image.crop.move" : "fei.image.crop.\(x).\(y)"
            view.accessibilityLabel = localized(chinese,english)
            view.isAccessibilityElement = true
            view.accessibilityTraits = .adjustable
            view.adjust = { [weak self] direction in
                let dy = x == 0 && y == 0 ? direction : CGFloat(y)*direction
                self?.adjust(x,y,dx: CGFloat(x)*direction,dy: dy)
            }
            if x == 0 && y == 0 || x != 0 && y != 0 {
                view.accessibilityCustomActions = [
                    (localized("向左移动","Move left"),CGFloat(-1),CGFloat(0)),
                    (localized("向右移动","Move right"),CGFloat(1),CGFloat(0)),
                    (localized("向上移动","Move up"),CGFloat(0),CGFloat(-1)),
                    (localized("向下移动","Move down"),CGFloat(0),CGFloat(1)),
                ].map { name,dx,dy in
                    UIAccessibilityCustomAction(name: name) { [weak self] _ in self?.adjust(x,y,dx: dx,dy: dy) ?? false }
                }
            }
            if x != 0 || y != 0 {
                let position: CropGrip.Position
                switch (x,y) {
                case (-1,-1): position = .topLeft
                case (1,-1): position = .topRight
                case (-1,1): position = .bottomLeft
                case (1,1): position = .bottomRight
                case (-1,0): position = .left
                case (1,0): position = .right
                case (0,-1): position = .top
                default: position = .bottom
                }
                let grip = UIHostingConfiguration {
                    CropGrip(position)
                }.margins(.all,0).makeContentView()
                grip.frame = CGRect(x:0,y:0,width:44,height:44)
                grip.isUserInteractionEnabled = false
                grip.accessibilityElementsHidden = true
                view.addSubview(grip)
            }
            view.addGestureRecognizer(UIPanGestureRecognizer(target: self,action: #selector(pan)))
            if x == 0 && y == 0 { insertSubview(view,aboveSubview: imageView) }
            else { addSubview(view) }
            handles.append((view,x,y))
        }
        accessibilityElements = [hint]+handles.map(\.0)
    }
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }
    func update(_ field: FeiObjectForm.Request.Field) {
        if path != field.path || imageView.image == nil { path = field.path; imageView.image = field.path.flatMap(UIImage.init(contentsOfFile:)) }
        if let next = field.rect,next.count == 4 { rect = next }
        hint.text = hasSourceImage ? nil : localized("原图暂不可用","Original image unavailable")
        accessibilityHint = hasSourceImage ? field.title : nil
        handles.forEach { $0.0.isHidden = !hasSourceImage }
        setNeedsLayout()
    }
    override func layoutSubviews() {
        super.layoutSubviews()
        let area = imageRect
        imageView.frame = area
        hint.frame = CGRect(x: 12,y: 8,width: max(0,bounds.width - 24),height: hintHeight)
        let crop = CGRect(x: area.minX+rect[0]*area.width,y: area.minY+rect[1]*area.height,width: (rect[2]-rect[0])*area.width,height: (rect[3]-rect[1])*area.height)
        let mask = UIBezierPath(rect: area)
        mask.append(UIBezierPath(rect: crop))
        CATransaction.begin(); CATransaction.setDisableActions(true)
        maskLayer.path = mask.cgPath
        borderLayer.path = UIBezierPath(rect: crop).cgPath
        CATransaction.commit()
        for (view,x,y) in handles {
            let horizontal = x > 0 ? rect[2] : rect[0]
            let vertical = y > 0 ? rect[3] : rect[1]
            let position = [
                x != 0 || y == 0 ? NumberFormatter.localizedString(from: NSNumber(value: Double(horizontal)),number: .percent) : nil,
                y != 0 || x == 0 ? NumberFormatter.localizedString(from: NSNumber(value: Double(vertical)),number: .percent) : nil,
            ].compactMap { $0 }
            view.accessibilityValue = position.joined(separator: ", ")
            if x == 0 && y == 0 { view.frame = crop.insetBy(dx: min(22,crop.width/3),dy: min(22,crop.height/3)) }
            else {
                let point = CGPoint(x: x < 0 ? crop.minX : x > 0 ? crop.maxX : crop.midX,y: y < 0 ? crop.minY : y > 0 ? crop.maxY : crop.midY)
                view.frame = CGRect(x: point.x-22,y: point.y-22,width: 44,height: 44)
            }
        }
    }
    @discardableResult
    private func adjust(_ hx: Int,_ hy: Int,dx: CGFloat,dy: CGFloat) -> Bool {
        guard imageRect.width > 0,imageRect.height > 0 else { return false }
        let x = hx > 0 ? rect[2] : rect[0]
        let y = hy > 0 ? rect[3] : rect[1]
        let step: CGFloat = 0.025
        sendPoint("crop-start",["hx":hx,"hy":hy,"x":x,"y":y])
        sendPoint("crop-move",["x":x+dx*step,"y":y+dy*step])
        send("crop-end","")
        return true
    }
    private func sendPoint(_ action: String,_ value: [String: Any]) {
        if let data = try? JSONSerialization.data(withJSONObject: value),let json = String(data: data,encoding: .utf8) { send(action,json) }
    }
    @objc private func pan(_ gesture: UIPanGestureRecognizer) {
        guard let target = gesture.view,let (_,hx,hy) = handles.first(where: { $0.0 === target }) else { return }
        let area = imageRect
        guard area.width > 0,area.height > 0 else { return }
        let point = gesture.location(in: self)
        var value: [String: Any] = ["x":(point.x-area.minX)/area.width,"y":(point.y-area.minY)/area.height]
        let action: String
        switch gesture.state {
        case .began: action = "crop-start"; value["hx"] = hx; value["hy"] = hy
        case .changed: action = "crop-move"
        case .ended,.cancelled,.failed: send("crop-end",""); return
        default: return
        }
        sendPoint(action,value)
    }
}
