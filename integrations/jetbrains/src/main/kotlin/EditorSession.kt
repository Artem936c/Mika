package mika.editor

import com.google.gson.JsonElement
import com.google.gson.JsonNull
import com.google.gson.JsonObject

internal fun json(vararg pairs: Pair<String, Any?>) = JsonObject().apply {
    for ((key, value) in pairs) {
        when (value) {
            null -> add(key, JsonNull.INSTANCE)
            is JsonElement -> add(key, value)
            is String -> addProperty(key, value)
            is Number -> addProperty(key, value)
            is Boolean -> addProperty(key, value)
            else -> error("Unsupported editor field")
        }
    }
}

internal interface EditorPort {
    fun current(): JsonObject?
    fun diskMatches(digest: String): Boolean
    fun inspect(): JsonObject
    fun reveal(line: Int): Boolean
    fun replace(start: Int, end: Int, value: String, expected: JsonObject, live: () -> Boolean): Boolean
}

/** Called entirely on the editor dispatch thread. */
internal class EditorSession(private val editor: EditorPort) {
    private var task: String? = null
    private var disk: String? = null
    private var identity: JsonObject? = null
    private var last: JsonObject? = null

    fun handle(request: JsonObject, connected: () -> Boolean): JsonObject {
        val owner = request["task"].asString
        val deadline = request["deadline"].asLong
        val digest = request["disk"].asString
        val action = request["action"].asString
        fun live() = (deadline - System.currentTimeMillis()) in 1..5000 && connected()
        fun fail(reason: String) = json("task" to owner, "error" to reason)
        if (!live()) return fail("expired")
        val current = editor.current() ?: return fail("restricted")
        if (!current["trusted"].asBoolean) return fail("restricted")
        val id = current.getAsJsonObject("identity")
        if (!owner.matches(Regex("""[0-9]+[.][0-9]+""")) || !digest.matches(Regex("[a-f0-9]{64}")) ||
            id["root"] != request["root"] || id["path"] != request["path"] ||
            task?.let { it != owner } == true || disk?.let { it != digest } == true ||
            identity?.let { it != id } == true) return fail("wrong_editor")

        fun report(doc: JsonObject, data: JsonObject = JsonObject()): JsonObject {
            if (editor.current() != doc) return fail("changed")
            data.add("document", doc)
            data.addProperty("task", owner)
            return data
        }

        if (action == "ping") return report(current)
        if (!editor.diskMatches(digest)) return fail("changed")
        if (action == "read") {
            val data = editor.inspect()
            if (data["text"].asString.toByteArray().size > 2097152) return fail("unsupported")
            task = owner
            disk = digest
            identity = id.deepCopy()
            last = current.deepCopy()
            return report(current, data)
        }
        if (last != current || current != request["expected"]) return fail("changed")
        val features = current.getAsJsonObject("features")
        if (action == "reveal") {
            val line = request["line"].asInt
            if (!features["reveal"].asBoolean || line < 1) return fail("unsupported")
            if (!live()) return fail("expired")
            return if (editor.reveal(line)) report(current) else fail("unsupported")
        }
        if (action != "replace") return fail("unsupported")
        if (current["dirty"].asBoolean || !features["edit"].asBoolean ||
            !request.getAsJsonPrimitive("replacement").isString) return fail("restricted")
        val replacement = request["replacement"].asString
        val selection = current.getAsJsonArray("selection")
        val start = selection[0].asInt
        val end = selection[1].asInt
        val before = editor.inspect()["text"].asString
        if (start < 0 || end <= start || end > before.length || replacement.length > 8192 ||
            before.substring(start, end) == replacement) return fail("restricted")
        val wanted = before.replaceRange(start, end, replacement)
        last = null
        if (editor.current() != current || !editor.diskMatches(digest)) return fail("changed")
        if (!live()) return fail("expired")
        if (!editor.replace(start, end, replacement, current, ::live)) return fail("unknown")
        val after = editor.current() ?: return fail("unknown")
        if (after["identity"] != id || !after["dirty"].asBoolean || !after["trusted"].asBoolean ||
            after["version"].asLong <= current["version"].asLong) return fail("unknown")
        val read = editor.inspect()
        return if (read["text"].asString == wanted) report(after, read) else fail("unknown")
    }
}
