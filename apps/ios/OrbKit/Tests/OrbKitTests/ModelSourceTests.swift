import XCTest
@testable import OrbKit

final class ModelSourceTests: XCTestCase {
    func testAModelOfAProviderIsTakenApartAtItsFirstSlash() {
        XCTAssertTrue(ModelSource.split("openrouter/moonshotai/kimi-k2") == ("openrouter", "moonshotai/kimi-k2"))
        XCTAssertTrue(ModelSource.split("") == ("", ""))
        XCTAssertTrue(ModelSource.of(engine: nil, model: "opus") == ("claude", "opus"))
    }

    func testOnlyWhatDiffersIsSent() {
        var bot = Bot(id: "b", name: "B")
        bot.engine = "codezal"
        bot.model = "openai/gpt-5"
        bot.effort = "high"
        let openai = ModelSource(id: "openai", name: "OpenAI", provider: true)
        XCTAssertNil(modelChange(of: bot, source: openai, model: "gpt-5", effort: "high"))
        XCTAssertEqual(modelChange(of: bot, source: openai, model: "gpt-6", effort: "high")?.model, "openai/gpt-6")
        // Another engine always brings its model, even the default one, whose name is empty.
        let moved = modelChange(of: bot, source: .claude, model: "", effort: "")
        XCTAssertEqual(moved?.engine, "claude")
        XCTAssertEqual(moved?.model, "")
        XCTAssertEqual(moved?.effort, "")
    }
}
