import Testing
@testable import OrbKit

struct RoutineStepsTests {
    func step(_ id: String, next: String? = nil, onError: String? = nil, goto: String? = nil) -> RoutineStep {
        RoutineStep(id: id, kind: .agent, prompt: id, when: goto.map { StepWhen(contains: "x", goto: $0, otherwise: .goto) }, next: next, onError: onError)
    }

    @Test func takingAStepOutDropsTheRoutesThatLedToItAndKeepsTheOthers() {
        let steps = [step("s1", next: "s3", onError: "s2"), step("s2", goto: "s3"), step("s3", next: "end"), step("s4", next: "s1")]
        let out = RoutineSteps.removed(steps, at: 2)
        #expect(out.map(\.id) == ["s1", "s2", "s4"])
        #expect(out[0].next == nil)
        #expect(out[0].onError == "s2")
        // A condition that went to the step taken out now skips its step instead.
        #expect(out[1].when?.otherwise == .skip)
        #expect(out[1].when?.goto == nil)
        #expect(out[1].when?.contains == "x")
        // A route back to an earlier step stays.
        #expect(out[2].next == "s1")
    }

    @Test func aRouteToItselfIsDroppedAndEndStays() {
        let out = RoutineSteps.mended([step("s1", next: "s1", onError: "s1"), step("s2", next: "end")])
        #expect(out[0].next == nil && out[0].onError == nil)
        #expect(out[1].next == "end")
    }

    @Test func aNewStepTakesAFreeIdAndTheRoutineHoldsTenAtMost() {
        let steps = [step("s1"), step("s3")]
        let out = RoutineSteps.inserted(steps, kind: .notify, at: 1)
        #expect(out?.map(\.id) == ["s1", "s2", "s3"])
        #expect(out?[1].withBefore == true)
        let full = (1...10).map { step("s\($0)") }
        #expect(RoutineSteps.inserted(full, kind: .agent, at: 0) == nil)
    }

    @Test func movingKeepsRoutesByIdNotByPlace() {
        let out = RoutineSteps.moved([step("s1", next: "s3"), step("s2"), step("s3")], from: 2, to: 0)
        #expect(out.map(\.id) == ["s3", "s1", "s2"])
        #expect(out[1].next == "s3")
    }

    @Test func stepsOfAKindThisAppDoesNotKnowAreNotWritten() {
        #expect(RoutineSteps.writable([step("s1")]))
        #expect(!RoutineSteps.writable([RoutineStep(id: "s1", kind: .unknown("later"))]))
        #expect(!RoutineSteps.writable([RoutineStep(id: "s1", kind: .wait, on: .unknown("later"))]))
    }
}
