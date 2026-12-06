import ActivityKit
import SwiftUI
import WidgetKit

@main
struct FeiCountdownWidget: Widget {
    private let accent = Color(red:0.64,green:0.79,blue:1)
    private func digits(_ context: ActivityViewContext<FeiCountdownAttributes>) -> some View {
        Group {
            if context.isStale { Text(verbatim:"0:00") }
            else { Text(timerInterval:context.state.started...context.state.ends,countsDown:true) }
        }.monospacedDigit()
    }
    private func card(_ context: ActivityViewContext<FeiCountdownAttributes>) -> some View {
        VStack(alignment:.leading,spacing:8) {
            HStack {
                Image("FeiNotesMark").resizable().frame(width:19,height:19).clipShape(RoundedRectangle(cornerRadius:4))
                Text(context.state.english ? "Fei Notes" : "飞记")
                Spacer()
                Text(context.state.english ? "Countdown" : "倒计时")
            }.font(.caption)
            HStack {
                Text(context.state.title).font(.headline).lineLimit(1)
                Spacer()
                digits(context).font(.title.bold()).foregroundStyle(accent)
            }
            ProgressView(timerInterval:context.state.started...context.state.ends,countsDown:true)
                .labelsHidden().tint(accent)
        }
    }
    var body: some WidgetConfiguration {
        ActivityConfiguration(for:FeiCountdownAttributes.self) { context in
            card(context).padding(14).foregroundStyle(.white)
                .activityBackgroundTint(Color(red:0.08,green:0.11,blue:0.16)).widgetURL(context.attributes.url)
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.bottom) { card(context) }
            } compactLeading: { Image(systemName:"timer").foregroundStyle(accent) }
              compactTrailing: { digits(context).font(.callout).foregroundStyle(accent).frame(maxWidth:62) }
              minimal: { Image(systemName:"timer").foregroundStyle(accent) }
            .widgetURL(context.attributes.url).keylineTint(accent)
        }
    }
}
