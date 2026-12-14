package dev.halixm.hokacepatcher

import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertThrows
import org.junit.Test
import kotlin.io.path.createTempDirectory

class DurableFilesTest {
    @Test
    fun `writeAtomic rejects missing parent directory`() {
        val root = createTempDirectory("durable-files-missing").toFile()
        try {
            val target = File(root, "missing/data.json")
            assertThrows(IllegalStateException::class.java) {
                DurableFiles.writeAtomic(target, "{}".toByteArray())
            }
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun `writeAtomic rejects symlinked target and backup siblings`() {
        val root = createTempDirectory("durable-files-symlink").toFile()
        try {
            val real = File(root, "real.json").apply { writeText("{}") }
            for (suffix in listOf("", ".bak", ".new")) {
                val dir = File(root, "case-${suffix.ifEmpty { "base" }}").apply { mkdirs() }
                val target = File(dir, "state.json")
                val link = File(dir, "state.json$suffix").toPath()
                Files.createSymbolicLink(link, real.toPath())
                assertThrows(IllegalStateException::class.java) {
                    DurableFiles.writeAtomic(target, "{}".toByteArray())
                }
            }
        } finally {
            root.deleteRecursively()
        }
    }
}
