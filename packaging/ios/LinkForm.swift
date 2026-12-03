import UIKit

@MainActor
final class FeiLinkForm: FeiObjectEditingPanel, UITextFieldDelegate, UIAdaptivePresentationControllerDelegate {
    struct Request: Decodable {
        let serial: UInt64
        let title: String
        let save: String
        let cancel: String
        let text_label: String
        let url_label: String
        let text: String
        let url: String
        let text_editable: Bool
        let remove: String?
    }
    private static weak var active: FeiLinkForm?
    private static var generation: UInt64 = 0
    private let request: Request
    private let textField = UITextField()
    private let urlField = UITextField()
    private var restoreEditorInput: (() -> Void)?
    private var waiting = false

    init(_ request: Request) { self.request = request; super.init(nibName:nil,bundle:nil) }
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func viewDidLoad() {
        super.viewDidLoad()
        heading.text = request.title
        view.accessibilityIdentifier = "fei.link.form"
        headerButton(leadingAction,text:request.cancel,symbol:"xmark")
        leadingAction.accessibilityIdentifier = "fei.link.cancel"
        leadingAction.addAction(UIAction { [weak self] _ in self?.cancel() },for:.touchUpInside)
        headerButton(commitAction,text:EditorHost.active?.navigationCoordinator?.localized("完成","Done") ?? request.save,symbol:"checkmark")
        commitAction.accessibilityIdentifier = "fei.link.save"
        commitAction.addAction(UIAction { [weak self] _ in self?.save() },for:.touchUpInside)
        errorLabel.accessibilityIdentifier = "fei.link.error"
        let textRow = labeled(request.text_label,textField)
        let urlRow = labeled(request.url_label,urlField)
        contents.addArrangedSubview(group([textRow,urlRow]))
        if let textLabel = textRow.arrangedSubviews.first as? UILabel, let urlLabel = urlRow.arrangedSubviews.first as? UILabel {
            for label in [textLabel,urlLabel] {
                label.numberOfLines = 1
                label.setContentHuggingPriority(.defaultHigh,for:.horizontal)
                label.setContentCompressionResistancePriority(.required,for:.horizontal)
            }
            textField.setContentCompressionResistancePriority(.defaultLow,for:.horizontal)
            urlField.setContentCompressionResistancePriority(.defaultLow,for:.horizontal)
            textLabel.widthAnchor.constraint(equalTo:urlLabel.widthAnchor).isActive = true
        }
        for field in [textField,urlField] {
            field.translatesAutoresizingMaskIntoConstraints = false
            field.font = .preferredFont(forTextStyle: .body)
            field.adjustsFontForContentSizeCategory = true
            field.clearButtonMode = .whileEditing
            field.delegate = self
            field.addTarget(self,action: #selector(edited),for: .editingChanged)
        }
        textField.text = request.text
        textField.isEnabled = request.text_editable
        textField.returnKeyType = .next
        textField.accessibilityIdentifier = "fei.link.text"
        urlField.text = request.url
        urlField.keyboardType = .URL
        urlField.textContentType = .URL
        urlField.autocapitalizationType = .none
        urlField.autocorrectionType = .no
        urlField.returnKeyType = .done
        urlField.accessibilityIdentifier = "fei.link.url"
        changed()
    }
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        focusInitial()
    }
    private var alreadyFocused = false
    private func focusInitial() {
        guard !alreadyFocused,view.window != nil else { return }
        alreadyFocused = true
        if request.text_editable && request.text.isEmpty { textField.becomeFirstResponder() }
        else { urlField.becomeFirstResponder() }
    }
    @objc private func edited() { showError(nil); changed() }
    @objc private func changed() { commitAction.isEnabled = !waiting && (request.remove != nil || !(urlField.text ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty) }
    @objc private func cancel() { send("link-cancel") }
    @objc private func save() {
        guard commitAction.isEnabled == true else { return }
        if request.remove != nil, (urlField.text ?? "").trimmingCharacters(in:.whitespacesAndNewlines).isEmpty {
            send("link-remove")
            return
        }
        guard let data = try? JSONSerialization.data(withJSONObject: ["text":textField.text ?? "","url":urlField.text ?? ""]),let value = String(data: data,encoding: .utf8) else { return }
        send("link-submit",value: value)
    }
    private func send(_ action: String, value: String? = nil) {
        guard !waiting else { return }
        waiting = true
        changed()
        var command: [String: Any] = ["action":action,"selection_serial":request.serial]
        if let value { command["value"] = value }
        guard let data = try? JSONSerialization.data(withJSONObject: command),let json = String(data: data,encoding: .utf8) else { return }
        json.withCString { fei_ios_command($0) }
    }
    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        if textField === self.textField { urlField.becomeFirstResponder() } else { save() }
        return true
    }
    func textFieldDidBeginEditing(_ field: UITextField) { revealInput(field) }
    static func enqueue(_ request: Request) {
        generation &+= 1
        let current = generation
        DispatchQueue.main.async {
            guard generation == current,let host = EditorHost.active?.navigationController?.topViewController else { return }
            let editor = EditorHost.active
            let panel = editor?.editingPanel
            let controls = panel?.topViewController as? FeiEditorControls
            let restore = active?.restoreEditorInput ?? editor?.navigationCoordinator?.captureEditorInputReturn(force: controls?.returnsInput == true || EditorHost.handoffPanelReturn)
            if let panel, controls != nil { editor?.removeEditingPanel(panel) }
            let present = {
                guard generation == current else { return }
                let controller = FeiLinkForm(request)
                controller.restoreEditorInput = restore
                active = controller
                let navigation = UINavigationController(rootViewController: controller)
                navigation.setNavigationBarHidden(true,animated:false)
                navigation.overrideUserInterfaceStyle = editor?.navigationCoordinator?.interfaceAppearance ?? .unspecified
                navigation.view.tintColor = host.view.tintColor
                host.view.endEditing(true)
                if editor?.attachEditingPanel(navigation) == true {
                    DispatchQueue.main.async { controller.focusInitial() }
                } else { controller.send("link-cancel") }
            }
            if let previous = host.presentedViewController { previous.dismiss(animated: true,completion: present) } else { present() }
        }
    }
    static func dismissCurrent() {
        generation &+= 1
        guard let controller = active else { return }
        active = nil
        let restore = controller.waiting ? controller.restoreEditorInput : nil
        if let nav = controller.navigationController, nav === EditorHost.active?.editingPanel {
            if controller.waiting { EditorHost.active?.dismissEditingPanel(nav) { restore?() } }
            else { EditorHost.active?.removeEditingPanel(nav) }
        }
    }
    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) { send("link-cancel") }
    static func fail(_ serial: UInt64, message: String) {
        guard let active,active.request.serial == serial else { return }
        active.waiting = false
        active.changed()
        active.showError(message)
    }
}

@_cdecl("fei_ios_present_link_form")
@MainActor
func feiIOSPresentLinkForm(_ json: UnsafePointer<CChar>) {
    guard let request = try? JSONDecoder().decode(FeiLinkForm.Request.self,from: Data(String(cString: json).utf8)) else { return }
    FeiLinkForm.enqueue(request)
}
@_cdecl("fei_ios_dismiss_link_form")
@MainActor
func feiIOSDismissLinkForm() { FeiLinkForm.dismissCurrent() }
@_cdecl("fei_ios_link_error")
@MainActor
func feiIOSLinkError(_ serial: UInt64,_ message: UnsafePointer<CChar>) { FeiLinkForm.fail(serial,message: String(cString: message)) }
