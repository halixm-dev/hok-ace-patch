# App-level R8 keep rules (trap T3); plugin consumer-rules.pro also contributes these.
-keep class dev.halixm.hokacepatcher.ShellServiceStarter {
    public static void main(java.lang.String[]);
}
-keep class dev.halixm.hokacepatcher.PrivilegedDeviceService { *; }
-keep class dev.halixm.hokacepatcher.IPrivilegedDeviceService { *; }
-keep class dev.halixm.hokacepatcher.IPrivilegedDeviceService$Stub { *; }
-keep class dev.halixm.hokacepatcher.IPrivilegedDeviceService$Default { *; }
-keep class dev.halixm.hokacepatcher.WorkerBinderProvider { *; }
-keep class dev.halixm.hokacepatcher.RecoveryApkProvider { *; }
-keep class dev.halixm.hokacepatcher.AppUpdateApkProvider { *; }
-keep class dev.halixm.hokacepatcher.PatchWorkerService { *; }
-keep class dev.halixm.hokacepatcher.WirelessDebugging$PairingReceiver { *; }
-keep class dev.halixm.hokacepatcher.AdbPairingRust { *; }
-keep class dev.halixm.hokacepatcher.RustWorkerBridge { *; }
