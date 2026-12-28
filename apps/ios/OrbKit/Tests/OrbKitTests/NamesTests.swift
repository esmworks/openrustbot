import Testing
@testable import OrbKit

struct NamesTests {
    @Test func aNameIsFoundWithoutItsAccents() {
        #expect(holds("Mygünay Teklif", typed: "gunay"))
        #expect(holds("Gunay", typed: "günay"))
        #expect(holds("Işık İşleri", typed: "isik"))
        #expect(holds("IŞIK", typed: "ışık"))
        #expect(holds("ÇİÇEK", typed: "cicek"))
        #expect(!holds("Günay", typed: "guney"))
    }
}
