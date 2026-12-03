import UIKit
import UniformTypeIdentifiers

@MainActor
final class FeiObjectForm: FeiObjectEditingPanel, UITextFieldDelegate, UITextViewDelegate, UIAdaptivePresentationControllerDelegate {
    struct Request: Decodable {
        struct Field: Decodable, Equatable {
            struct Option: Decodable, Equatable { let value: String; let title: String; let swatch: [CGFloat]? }
            let key: String; let title: String; let kind: String; let value: String
            let options: [Option]?
            let value_title: String?
            let max_length: Int?
            let offset: Int?
            let date_mode: String?
            let enabled: Bool?
            let minimum: Float?; let maximum: Float?
            let path: String?; let rect: [CGFloat]?
            let search_key: String?; let search_text: String?; let search_placeholder: String?
        }
        let serial: UInt64; let kind: String; let title: String
        let live: Bool; let save: String; let cancel: String; let done: String
        let fields: [Field]
        let file_name: String?
        let error: String?
        let initial: String?
    }
    private static weak var active: FeiObjectForm?
    private static var generation: UInt64 = 0
    private var request: Request
    private var inputs: [String: UIView] = [:]
    var inputReturn: (() -> Void)?
    private var waiting = false
    private var groups: [String:UIStackView] = [:]
    private var fields: [String:UIView] = [:]
    private var dimensionInputs: [String:UITextField] = [:]
    private let undoEdit = UIButton(type:.system)
    private var railWidths: [String:NSLayoutConstraint] = [:]
    private var languageBrowser: UIStackView?
    private let optionsBody = UIStackView()
    private let search = UISearchTextField()
    private var optionField: String?
    private var lastRendered: [String:Request.Field] = [:]
    private var focusedInitialField = false
    private var formulaHeight: NSLayoutConstraint?

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        if let text = inputs["source"] as? UITextView,let formulaHeight,text.bounds.width > 0 {
            let needed = text.sizeThatFits(.init(width:text.bounds.width,height:.greatestFiniteMagnitude)).height
            let h = ceil(max(44,min(needed,128)))
            if abs(formulaHeight.constant - h) > 1 { formulaHeight.constant = h }
            text.isScrollEnabled = needed > h
        }
        guard scroll.bounds.width > 28 else { return }
        let usableWidth = scroll.bounds.width - 28
        let largeText = traitCollection.preferredContentSizeCategory.isAccessibilityCategory
        // Each pair wraps at its own content width. A narrow split window can
        // still accommodate two short dimension fields or a reminder button.
        let minimums: [(String, CGFloat)] = [
            ("countdown-options", 232), ("file-view", 312), ("image-tools", 226),
            ("dimensions", 220), ("duration-summary", 314), ("reminder-date", 296), ("reminder-alert", 250), ("code-heading", 260), ("button-style", 265)
        ]
        for (key, minimum) in minimums {
            let vertical = largeText || usableWidth < minimum
            groups[key]?.axis = vertical ? .vertical : .horizontal
        }
        dimensionSeparator?.isHidden = groups["dimensions"]?.axis == .vertical ||
            fields["width"]?.isHidden != false || fields["height"]?.isHidden != false
        let compact = largeText || usableWidth < 295
        for key in ["when","end"] {
            if let line = fields[key] as? UIStackView {
                line.axis = compact ? .vertical : .horizontal
                line.alignment = compact ? .leading : .center
            }
        }
    }

    init(_ request: Request) { self.request = request; super.init(nibName:nil,bundle:nil) }
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }
    override func viewDidLoad() {
        super.viewDidLoad()
        view.accessibilityIdentifier = "fei.object.form"
        leadingAction.accessibilityIdentifier = "fei.object.cancel"
        commitAction.accessibilityIdentifier = "fei.object.save"
        errorLabel.accessibilityIdentifier = "fei.object.error"
        leadingAction.addAction(UIAction { [weak self] _ in self?.cancelOrBack() }, for:.touchUpInside)
        commitAction.addAction(UIAction { [weak self] _ in self?.save() }, for:.touchUpInside)
        fileActions.addArrangedSubview(undoEdit)
        headerButton(undoEdit,text:localized("撤销","Undo"),symbol:"arrow.uturn.backward")
        undoEdit.widthAnchor.constraint(equalToConstant:44).isActive = true
        undoEdit.heightAnchor.constraint(equalToConstant:44).isActive = true
        undoEdit.accessibilityIdentifier = "fei.object.undo"
        undoEdit.addAction(UIAction { _ in EditorHost.active?.navigationCoordinator?.undoPanelEdit() },for:.touchUpInside)
        update(request)
    }
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        focusInitialField()
    }
    private func focusInitialField() {
        guard !focusedInitialField,view.window != nil else { return }
        focusedInitialField = true
        if let key = request.initial, let field = request.fields.first(where: { $0.key == key && $0.enabled != false && $0.search_key != nil }) {
            showOptions(field)
        } else if request.kind == "equation", let input = inputs["source"] as? UITextView {
            input.becomeFirstResponder()
        }
    }
    private func cancelOrBack() {
        if optionField != nil { closeOptions() } else { cancel() }
    }
    private var attachmentTitle: String {
        guard let filename = request.file_name else { return localized("附件","Attachment") }
        guard let type = UTType(filenameExtension:(filename as NSString).pathExtension) else { return localized("文件","File") }
        if type.conforms(to:.movie) { return localized("视频","Video") }
        if type.conforms(to:.audio) { return localized("音频","Audio") }
        return type.conforms(to:.pdf) ? "PDF" : localized("文件","File")
    }
    func updateUndoAvailability() { undoEdit.isEnabled = EditorHost.active?.panelCanUndo == true }
    private func header() {
        updateUndoAvailability()
        let back = optionField != nil
        positionBackButton(back)
        fileActions.isHidden = !request.live || back
        heading.text = back ? request.fields.first(where:{ $0.key == optionField })?.title : (request.kind == "file-preview" ? attachmentTitle : request.title)
        leadingAction.isHidden = request.live && !back
        headerButton(leadingAction,text:back ? localized("返回","Back") : request.cancel,symbol:back ? "chevron.backward" : "xmark")
        commitAction.isHidden = back
        headerButton(commitAction,text:request.live ? localized("关闭","Close") : request.done,symbol:request.live ? "xmark" : "checkmark")
        commitAction.isEnabled = !waiting
        leadingAction.isEnabled = !waiting
    }
    private func localized(_ chinese:String, _ english:String) -> String {
        EditorHost.active?.navigationCoordinator?.localized(chinese,english) ?? english
    }
    private func update(_ next: Request) {
        request = next
        guard isViewLoaded else { return }
        // A live field can acknowledge its final edit while the close command is
        // already queued. Only validation failure reopens the submit button.
        if next.error?.isEmpty == false { waiting = false }
        header()
        let present = Set(next.fields.map(\.key))
        for (key, row) in fields { row.isHidden = !present.contains(key) }
        for field in next.fields {
            if fields[field.key] == nil { install(field) }
            if lastRendered[field.key] != field { refresh(field) }
            lastRendered[field.key] = field
        }
        dimensionSeparator?.isHidden = !present.contains("height") || !present.contains("width")
        for group in groups.values {
            group.isHidden = optionField != nil || group.arrangedSubviews.allSatisfy { $0.isHidden }
        }
        if next.kind == "countdown" { updateDurationPresets() }
        if let key = optionField, let field = next.fields.first(where:{ $0.key == key }) { renderSearchResults(field) }
        if let crop = inputs["crop"] as? FeiImageCrop { commitAction.isEnabled = crop.hasSourceImage && !waiting }
        showError(next.error)
    }
    @objc private func cancel() { finish("object-close") }
    @objc private func save() { finish("object-submit") }
    private func finish(_ action: String) {
        guard !waiting else { return }
        waiting = true
        view.endEditing(true)
        commitAction.isEnabled = false
        leadingAction.isEnabled = false
        send(action)
    }
    private func send(_ action: String, key: String? = nil, value: String? = nil) {
        var command: [String: Any] = ["action":action,"selection_serial":request.serial]
        if let key,let value,let data = try? JSONSerialization.data(withJSONObject: ["key":key,"value":value]) { command["value"] = String(data: data,encoding: .utf8) }
        guard let data = try? JSONSerialization.data(withJSONObject: command),let json = String(data: data,encoding: .utf8) else { return }
        DispatchQueue.main.async { json.withCString { fei_ios_command($0) } }
    }
    @objc private func textChanged(_ field: UITextField) {
        guard let key = inputs.first(where: { $0.value === field })?.key else { return }
        send("object-edit",key: key,value: field.text ?? "")
    }
    @objc private func toggleChanged(_ control: UISwitch) {
        guard let key = inputs.first(where: { $0.value === control })?.key else { return }
        send("object-edit",key: key,value: control.isOn ? "true" : "false")
    }
    @objc private func sliderChanged(_ control: UISlider) {
        guard let key = inputs.first(where: { $0.value === control })?.key else { return }
        send("object-edit",key: key,value: String(control.value))
        updateSliderLabel(control)
    }
    @objc private func sliderEnded(_ control: UISlider) { send("object-action",key: "resize-end",value: "") }
    private func updateSliderLabel(_ control: UISlider) {
        guard let key = inputs.first(where: { $0.value === control })?.key,request.fields.contains(where: { $0.key == key }) else { return }
        control.accessibilityValue = String(Int(control.value.rounded()))
        if let number = dimensionInputs[key], !number.isFirstResponder { number.text = control.accessibilityValue }
    }
    @objc private func dateChanged(_ control: UIDatePicker) {
        guard let key = inputs.first(where: { $0.value === control })?.key else { return }
        send("object-edit",key: key,value: String(Int64(control.date.timeIntervalSince1970*1000)))
    }
    func textViewDidChange(_ textView: UITextView) {
        guard let key = inputs.first(where: { $0.value === textView })?.key else { return }
        send("object-edit",key: key,value: textView.text)
        view.setNeedsLayout()
    }
    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        if dimensionInputs.values.contains(textField) { textField.resignFirstResponder(); return true }
        let fields = request.fields.compactMap { inputs[$0.key] as? UITextField }
        if let index = fields.firstIndex(where: { $0 === textField }),index+1 < fields.count { fields[index+1].becomeFirstResponder() }
        else { save() }
        return true
    }
    func textField(_ textField: UITextField, shouldChangeCharactersIn range: NSRange, replacementString string: String) -> Bool {
        guard let key = inputs.first(where: { $0.value === textField })?.key,let field = request.fields.first(where: { $0.key == key }),field.kind == "number" else { return true }
        guard string.unicodeScalars.allSatisfy({ (48...57).contains($0.value) }),let changed = Range(range,in: textField.text ?? "") else { return false }
        let value = (textField.text ?? "").replacingCharacters(in: changed,with: string)
        return field.max_length.map { value.count <= $0 } ?? true
    }
    private func arrangement(_ field: Request.Field) -> (String, Int, Bool) {
        if request.kind == "countdown",["mode","notify"].contains(field.key) { return ("countdown-options",0,true) }
        if request.kind == "file-preview" {
            if ["view","alignment"].contains(field.key) { return ("file-view",0,true) }
            if ["width","height","reset"].contains(field.key) { return ("dimensions",2,true) }
        }
        if request.kind == "image", ["width","reset","retry"].contains(field.key) || request.kind == "image" && field.key == "crop" && field.kind == "action" { return ("image-size",2,true) }
        if request.kind == "image" && ["caption","alignment"].contains(field.key) { return ("image-tools",1,true) }
        if request.kind == "reminder" {
            if ["whole","when"].contains(field.key) { return ("reminder-date",0,true) }
            if ["notify","advance","permission"].contains(field.key) { return ("reminder-alert",1,true) }
        }
        if request.kind == "code", ["caption","language"].contains(field.key) { return ("code-heading",0,true) }
        if request.kind == "button", ["action","color"].contains(field.key) { return ("button-style",1,true) }
        if request.kind == "file-preview", ["open","export"].contains(field.key) { return ("file-commands",3,true) }
        switch field.key {
        case "caption", "text", "source", "mode", "whole": return (field.key,0,false)
        case "language", "action", "alignment", "when", "end": return (field.key,1,false)
        case "minutes","days","hours","seconds": return ("duration-summary",1,true)
        case "width","height": return ("dimensions",2,false)
        case "wrap","folded","copy": return ("code-actions",2,true)
        case "url", "notify": return (field.key,2,false)
        case "advance": return (field.key,3,false)
        case "color": return (field.key,4,false)
        case "retry","reset": return ("image-actions",5,true)
        case "crop" where field.kind == "action": return ("image-actions",5,true)
        default: return (field.key,4,false)
        }
    }
    private let durations = [5,15,30]
    private var durationPresets: [Int:UIButton] = [:]

    private let durationUnits = UIStackView()
    private func updateDurationPresets() {
        guard let main = groups["duration-summary"] else { return }
        let minutes = request.fields.first { $0.key == "minutes" }
        main.isHidden = minutes == nil || optionField != nil
        guard let minutes else { return }
        if durationPresets.isEmpty {
            let controls = durations.map { value in
                let button = UIButton(type:.system)
                button.accessibilityIdentifier = "fei.object.duration.\(value)"
                button.heightAnchor.constraint(greaterThanOrEqualToConstant:44).isActive = true
                button.addAction(UIAction { [weak self] _ in self?.setDuration(value) },for:.touchUpInside)
                durationPresets[value] = button
                return button
            }
            let rail = group(controls,horizontal:true,equal:true)
            rail.setContentHuggingPriority(.required,for:.horizontal)
            rail.spacing = 0
            rail.directionalLayoutMargins = .zero
            rail.clipsToBounds = true
            main.addArrangedSubview(rail)
        }
        let exact = request.fields.filter { ["days","hours","seconds"].contains($0.key) }.allSatisfy { (Int($0.value) ?? 0) == 0 }
        for (value,button) in durationPresets {
            configure(button,title:localized("\(value)分","\(value)m"),selected:exact && Int(minutes.value) == value)
            button.configuration?.background.cornerRadius = 0
            button.configuration?.cornerStyle = .fixed
            button.isEnabled = minutes.enabled != false
        }
    }
    private func setDuration(_ value:Int) {
        let numbers = request.fields.filter { ["days","hours","minutes","seconds"].contains($0.key) }
        guard !waiting,numbers.count == 4,numbers.allSatisfy({ $0.enabled != false }) else { return }
        view.endEditing(true)
        for field in numbers {
            let next = field.key == "minutes" ? value : 0
            if Int(field.value) != next { send("object-edit",key:field.key,value:String(next)) }
        }
    }
    private weak var dimensionSeparator: UILabel?
    private var groupOrder: [String:Int] = [:]
    private func install(_ field: Request.Field) {
        let (name,order,horizontal) = arrangement(field)
        let section: UIStackView
        if let existing = groups[name] { section = existing }
        else {
            section = group([],horizontal:horizontal,equal:horizontal && !["countdown-options","file-view","image-tools","dimensions","duration-summary","reminder-date","reminder-alert","code-heading","button-style","image-size"].contains(name))
            if request.kind == "countdown" { section.directionalLayoutMargins = .init(top:0,leading:6,bottom:0,trailing:6) }
            if ["file-view","dimensions","image-tools","countdown-options","reminder-date","reminder-alert","code-heading","button-style","image-actions","image-size","file-commands","crop","color","duration-summary","action","language"].contains(name) {
                section.backgroundColor = .clear
                section.directionalLayoutMargins = .zero
                section.spacing = 8
            }
            groupOrder[name] = order
            let position = contents.arrangedSubviews.firstIndex { item in
                groups.first(where:{ $0.value === item }).flatMap { groupOrder[$0.key] }.map { $0 > order } ?? false
            } ?? contents.arrangedSubviews.count
            contents.insertArrangedSubview(section,at:position)
            groups[name] = section
        }
        let input: UIView
        let row: UIView
        switch field.kind {
        case "image-crop":
            let crop = FeiImageCrop { [weak self] key,value in self?.send("object-action",key:key,value:value) }
            crop.heightAnchor.constraint(equalToConstant:198).isActive = true
            input = crop; row = crop
        case "slider":
            let slider = UISlider()
            slider.minimumTrackTintColor = .secondaryLabel
            slider.addTarget(self,action:#selector(sliderChanged),for:.valueChanged)
            slider.addTarget(self,action:#selector(sliderEnded),for:[.touchUpInside,.touchUpOutside,.touchCancel])
            let number = UITextField()
            number.delegate = self
            number.keyboardType = .numbersAndPunctuation
            number.returnKeyType = .done
            number.font = .monospacedDigitSystemFont(ofSize:16,weight:.medium)
            number.accessibilityIdentifier = "fei.object." + field.key
            number.accessibilityLabel = field.title
            number.widthAnchor.constraint(greaterThanOrEqualToConstant:40).isActive = true
            dimensionInputs[field.key] = number
            let value = labeled(field.key == "width" ? localized("宽","Width") : localized("高","Height"),number)
            value.spacing = 4
            let pair = UIStackView(arrangedSubviews:[value,slider])
            pair.axis = request.kind == "file-preview" ? .vertical : .horizontal
            pair.spacing = 3
            input = slider; row = pair
        case "date":
            let date = UIDatePicker()
            date.calendar = Calendar(identifier:.gregorian)
            date.preferredDatePickerStyle = .compact
            date.minimumDate = Date(timeIntervalSince1970:-62_135_596_800)
            date.maximumDate = Date(timeIntervalSince1970:253_402_300_799)
            date.addTarget(self,action:#selector(dateChanged),for:.valueChanged)
            let line = labeled(field.title,date)
            date.setContentHuggingPriority(.required,for:.horizontal)
            date.setContentCompressionResistancePriority(.required,for:.horizontal)
            (line.arrangedSubviews.first as? UILabel)?.setContentHuggingPriority(.defaultLow,for:.horizontal)
            input = date; row = request.kind == "reminder" ? date : line
        case "multiline":
            let text = UITextView()
            text.font = .monospacedSystemFont(ofSize:UIFont.preferredFont(forTextStyle:.body).pointSize,weight:.regular)
            text.adjustsFontForContentSizeCategory = true
            text.backgroundColor = .clear
            text.autocapitalizationType = .none; text.autocorrectionType = .no
            text.smartQuotesType = .no; text.smartDashesType = .no
            text.delegate = self
            formulaHeight = text.heightAnchor.constraint(equalToConstant:44)
            formulaHeight?.isActive = true
            input = text; row = labeled(field.title,text,vertical:true)
        case "text","number","url":
            let text = UITextField()
            text.font = .preferredFont(forTextStyle:.body)
            text.adjustsFontForContentSizeCategory = true
            text.clearButtonMode = field.kind == "number" ? .never : .whileEditing
            text.returnKeyType = field.kind == "url" ? .done : .next
            text.delegate = self
            text.addTarget(self,action:#selector(textChanged),for:.editingChanged)
            if field.kind == "url" {
                text.textContentType = .URL; text.keyboardType = .URL
                text.autocapitalizationType = .none; text.autocorrectionType = .no
            }
            if field.kind == "number" {
                text.keyboardType = .numberPad
                text.font = .monospacedDigitSystemFont(ofSize:18,weight:.medium)
                text.placeholder = "0"
                text.textAlignment = .center
            }
            if field.key == "caption" {
                text.placeholder = field.title
                text.setContentCompressionResistancePriority(.defaultLow,for:.horizontal)
                input = text; row = text
            } else {
                let line = labeled(field.title,text,vertical:field.kind == "number")
                if field.kind == "number", let label=line.arrangedSubviews.first as? UILabel {
                    label.textAlignment = .center
                    label.setContentHuggingPriority(.defaultLow,for:.horizontal)
                }
                input = text; row = line
            }
        case "info":
            let label = UILabel()
            label.font = .preferredFont(forTextStyle:.subheadline)
            label.numberOfLines = 0
            input = label; row = labeled(field.title,label)
        case "choice" where field.key == "color" && request.kind == "countdown":
            let colors = UIStackView()
            colors.distribution = .fillEqually
            input = colors; row = colors
        case "choice" where field.key == "color":
            let button = UIButton(type:.system)
            button.showsMenuAsPrimaryAction = true
            button.contentHorizontalAlignment = .trailing
            let line = labeled(field.title,button)
            input = button; row = line
        case "choice" where ["alignment","mode","action","view"].contains(field.key):
            let choices = UIStackView()
            choices.distribution = .fillEqually
            choices.spacing = 0
            choices.backgroundColor = .tertiarySystemFill
            choices.layer.cornerRadius = 15
            choices.layer.cornerCurve = .continuous
            choices.clipsToBounds = true
            let flexible = UIView()
            flexible.setContentHuggingPriority(.defaultLow,for:.horizontal)
            let trailing = field.key == "alignment" && ["file-preview","image"].contains(request.kind)
            let line = UIStackView(arrangedSubviews:trailing ? [flexible,choices] : [choices,flexible])
            let natural = choices.widthAnchor.constraint(equalToConstant:144)
            natural.priority = .defaultHigh
            natural.isActive = true
            railWidths[field.key] = natural
            input = choices; row = line
        default:
            let button = UIButton(type:.system)
            button.heightAnchor.constraint(greaterThanOrEqualToConstant:44).isActive = true
            button.addAction(UIAction { [weak self] _ in self?.activate(field.key) },for:.touchUpInside)
            if field.key == "language" {
                button.contentHorizontalAlignment = .trailing
                input = button; row = button
            } else { input = button; row = button }
        }
        if field.kind != "image-crop" { input.accessibilityIdentifier = "fei.object.\(field.key)" }
        input.accessibilityLabel = field.title
        if input !== row { row.accessibilityIdentifier = "fei.object.row.\(field.key)" }
        inputs[field.key] = input
        fields[field.key] = row
        if name == "duration-summary" {
            let keys = ["days","hours","minutes","seconds"]
            if durationUnits.superview == nil {
                durationUnits.distribution = .fillEqually
                section.distribution = .fillEqually
                durationUnits.spacing = 2
                section.addArrangedSubview(durationUnits)
            }
            let rank = keys.firstIndex(of:field.key) ?? 0
            let index = keys.prefix(rank).compactMap { fields[$0] }.count
            durationUnits.insertArrangedSubview(row,at:index)
        } else if name == "dimensions", field.key == "height", let reset = fields["reset"], let index = section.arrangedSubviews.firstIndex(of:reset) {
            section.insertArrangedSubview(row,at:index)
        } else if field.key == "whole" || field.key == "notify" && name == "reminder-alert" {
            section.insertArrangedSubview(row,at:0)
        } else if field.key == "advance", let permission = fields["permission"], let index = section.arrangedSubviews.firstIndex(of:permission) {
            section.insertArrangedSubview(row,at:index)
        } else {
            section.addArrangedSubview(row)
        }
        if name == "dimensions",field.key == "height",let other = fields["width"] {
            // Both fields must already belong to the dimensions group.
            let equal = other.widthAnchor.constraint(equalTo:row.widthAnchor)
            equal.priority = .defaultHigh
            equal.isActive = true
        }
    }
    private func refresh(_ field: Request.Field) {
        guard let input = inputs[field.key] else { return }
        (input as? UIControl)?.isEnabled = field.enabled != false
        switch input {
        case let text as UITextField:
            if !text.isFirstResponder {
                if field.kind == "slider",let value = Double(field.value) { text.text = String(Int(value.rounded())) }
                else { text.text = field.value }
            }
        case let text as UITextView:
            text.isEditable = field.enabled != false
            if !text.isFirstResponder { text.text = field.value }
        case let slider as UISlider:
            if !slider.isTracking {
                slider.minimumValue = field.minimum ?? 0; slider.maximumValue = field.maximum ?? 1
                slider.value = Float(field.value) ?? slider.minimumValue
                updateSliderLabel(slider)
            }
        case let date as UIDatePicker:
            date.datePickerMode = field.date_mode == "date" ? .date : .dateAndTime
            date.timeZone = TimeZone(secondsFromGMT:field.offset ?? 0)
            if let ms = Double(field.value),abs(date.date.timeIntervalSince1970-ms/1000) > 0.5 { date.date = Date(timeIntervalSince1970:ms/1000) }
            if let wrapper = fields[field.key] as? UIStackView {
                (wrapper.arrangedSubviews.first as? UILabel)?.text = field.title.replacingOccurrences(of:" (GMT",with:"\n(GMT")
            }
        case let toggle as UISwitch: toggle.isOn = field.value == "true"
        case let crop as FeiImageCrop:
            crop.update(field)
            commitAction.isEnabled = crop.hasSourceImage && !waiting
        case let label as UILabel: label.text = field.value
        case let stack as UIStackView: renderChoices(field,in:stack)
        case let button as UIButton:
            if request.kind == "file-preview", ["open","export"].contains(field.key) {
                let title = field.key == "open" ? localized("打开" + attachmentTitle,"Open " + attachmentTitle) : field.title
                configure(button,title:field.key == "export" ? localized("分享","Share") : localized("打开","Open"),icon:field.key == "export" ? "square.and.arrow.up" : "arrow.up.right.square")
                button.accessibilityLabel = field.key == "export" ? localized("分享附件","Share attachment") : title
                return
            }
            if field.key == "color",field.kind == "choice" {
                configureColor(button,field:field)
                return
            }
            let selected = field.kind == "toggle" && field.value == "true"
            let symbol = ["wrap":"arrow.turn.down.left","folded":"chevron.up.chevron.down","copy":"doc.on.doc","crop":"crop","reset":"arrow.counterclockwise","permission":"bell.badge","open":"arrow.up.right.square","export":"square.and.arrow.up","retry":"arrow.clockwise","language":"chevron.up.chevron.down","notify":selected ? "bell.fill" : "bell","whole":"calendar"][field.key]
            let current = field.options?.first(where:{ $0.value == field.value })?.title ?? field.value_title ?? field.value
            let title = field.key == "notify" ? localized("提醒","Notify") : field.key == "language" ? current : field.kind == "choice" ? [field.title,current].filter { !$0.isEmpty }.joined(separator:" · ") : field.title
            let iconOnly = ["reset","permission","crop"].contains(field.key)
            configure(button,title:iconOnly ? "" : title,icon:symbol,selected:selected)
            if ["notify","whole"].contains(field.key) {
                button.contentHorizontalAlignment = .leading
                button.configuration?.background.backgroundColor = .clear
                preservesOwnBackground(button)
            }
            if iconOnly { button.setContentHuggingPriority(.required,for:.horizontal) }
            button.accessibilityLabel = field.title
            if field.kind == "toggle" {
                button.accessibilityValue = selected ? localized("开启","On") : localized("关闭","Off")
                button.accessibilityTraits.insert(.toggleButton)
            } else { button.accessibilityValue = field.kind == "choice" ? current : nil }
            if field.kind == "choice" && field.search_key == nil {
                button.menu = UIMenu(children:(field.options ?? []).map { option in
                    UIAction(title:option.title,state:option.value == field.value ? .on : .off) { [weak self] _ in self?.editChoice(field.key,option.value) }
                })
                button.showsMenuAsPrimaryAction = true
            }
        default: break
        }
    }
    private func swatch(_ option:Request.Field.Option?) -> UIColor? {
        guard let c = option?.swatch,c.count == 4 else { return nil }
        return UIColor(red:c[0],green:c[1],blue:c[2],alpha:c[3])
    }
    private func configureColor(_ button:UIButton,field:Request.Field) {
        let options = field.options ?? []
        let selected = options.first { $0.value.caseInsensitiveCompare(field.value) == .orderedSame }
        var ink = swatch(selected)
        if ink == nil, field.value.hasPrefix("#"),field.value.count == 7,let hex = UInt32(field.value.dropFirst(),radix:16) {
            ink = UIColor(red:CGFloat(hex >> 16)/255,green:CGFloat((hex >> 8) & 255)/255,blue:CGFloat(hex & 255)/255,alpha:1)
        }
        let name = selected?.title ?? field.value_title ?? field.value
        configure(button,title:name,icon:"circle.fill")
        let dot = UIImage(systemName:"circle.fill",withConfiguration:UIImage.SymbolConfiguration(pointSize:13))
        button.configuration?.image = dot?.withTintColor(ink ?? .secondaryLabel,renderingMode:.alwaysOriginal)
        button.accessibilityLabel = field.title
        button.accessibilityValue = name
        button.menu = UIMenu(children:options.map { option in
            let image = swatch(option).flatMap { dot?.withTintColor($0,renderingMode:.alwaysOriginal) }
            let action = UIAction(title:option.title,image:image,state:selected?.value == option.value ? .on : .off) { [weak self] _ in self?.editChoice(field.key,option.value) }
            action.accessibilityIdentifier = "fei.object.option." + option.value
            return action
        })
    }
    private func renderChoices(_ field: Request.Field,in stack: UIStackView) {
        for old in stack.arrangedSubviews { old.removeFromSuperview() }
        let buttons = (field.options ?? []).map { optionButton($0,field:field) }
        for button in buttons { stack.addArrangedSubview(button) }
        let widest = buttons.map { $0.intrinsicContentSize.width }.max() ?? 44
        let minimum: CGFloat = field.key == "alignment" ? 44 : 62
        railWidths[field.key]?.constant = max(minimum,widest+12) * CGFloat(buttons.count)
    }
    private func optionButton(_ option: Request.Field.Option,field: Request.Field) -> UIButton {
        let button = UIButton(type:.system)
        button.accessibilityIdentifier = "fei.object.option.\(option.value)"
        button.isEnabled = field.enabled != false
        let selected = field.key == "color" ? field.value.caseInsensitiveCompare(option.value) == .orderedSame : field.value == option.value
        let alignment = ["left":"text.alignleft","center":"text.aligncenter","right":"text.alignright"][option.value]
        let title = request.kind == "countdown" && field.key == "mode" ? (option.value == "date" ? localized("日期","Date") : localized("时长","Duration")) : option.title
        configure(button,title:alignment == nil ? title : "",icon:alignment,selected:selected)
        if var config = button.configuration {
            if field.key == "alignment" {
                config.background.backgroundInsets = .init(top:6,leading:4,bottom:6,trailing:4)
                config.background.cornerRadius = 9
                button.widthAnchor.constraint(greaterThanOrEqualToConstant:44).isActive = true
            } else {
                config.background.cornerRadius = 0
            }
            config.cornerStyle = .fixed
            button.configuration = config
        }
        if field.key == "color" {
            let image = UIImage(systemName:selected ? "checkmark.circle.fill" : "circle.fill",withConfiguration:UIImage.SymbolConfiguration(pointSize:22))
            button.configuration?.title = nil
            button.configuration?.image = image?.withTintColor(swatch(option) ?? .secondaryLabel,renderingMode:.alwaysOriginal)
            button.configuration?.background.backgroundColor = .clear
            preservesOwnBackground(button)
        }
        button.accessibilityLabel = title
        button.heightAnchor.constraint(greaterThanOrEqualToConstant:44).isActive = true
        button.addAction(UIAction { [weak self] _ in self?.editChoice(field.key,option.value) },for:.touchUpInside)
        return button
    }
    private func activate(_ key: String) {
        guard !waiting, let field = request.fields.first(where:{ $0.key == key }), field.enabled != false else { return }
        if field.search_key != nil { showOptions(field); return }
        if field.kind == "toggle" { send("object-edit",key:key,value:field.value == "true" ? "false" : "true"); return }
        if field.kind == "action" {
            view.endEditing(true)
            if key == "copy" { waiting = true }
            send("object-action",key:key,value:"")
        }
    }
    private func editChoice(_ key:String,_ value:String) {
        guard !waiting,let field = request.fields.first(where:{ $0.key == key }),field.enabled != false,
              field.options?.contains(where:{ $0.value == value }) == true else { return }
        view.endEditing(true)
        send("object-edit",key:key,value:value)
    }
    private func showOptions(_ field: Request.Field) {
        guard field.enabled != false, let key = field.search_key else { return }
        view.endEditing(true)
        optionField = field.key
        for section in groups.values { section.isHidden = true }
        header()
        search.accessibilityIdentifier = "fei.object.\(key)"
        search.placeholder = field.search_placeholder
        search.text = field.search_text
        search.autocorrectionType = .no; search.autocapitalizationType = .none
        if languageBrowser == nil {
            optionsBody.axis = .vertical
            search.addTarget(self,action:#selector(searchChanged),for:.editingChanged)
            filters.addArrangedSubview(search)
            let browser = UIStackView(arrangedSubviews:[optionsBody])
            browser.axis = .vertical; browser.spacing = 4
            search.heightAnchor.constraint(equalToConstant:38).isActive = true
            contents.addArrangedSubview(browser)
            languageBrowser = browser
        }
        search.isHidden = false
        languageBrowser?.isHidden = false
        renderSearchResults(field)
        scroll.setContentOffset(.zero,animated:false)
    }
    @objc private func searchChanged() {
        guard let field = request.fields.first(where:{ $0.key == optionField }),let key = field.search_key else { return }
        send("object-edit",key:key,value:search.text ?? "")
    }
    private var renderedOptions: [Request.Field.Option]?
    private var renderedSelection: String?
    private func renderSearchResults(_ field: Request.Field) {
        let options = field.options ?? []
        guard renderedOptions != options || renderedSelection != field.value else { return }
        renderedOptions = options; renderedSelection = field.value
        for old in optionsBody.arrangedSubviews { old.removeFromSuperview() }
        if options.isEmpty {
            let label = UILabel()
            label.text = localized("没有匹配的语言","No matching languages")
            label.textColor = .secondaryLabel
            optionsBody.addArrangedSubview(label)
        }
        for option in options {
            let button = UIButton(type:.system)
            configure(button,title:option.title,icon:option.value == field.value ? "checkmark" : nil,selected:option.value == field.value)
            button.accessibilityIdentifier = "fei.object.option.\(option.value)"
            button.contentHorizontalAlignment = .leading
            button.heightAnchor.constraint(greaterThanOrEqualToConstant:44).isActive = true
            button.addAction(UIAction { [weak self] _ in self?.editChoice(field.key,option.value); self?.closeOptions() },for:.touchUpInside)
            optionsBody.addArrangedSubview(button)
        }
    }
    private func closeOptions() {
        search.resignFirstResponder()
        optionField = nil
        search.isHidden = true
        languageBrowser?.isHidden = true
        update(request)
        scroll.setContentOffset(.zero,animated:false)
    }
    func textFieldDidBeginEditing(_ textField: UITextField) {
        revealInput(textField)
        if dimensionInputs.values.contains(textField) {
            DispatchQueue.main.async { [weak textField] in
                if textField?.isFirstResponder == true { textField?.selectAll(nil) }
            }
        }
    }
    func textFieldDidEndEditing(_ textField: UITextField) {
        guard let key = dimensionInputs.first(where:{ $0.value === textField })?.key,
              let field = request.fields.first(where:{ $0.key == key && $0.kind == "slider" }) else { return }
        let previous = Float(field.value) ?? 0
        guard let value = Float(textField.text ?? ""),value.isFinite else {
            textField.text = String(Int(previous.rounded()))
            return
        }
        let target = max(field.minimum ?? 0,min(field.maximum ?? value,value))
        textField.text = String(Int(target.rounded()))
        guard abs(previous - target) >= 0.5 else { return }
        send("object-edit",key:key,value:String(target))
        send("object-action",key:"resize-end",value:"")
    }
    func textViewDidBeginEditing(_ textView: UITextView) { revealInput(textView) }
    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) { send("object-close") }
    var handoffPage: String? {
        if optionField == "language" { return "language" }
        return request.fields.contains(where:{ $0.kind == "image-crop" }) ? "crop" : nil
    }

    static func enqueue(_ request: Request) {
        let resumeLanguage = EditorHost.handoffPanelPage == "language"
        let returnInput = EditorHost.handoffPanelReturn
        generation &+= 1
        let current = generation
        DispatchQueue.main.async {
            guard generation == current else { return }
            if let active,active.request.serial == request.serial,
               let nav = active.navigationController,
               active.request.kind == request.kind && active.request.live == request.live && (nav.presentingViewController != nil || nav === EditorHost.active?.editingPanel) {
                active.update(request); return
            }
            let previousControls = EditorHost.active?.editingPanel?.topViewController as? FeiEditorControls
            let restore = active?.inputReturn ?? EditorHost.active?.navigationCoordinator?.captureEditorInputReturn(force:returnInput || previousControls?.returnsInput == true)
            if let nav = active?.navigationController,nav === EditorHost.active?.editingPanel { EditorHost.active?.removeEditingPanel(nav) }
            guard let host = EditorHost.active?.navigationController?.topViewController else { return }
            host.view.endEditing(true)
            let present = {
                guard generation == current else { return }
                let controller = FeiObjectForm(request)
                if resumeLanguage,let choice = request.fields.first(where:{ $0.key == "language" }) {
                    controller.loadViewIfNeeded()
                    controller.showOptions(choice)
                }
                controller.inputReturn = restore
                active = controller
                let navigation = UINavigationController(rootViewController: controller)
                navigation.overrideUserInterfaceStyle = EditorHost.active?.navigationCoordinator?.interfaceAppearance ?? .unspecified
                navigation.view.tintColor = host.view.tintColor
                navigation.setNavigationBarHidden(true,animated:false)
                if EditorHost.active?.attachEditingPanel(navigation) == true {
                    DispatchQueue.main.async { controller.focusInitialField() }
                    return
                }
                // A stale route must not apply edits to another note.
                controller.send("object-close")
            }
            if let previous = host.presentedViewController { previous.dismiss(animated: true,completion: present) } else { present() }
        }
    }
    static func dismissCurrent() {
        generation &+= 1
        let current = generation
        DispatchQueue.main.async {
            guard generation == current else { return }
            let restore = active?.waiting == true ? active?.inputReturn : nil
            if let nav = active?.navigationController,nav === EditorHost.active?.editingPanel {
                if active?.waiting == true { EditorHost.active?.dismissEditingPanel(nav) { restore?() } }
                else { EditorHost.active?.removeEditingPanel(nav) }
            }
            else { active?.dismiss(animated: true) { restore?() } }
            active = nil
        }
    }
}

@_cdecl("fei_ios_present_object_form")
@MainActor
func feiIOSPresentObjectForm(_ json: UnsafePointer<CChar>) {
    guard let request = try? JSONDecoder().decode(FeiObjectForm.Request.self,from: Data(String(cString: json).utf8)) else { return }
    FeiObjectForm.enqueue(request)
}
@_cdecl("fei_ios_dismiss_object_form")
@MainActor
func feiIOSDismissObjectForm() { FeiObjectForm.dismissCurrent() }
