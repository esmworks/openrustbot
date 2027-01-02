package com.openrustbot.kit

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertNull

class AccountTest {
    /** The pair in the appendix of the PKCE standard (RFC 7636). */
    @Test fun thePageIsGivenTheVerifiersChallenge() {
        val pair = Pkce("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk")
        assertEquals("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM", pair.challenge)
        assertEquals("https://www.openrustbot.com/tr/connect?challenge=${pair.challenge}", pair.page("tr"))
        assertNotEquals(Pkce().verifier, Pkce().verifier)
    }

    @Test fun aLinkBackGivesItsCode() {
        assertEquals("ABCDE-FGHJK", connectCode("openrustbot://connect?code=abcde-fghjk"))
        for (link in listOf("openrustbot://connect", "openrustbot://pair?code=ABCDE-FGHJK", "https://connect?code=ABCDE-FGHJK", "openrustbot://connect?code=ABCDE-FGHI1", "x")) assertNull(connectCode(link), link)
    }

    @Test fun aSignInIsKeptAndNeverPrinted() {
        val signIn = AccountSignIn(AccountUser("u", "a@b.example"), "s", "secret-token")
        assertEquals(signIn, AccountSignIn.read(signIn.write()))
        assertFalse("secret-token" in signIn.toString())
    }
}
