import ActivityKit
import Foundation

struct FeiCountdownAttributes: ActivityAttributes {
    struct ContentState: Codable, Hashable {
        let title: String
        let started: Date
        let ends: Date
        let english: Bool
    }
    let library: String
    let document: String
    let start: UInt64

    var url: URL? {
        var parts = URLComponents()
        guard var bundle = Bundle.main.bundleIdentifier else { return nil }
        if bundle.hasSuffix(".countdown") { bundle.removeLast(".countdown".count) }
        parts.scheme = "fei-countdown-" + bundle
        parts.host = "countdown"
        parts.queryItems = [URLQueryItem(name:"library",value:library),URLQueryItem(name:"document",value:document),
                            URLQueryItem(name:"timer",value:String(start))]
        return parts.url
    }
}
