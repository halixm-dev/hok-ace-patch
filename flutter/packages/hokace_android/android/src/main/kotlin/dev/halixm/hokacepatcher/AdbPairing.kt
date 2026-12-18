package dev.halixm.hokacepatcher

import java.io.IOException

/** The six-digit code did not match the one Settings shows; `adbd` answers a wrong code this way. */
class AdbWrongPairingCode : IOException("Wrong wireless debugging pairing code")
