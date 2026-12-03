import UIKit

extension UIColor {
    // Bright custom pigments remain intact in colour samples. Increase contrast
    // of selected text against the tinted well without spreading the brand tint.
    func feiPanelSelectedInk(in traitCollection: UITraitCollection) -> UIColor {
        typealias RGB = (CGFloat,CGFloat,CGFloat)
        func rgb(_ color:UIColor) -> RGB {
            var r:CGFloat=0,g:CGFloat=0,b:CGFloat=0,a:CGFloat=0
            color.resolvedColor(with:traitCollection).getRed(&r,green:&g,blue:&b,alpha:&a)
            return (r,g,b)
        }
        func mix(_ a:RGB,_ b:RGB,_ t:CGFloat) -> RGB {
            (a.0*(1-t)+b.0*t, a.1*(1-t)+b.1*t, a.2*(1-t)+b.2*t)
        }
        func luminance(_ c:RGB) -> CGFloat {
            func linear(_ v:CGFloat)->CGFloat { v <= 0.04045 ? v/12.92 : pow((v+0.055)/1.055,2.4) }
            return 0.2126*linear(c.0) + 0.7152*linear(c.1) + 0.0722*linear(c.2)
        }
        let accent = rgb(self), foreground = rgb(.label)
        let bg = luminance(mix(rgb(.secondarySystemGroupedBackground),accent,0.18))
        for i in 0...10 {
            let c = mix(accent,foreground,CGFloat(i)/10), value = luminance(c)
            if (max(bg,value)+0.05)/(min(bg,value)+0.05) >= 4.5 {
                return UIColor(red:c.0,green:c.1,blue:c.2,alpha:1)
            }
        }
        return .label
    }
}


enum FeiLowPanelGeometry {
    static let height: CGFloat = 286
    static let column: CGFloat = 548
}

@MainActor
private final class FeiEditingPanelSurface: UIView {
    var tintChanged: (() -> Void)?
    override func tintColorDidChange() {
        super.tintColorDidChange()
        tintChanged?()
    }
}

/// Disable panning on short pages, while letting large type and short windows scroll.
@MainActor
private final class FeiPanelScrollView: UIScrollView {
    var contentChanged: (() -> Void)?
    override var contentSize: CGSize {
        didSet { if contentSize != oldValue { contentChanged?() } }
    }
    override func layoutSubviews() {
        super.layoutSubviews()
        let overflow = contentSize.height + adjustedContentInset.top + adjustedContentInset.bottom > bounds.height + 1
        if isScrollEnabled != overflow { isScrollEnabled = overflow }
    }
}

/// Shared shell for native document-object properties and atomic drafts.
/// The route owns the space above the keyboard. Only the controls scroll.
@MainActor
class FeiObjectEditingPanel: UIViewController {
    let contents = UIStackView()
    let scroll: UIScrollView = FeiPanelScrollView()
    let errorLabel = UILabel()
    let heading = UILabel()
    let leadingAction = UIButton(type: .system)
    let commitAction = UIButton(type: .system)
    let filters = UIStackView()
    let fileActions = UIStackView()
    private let header = UIStackView()
    private var refreshPending = false

    var editingHeight: CGFloat {
        guard isViewLoaded,availableColumnWidth > 32 else { return FeiLowPanelGeometry.height }
        let fit = CGSize(width:availableColumnWidth - 32,height:UIView.layoutFittingCompressedSize.height)
        let body = contents.systemLayoutSizeFitting(fit,withHorizontalFittingPriority:.required,
            verticalFittingPriority:.fittingSizeLevel).height
        let error = errorLabel.isHidden ? 0 : errorLabel.sizeThatFits(fit).height + 6
        let controls = max(44,header.bounds.height) + filters.bounds.height + 6 + body + error + 12
        let cap: CGFloat = traitCollection.preferredContentSizeCategory.isAccessibilityCategory ? 400 : 310
        return ceil(min(controls,cap) + view.safeAreaInsets.top + view.safeAreaInsets.bottom)
    }

    private func scheduleHeightUpdate() {
        guard !refreshPending else { return }
        refreshPending = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            refreshPending = false
            EditorHost.active?.updateObjectPanelHeight(self,height:editingHeight)
        }
    }
    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        scheduleHeightUpdate()
    }
    private let accentButtons = NSHashTable<UIButton>.weakObjects()
    var panelAccent: UIColor { EditorHost.active?.navigationCoordinator?.theme.accentColor ?? view.tintColor }
    private var selectedInk: UIColor { panelAccent.feiPanelSelectedInk(in:traitCollection) }
    override func loadView() {
        let surface = FeiEditingPanelSurface()
        surface.tintChanged = { [weak self] in self?.refreshPanelTint() }
        view = surface
    }
    func preservesOwnBackground(_ button:UIButton) { accentButtons.remove(button) }
    private func refreshPanelTint() {
        for button in accentButtons.allObjects {
            guard var config = button.configuration,button.accessibilityTraits.contains(.selected) else { continue }
            config.baseForegroundColor = selectedInk
            config.background.backgroundColor = panelAccent.withAlphaComponent(0.14)
            button.configuration = config
        }
    }


    private var columnWidth: NSLayoutConstraint?
    private var availableColumnWidth: CGFloat {
        min(FeiLowPanelGeometry.column,max(0,view.bounds.width - view.safeAreaInsets.left - view.safeAreaInsets.right))
    }
    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        columnWidth?.constant = availableColumnWidth
    }
    override func viewSafeAreaInsetsDidChange() {
        super.viewSafeAreaInsetsDidChange()
        columnWidth?.constant = availableColumnWidth
    }
    override func viewDidLoad() {
        super.viewDidLoad()
        navigationController?.setNavigationBarHidden(true, animated: false)
        view.backgroundColor = .systemBackground
        let divider = UIView()
        divider.backgroundColor = .separator
        fileActions.spacing = 2
        fileActions.isHidden = true
        for item in [heading,fileActions,leadingAction,commitAction] { header.addArrangedSubview(item) }
        header.alignment = .center
        header.spacing = 4
        heading.font = .preferredFont(forTextStyle:.headline)
        heading.adjustsFontForContentSizeCategory = true
        heading.accessibilityIdentifier = "fei.panel.title"
        heading.accessibilityTraits = .header
        heading.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        heading.lineBreakMode = .byTruncatingTail
        for button in [leadingAction, commitAction] {
            button.titleLabel?.font = .preferredFont(forTextStyle: .subheadline)
            button.titleLabel?.adjustsFontForContentSizeCategory = true
            button.setContentHuggingPriority(.required, for: .horizontal)
            button.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
            button.widthAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
        }
        contents.axis = .vertical
        contents.spacing = 5
        errorLabel.font = .preferredFont(forTextStyle: .footnote)
        errorLabel.textColor = .systemRed
        errorLabel.numberOfLines = 0
        errorLabel.isHidden = true
        let body = UIStackView(arrangedSubviews: [errorLabel, contents])
        body.axis = .vertical
        body.spacing = 6
        (scroll as? FeiPanelScrollView)?.contentChanged = { [weak self] in self?.scheduleHeightUpdate() }
        scroll.accessibilityIdentifier = "fei.object.content-scroll"
        scroll.contentInsetAdjustmentBehavior = .never
        scroll.keyboardDismissMode = .onDrag
        scroll.alwaysBounceVertical = false
        scroll.bounces = false
        filters.axis = .vertical
        for child in [divider,header,filters,scroll] { child.translatesAutoresizingMaskIntoConstraints = false; view.addSubview(child) }
        body.translatesAutoresizingMaskIntoConstraints = false
        scroll.addSubview(body)
        let guides = view.safeAreaLayoutGuide
        let column = UILayoutGuide()
        view.addLayoutGuide(column)
        let fill = column.widthAnchor.constraint(equalToConstant:availableColumnWidth)
        columnWidth = fill
        NSLayoutConstraint.activate([
            column.centerXAnchor.constraint(equalTo:guides.centerXAnchor),
            column.topAnchor.constraint(equalTo:guides.topAnchor),column.bottomAnchor.constraint(equalTo:guides.bottomAnchor),
            fill,
            divider.topAnchor.constraint(equalTo:view.topAnchor),divider.heightAnchor.constraint(equalToConstant:1 / UIScreen.main.scale),
            divider.leadingAnchor.constraint(equalTo:view.leadingAnchor),divider.trailingAnchor.constraint(equalTo:view.trailingAnchor),
            header.topAnchor.constraint(equalTo:guides.topAnchor,constant:8),header.leadingAnchor.constraint(equalTo:column.leadingAnchor,constant:16),
            header.trailingAnchor.constraint(equalTo:column.trailingAnchor,constant:-16),
            filters.topAnchor.constraint(equalTo:header.bottomAnchor),filters.leadingAnchor.constraint(equalTo:header.leadingAnchor),
            filters.trailingAnchor.constraint(equalTo:header.trailingAnchor),scroll.topAnchor.constraint(equalTo:filters.bottomAnchor),scroll.leadingAnchor.constraint(equalTo:column.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo:column.trailingAnchor),scroll.bottomAnchor.constraint(equalTo:guides.bottomAnchor),
            body.leadingAnchor.constraint(equalTo:scroll.contentLayoutGuide.leadingAnchor,constant:16),
            body.trailingAnchor.constraint(equalTo:scroll.contentLayoutGuide.trailingAnchor,constant:-16),
            body.topAnchor.constraint(equalTo:scroll.contentLayoutGuide.topAnchor,constant:2),
            body.bottomAnchor.constraint(equalTo:scroll.contentLayoutGuide.bottomAnchor,constant:-8),
            body.widthAnchor.constraint(equalTo:scroll.frameLayoutGuide.widthAnchor,constant:-32)
        ])
    }

    func positionBackButton(_ isBack: Bool) {
        let target = isBack ? 0 : header.arrangedSubviews.count - 2
        if header.arrangedSubviews[target] !== leadingAction {
            header.removeArrangedSubview(leadingAction)
            header.insertArrangedSubview(leadingAction, at: target)
        }
    }

    func headerButton(_ button:UIButton,text:String,symbol:String? = nil) {
        var config = UIButton.Configuration.plain()
        config.contentInsets = .init(top:0,leading:4,bottom:0,trailing:4)
        config.title = symbol == nil ? text : nil
        if let symbol {
            config.image = UIImage(systemName:symbol,withConfiguration:UIImage.SymbolConfiguration(pointSize:16,weight:.medium))
            config.baseForegroundColor = .label
            config.background.backgroundColor = .tertiarySystemFill
            config.background.cornerRadius = 17
            config.background.backgroundInsets = .init(top:5,leading:5,bottom:5,trailing:5)
        } else {
            config.baseForegroundColor = .label
            config.background.backgroundColor = .tertiarySystemFill
            config.background.cornerRadius = 17
            config.background.backgroundInsets = .init(top:5,leading:0,bottom:5,trailing:0)
            config.contentInsets = .init(top:0,leading:11,bottom:0,trailing:11)
            config.titleTextAttributesTransformer = .init { attrs in
                var attrs = attrs
                attrs.font = .preferredFont(forTextStyle:.subheadline)
                return attrs
            }
        }
        button.configuration = config
        button.accessibilityLabel = text
    }

    func showError(_ message: String?) {
        let changed = errorLabel.text != message
        errorLabel.text = message
        errorLabel.isHidden = message?.isEmpty != false
        if changed, let message, !message.isEmpty {
            scroll.setContentOffset(.zero, animated: false)
            UIAccessibility.post(notification: .announcement, argument: message)
        }
    }

    func revealInput(_ input: UIView) {
        DispatchQueue.main.async { [weak self, weak input] in
            guard let self, let input, input.isFirstResponder else { return }
            self.scroll.scrollRectToVisible(input.convert(input.bounds, to:self.scroll).insetBy(dx:0,dy:-4), animated:false)
        }
    }

    func group(_ views: [UIView], horizontal: Bool = false, equal: Bool = false) -> UIStackView {
        let stack = UIStackView(arrangedSubviews: views)
        stack.axis = horizontal ? .horizontal : .vertical
        stack.spacing = horizontal ? 6 : 1
        if equal { stack.distribution = .fillEqually }
        stack.isLayoutMarginsRelativeArrangement = true
        stack.directionalLayoutMargins = NSDirectionalEdgeInsets(top:0,leading:9,bottom:0,trailing:9)
        stack.backgroundColor = .secondarySystemFill
        stack.layer.cornerRadius = 12
        stack.layer.cornerCurve = .continuous
        return stack
    }

    func labeled(_ title: String, _ child: UIView, vertical: Bool = false) -> UIStackView {
        let label = UILabel()
        label.text = title
        label.numberOfLines = 0
        label.font = .preferredFont(forTextStyle:.subheadline)
        label.adjustsFontForContentSizeCategory = true
        label.textColor = .secondaryLabel
        label.setContentHuggingPriority(.required, for:.horizontal)
        let stack = UIStackView(arrangedSubviews:[label,child])
        stack.axis = vertical ? .vertical : .horizontal
        stack.spacing = vertical ? 3 : 10
        stack.alignment = vertical ? .fill : .center
        let height = stack.heightAnchor.constraint(greaterThanOrEqualToConstant:44)
        height.priority = .defaultHigh
        height.isActive = true
        child.accessibilityLabel = title
        label.isAccessibilityElement = false
        return stack
    }

    func configure(_ button: UIButton, title: String, icon: String? = nil, selected: Bool = false) {
        var config = UIButton.Configuration.plain()
        config.title = title
        config.image = icon.flatMap { UIImage(systemName:$0) }
        config.imagePadding = 5
        config.contentInsets = .init(top:5,leading:4,bottom:5,trailing:4)
        config.baseForegroundColor = selected ? selectedInk : .label
        config.background.backgroundColor = selected ? panelAccent.withAlphaComponent(0.14) : .clear
        config.background.cornerRadius = 9
        config.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { original in
            var copy = original
            copy.font = .preferredFont(forTextStyle:.subheadline)
            return copy
        }
        accentButtons.add(button)
        button.configuration = config
        button.accessibilityTraits = selected ? [.button,.selected] : .button
    }
}
