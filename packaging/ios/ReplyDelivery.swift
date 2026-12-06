import CloudKit
import UIKit
import UserNotifications

@MainActor
final class FeiReplyDelivery {
    static let shared = FeiReplyDelivery()
    struct Reply: Decodable {
        let library, room, document, thread, message, preview, title: String
        let author: String?
        let english: Bool
        var group: String { "fei.reply.\(library).\(room).\(document).\(thread)" }
        var identity: String { group + "." + message }
    }
    private let center = UNUserNotificationCenter.current()
    private var queued: [Reply] = []
    private var submitting = false
    private var registering = false
    private var registeredAccount: CKRecord.ID?
    private let receiptKey = "fei.replies.submitted.v1"
    private var fetches: [UUID:(UIBackgroundFetchResult)->Void] = [:]
    private let watchesKey = "fei.replies.watchedRooms.v1"
    func watch(library:String,room:String) {
        var routes = UserDefaults.standard.dictionary(forKey:watchesKey) as? [String:[String]] ?? [:]
        var rooms = Set(routes[library] ?? [])
        if rooms.insert(room).inserted {
            routes[library] = Array(rooms)
            UserDefaults.standard.set(routes,forKey:watchesKey)
            Task { await register() }
        }
    }
    private var lastRecovery: [String:Date] = [:]
    func recover(library:String,force:Bool = false) {
        guard (UserDefaults.standard.dictionary(forKey:watchesKey) as? [String:[String]])?[library]?.isEmpty == false else { return }
        if !force,let last = lastRecovery[library], Date().timeIntervalSince(last) < 60 { return }
        lastRecovery[library] = Date()
        Task { await register() }
        wakeRooms()
    }
    private func wakeRooms() {
        fei_ios_wake_collaboration()
        let routes = UserDefaults.standard.dictionary(forKey:watchesKey) as? [String:[String]] ?? [:]
        for (library,rooms) in routes {
            guard let roomData = try? JSONEncoder().encode(rooms), let value = String(data:roomData,encoding:.utf8),
              let command = try? JSONEncoder().encode(["action":"reply-wake","scope":library,"value":value]),
              let json = String(data:command,encoding:.utf8) else { continue }
            json.withCString { fei_ios_command($0) }
        }
    }
    private func register() async {
        guard !registering else { return }
        registering = true
        defer { registering = false }
        do {
            let container = try feiCloudContainer()
            let account = try await container.userRecordID()
            guard registeredAccount != account else { return }
            UIApplication.shared.registerForRemoteNotifications()
            for database in [container.privateCloudDatabase,container.sharedCloudDatabase] {
                let subscription = CKDatabaseSubscription(subscriptionID:"fei.collaboration.edits.v1.\(database.databaseScope.rawValue)")
                subscription.recordType = "QuietNoteEdit"
                let info = CKSubscription.NotificationInfo()
                info.shouldSendContentAvailable = true
                subscription.notificationInfo = info
                _ = try await database.save(subscription)
            }
            registeredAccount = account
        } catch { NSLog("Collaboration subscription unavailable: %@",error.localizedDescription) }
    }
    func receivedPush(_ info: [AnyHashable:Any], completion: @escaping (UIBackgroundFetchResult)->Void) {
        guard let notification = CKNotification(fromRemoteNotificationDictionary:info),
              notification.subscriptionID?.hasPrefix("fei.collaboration.edits.v1.") == true else { completion(.noData); return }
        let id = UUID()
        fetches[id] = completion
        wakeRooms()
        Task {
            for _ in 0..<5 {
                try? await Task.sleep(for:.seconds(4))
                guard fetches[id] != nil else { return }
                wakeRooms()
            }
            fetches.removeValue(forKey:id)?(.noData)
        }
    }
    func isVisible(_ info: [AnyHashable:Any]) -> Bool {
        guard let thread = info["thread"] as? String else { return false }
        return FeiCommentsController.displays(thread)
    }
    private func acknowledge(_ replies:[Reply]) {
        for reply in replies {
            let response = ["action":"reply-alert-complete","scope":reply.room,"id":reply.document,"value":reply.message]
            if let data = try? JSONEncoder().encode(response),let json = String(data:data,encoding:.utf8) {
                json.withCString { fei_ios_command($0) }
            }
        }
    }
    func accept(_ replies: [Reply]) {
        queued.append(contentsOf:replies)
        guard !submitting else { return }
        submitting = true
        Task {
            defer { submitting = false }
            while !queued.isEmpty {
                let batch = queued
                queued.removeAll()
                let settings = await center.notificationSettings()
                guard [.authorized,.provisional,.ephemeral].contains(settings.authorizationStatus) else { acknowledge(batch); continue }
                var receipts = Set(UserDefaults.standard.stringArray(forKey:receiptKey) ?? [])
                acknowledge(batch.filter { receipts.contains($0.identity) })
                let groups = Dictionary(grouping:batch.filter { !receipts.contains($0.identity) },by: \.group)
                for (group,replies) in groups {
                    guard let last = replies.last else { continue }
                    if !FeiCommentsController.displays(last.thread) {
                        let content = UNMutableNotificationContent()
                        let author = last.author ?? (last.english ? "Someone" : "有人")
                        content.title = last.english ? "\(author) replied to your comment" : "\(author)回复了你的批注"
                        content.subtitle = last.title
                        content.body = last.preview
                        content.sound = .default
                        content.threadIdentifier = group
                        content.userInfo = ["document":last.document,"library":last.library,"message":last.message,"thread":last.thread,
                            "anchor":"reply:\(last.room):\(last.thread)"]
                        do { try await center.add(UNNotificationRequest(identifier:group,content:content,trigger:nil)) }
                        catch { continue }
                    }
                    receipts.formUnion(replies.map(\.identity))
                    acknowledge(replies)
                }
                let recent = Set(batch.map(\.identity)).intersection(receipts)
                let bounded = recent.union(receipts.subtracting(recent).prefix(max(0,512-recent.count)))
                UserDefaults.standard.set(Array(bounded),forKey:receiptKey)
                if !groups.isEmpty {
                    let done = Array(fetches.values); fetches.removeAll()
                    done.forEach { $0(.newData) }
                }
            }
        }
    }
}
@_cdecl("fei_ios_reply_alerts")
func feiIOSReplyAlerts(_ json: UnsafePointer<CChar>) {
    guard let replies = try? JSONDecoder().decode([FeiReplyDelivery.Reply].self,from:Data(String(cString:json).utf8)) else { return }
    Task { @MainActor in FeiReplyDelivery.shared.accept(replies) }
}

@_cdecl("fei_ios_watch_reply_room")
func feiIOSWatchReplyRoom(_ json:UnsafePointer<CChar>) {
    guard let item = try? JSONDecoder().decode([String:String].self,from:Data(String(cString:json).utf8)),
          let room = item["room"],let library = item["library"] else { return }
    Task { @MainActor in FeiReplyDelivery.shared.watch(library:library,room:room) }
}
