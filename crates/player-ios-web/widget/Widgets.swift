// Krate's widget (IC-1019): the apps opened most recently, on the Home
// Screen (small and medium) and the Lock Screen (circular and rectangular).
// A tap opens that app in Krate, through its usual sheet.
//
// The Player writes the list and each app's icon into the App Group both
// share (crates/player-ios-web/Reach.swift, Shared): recents.json and
// icons/<hash>.png. This extension only reads them; it never reaches the
// network.
//
// Built by scripts/package-ios-web-player.sh into PlugIns/KrateWidgets.appex
// and by the Xcode project's KrateWidgets target, from this one file.

import SwiftUI
import WidgetKit

struct Recent: Codable, Hashable {
    var hash: String
    var name: String
    var category: String
    var icon: String?
}

enum Shelf {
    static let group = "group.tech.krate.player"
    static var folder: URL? { FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group) }

    static func read() -> [Recent] {
        guard let f = folder, let d = try? Data(contentsOf: f.appendingPathComponent("recents.json")) else { return [] }
        return (try? JSONDecoder().decode([Recent].self, from: d)) ?? []
    }

    static func icon(_ r: Recent) -> UIImage? {
        guard let f = folder, let name = r.icon else { return nil }
        return UIImage(contentsOfFile: f.appendingPathComponent("icons").appendingPathComponent(name).path)
    }

    static func link(_ r: Recent) -> URL { URL(string: "krate-player://open/\(r.hash)")! }
    static let store = URL(string: "krate-player://store")!
}

struct Entry: TimelineEntry {
    let date: Date
    let apps: [Recent]
}

struct Provider: TimelineProvider {
    static let sample = [
        Recent(hash: String(repeating: "0", count: 64), name: "Habit Tracker", category: "Productivity", icon: nil),
        Recent(hash: String(repeating: "1", count: 64), name: "Split the Bill", category: "Tools", icon: nil),
        Recent(hash: String(repeating: "2", count: 64), name: "Flashcards", category: "Learning", icon: nil),
        Recent(hash: String(repeating: "3", count: 64), name: "Workout Log", category: "Productivity", icon: nil),
    ]
    func placeholder(in context: Context) -> Entry { Entry(date: Date(), apps: Provider.sample) }
    func getSnapshot(in context: Context, completion: @escaping (Entry) -> Void) {
        let apps = Shelf.read()
        completion(Entry(date: Date(), apps: apps.isEmpty && context.isPreview ? Provider.sample : apps))
    }
    func getTimeline(in context: Context, completion: @escaping (Timeline<Entry>) -> Void) {
        // The Player asks for a new timeline whenever its Library changes.
        completion(Timeline(entries: [Entry(date: Date(), apps: Shelf.read())], policy: .never))
    }
}

/// An app's icon: its own picture, else its initial on Krate's blue.
struct AppIcon: View {
    let app: Recent
    let side: CGFloat
    var body: some View {
        Group {
            if let img = Shelf.icon(app) {
                Image(uiImage: img).resizable().aspectRatio(contentMode: .fill)
            } else {
                ZStack {
                    LinearGradient(colors: [Color(red: 0.24, green: 0.43, blue: 0.94), Color(red: 0.49, green: 0.36, blue: 1.0)],
                                   startPoint: .topLeading, endPoint: .bottomTrailing)
                    Text(String(app.name.prefix(1)).uppercased())
                        .font(.system(size: side * 0.45, weight: .bold, design: .rounded))
                        .foregroundStyle(.white)
                }
            }
        }
        .frame(width: side, height: side)
        .clipShape(RoundedRectangle(cornerRadius: side * 0.225, style: .continuous))
        .accessibilityHidden(true)
    }
}

struct Empty: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Image(systemName: "square.stack")
                .font(.title2.weight(.semibold))
                .foregroundStyle(Color.accentColor)
            Spacer(minLength: 0)
            Text("Apps you open in Krate show here")
                .font(.subheadline.weight(.semibold))
                .minimumScaleFactor(0.8)
            Text("Discover apps")
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .widgetURL(Shelf.store)
    }
}

struct SmallView: View {
    let apps: [Recent]
    var body: some View {
        if let first = apps.first {
            VStack(alignment: .leading, spacing: 0) {
                AppIcon(app: first, side: 58)
                Spacer(minLength: 6)
                Text(first.name)
                    .font(.headline)
                    .lineLimit(2)
                    .minimumScaleFactor(0.8)
                Text(first.category.isEmpty ? "Recently opened" : first.category)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .widgetURL(Shelf.link(first))
            .accessibilityElement(children: .combine)
            .accessibilityLabel("Open \(first.name) in Krate")
        } else {
            Empty()
        }
    }
}

struct MediumView: View {
    let apps: [Recent]
    var body: some View {
        if apps.isEmpty {
            Empty()
        } else {
            VStack(alignment: .leading, spacing: 10) {
                Text("Recently opened")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
                HStack(alignment: .top, spacing: 0) {
                    ForEach(apps.prefix(4), id: \.hash) { app in
                        Link(destination: Shelf.link(app)) {
                            VStack(spacing: 6) {
                                AppIcon(app: app, side: 54)
                                Text(app.name)
                                    .font(.caption2.weight(.medium))
                                    .lineLimit(2)
                                    .multilineTextAlignment(.center)
                                    .minimumScaleFactor(0.85)
                            }
                            .frame(maxWidth: .infinity)
                        }
                        .accessibilityLabel("Open \(app.name) in Krate")
                    }
                    ForEach(0..<max(0, 4 - apps.count), id: \.self) { _ in Color.clear.frame(maxWidth: .infinity) }
                }
                Spacer(minLength: 0)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
    }
}

struct CircularView: View {
    let apps: [Recent]
    var body: some View {
        ZStack {
            AccessoryWidgetBackground()
            if let first = apps.first {
                Text(String(first.name.prefix(2)))
                    .font(.system(.title3, design: .rounded).weight(.bold))
                    .widgetAccentable()
            } else {
                Image(systemName: "square.stack").font(.title3.weight(.semibold))
            }
        }
        .widgetURL(apps.first.map(Shelf.link) ?? Shelf.store)
        .accessibilityLabel(apps.first.map { "Open \($0.name) in Krate" } ?? "Open Discover in Krate")
    }
}

struct RectangularView: View {
    let apps: [Recent]
    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            Label("Krate", systemImage: "square.stack")
                .font(.caption.weight(.semibold))
                .widgetAccentable()
            if apps.isEmpty {
                Text("Apps you open show here").font(.caption).lineLimit(2)
            } else {
                ForEach(apps.prefix(2), id: \.hash) { app in
                    Text(app.name).font(.headline).lineLimit(1)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .widgetURL(apps.first.map(Shelf.link) ?? Shelf.store)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(apps.isEmpty ? "Krate. Apps you open show here" : "Krate, recently opened: " + apps.prefix(2).map(\.name).joined(separator: ", "))
    }
}

struct RecentView: View {
    @Environment(\.widgetFamily) var family
    let entry: Entry
    var body: some View {
        switch family {
        case .systemMedium: MediumView(apps: entry.apps)
        case .accessoryCircular: CircularView(apps: entry.apps)
        case .accessoryRectangular: RectangularView(apps: entry.apps)
        default: SmallView(apps: entry.apps)
        }
    }
}

struct RecentWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "tech.krate.player.recent", provider: Provider()) { entry in
            RecentView(entry: entry)
                .containerBackground(for: .widget) { Color(UIColor.systemBackground) }
        }
        .configurationDisplayName("Recently opened")
        .description("The Krate apps you opened last. Tap one to open it.")
        .supportedFamilies([.systemSmall, .systemMedium, .accessoryCircular, .accessoryRectangular])
    }
}

@main
struct KrateWidgets: WidgetBundle {
    var body: some Widget { RecentWidget() }
}
