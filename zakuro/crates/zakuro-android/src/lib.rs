//! what the Android app's activity (PlayActivity.java) loads: it starts Zakuro on a thread of its own

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    zakuro::run_android(app);
}
