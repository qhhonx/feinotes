import ActivityKit
import UIKit
import UserNotifications

@MainActor
final class FeiCountdownTracker {
    static let shared = FeiCountdownTracker()
    struct Timer: Codable {
        let library: String
        let document: String
        let title: String
        let start: UInt64
        let end: UInt64
        let notify: Bool
        let english: Bool
        var key: String { "fei.timer.\(library).\(document).\(start)" }
        var deadline: Date { Date(timeIntervalSince1970:Double(end)/1000) }
        var attributes: FeiCountdownAttributes { .init(library:library,document:document,start:start) }
    }
    private var wakes: [String:Task<Void,Never>] = [:]
    private var notifiedThrough: [UInt64:Date] = [:]
    private let center = UNUserNotificationCenter.current()
    private let defaultsKey = "fei.local.countdowns.v1"
    private lazy var timers = (UserDefaults.standard.data(forKey:defaultsKey).flatMap { try? JSONDecoder().decode([String:Timer].self,from:$0) }) ?? [:]
    func publishRoutes() {
        var routes = [String:Set<String>]()
        for timer in timers.values { routes[timer.library,default:[]].insert(timer.document) }
        if let data = try? JSONEncoder().encode(routes),let text = String(data:data,encoding:.utf8) {
            text.withCString { fei_ios_tracked_timers($0) }
        }
    }
    private func persist() {
        publishRoutes()
        if let data = try? JSONEncoder().encode(timers) { UserDefaults.standard.set(data,forKey:defaultsKey) }
    }
    func start(_ timer: Timer) {
        guard timer.deadline > Date(),timers[timer.key] == nil else { return }
        timers[timer.key] = timer
        persist()
        arm(timer)
        let state = FeiCountdownAttributes.ContentState(title:timer.title,
            started:Date(timeIntervalSince1970:Double(timer.start)/1000),ends:timer.deadline,english:timer.english)
        if timer.deadline.timeIntervalSinceNow <= 8*3600, ActivityAuthorizationInfo().areActivitiesEnabled {
            do {
                _ = try Activity.request(attributes:timer.attributes,content:.init(state:state,staleDate:timer.deadline),pushType:nil)
            } catch { NSLog("Countdown Live Activity unavailable: %@",error.localizedDescription) }
        }
        guard timer.notify else { return }
        Task {
            var settings = await center.notificationSettings()
            if settings.authorizationStatus == .notDetermined {
                _ = try? await center.requestAuthorization(options:[.alert,.sound])
                settings = await center.notificationSettings()
            }
            guard settings.authorizationStatus != .denied,timers[timer.key] != nil,
                  timer.deadline > Date() else { return }
            let content = UNMutableNotificationContent()
            content.title = timer.title
            content.body = timer.english ? "Countdown finished" : "倒计时已结束"
            content.sound = .default
            content.userInfo = ["document":timer.document,"library":timer.library,"anchor":"{\"timer\":\(timer.start)}"]
            let trigger = UNTimeIntervalNotificationTrigger(timeInterval:max(1,timer.deadline.timeIntervalSinceNow),repeats:false)
            do {
                try await center.add(.init(identifier:timer.key,content:content,trigger:trigger))
                notifiedThrough[timer.start] = timer.deadline.addingTimeInterval(20)
            } catch {
                NSLog("Countdown notification unavailable: %@",error.localizedDescription)
            }
            if timers[timer.key] == nil && timer.deadline > Date() { center.removePendingNotificationRequests(withIdentifiers:[timer.key]) }
        }
    }
    private func arm(_ timer: Timer) {
        guard wakes[timer.key] == nil else { return }
        wakes[timer.key] = Task {
            let delay = max(0,timer.deadline.timeIntervalSinceNow)
            try? await Task.sleep(for:.seconds(delay))
            guard !Task.isCancelled else { return }
            finish(timer,cancelAlert:false)
        }
    }
    private func finish(_ timer:Timer,cancelAlert:Bool) {
        guard timers.removeValue(forKey:timer.key) != nil else { return }
        wakes.removeValue(forKey:timer.key)?.cancel()
        if cancelAlert {
            center.removePendingNotificationRequests(withIdentifiers:[timer.key])
            notifiedThrough.removeValue(forKey:timer.start)
        }
        for activity in Activity<FeiCountdownAttributes>.activities where activity.attributes.library == timer.library
            && activity.attributes.document == timer.document && activity.attributes.start == timer.start {
            Task { await activity.end(nil,dismissalPolicy:.immediate) }
        }
        persist()
    }
    func handlesAlert(_ start: UInt64) -> Bool { (notifiedThrough[start] ?? .distantPast) > Date() }
    func reconcile(_ plan: FeiReminderNotifications.Plan) {
        let starts = Set(plan.timers ?? [])
        let documents = Set(plan.documents ?? [])
        for timer in timers.values {
            let expired = timer.deadline <= Date()
            let removed = timer.library == plan.namespace && (!documents.contains(timer.document)
                || (plan.current == timer.document && !starts.contains(timer.start))
                || plan.trackedTimers?[timer.document]?.contains(timer.start) == false)
            if expired || removed { finish(timer,cancelAlert:removed && !expired) }
            else { arm(timer) }
        }
        notifiedThrough = notifiedThrough.filter { $0.value > Date() }
    }
    func open(_ url: URL) -> Bool {
        guard let bundle = Bundle.main.bundleIdentifier,url.scheme == "fei-countdown-" + bundle,url.host == "countdown",
              let query = URLComponents(url:url,resolvingAgainstBaseURL:false)?.queryItems else { return false }
        func item(_ key: String) -> String? { query.first { $0.name == key }?.value }
        guard let document = item("document"),let library = item("library"),let start = item("timer").flatMap(UInt64.init) else { return false }
        FeiReminderNotifications.shared.open(document,library:library,anchor:"{\"timer\":\(start)}")
        return true
    }
}
@_cdecl("fei_ios_start_timer")
func feiIOSStartTimer(_ json: UnsafePointer<CChar>) {
    guard let timer = try? JSONDecoder().decode(FeiCountdownTracker.Timer.self,from:Data(String(cString:json).utf8)) else { return }
    Task { @MainActor in FeiCountdownTracker.shared.start(timer) }
}

@MainActor
@_cdecl("fei_ios_timer_has_alert")
func feiIOSTimerHasAlert(_ start:UInt64) -> Bool { FeiCountdownTracker.shared.handlesAlert(start) }
