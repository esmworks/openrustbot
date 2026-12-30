import Testing
@testable import OrbKit

struct MessageWordsTests {
    @Test func readingAloudSkipsCodeAndFormattingMarks() {
        let said = MessageWords.spoken("# Title\n\n**Bold** and [a link](https://example.com).\n\n```rust\nfn main() {}\n```\n- [x] item\n---\n|a|b|\n|---|---|")
        #expect(said.contains("Title"))
        #expect(said.contains("and a link."))
        #expect(said.contains("\nitem"))
        for noise in ["fn main", "example.com", "#", "*", "|", "---", "["] { #expect(!said.contains(noise), "\(noise)") }
    }

    @Test func aMessagesLinksAreFoundOnceWithoutTheSentencesEnd() {
        let text = "See https://www.example.com/a?b=1. And (https://example.org/x) or http://example.com/a?b=1, and "
            + "[here](https://docs.example.net/p), https://example.org/x again, but not ftp://x.example nor https://"
        #expect(MessageWords.links(text) == ["https://www.example.com/a?b=1", "https://example.org/x", "http://example.com/a?b=1", "https://docs.example.net/p"])
        #expect(MessageWords.host("https://www.example.com/a") == "example.com")
    }

    @Test func aChatIsWrittenOutWithItsAuthorsAndFiles() {
        let messages = [
            ChatMessage(id: "1", chat: "c", author: .person(AuthorPerson(id: "p", name: "")), parts: [.text(PartText(text: "hello"))],
                        createdAt: 1, turn: nil, clientNonce: nil, status: .done),
            ChatMessage(id: "2", chat: "c", author: .bot(AuthorBot(id: "b", name: "Bot")), parts: [.file(PartFile(id: "f", name: "a.pdf", mime: "x", size: 1))],
                        createdAt: 2, turn: nil, clientNonce: nil, status: .done),
            ChatMessage(id: "3", chat: "c", author: .system(AuthorSystem()), parts: [], createdAt: 3, turn: nil, clientNonce: nil, status: .done),
        ]
        let words = MessageWords.document(title: "T", messages, authors: .init(me: "Me", bot: "B", system: "S")) { "t\($0)" }
        #expect(words == "# T\n\n## Me · t1\n\nhello\n\n## Bot · t2\n\n- 📎 a.pdf\n")
    }

    @Test func fileNamesDropWhatFileSystemsRefuse() {
        #expect(MessageWords.fileName("a/b: c?", day: "2026-12-04", unnamed: "Chat") == "a b c 2026-12-04.md")
        #expect(MessageWords.fileName("  ", day: "2026-12-04", unnamed: "Chat") == "Chat 2026-12-04.md")
    }

    @Test func aSlashOrADollarNamesWhatToPutThere() {
        #expect(Typed.command("/ne") == "ne")
        #expect(Typed.command("/") == "")
        #expect(Typed.command("/etc/hosts") == nil)
        #expect(Typed.command("/new chat") == nil)
        #expect(Typed.skill("look $rep")?.word == "rep")
        #expect(Typed.skill("price 5$") == nil, "a dollar after a word is money")
        #expect(Typed.skill("$a b") == nil)
        let skills = [Skill(name: "monthly-report", description: ""), Skill(name: "report", description: ""), Skill(name: "x", description: "", off: true)]
        #expect(Typed.matching(skills, "rep").map(\.name) == ["report", "monthly-report"])
        #expect(Typed.matching(skills, "").count == 2)
    }
}
