package dev.halixm.hokacepatcher

import java.io.EOFException
import java.io.File
import java.lang.reflect.Modifier
import java.util.concurrent.ExecutionException
import java.util.concurrent.TimeoutException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Rust finds [RustWorkerBridge] methods by name and signature at run time, so nothing else checks them. */
class RustBridgeContractTest {
    private fun source(path: String): String {
        val root = generateSequence(File("").absoluteFile) { it.parentFile }
            .first { File(it, "rust/hokace/bridge").isDirectory }
        return File(root, path).readText()
    }

    @Test
    fun everyMethodRustCallsExistsWithTheSameSignature() {
        val methods = RustWorkerBridge::class.java.declaredMethods.filter { Modifier.isStatic(it.modifiers) }
        val results = mapOf("()" to "void", "bool" to "boolean", "i64" to "long", "String" to "String")
        // The nearest type before a call: its own, its variable's, or the enclosing function's.
        val result = Regex("""(?:Result<|-> |: |::<)(\(\)|bool|i64|String)(?=[,> ])""")
        val codes = mapOf("Text" to "String", "NoText" to "String", "Int" to "int", "Long" to "long", "Flag" to "boolean")
        val calls = Regex("""invoke(?:::<\w+>)?\(\s*"(\w+)",\s*&\[(.*?)]\s*,?\s*\)""", RegexOption.DOT_MATCHES_ALL)
        val found = listOf("android_worker.rs", "android_jni.rs").flatMap { name ->
            val text = source("rust/hokace/bridge/src/$name")
            calls.findAll(text).map { call ->
                val arguments = Regex("""Arg::(Text|Int|Long|Flag)\(|\blong\(|\bmaximum\b|map_or\(Arg::NoText""")
                    .findAll(call.groupValues[2]).map { argument ->
                        when {
                            argument.value.startsWith("map_or") -> "String"
                            argument.groupValues[1].isNotEmpty() -> codes.getValue(argument.groupValues[1])
                            else -> "long"
                        }
                    }.toList()
                val before = text.substring(0, call.range.first) + call.value.substringBefore('(') + " "
                call.groupValues[1] to arguments + results.getValue(result.findAll(before).last().groupValues[1])
            }
        }
        assertTrue("Rust calls not found: $found", found.size >= 28)
        for ((name, signature) in found) {
            val declared = methods.filter { it.name == name }
                .map { method -> (method.parameterTypes + method.returnType).map { it.simpleName } }
            assertTrue("$name$signature is not among $declared", signature in declared)
        }
    }

    @Test
    fun everyNativeMethodIsExportedWithTheSameParameters() {
        val types = mapOf("JObject" to "Context", "JString" to "String")
        val exported = Regex("""RustWorkerBridge_(\w+)(?:<'local>)?\((.*?)\)(?: -> (\w+))? \{""", RegexOption.DOT_MATCHES_ALL)
            .findAll(source("rust/hokace/bridge/src/android_jni.rs")).associate { match ->
                val parameters = Regex(""": (JObject|JString)<""").findAll(match.groupValues[2])
                    .map { types.getValue(it.groupValues[1]) }.toList()
                match.groupValues[1] to parameters + if (match.groupValues[3] == "jstring") "String" else "void"
            }
        val declared = RustWorkerBridge::class.java.declaredMethods.filter { Modifier.isNative(it.modifiers) }
            .associate { method -> method.name to (method.parameterTypes + method.returnType).map { it.simpleName } }
        assertEquals(declared, exported)
    }

    @Test
    fun aFailureNamesItsKindAndFirstMessage() {
        fun describe(error: Throwable) = RustWorkerBridge.describeFailure(error)
        assertEquals("refusal\nWrong package", describe(IllegalStateException("Wrong package")))
        assertEquals("refusal\nIllegalStateException", describe(IllegalStateException()))
        assertEquals("eof\nshort", describe(ExecutionException(null, EOFException("short"))))
        assertEquals("timeout\nslow", describe(TimeoutException("slow")))
        val lost = runCatching { RustWorkerBridge.gameApkInfo() }.exceptionOrNull()!!
        assertEquals("disconnected\nPrivileged device service is not connected", describe(lost))
    }
}
