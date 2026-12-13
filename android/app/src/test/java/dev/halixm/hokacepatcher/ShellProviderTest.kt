package dev.halixm.hokacepatcher

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/** The shell provider choice, the worker's uid dispatch and the provider-specific strings. */
class ShellProviderTest {
    @Test fun eachProviderReadsBackFromTheKeyItIsSavedUnder() {
        ShellProvider.entries.forEach { assertEquals(it, ShellProvider.of(it.key, 30)) }
        assertEquals(ShellProvider.entries.size, ShellProvider.entries.map { it.key }.toSet().size)
    }

    @Test fun android11DefaultsToWirelessDebugging() {
        assertEquals(ShellProvider.WIRELESS, ShellProvider.of(null, 30))
        assertEquals(ShellProvider.WIRELESS, ShellProvider.of("adb", 30))
    }

    @Test fun android10OffersShizukuAndRootAndDefaultsToShizuku() {
        assertFalse(ShellProvider.WIRELESS.availableOn(29))
        assertTrue(ShellProvider.SHIZUKU.availableOn(29))
        assertTrue(ShellProvider.ROOT.availableOn(29))
        assertEquals(ShellProvider.SHIZUKU, ShellProvider.of(null, 29))
        assertEquals(ShellProvider.SHIZUKU, ShellProvider.of("wireless", 29))
        assertEquals(ShellProvider.ROOT, ShellProvider.of("root", 29))
    }

    @Test fun thePickerListsWirelessDebuggingThenShizukuThenRoot() {
        assertEquals(listOf(ShellProvider.WIRELESS, ShellProvider.SHIZUKU, ShellProvider.ROOT), ShellProvider.entries)
    }

    @Test fun theWorkerTakesTheShellPathAsUid2000AndTheRootPathAsUid0() {
        assertEquals(WorkerAccess.SHELL, WorkerAccess.of(2000))
        assertEquals(WorkerAccess.ROOT, WorkerAccess.of(0))
        assertThrows(IllegalStateException::class.java) { WorkerAccess.of(10234) }
        assertThrows(IllegalStateException::class.java) { WorkerAccess.of(1000) }
    }

    @Test fun savedRootRefusalsResolveToTheCurrentCopyInBothLanguages() {
        mapOf(
            RootWorkerStarter.NO_ROOT to "root_no_access",
            RootWorkerStarter.NOT_ROOT to "root_not_root",
            PatchCoordinator.ROOT_ACCESS_INSTALLED to "root_access_build_installed",
            PatchCoordinator.OTHER_PROVIDER to "recover_with_other_provider",
        ).forEach { (source, key) ->
            assertNotEquals(source, UiText.translate("id", source))
            assertEquals(UiText.english(key), UiText.translate("en", source))
            assertNotEquals(source, UiText.translate("en", source))
        }
    }

    @Test fun rootSkippedStepsHaveIndonesian() {
        listOf(WorkerStep.ROOT_SKIPS_ACCESS, WorkerStep.ROOT_SKIPS_RESTORE).forEach {
            assertNotEquals(it, UiText.translate("id", it))
            assertEquals(it, UiText.translate("en", it))
        }
    }

    @Test fun onlyTheRootLockGivesWhatItCreatesTheGamesOwnerAndLabel() {
        val shell = GameFileLock.script("own x")
        val root = GameFileLock.script("own x", root = true)
        assertFalse(shell.contains("chown") || shell.contains("chcon"))
        assertTrue(shell.contains("own() { :; }"))
        // Defined before the lock is opened and again inside the exec'd body, which does not inherit functions.
        assertEquals(2, Regex("chcon").findAll(root).count())
        assertTrue(root.contains("stat -c %C files/QtsVFSCache"))
        assertTrue(root.contains("umask 000"))
        assertTrue(root.contains("own 'files/QtsVFSCache/.hok-ace-patcher.lock'"))
    }


    @Test fun everyProviderNameAndTheRootedShizukuRefusalHaveIndonesian() {
        ShellProvider.entries.forEach { assertTrue(it.label, UiText.translate("id", it.label).isNotEmpty()) }
        assertEquals("Debugging nirkabel", UiText.translate("id", ShellProvider.WIRELESS.label))
        assertNotEquals(ShellProvider.SHIZUKU_AS_ROOT, UiText.translate("id", ShellProvider.SHIZUKU_AS_ROOT))
        assertEquals(UiText.english("shizuku_as_root"), UiText.translate("en", ShellProvider.SHIZUKU_AS_ROOT))
    }

    @Test fun gameMissingNamesNoProvider() {
        ShellProvider.entries.forEach { assertFalse(PrivilegedDeviceService.GAME_MISSING.contains(it.label, ignoreCase = true)) }
    }
}
