package dev.halixm.hokacepatcher

import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.text.Editable
import android.text.TextWatcher
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.RadioButton
import android.widget.ScrollView
import android.widget.TextView
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import java.io.File

/** UI-only checks: never start a worker, change Shizuku installation, or access game data. */
class InterfaceProbeTest {
    private fun shownTexts(view: View): List<String> = when (view) {
        is TextView -> listOf(view.text.toString())
        is ViewGroup -> (0 until view.childCount).flatMap { shownTexts(view.getChildAt(it)) }
        else -> emptyList()
    }

    @Test fun shizukuLaunchAndStoreFallbacks() {
        val installed = Intent("test.installed")
        val attempts = mutableListOf<Intent>()
        assertTrue(ShizukuLauncher.open(installed) { attempts += it })
        assertSame(installed, attempts.single())
        attempts.clear()
        assertTrue(ShizukuLauncher.open(null) { attempts += it })
        assertEquals("com.android.vending", attempts.single().`package`)
        assertEquals("market://details?id=${ShizukuLauncher.PACKAGE}", attempts.single().dataString)
        attempts.clear()
        assertTrue(ShizukuLauncher.open(null) {
            attempts += it
            if (attempts.size == 1) throw ActivityNotFoundException()
        })
        assertEquals(ShizukuLauncher.STORE_URL, attempts.last().dataString)
        assertFalse(ShizukuLauncher.open(null) { throw ActivityNotFoundException() })
        assertFalse(ShizukuLauncher.open(installed) { throw SecurityException() })
    }

    @Test fun pickerChangesInterfaceAndPersistsAcrossRecreation() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val original = PatchLanguage.current(context)
        try {
            PatchLanguage.set(context, "en")
            ActivityScenario.launch(MainActivity::class.java).use { scenario ->
                scenario.onActivity { activity ->
                    activity.window.decorView.findViewWithTag<RadioButton>("language-id").performClick()
                }
                instrumentation.waitForIdleSync()
                scenario.onActivity { activity ->
                    assertEquals("id", PatchLanguage.current(activity))
                    assertEquals("Alat teknis", activity.home.overflowMenu().menu.getItem(0).title.toString())
                    assertTrue(UiText.firstSetup(activity).startsWith("Penyiapan awal menghapus data game"))
                    // The finish-updates instruction sits on ③ before Start, in the interface language (ticket 13).
                    val ready = UiText.string(activity, "ready_before_start")
                    assertTrue(ready.startsWith("1. Tunggu sampai semua unduhan"))
                    assertTrue(ready.contains("3. Ketuk ${UiText.string(activity, "start_patching")}."))
                    assertTrue(UiText.storage(activity, StorageBudget.explainFailure("2000000000 bytes required, 1000000000 available")!!).contains("1.0 GB lagi"))
                    // The hero names a community patcher, not the game's publisher, and has no tagline.
                    assertTrue(activity.window.decorView.findViewWithTag<TextView>("patcher-version").text.startsWith("Patcher komunitas"))
                    assertFalse(shownTexts(activity.window.decorView).any { it.startsWith("Langkah berikutnya") || it.startsWith("Your next move") })
                    assertEquals("Terjemahan ditulis", UiText.text(activity, "Translation written"))
                    assertTrue(UiText.text(activity, WorkerStatus.UNCONFIRMED).startsWith("Pemulihan selesai."))
                    val view = activity.window.decorView
                    val bitmap = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
                    view.draw(Canvas(bitmap))
                    File(activity.cacheDir, "interface-id.png").outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
                    bitmap.recycle()
                }
                scenario.recreate()
                scenario.onActivity { activity ->
                    assertEquals("Alat teknis", activity.home.overflowMenu().menu.getItem(0).title.toString())
                    activity.window.decorView.findViewWithTag<RadioButton>("language-en").performClick()
                }
                instrumentation.waitForIdleSync()
                scenario.onActivity { activity ->
                    assertEquals("en", PatchLanguage.current(activity))
                    assertEquals("Technical tools", activity.home.overflowMenu().menu.getItem(0).title.toString())
                    assertTrue(activity.window.decorView.findViewWithTag<TextView>("patcher-version").text.startsWith("Community patcher"))
                    val view = activity.window.decorView
                    val bitmap = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
                    view.draw(Canvas(bitmap))
                    File(activity.cacheDir, "interface-en.png").outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
                    bitmap.recycle()
                }
            }
        } finally { PatchLanguage.set(context, original) }
    }

    @Test fun languageCardAndMenuReflectWhetherOriginalFilesAreBackedUp() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val original = PatchLanguage.current(context)
        // Move a delta this phone already keeps aside, and put it back afterwards.
        val delta = File(PristineDelta.directory(context), "delta.bin")
        val kept = File(PristineDelta.directory(context), "delta.bin.probe")
        if (delta.isFile) assertTrue(delta.renameTo(kept))
        try {
            val clear = "If another patcher or an older version translated this game, clear its data before you switch languages."
            val noClear = "The patcher keeps the original files so that you can switch languages."
            for ((code, held) in listOf("en" to false, "en" to true, "id" to false, "id" to true)) {
                PatchLanguage.set(context, code)
                val note = UiText.text(context, if (held) noClear else clear)
                if (held) { delta.parentFile!!.mkdirs(); delta.writeBytes(byteArrayOf()) } else delta.delete()
                ActivityScenario.launch(MainActivity::class.java).use { scenario ->
                    scenario.onActivity { activity ->
                        val view = activity.window.decorView
                        val card = view.findViewWithTag<ViewGroup>("language-card")
                        val order = listOf("language-note", "language-picker")
                            .map { tag -> (0 until card.childCount).indexOfFirst { card.getChildAt(it).tag == tag } }
                        val title = (0 until card.childCount).indexOfFirst {
                            (card.getChildAt(it) as? TextView)?.text?.toString() == UiText.text(activity, "Translation language") }
                        assertTrue("$code: title $title, then $order", title >= 0 && order.all { it > title } && order == order.sorted())
                        assertEquals(note, view.findViewWithTag<TextView>("language-note").text.toString())
                        val menu = activity.home.overflowMenu().menu
                        val remove = menu.findItem(4)
                        val titleIfHeld = if (held) UiText.text(activity, "Remove translation") else null
                        assertEquals("$code, delta $held", titleIfHeld, remove?.title)
                    }
                }
            }
            // Locked while work runs, in the disabled colours rather than a lower alpha.
            ActivityScenario.launch(MainActivity::class.java).use { scenario ->
                scenario.onActivity { activity ->
                    val home = GuidedHome(activity) { }
                    home.languageEnabled(false)
                    val view = activity.window.decorView
                    val choice = view.findViewWithTag<RadioButton>("language-en")
                    assertFalse(choice.isEnabled)
                    assertEquals(1f, choice.alpha)
                    assertEquals(activity.getColor(R.color.disabled_text), choice.currentTextColor)
                    assertFalse(home.overflowMenu().menu.findItem(4).isEnabled)
                    home.languageEnabled(true)
                    assertTrue(choice.isEnabled)
                    assertEquals(activity.getColor(R.color.ink), choice.currentTextColor)
                }
            }
        } finally {
            delta.delete()
            if (kept.isFile) kept.renameTo(delta)
            PatchLanguage.set(context, original)
        }
    }

    /** ② rewrites itself for each result state, in both languages; error and warning cards sit under it, above the log. */
    @Test fun startCardShowsResultStatesAndCardsSitAboveTheLog() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val original = PatchLanguage.current(context)
        val counts = org.json.JSONObject().put("text_tables", 12345).put("applied_textures", 3)
            .put("skipped_tables", 0).put("skipped_textures", 1)
        val states = listOf(
            org.json.JSONObject().put("status", "complete").put("counts", counts),
            org.json.JSONObject().put("status", "complete").put("removed", 7),
            org.json.JSONObject().put("status", "recovered_unconfirmed"),
            org.json.JSONObject().put("status", "space_freed").put("freed_bytes", 2_000_000_000L).put("free_bytes", 5_000_000_000L))
        val headings = mapOf(
            "en" to listOf("Translation added", "Translation removed", "Translation written", "Space freed"),
            "id" to listOf("Terjemahan diterapkan", "Terjemahan dihapus", "Terjemahan ditulis", "Ruang dikosongkan"))
        try {
            for ((code, expected) in headings) {
                PatchLanguage.set(context, code)
                ActivityScenario.launch(MainActivity::class.java).use { scenario ->
                    scenario.onActivity { activity ->
                        val home = GuidedHome(activity) { }
                        val view = activity.window.decorView
                        val card = view.findViewWithTag<ViewGroup>("start-card")
                        val eyebrow = view.findViewWithTag<TextView>("start-eyebrow")
                        for ((state, heading) in states.zip(expected)) {
                            home.result(UiText.result(code, state)!!, "Start")
                            val texts = shownTexts(card)
                            assertTrue("$code: $heading in $texts", heading in texts)
                            assertEquals(UiText.translate(code, "03  /  DONE").substringAfter("/").trim(), eyebrow.text.toString())
                            // Only verified patch and removal results offer Open game.
                            val primary = view.findViewWithTag<TextView>("next-step")
                            val again = view.findViewWithTag<TextView>("start-again")
                            if (state.getString("status") != "complete") {
                                assertEquals(UiText.translate(code, "Start"), primary.text.toString())
                                assertEquals(View.GONE, again.visibility)
                            } else {
                                assertEquals(UiText.translate(code, "Open game"), primary.text.toString())
                                assertEquals(View.VISIBLE, again.visibility)
                                assertEquals(UiText.translate(code, "Start"), again.text.toString())
                            }
                        }
                        // Translation added: four count rows, the value at the end of each, then the login note.
                        home.result(UiText.result(code, states[0])!!, "Start another patch")
                        val items = view.findViewWithTag<ViewGroup>("result-items")
                        assertEquals(View.VISIBLE, items.visibility)
                        assertEquals(4, items.childCount)
                        assertEquals("12345", shownTexts(items.getChildAt(0)).first())
                        assertEquals(View.VISIBLE, view.findViewWithTag<View>("result-note").visibility)
                        // A notice is one ink line inside ②; a failure leads with the warning disc, other notices do not.
                        home.message("Access was not allowed. Tap Start to try again.", failure = true)
                        val notice = view.findViewWithTag<TextView>("friendly-notice")
                        val noticeRow = view.findViewWithTag<View>("friendly-notice-row")
                        val mark = view.findViewWithTag<View>("notice-mark")
                        assertSame(card, noticeRow.parent)
                        assertEquals(View.VISIBLE, noticeRow.visibility)
                        assertEquals(View.VISIBLE, mark.visibility)
                        assertEquals(activity.getColor(R.color.ink), notice.currentTextColor)
                        home.message("Finish the current work before freeing space.")
                        assertEquals(View.GONE, mark.visibility)
                        // Any other state clears the counts; the eyebrow names the state, never "READY TO PLAY" on a failure.
                        home.show("Ready when you are", "Tap Start.", "Start", "start", true)
                        assertEquals(View.GONE, items.visibility)
                        assertEquals(UiText.translate(code, "03  /  READY TO PLAY").substringAfter("/").trim(), eyebrow.text.toString())
                        home.show("Start Shizuku", "Tap Open Shizuku.", "Open Shizuku", "start", false, GuidedHome.Stage.ACCESS)
                        assertEquals(UiText.translate(code, "03  /  NEEDS ACCESS").substringAfter("/").trim(), eyebrow.text.toString())
                        home.show("Work stopped", "Tap Try again.", "Try again", "start", true, GuidedHome.Stage.ATTENTION)
                        assertEquals(UiText.translate(code, "03  /  NEEDS ATTENTION").substringAfter("/").trim(), eyebrow.text.toString())
                        // One Save log for help: the recovery group's steps aside while the error card shows.
                        val recoveryExport = view.findViewWithTag<View>("export-log")
                        assertEquals(View.VISIBLE, recoveryExport.visibility)
                        home.errorDetails("Device command failed: probe")
                        assertEquals(View.GONE, recoveryExport.visibility)
                        home.logs(listOf("Log line"))
                        val root = card.parent as ViewGroup
                        val order = listOf("start-card", "error-card", "recovery-card", "live-log-scroll").map { tag ->
                            (0 until root.childCount).indexOfFirst { root.getChildAt(it).findViewWithTag<View>(tag) != null }
                        }
                        assertEquals("$code: $order", order.sorted(), order)
                        assertTrue(order.all { it >= 0 })
                        for (tag in listOf("copy-error", "error-export-log")) {
                            assertNotNull(tag, view.findViewWithTag<ViewGroup>("error-card").findViewWithTag<View>(tag))
                        }
                    }
                }
            }
        } finally { PatchLanguage.set(context, original) }
    }

    /** Running: a determinate bar in place of the button and "Step N of M · <step>"; an older record without a step keeps its line. */
    @Test fun progressShowsTheStepFromTheSavedState() {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        val context = instrumentation.targetContext
        val original = PatchLanguage.current(context)
        val saved = org.json.JSONObject().put("status", "running").put("action", "patch")
            .put("progress", "Opening game data access").put("step", "unlock_access").put("steps", 6)
        try {
            for ((code, line) in listOf("en" to "Step 3 of 6 · Unlock access", "id" to "Langkah 3 dari 6 · Buka akses")) {
                PatchLanguage.set(context, code)
                ActivityScenario.launch(MainActivity::class.java).use { scenario ->
                    scenario.onActivity { activity ->
                        val home = GuidedHome(activity) { }
                        val view = activity.window.decorView
                        val step = UiText.step(code, saved)!!
                        home.show("Working on your game", step.line, "Please wait", "start", false)
                        home.progress(true, step)
                        assertTrue("$code: $line", line in shownTexts(view.findViewWithTag<ViewGroup>("start-card")))
                        val bar = view.findViewWithTag<android.widget.ProgressBar>("progress-bar")
                        assertEquals(View.VISIBLE, bar.visibility)
                        assertFalse(bar.isIndeterminate)
                        assertEquals(3, bar.progress); assertEquals(6, bar.max)
                        assertEquals(View.GONE, view.findViewWithTag<View>("next-step").visibility)
                        assertEquals(View.VISIBLE, view.findViewWithTag<View>("stop-automatic").visibility)
                        // Without a step the bar only moves; done, the button comes back.
                        assertNull(UiText.step(code, org.json.JSONObject(saved.toString()).apply { remove("step") }))
                        home.progress(true, null)
                        assertTrue(bar.isIndeterminate)
                        home.progress(false)
                        assertEquals(View.GONE, bar.visibility)
                        assertEquals(View.VISIBLE, view.findViewWithTag<View>("next-step").visibility)
                    }
                }
            }
        } finally { PatchLanguage.set(context, original) }
    }

    @Test fun mastheadMenuShowsTheUpdateBadgeAndRoutesUtilities() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            lateinit var home: GuidedHome
            val taps = mutableListOf<String>()
            scenario.onActivity { activity ->
                home = GuidedHome(activity) { taps += it }
                // Recovery: folded until asked.
                home.show("Finish your game safely", "We will check unfinished work.", "Continue", "start", true)
                home.recoveryActions(null)
                val options = activity.window.decorView.findViewWithTag<ViewGroup>("recovery-options")
                assertEquals(View.GONE, options.visibility)
                // The toggle names what a tap will do.
                val toggle = activity.window.decorView.findViewWithTag<TextView>("show-recovery")
                assertEquals(UiText.text(activity, "Show recovery options"), toggle.text.toString())
                toggle.performClick()
                assertEquals(View.VISIBLE, options.visibility)
                assertEquals(UiText.text(activity, "Hide recovery options"), toggle.text.toString())
                toggle.performClick()
                assertEquals(View.GONE, options.visibility)
                assertEquals(UiText.text(activity, "Show recovery options"), toggle.text.toString())
                toggle.performClick()
            }
            InstrumentationRegistry.getInstrumentation().waitForIdleSync()
            scenario.onActivity { activity ->
                val view = activity.window.decorView
                val masthead = view.findViewWithTag<ViewGroup>("patcher-masthead")
                val wordmark = masthead.findViewWithTag<View>("patcher-wordmark")
                assertEquals("HONOR OF KINGS ACE", wordmark.contentDescription)
                assertTrue(wordmark.isAccessibilityHeading)
                val version = masthead.findViewWithTag<TextView>("patcher-version")
                val button = masthead.findViewWithTag<View>("overflow-menu")
                val badge = masthead.findViewWithTag<View>("update-badge")
                val installedVersion = activity.packageManager.getPackageInfo(activity.packageName, 0).versionName
                assertTrue(version.text.endsWith("v$installedVersion"))
                assertEquals(UiText.text(activity, "More options"), button.contentDescription)
                assertEquals(View.GONE, badge.visibility)
                assertEquals(UiText.text(activity, "Check for updates"), home.overflowMenu().menu.getItem(2).title)
                home.updateStatus(checking = true, available = false)
                assertTrue(button.isEnabled)
                assertEquals(UiText.text(activity, "Checking for updates…"), home.overflowMenu().menu.getItem(2).title)
                home.updateStatus(checking = false, available = true)
                assertEquals(View.VISIBLE, badge.visibility)
                assertEquals(UiText.text(activity, "More options, update available"), button.contentDescription)
                val menu = home.overflowMenu().menu
                assertEquals(UiText.text(activity, "Update available"), menu.getItem(2).title)
                assertTrue(menu.performIdentifierAction(menu.getItem(0).itemId, 0))
                assertEquals(View.VISIBLE, home.advanced.visibility)
                assertTrue(menu.performIdentifierAction(menu.getItem(0).itemId, 0))
                assertEquals(View.GONE, home.advanced.visibility)
                assertTrue(menu.performIdentifierAction(menu.getItem(1).itemId, 0))
                assertTrue(menu.performIdentifierAction(menu.getItem(2).itemId, 0))
                val help = menu.findItem(5)
                assertEquals(UiText.text(activity, "Help and issue reports"), help.title)
                assertTrue(menu.performIdentifierAction(help.itemId, 0))
                assertEquals(listOf("free_space", "check_update", "open_support"), taps)
                home.working(true)
                assertFalse(home.overflowMenu().menu.getItem(1).isEnabled)
                // The floating action stays above the scroll viewport near its trailing edge.
                val primary = view.findViewWithTag<View>("next-step")
                val scroll = view.findViewWithTag<View>("home-scroll")
                assertTrue(primary.elevation > 0)
                assertTrue(primary.width < scroll.width)
                assertFalse(generateSequence(primary.parent) { it.parent }.any { it === scroll })
                // Restore first, every other tool in the quieter group.
                val options = view.findViewWithTag<ViewGroup>("recovery-options")
                assertEquals("recover-patch", options.getChildAt(0).tag)
                val more = view.findViewWithTag<ViewGroup>("more-recovery-tools")
                assertEquals(UiText.text(activity, "More recovery tools"), shownTexts(more.getChildAt(0)).single())
                for (tag in listOf("recover-setup", "recover-apk", "verify-game", "export-log")) {
                    assertNotNull(tag, more.findViewWithTag<View>(tag))
                }
                // Every action still routes to its callback and has a 48 dp touch target.
                val keys = mapOf("recover-patch" to "recover", "recover-setup" to "setup_recover",
                    "recover-apk" to "installer", "verify-game" to "verify", "export-log" to "export")
                for ((tag, key) in keys) {
                    taps.clear()
                    assertTrue(tag, view.findViewWithTag<View>(tag).performClick())
                    assertEquals(tag, listOf(key), taps)
                }
                val minimum = 48 * activity.resources.displayMetrics.density - 1
                for (tag in keys.keys + "overflow-menu") {
                    val target = view.findViewWithTag<View>(tag)
                    assertTrue("$tag is ${target.height}px", target.height >= minimum)
                }
            }
        }
    }

    @Test fun downloadWaitUsesMatchingFloatingButtons() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                val home = GuidedHome(activity) { }
                home.show("Waiting for downloads", "", "Open game", "game", recoveryNeeded = false,
                    secondaryLabel = "Downloads finished")
                home.progress(false, canStop = true)
            }
            InstrumentationRegistry.getInstrumentation().waitForIdleSync()
            scenario.onActivity { activity ->
                val view = activity.window.decorView
                val footer = view.findViewWithTag<ViewGroup>("footer")
                val buttons = listOf("next-step", "start-again", "stop-automatic")
                    .map { view.findViewWithTag<TextView>(it) }
                val first = buttons.first()
                assertTrue(first.elevation > 0)
                for (button in buttons) {
                    assertEquals(View.VISIBLE, button.visibility)
                    assertEquals(first.elevation, button.elevation, 0f)
                    assertEquals(first.minimumHeight, button.minimumHeight)
                    assertEquals(first.currentTextColor, button.currentTextColor)
                    assertEquals(footer.width - footer.paddingRight, button.right)
                    assertTrue(button.width < footer.width - footer.paddingStart - footer.paddingEnd)
                }
                assertTrue(buttons.zipWithNext().all { (above, below) -> above.bottom <= below.top })
            }
        }
    }

    @Test fun longLogsScrollWithoutMovingHome() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            lateinit var home: GuidedHome
            scenario.onActivity { activity ->
                // Render the same view with inert callbacks and synthetic logs.
                home = GuidedHome(activity) { }
                home.logs((1..100).map { "Log line $it" })
                home.addDiagnosticLog(TextView(activity).apply { text = (1..100).joinToString("\n") { "Diagnostic $it" } })
                val menu = home.overflowMenu().menu
                assertTrue(menu.performIdentifierAction(menu.getItem(0).itemId, 0))
            }
            InstrumentationRegistry.getInstrumentation().waitForIdleSync()
            scenario.onActivity { activity ->
                for (tag in listOf("live-log-scroll", "diagnostic-log-scroll")) {
                    val scroll = activity.window.decorView.findViewWithTag<ScrollView>(tag)
                    assertTrue(scroll.getChildAt(0).height > scroll.height)
                    scroll.scrollTo(0, 0)
                    val outer = generateSequence(scroll.parent) { it.parent }.filterIsInstance<ScrollView>().first()
                    val before = outer.scrollY
                    val time = android.os.SystemClock.uptimeMillis()
                    for ((index, y) in listOf(140f, 100f, 40f, 10f).withIndex()) {
                        val event = MotionEvent.obtain(time, time + index * 30L,
                            if (index == 0) MotionEvent.ACTION_DOWN else MotionEvent.ACTION_MOVE,
                            30f, y * activity.resources.displayMetrics.density, 0)
                        scroll.dispatchTouchEvent(event); event.recycle()
                    }
                    assertTrue("$tag must consume the vertical drag", scroll.scrollY > 0)
                    assertEquals(before, outer.scrollY)
                    val cancel = MotionEvent.obtain(time, time + 150, MotionEvent.ACTION_CANCEL, 0f, 0f, 0)
                    scroll.dispatchTouchEvent(cancel); cancel.recycle()
                }
            }
        }
    }

    @Test fun repeatedStatusPollLeavesVisibleTextAlone() {
        ActivityScenario.launch(MainActivity::class.java).use { scenario ->
            scenario.onActivity { activity ->
                val home = GuidedHome(activity) { }
                fun refresh() {
                    home.show("Ready when you are", "Keep the game closed.", "Start", "start", false)
                    home.languageEnabled(true)
                    home.stopping(false)
                    home.logs(listOf("Preparation is ready"))
                }
                refresh()
                var textChanges = 0
                val watch = object : TextWatcher {
                    override fun beforeTextChanged(text: CharSequence?, start: Int, count: Int, after: Int) = Unit
                    override fun onTextChanged(text: CharSequence?, start: Int, before: Int, count: Int) { textChanges++ }
                    override fun afterTextChanged(text: Editable?) = Unit
                }
                val view = activity.window.decorView
                for (tag in listOf("next-step", "language-note", "stop-automatic", "live-patch-log", "result-note")) {
                    view.findViewWithTag<TextView>(tag).addTextChangedListener(watch)
                }
                refresh()
                assertEquals(0, textChanges)
            }
        }
    }
}
