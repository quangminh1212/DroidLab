package dev.droidlab.agent.report

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class ReportTest {
    private val room = "AbCdEfGhIjKlMnOp12345678"

    @Test fun inviteLinkIsRemoved() {
        val out = Redactor.redact("paste droidlab://relay?u=wss%3A%2F%2Fx.com&r=$room&k=SUPERSECRET done")
        assertFalse(out.contains("SUPERSECRET"))
        assertFalse(out.contains(room))
        assertTrue(out.contains("done"))
    }

    @Test fun secretFieldsAndRoomPathsAreRemoved() {
        val out = Redactor.redact("{\"t\":\"hello\",\"secret\":\"TOPSECRET\"} GET /v1/room/$room/agent secret=ZZZ")
        assertFalse(out.contains("TOPSECRET"))
        assertFalse(out.contains("ZZZ"))
        assertFalse(out.contains(room))
        assertTrue(out.contains("/v1/room/<room>/agent"))
    }

    @Test fun ordinaryTextIsUntouched() {
        val s = "java.lang.NullPointerException at dev.droidlab.agent.MainActivity.render(MainActivity.kt:99)"
        assertEquals(s, Redactor.redact(s))
    }

    @Test fun payloadRedactsEveryFieldAndKeepsTheTail() {
        val j = ReportPayload.fields(
            "error", "dev.droidlab.agent", "0.1.3", "samsung SM-N950F", "9 (API 28)",
            "bad k=SECRET1 here", "droidlab://relay?u=a&r=$room&k=SECRET2",
            "x".repeat(ReportPayload.MAX_LOG_CHARS + 500) + " END secret=SECRET3",
        )
        val all = j.values.joinToString("|")
        listOf("SECRET1", "SECRET2", "SECRET3", room).forEach { assertFalse(all.contains(it), it) }
        assertEquals(ReportPayload.MAX_LOG_CHARS, j.getValue("log").length)
        assertTrue(j.getValue("log").endsWith("<redacted>"))
        assertEquals("error", j.getValue("kind"))
    }

    @Test fun dedupeSuppressesRepeatsWithinTheWindowOnly() {
        val d = ReportPayload.Dedupe(windowMs = 1_000)
        assertTrue(d.shouldSend("boom", 0))
        assertFalse(d.shouldSend("boom", 500))
        assertTrue(d.shouldSend("other", 500))
        assertTrue(d.shouldSend("boom", 1_500))
    }
}
