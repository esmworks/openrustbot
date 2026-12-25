import OrbKit
import QuickLook
import SwiftUI
import UIKit

/// Things a bot sets before the person to choose among: products, places, payments, options side by side. As cards
/// they scroll sideways, each with its picture on top; as a list they stand one under another. A press on a choice or
/// a button sends the person's message in the chat, in the words the card shows; a link opens in the browser. A
/// tap on a picture shows it whole, as the card shows only the part that fits. While another card of the chat waits, a
/// press sends nothing, as a message then would answer that card.
struct ItemsCard: View {
    let spec: CardSpecItems
    /// The card's id: a picture is kept by it, so a later card showing a file the bot wrote again brings it again.
    let card: String
    let chat: String
    let api: Api
    let store: ChatStore?
    @State private var note: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if let title = spec.title { Text(title).font(.system(size: 17, weight: .semibold)) }
            if spec.layout == .list {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(spec.items.enumerated()), id: \.offset) { i, item in
                        listRow(item)
                        if i + 1 < spec.items.count { Divider() }
                    }
                }
            } else {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(alignment: .top, spacing: 10) {
                        ForEach(Array(spec.items.enumerated()), id: \.offset) { _, item in tile(item) }
                    }
                }
            }
            if let total = spec.total {
                Divider()
                HStack(alignment: .firstTextBaseline) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(total.label).font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText)
                        if let n = total.note { Text(n).font(.system(size: 13)).foregroundStyle(Palette.mutedText) }
                    }
                    Spacer()
                    Text(total.value).font(.system(size: 17, weight: .semibold))
                }
            }
            let actions = spec.actions ?? []
            if !actions.isEmpty {
                HStack(spacing: 8) {
                    Spacer()
                    ForEach(actions, id: \.self) { a in
                        Button(a) { press(spec.title.map { "\(a): \($0)" } ?? a) }.buttonStyle(PrimaryButton())
                    }
                }
            }
            if let note { Text(note).font(.system(size: 13)).foregroundStyle(Palette.mutedText) }
        }
    }

    /// Sends what was pressed, as the person's message, unless a card of the chat waits for its answer.
    func press(_ words: String) {
        if let store, store.cards.values.contains(where: { $0.chat == chat && $0.state == .pending }) {
            note = String(localized: "Answer the card that waits first; a message now would be taken as its answer.")
            return
        }
        note = nil
        Task {
            do {
                _ = try await api.send(chat: chat, nonce: UUID().uuidString, text: words)
            } catch {
                note = String(localized: "Could not send the message: \(error.localizedDescription)")
            }
        }
    }

    @ViewBuilder func price(_ item: CardItem) -> some View {
        if item.price != nil || item.was != nil {
            HStack(spacing: 6) {
                if let p = item.price { Text(p).font(.system(size: 16, weight: .semibold)) }
                if let w = item.was { Text(w).font(.system(size: 13)).strikethrough().foregroundStyle(Palette.mutedText) }
            }
        }
    }

    @ViewBuilder func about(_ item: CardItem) -> some View {
        if let sub = item.subtitle { Text(sub).font(.system(size: 13)).foregroundStyle(Palette.mutedText).lineLimit(2) }
        if let r = item.rating { Text("★ \(r.formatted(.number.precision(.fractionLength(0...1))))").font(.system(size: 13, weight: .medium)) }
        ForEach(item.lines ?? [], id: \.self) { l in
            Text(l).font(.system(size: 13)).foregroundStyle(Palette.mutedText).lineLimit(2)
        }
    }

    @ViewBuilder func presses(_ item: CardItem) -> some View {
        let choices = item.choices ?? []
        if !choices.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(choices, id: \.self) { c in
                        Button(c) { press("\(item.title) — \(c)") }
                            .font(.system(size: 14, weight: .medium))
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                            .background(Palette.muted, in: RoundedRectangle(cornerRadius: 8))
                            .buttonStyle(.plain)
                    }
                }
            }
        }
        let actions = item.actions ?? []
        if item.link != nil || !actions.isEmpty {
            HStack(spacing: 6) {
                if let link = item.link, let url = webLink(link) {
                    Link(String(localized: "Open link"), destination: url).font(.system(size: 14, weight: .medium)).buttonStyle(GhostButton())
                }
                ForEach(actions, id: \.self) { a in
                    Button(a) { press("\(a): \(item.title)") }.buttonStyle(PrimaryButton())
                }
            }
        }
    }

    func tile(_ item: CardItem) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            if let path = item.image {
                ItemPicture(card: card, chat: chat, path: path, title: item.title, api: api) { note = $0 }
                    .frame(width: 200, height: 128)
                    .clipped()
                    .overlay(alignment: .topLeading) {
                        if let b = item.badge {
                            Text(b).font(.system(size: 11, weight: .semibold)).foregroundStyle(Palette.onPrimary)
                                .padding(.horizontal, 8).padding(.vertical, 3)
                                .background(Palette.primary, in: RoundedRectangle(cornerRadius: 8))
                                .padding(8)
                                .allowsHitTesting(false)
                        }
                    }
            }
            VStack(alignment: .leading, spacing: 4) {
                if item.image == nil, let b = item.badge {
                    Text(b).font(.system(size: 11, weight: .semibold))
                        .padding(.horizontal, 8).padding(.vertical, 3)
                        .background(Palette.muted, in: RoundedRectangle(cornerRadius: 8))
                }
                Text(item.title).font(.system(size: 15, weight: .semibold)).lineLimit(2)
                about(item)
                price(item)
                presses(item).padding(.top, 4)
            }
            .padding(12)
        }
        .frame(width: 200, alignment: .leading)
        .background(Palette.card)
        .clipShape(RoundedRectangle(cornerRadius: 16))
        .overlay(RoundedRectangle(cornerRadius: 16).stroke(Palette.border))
    }

    func listRow(_ item: CardItem) -> some View {
        HStack(alignment: .top, spacing: 12) {
            if let path = item.image {
                ItemPicture(card: card, chat: chat, path: path, title: item.title, api: api) { note = $0 }
                    .frame(width: 44, height: 44)
                    .clipShape(RoundedRectangle(cornerRadius: 10))
            }
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    Text(item.title).font(.system(size: 15, weight: .medium)).lineLimit(1)
                    if let b = item.badge {
                        Text(b).font(.system(size: 11, weight: .semibold))
                            .padding(.horizontal, 6).padding(.vertical, 2)
                            .background(Palette.muted, in: RoundedRectangle(cornerRadius: 6))
                    }
                }
                about(item)
                presses(item)
            }
            Spacer(minLength: 4)
            price(item)
        }
        .padding(.vertical, 10)
    }
}

/// An item's picture, fetched from the bot's folders once it shows; a soft square while it comes or when it cannot. A
/// tap shows it whole with Quick Look, as a file the bot sent is, where it can be zoomed, shared and saved.
struct ItemPicture: View {
    let card: String
    let chat: String
    let path: String
    let title: String
    let api: Api
    /// Told why the picture could not be opened, and nothing when it is tried again.
    let failed: (String?) -> Void
    @State private var image: UIImage?
    @State private var shown: URL?
    @State private var fetching = false

    var body: some View {
        Button { Task { await open() } } label: {
            // The picture fills the square and runs past it: laid over the square, it leaves its size and the place
            // that takes the tap alone.
            Palette.muted
                .overlay { if let image { Image(uiImage: image).resizable().scaledToFill() } }
                .overlay { if fetching { ProgressView().controlSize(.small) } }
                .clipped()
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(image == nil || fetching)
        .accessibilityLabel(Text(verbatim: title))
        .quickLookPreview($shown)
        .task(id: path) {
            let key = "\(card)\n\(chat)\n\(path)" as NSString
            if image == nil, let kept = itemPictures.object(forKey: key) { image = kept }
            guard image == nil, let data = try? await api.chatFile(chat: chat, path: path), let read = UIImage(data: data) else { return }
            itemPictures.setObject(read, forKey: key)
            image = read
        }
    }

    func open() async {
        fetching = true
        failed(nil)
        defer { fetching = false }
        do {
            shown = try await fetchedChatFile(path, chat: chat, api: api)
        } catch {
            failed(fetchFailure(error))
        }
    }
}

/// The items' pictures brought down while the app runs, by card and path: a card scrolled away and back, or a chat
/// opened again, shows them at once instead of bringing each again. `NSCache` lets go of them when memory is short.
private nonisolated(unsafe) let itemPictures: NSCache<NSString, UIImage> = {
    let cache = NSCache<NSString, UIImage>()
    cache.countLimit = 300
    return cache
}()
