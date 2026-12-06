#if os(iOS)
import UIKit
#else
import AppKit
#endif
import Combine
@preconcurrency import UserNotifications

@MainActor
final class FeiReminderNotifications: NSObject, UNUserNotificationCenterDelegate, ObservableObject {
    struct Plan: Codable {
        struct Item: Codable, Equatable { let identifier: String; let document: String; let title: String; let body: String; let at: Int64; let anchor: String? }
        let namespace: String; let english: Bool; let total: Int; let requests: [Item]; let current: String?; let timers: [UInt64]?; let documents: [String]?; let cloud: Bool?; let trackedTimers: [String:[UInt64]]?
    }
    struct Row: Equatable {
        let title: String
        let detail: String
        let at: Date
        let document: String
        let library: String
        let anchor: String?
        init(_ request: UNNotificationRequest, at: Date) {
            let info = request.content.userInfo
            self.at = at; title = request.content.title; detail = request.content.body
            document = info["document"] as? String ?? ""; library = info["library"] as? String ?? ""
            anchor = info["anchor"] as? String
        }
    }
    struct Snapshot: Equatable {
        var authorization = UNAuthorizationStatus.notDetermined
        var pending: [Row] = []
        var delivered: [Row] = []
        var error: String?
        var total = 0
    }
    static let shared = FeiReminderNotifications()
    private let center = UNUserNotificationCenter.current()
    private var plan: Plan?
    private var revision: UInt64 = 0
    private var running = false

#if os(iOS)
    private var backgroundTask = UIBackgroundTaskIdentifier.invalid
#endif

    private var permissionError: String?
    private var openResponse: (String,String,String?)?
    private var switchingForResponse = false
    private let modesKey = "fei.reminders.libraryModes.v1"
    private let planKey = "fei.reminders.byLibrary.v2"
    private lazy var libraries: [String:[Plan.Item]] = {
        guard let data = UserDefaults.standard.data(forKey:planKey) else { return [:] }
        return (try? JSONDecoder().decode([String:[Plan.Item]].self,from:data)) ?? [:]
    }()
    func open(_ document: String, library: String, anchor: String?) {
        switchingForResponse = false
        openResponse = (document,library,anchor)
        openPendingResponse()
    }
    @Published private(set) var snapshot = Snapshot()
    var english = false

#if os(iOS)
    weak var screen: FeiReminderSettings?
#endif

    func text(_ zh: String,_ en: String) -> String { english ? en : zh }
    func start() {
        center.delegate = self
        #if os(iOS)
        FeiCountdownTracker.shared.publishRoutes()
        #endif
        refresh()
    }
    #if os(iOS)
    func becameActive() {
        if let plan { FeiCountdownTracker.shared.reconcile(plan); FeiReplyDelivery.shared.recover(library:plan.namespace,force:true) }
        refresh()
    }
    #endif
    func receive(_ plan: Plan) {
        self.plan = plan; english = plan.english
        if let cloud = plan.cloud {
            var modes = UserDefaults.standard.dictionary(forKey:modesKey) as? [String:Bool] ?? [:]
            if modes[plan.namespace] != cloud { modes[plan.namespace] = cloud; UserDefaults.standard.set(modes,forKey:modesKey) }
        }
        if libraries[plan.namespace] != plan.requests {
            libraries[plan.namespace] = plan.requests
            if let data = try? JSONEncoder().encode(libraries) { UserDefaults.standard.set(data,forKey:planKey) }
        }

#if os(iOS)
        FeiCountdownTracker.shared.reconcile(plan)
        FeiReplyDelivery.shared.recover(library:plan.namespace)
#else
        center.delegate = self
#endif

        refresh()
        openPendingResponse()
    }
    func refresh() {
        revision &+= 1
        guard !running else { return }
        running = true
        Task {

#if os(iOS)
            backgroundTask = UIApplication.shared.beginBackgroundTask(withName: "Reminder schedule") {
                Task { @MainActor in self.finishBackgroundTask() }
            }
            defer { running = false; finishBackgroundTask() }
#else
            defer { running = false }
#endif

            repeat {
                let current = revision
                await reconcile(current)
                if current == revision { break }
            } while true
        }
    }

#if os(iOS)
    private func finishBackgroundTask() {
        guard backgroundTask != .invalid else { return }
        UIApplication.shared.endBackgroundTask(backgroundTask)
        backgroundTask = .invalid
    }

#endif
    static func futureRequests(_ libraries:[String:[Plan.Item]],after now:Double) -> [(String,Plan.Item)] {
        var future: [(String,Plan.Item)] = []
        for (library,items) in libraries {
            for item in items where Double(item.at) > now { future.append((library,item)) }
        }
        future.sort { left,right in
            if left.1.at != right.1.at { return left.1.at < right.1.at }
            return left.1.identifier < right.1.identifier
        }
        return future
    }
    private func reconcile(_ current: UInt64) async {
        let settings = await center.notificationSettings()
        let existing = await center.pendingNotificationRequests()
        let allowed = settings.authorizationStatus == .authorized || settings.authorizationStatus == .provisional
        if allowed { permissionError = nil }
        let now = Date().timeIntervalSince1970*1000
        let future = Self.futureRequests(libraries,after:now)
        let otherCount = existing.filter { !$0.identifier.hasPrefix("fei.reminder.") }.count
        let available = min(60,max(0,64-otherCount))
        let desired = allowed ? Array(future.prefix(available)) : []
        let wanted = Set(desired.map { $0.1.identifier })
        let obsolete = existing.filter { $0.identifier.hasPrefix("fei.reminder.") && !wanted.contains($0.identifier) }.map(\.identifier)
        guard current == revision else { return }
        if plan != nil { center.removePendingNotificationRequests(withIdentifiers: obsolete) }
        let known = Dictionary(existing.map { ($0.identifier,$0) },uniquingKeysWith: { a,_ in a })
        var error: String?
        for (library,item) in desired {
            guard current == revision else { return }
            if let old = known[item.identifier],old.trigger is UNCalendarNotificationTrigger,old.content.title == item.title,old.content.body == item.body,old.content.userInfo["anchor"] as? String == item.anchor,old.content.userInfo["at"] as? String == String(item.at) { continue }
            let content = UNMutableNotificationContent()
            content.title = item.title; content.body = item.body; content.sound = .default
            content.userInfo = ["document":item.document,"library":library,"at":String(item.at)]
            if let anchor = item.anchor { content.userInfo["anchor"] = anchor }
            guard Double(item.at)/1000 > Date().timeIntervalSince1970 else { continue }
            var calendar = Calendar(identifier: .gregorian)
            calendar.timeZone = TimeZone(secondsFromGMT: 0)!
            var date = calendar.dateComponents([.year,.month,.day,.hour,.minute,.second],from: Date(timeIntervalSince1970: ceil(Double(item.at)/1000)))
            date.calendar = calendar; date.timeZone = calendar.timeZone
            let trigger = UNCalendarNotificationTrigger(dateMatching: date,repeats: false)
            do { try await center.add(UNNotificationRequest(identifier: item.identifier,content: content,trigger: trigger)) }
            catch let failure { error = failure.localizedDescription }
        }
        let pending = await center.pendingNotificationRequests()
        let delivered = await center.deliveredNotifications()
        guard current == revision else { return }
        let scheduled = pending.filter { $0.identifier.hasPrefix("fei.reminder.") }.map { req in
            Row(req,at:(req.trigger as? UNCalendarNotificationTrigger)?.nextTriggerDate() ?? .distantFuture)
        }.sorted { $0.at < $1.at }
        let history = delivered.filter { $0.request.identifier.hasPrefix("fei.reminder.") }
            .map { Row($0.request,at:$0.date) }.sorted { $0.at > $1.at }
        snapshot = Snapshot(authorization:settings.authorizationStatus,pending:scheduled,delivered:history,error:error ?? permissionError,total:future.count)

#if os(iOS)
        screen?.update()
#endif

    }
    func requestPermission() {
        Task {
            do { _ = try await center.requestAuthorization(options: [.alert,.sound]); permissionError = nil }
            catch { permissionError = error.localizedDescription }
            refresh()
        }
    }

#if os(iOS)
    func openSystemSettings() {
        if let url = URL(string: UIApplication.openNotificationSettingsURLString) { UIApplication.shared.open(url) }
    }

#endif
    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter,willPresent notification: UNNotification,withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void) {
        let id = notification.request.identifier

#if os(iOS)
        if id.hasPrefix("fei.reply.") {
            let info = notification.request.content.userInfo
            Task { @MainActor in
                let visible = FeiReplyDelivery.shared.isVisible(info)
                completionHandler(visible ? [] : [.banner,.sound,.list])
            }
        } else {
            completionHandler(id.hasPrefix("fei.reminder.") || id.hasPrefix("fei.timer.") ? [.banner,.sound,.list] : [])
        }

#else
        completionHandler(id.hasPrefix("fei.reminder.") ? [.banner,.sound,.list] : [])
#endif
        Task { @MainActor in self.refresh() }
    }
    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter,didReceive response: UNNotificationResponse,withCompletionHandler completionHandler: @escaping () -> Void) {
        if response.actionIdentifier == UNNotificationDefaultActionIdentifier,["fei.reminder.","fei.timer.","fei.reply."].contains(where: response.notification.request.identifier.hasPrefix),let document = response.notification.request.content.userInfo["document"] as? String,let library = response.notification.request.content.userInfo["library"] as? String {
            let anchor = response.notification.request.content.userInfo["anchor"] as? String
            #if os(iOS)
            let message = response.notification.request.content.userInfo["message"] as? String
            #endif
            Task { @MainActor in
                #if os(iOS)
                FeiCommentsController.requestedMessage = message
                #endif
                self.open(document,library:library,anchor:anchor); self.refresh()
            }
        }
        completionHandler()
    }
    private func openPendingResponse() {
        guard let plan,let (document,library,anchor) = openResponse else { return }

#if os(iOS)
        if library != plan.namespace, let modes = UserDefaults.standard.dictionary(forKey:modesKey) as? [String:Bool],
           let cloud = modes[library],cloud != plan.cloud {
            if !switchingForResponse {
                switchingForResponse = true
                let action = cloud ? "library-cloud" : "library-local"
                DispatchQueue.main.async { "{\"action\":\"\(action)\"}".withCString { fei_ios_command($0) } }
            }
            return
        }

#endif
        openResponse = nil
        var command = ["action":"reminder-open","id":document,"value":library]
        command["scope"] = anchor

#if os(iOS)
        if let data = try? JSONSerialization.data(withJSONObject: command),let json = String(data: data,encoding: .utf8) {
            DispatchQueue.main.async { json.withCString { fei_ios_command($0) } }
        }
#else
        if let data = try? JSONSerialization.data(withJSONObject:command) {
            FeiMacDateResponse.shared.put(library,data)
        }
#endif

    }
}


#if os(iOS)
@MainActor
final class FeiReminderSettings: UITableViewController {
    private let service = FeiReminderNotifications.shared
    private var shown: FeiReminderNotifications.Snapshot?
    init() { super.init(style: .insetGrouped) }
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }
    override func viewDidLoad() {
        super.viewDidLoad()
        title = service.text("日期提醒通知","Reminder notifications")
        tableView.accessibilityIdentifier = "fei.reminder.notifications"
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 52
        navigationItem.rightBarButtonItem = UIBarButtonItem(title: service.text("完成","Done"),style: .done,target: self,action: #selector(done))
        navigationItem.rightBarButtonItem?.accessibilityIdentifier = "fei.reminder.notifications.done"
        service.screen = self
        update()
    }
    override func viewDidAppear(_ animated: Bool) { super.viewDidAppear(animated); service.refresh() }
    @objc private func done() { service.screen = nil; dismiss(animated: true) }
    func update() { if shown != service.snapshot { shown = service.snapshot; if isViewLoaded { tableView.reloadData() } } }
    override func numberOfSections(in tableView: UITableView) -> Int { 3 }
    override func tableView(_ tableView: UITableView,numberOfRowsInSection section: Int) -> Int { section == 0 ? 2 : section == 1 ? max(1,service.snapshot.pending.count) : max(1,service.snapshot.delivered.count) }
    override func tableView(_ tableView: UITableView,titleForHeaderInSection section: Int) -> String? {
        switch section { case 1: return service.text("已安排的日期提醒","Scheduled reminders"); case 2: return service.text("通知中心中的提醒","Reminders in Notification Center"); default: return nil }
    }
    override func tableView(_ tableView: UITableView,titleForFooterInSection section: Int) -> String? {
        if section == 0 { return service.snapshot.error ?? service.text("允许通知后，可在后台收到日期提醒。","Allow notifications to receive date reminders in the background.") }
        if section == 1 && service.snapshot.total > 60 { return service.text("已安排最近的 60 个提醒；再次打开文档库时更新后续提醒。","The next 60 reminders are scheduled. Opening the library updates later reminders.") }
        return nil
    }
    override func tableView(_ tableView: UITableView,cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .value1,reuseIdentifier: nil)
        var content = cell.defaultContentConfiguration()
        if indexPath.section == 0 && indexPath.row == 0 {
            content.text = service.text("通知权限","Notification permission")
            switch service.snapshot.authorization {
            case .notDetermined: content.secondaryText = service.text("尚未允许","Not requested")
            case .denied: content.secondaryText = service.text("已关闭","Disabled")
            case .authorized,.provisional,.ephemeral: content.secondaryText = service.text("已允许","Allowed")
            @unknown default: content.secondaryText = service.text("暂不可用","Unavailable")
            }
            cell.accessibilityIdentifier = "fei.reminder.notifications.status"
            cell.selectionStyle = .none
        } else if indexPath.section == 0 {
            content.text = service.snapshot.authorization == .notDetermined ? service.text("允许通知","Allow notifications") : service.text("打开系统设置","Open system settings")
            content.textProperties.color = view.tintColor
            cell.accessibilityIdentifier = "fei.reminder.notifications.permission"
        } else {
            let titles = indexPath.section == 1 ? service.snapshot.pending : service.snapshot.delivered
            if titles.isEmpty { content.text = service.text("暂无提醒","No reminders") }
            else {
                let row = titles[indexPath.row]
                content = UIListContentConfiguration.subtitleCell()
                content.text = row.title
                content.secondaryText = row.at.formatted(date:.abbreviated,time:.shortened) + " · " + row.detail
                cell.accessoryType = .disclosureIndicator
            }
            cell.accessibilityIdentifier = indexPath.section == 1 ? "fei.reminder.notifications.pending.\(indexPath.row)" : "fei.reminder.notifications.delivered.\(indexPath.row)"
            cell.selectionStyle = titles.isEmpty ? .none : .default
        }
        content.textProperties.numberOfLines = 0
        cell.contentConfiguration = content
        return cell
    }
    override func tableView(_ tableView: UITableView,didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath,animated: true)
        if indexPath.section > 0 {
            let rows = indexPath.section == 1 ? service.snapshot.pending : service.snapshot.delivered
            guard rows.indices.contains(indexPath.row) else { return }
            let row = rows[indexPath.row]
            dismiss(animated:true) { self.service.open(row.document,library:row.library,anchor:row.anchor) }
            return
        }
        guard indexPath.row == 1 else { return }
        if service.snapshot.authorization == .notDetermined { service.requestPermission() } else { service.openSystemSettings() }
    }
    static func present(english: Bool) {
        let service = FeiReminderNotifications.shared
        service.english = english
        DispatchQueue.main.async { "{\"action\":\"reminder-refresh\"}".withCString { fei_ios_command($0) } }
        if let screen = service.screen,screen.navigationController?.presentingViewController != nil { screen.update(); return }
        guard var host: UIViewController = EditorHost.active?.navigationController?.topViewController else { return }
        while let next = host.presentedViewController { host = next }
        host.view.endEditing(true)
        let controller = FeiReminderSettings()
        let navigation = UINavigationController(rootViewController: controller)
        navigation.sheetPresentationController?.detents = [.large()]
        navigation.sheetPresentationController?.prefersGrabberVisible = true
        host.present(navigation,animated: true)
    }
}


#endif
@_cdecl("fei_ios_reminders_changed")
@MainActor
public func feiIOSRemindersChanged(_ json: UnsafePointer<CChar>) {
    #if os(macOS)
    guard Bundle.main.bundleURL.pathExtension == "app" else { return }
    #endif
    guard let plan = try? JSONDecoder().decode(FeiReminderNotifications.Plan.self,from: Data(String(cString: json).utf8)) else { return }
    DispatchQueue.main.async { FeiReminderNotifications.shared.receive(plan) }
}

#if os(iOS)
@_cdecl("fei_ios_present_reminder_settings")
@MainActor
func feiIOSPresentReminderSettings(_ english: Bool) { DispatchQueue.main.async { FeiReminderSettings.present(english: english) } }


#endif
@_cdecl("fei_ios_request_notification_permission")
public func feiRequestNotificationPermission() {
    #if os(macOS)
    guard Bundle.main.bundleURL.pathExtension == "app" else { return }
    #endif
    Task { @MainActor in
        let settings = await UNUserNotificationCenter.current().notificationSettings()
        if settings.authorizationStatus == .notDetermined { FeiReminderNotifications.shared.requestPermission() }
    }
}

#if os(macOS)
private final class FeiMacDateResponse: @unchecked Sendable {
    static let shared = FeiMacDateResponse()
    private let lock = NSLock()
    private var pending: [String:Data] = [:]
    func put(_ library:String,_ data:Data) { lock.withLock { pending[library] = data } }
    func take(_ library:String) -> Data? { lock.withLock { pending.removeValue(forKey:library) } }
}
@_cdecl("fei_mac_take_date_response")
public func feiMacTakeDateResponse(_ raw:UnsafePointer<CChar>) -> UnsafeMutablePointer<CChar>? {
    guard let data = FeiMacDateResponse.shared.take(String(cString:raw)), let text = String(data:data,encoding:.utf8) else { return nil }
    return strdup(text)
}
@_cdecl("fei_mac_free_date_response")
public func feiMacFreeDateResponse(_ raw:UnsafeMutablePointer<CChar>) { free(raw) }
#endif
