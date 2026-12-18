# R8 keep rules for hokace_android (trap T3).
# app_process worker entry point and Shizuku user service run via reflection / Binder.
-keep class dev.halixm.hokacepatcher.ShellServiceStarter {
    public static void main(java.lang.String[]);
}
-keep class dev.halixm.hokacepatcher.PrivilegedDeviceService { *; }
-keep class dev.halixm.hokacepatcher.IPrivilegedDeviceService { *; }
-keep class dev.halixm.hokacepatcher.IPrivilegedDeviceService$Stub { *; }
-keep class dev.halixm.hokacepatcher.IPrivilegedDeviceService$Default { *; }

# Manifest-declared providers, service, and broadcast receiver.
-keep class dev.halixm.hokacepatcher.WorkerBinderProvider { *; }
-keep class dev.halixm.hokacepatcher.RecoveryApkProvider { *; }
-keep class dev.halixm.hokacepatcher.AppUpdateApkProvider { *; }
-keep class dev.halixm.hokacepatcher.PatchWorkerService { *; }
-keep class dev.halixm.hokacepatcher.WirelessDebugging$PairingReceiver { *; }

# JNI targets called from libhokace_adb_rs.so and libhokace_bridge.so.
-keep class dev.halixm.hokacepatcher.AdbPairingRust { *; }
-keep class dev.halixm.hokacepatcher.RustWorkerBridge { *; }
-keep class dev.halixm.hokacepatcher.plugin.HokAceAndroidPlugin { *; }
