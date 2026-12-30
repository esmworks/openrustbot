import Testing
@testable import OrbKit

@Test func aCardsExpiryIsReadAsPeopleTypeIt() {
    for (typed, month, year) in [("12/30", 12, 30), (" 03 / 2031 ", 3, 2031), ("0330", 3, 30), ("032031", 3, 2031)] {
        let read = cardExpiry(typed)
        #expect(read?.month == UInt32(month) && read?.year == UInt32(year), "\(typed)")
    }
    for typed in ["13/30", "0/30", "12", "", "12/300", "ab/cd"] {
        #expect(cardExpiry(typed) == nil, "\(typed)")
    }
}

@Test func severalAddressesInOneFieldAreToldApart() {
    #expect(severalTyped("a@x.com, b@x.com\n c@x.com ,,") == ["a@x.com", "b@x.com", "c@x.com"])
    #expect(severalTyped("  ").isEmpty)
}
