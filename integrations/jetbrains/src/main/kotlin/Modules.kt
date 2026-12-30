package mika.editor

import com.google.gson.JsonArray

internal enum class Product(val id: String, vararg val codes: String) {
    IDEA("idea", "IC", "IU"), PYCHARM("pycharm", "PY", "PC"), WEBSTORM("webstorm", "WS"),
    RIDER("rider", "RD"), CLION("clion", "CL"), GOLAND("goland", "GO"),
    PHPSTORM("phpstorm", "PS"), RUSTROVER("rustrover", "RR"), DATAGRIP("datagrip", "DB");

    companion object {
        fun detect(code: String) = entries.singleOrNull { code in it.codes }
    }
}

/** A file extension suggests a language. Only an enabled product dependency
 * and the current editor state can make its PSI or test hints available. */
internal fun language(extension: String?) = when (extension?.lowercase()) {
    "java" -> "java"
    "kt", "kts" -> "kotlin"
    "py", "pyw" -> "python"
    "js", "jsx", "mjs", "cjs", "ts", "tsx" -> "javascript"
    "cs" -> "rider"
    "cpp", "cc", "c", "cxx", "h", "hpp" -> "cpp"
    "go" -> "go"
    "php" -> "php"
    "rs" -> "rust"
    "sql" -> "database"
    else -> "other"
}

internal data class Modules(val loaded: Set<String>, val indexing: Boolean) {
    fun symbols(language: String, committed: Boolean) = !indexing && committed &&
        language in loaded && language != "other"

    fun sql(language: String) = language == "database" && !indexing && language in loaded

    fun status(language: String, committed: Boolean) = json(
        "indexing" to indexing, "symbols" to symbols(language, committed),
        "modules" to JsonArray().also { all -> loaded.sorted().forEach { all.add(it) } }
    )

    // These are bounded lexical hints, never a test discovery or result API.
    fun hints(language: String, text: String): JsonArray {
        val rows = JsonArray()
        if (indexing || language !in loaded) return rows
        val signature = when (language) {
            "cpp" -> Regex("""^\s*(?:TEST|TEST_F|TEST_P|TEST_METHOD)\s*\(([^)]{1,120})\)""")
            "go" -> Regex("""^\s*func\s+(Test\w{1,116})\(""")
            "php" -> Regex("""^\s*(?:public\s+)?function\s+(test\w{1,116})\(""")
            "python" -> Regex("""^\s*(?:async\s+)?def\s+(test_\w{1,115})\(""")
            "javascript" -> Regex("""^\s*(?:it|test)\s*\(\s*["']([^"']{1,120})["']""")
            "java", "kotlin", "rider", "rust" ->
                Regex("""(?:^|\s)(?:void|fun|fn|Task)\s+(\w{1,120})\s*\(""")
            else -> return rows
        }
        val annotation = when (language) {
            "java", "kotlin" -> Regex("""^\s*@(?:Test|ParameterizedTest)\b""")
            "rider" -> Regex("""^\s*\[(?:Fact|Test|Theory|TestMethod)\b""")
            "rust" -> Regex("""^\s*#\[(?:tokio::)?test\]""")
            else -> null
        }
        var previous = false
        for ((index, line) in text.lineSequence().withIndex()) {
            if (rows.size() >= 32 || index > 25000) break
            if (line.length > 512) { previous = false; continue }
            if (annotation != null) {
                val annotated = annotation.containsMatchIn(line)
                if (!previous && !annotated) continue
                previous = annotated
            }
            val match = signature.find(line) ?: continue
            previous = false
            rows.add(json("line" to index + 1, "name" to match.groupValues[1]))
        }
        return rows
    }
}
