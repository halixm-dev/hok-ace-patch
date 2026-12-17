package dev.halixm.hokacepatcher

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

class ShellProviderTest {
    @Test
    fun wirelessRequiresAndroid11() {
        assertFalse(ShellProvider.WIRELESS.availableOn(29))
        assertTrue(ShellProvider.WIRELESS.availableOn(30))
        assertTrue(ShellProvider.SHIZUKU.availableOn(29))
        assertTrue(ShellProvider.ROOT.availableOn(29))
    }

    @Test
    fun resolvesSavedProviderWithSdkFallback() {
        assertEquals(ShellProvider.SHIZUKU, ShellProvider.of("wireless", 29))
        assertEquals(ShellProvider.WIRELESS, ShellProvider.of("wireless", 30))
        assertEquals(ShellProvider.ROOT, ShellProvider.of("root", 29))
        assertEquals(ShellProvider.WIRELESS, ShellProvider.of("unknown", 35))
    }

    @Test
    fun workerAccessAcceptsOnlyShellAndRoot() {
        assertEquals(WorkerAccess.SHELL, WorkerAccess.of(WorkerAccess.SHELL_UID))
        assertEquals(WorkerAccess.ROOT, WorkerAccess.of(WorkerAccess.ROOT_UID))
        assertThrows(IllegalStateException::class.java) {
            WorkerAccess.of(1000)
        }
    }

    @Test
    fun patchLanguageNormalizesSavedCode() {
        assertEquals("en", PatchLanguage.of(null))
        assertEquals("en", PatchLanguage.of("en"))
        assertEquals("id", PatchLanguage.of("id"))
        assertEquals("en", PatchLanguage.of("jp"))
        assertEquals("English", PatchLanguage.name("en"))
        assertEquals("Bahasa Indonesia", PatchLanguage.name("id"))
        assertEquals("English", PatchLanguage.name("unknown"))
    }
}
