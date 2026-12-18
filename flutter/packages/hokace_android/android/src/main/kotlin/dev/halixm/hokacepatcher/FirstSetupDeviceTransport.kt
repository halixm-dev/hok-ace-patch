package dev.halixm.hokacepatcher

import android.os.ParcelFileDescriptor
import java.io.File

/** Fixed game-only Shizuku adapter for first-setup operations; installer replies never substitute for verification. */
class FirstSetupDeviceTransport(private val device: IPrivilegedDeviceService) {
    fun gameAbsent(): Boolean = device.firstSetupGameAbsent()

    fun forceStop() = device.forceStopGame()

    fun validateSource(expectedSourceSha256: String) {
        device.validateFirstSetupSource(expectedSourceSha256)
    }

    fun uninstallVerified(expectedSourceSha256: String) {
        device.removeGameForFirstSetup(expectedSourceSha256)
    }

    fun installNormal(file: File, expectedLength: Long): String {
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY).use {
            device.installFirstSetupGame(it, expectedLength)
        }
    }
}
