package mika.editor

import com.google.gson.JsonArray
import com.google.gson.JsonObject
import java.io.EOFException
import java.nio.file.Path
import java.util.HexFormat

private class Fake(root: Path, product: Product = Product.CLION) : EditorPort {
    var source = "int held = 0;\n"
    var reveals = 0
    var writes = 0
    var disk = true
    val doc = json(
        "identity" to json(
            "product" to "jetbrains", "pid" to 22, "window" to "test-100",
            "root" to root.toString(), "path" to root.resolve("source.cpp").toString(),
            "jetbrains" to json(
                "product" to product.id, "build" to "243.28141.41", "module" to "demo", "language" to "cpp",
                "configuration" to json("name" to "Test", "kind" to "Demo")
            )
        ),
        "version" to 8, "selection" to JsonArray().apply { add(4); add(8) },
        "trusted" to true, "dirty" to false,
        "features" to json(
            "reveal" to true, "edit" to true, "diagnostics" to false, "tests" to false, "debug" to false
        ),
        "environment" to Modules(setOf("cpp", "debugger"), false).status("cpp", true)
    )
    override fun current() = doc.deepCopy()
    override fun diskMatches(digest: String) = disk
    override fun inspect() = json("text" to source)
    override fun reveal(line: Int): Boolean { reveals++; return line == 1 }
    override fun replace(start: Int, end: Int, value: String, expected: JsonObject, live: () -> Boolean): Boolean {
        if (!live() || current() != expected) return false
        writes++
        source = source.replaceRange(start, end, value)
        doc.addProperty("version", 9)
        doc.addProperty("dirty", true)
        return true
    }
}

private fun request(root: Path, action: String) = json(
    "action" to action, "root" to root.toString(), "path" to root.resolve("source.cpp").toString(),
    "task" to "42.7", "disk" to "a".repeat(64), "deadline" to System.currentTimeMillis() + 4000
)

private fun missingModuleDoesNotClaimCapability() {
    val products = mapOf(
        "IC" to Product.IDEA, "IU" to Product.IDEA, "PY" to Product.PYCHARM, "PC" to Product.PYCHARM,
        "WS" to Product.WEBSTORM, "RD" to Product.RIDER, "CL" to Product.CLION, "GO" to Product.GOLAND,
        "PS" to Product.PHPSTORM, "RR" to Product.RUSTROVER, "DB" to Product.DATAGRIP
    )
    for ((id, product) in products) check(Product.detect(id) == product)
    check(Product.detect("AI") == null)
    val active = Modules(setOf("cpp", "debugger"), false)
    check(active.symbols("cpp", true))
    check(!active.symbols("java", true))
    check(!active.symbols("cpp", false))
    check(!active.copy(indexing = true).symbols("cpp", true))
    check(!active.copy(loaded = emptySet()).symbols("cpp", true))
    check(!active.copy(indexing = true).hints("cpp", "TEST(Demo, Hold) {}").iterator().hasNext())
    check(active.hints("cpp", "TEST(Demo, Hold) {}").size() == 1)
    check(active.hints("rider", "[Test] public void Hold() {}").size() == 0)
    check(!active.sql("database"))
    check(Modules(setOf("database"), false).sql("database"))
    check(!Modules(setOf("database"), true).sql("database"))
    val signatures = mapOf(
        "java" to "@Test public void hold() {}",
        "kotlin" to "@Test\nfun hold() {}",
        "python" to "def test_hold(): pass",
        "javascript" to "test('hold', () => {})",
        "rider" to "[Fact] public void Hold() {}",
        "cpp" to "TEST(Hold, Once) {}",
        "go" to "func TestHold(t *testing.T) {}",
        "php" to "public function testHold() {}",
        "rust" to "#[test]\nfn hold() {}"
    )
    for ((id, text) in signatures) {
        val present = Modules(setOf(id), false)
        check(present.hints(id, text).size() == 1) { id }
        check(present.copy(indexing = true).hints(id, text).size() == 0)
        check(present.copy(loaded = emptySet()).hints(id, text).size() == 0)
    }
}

private fun changesInvalidateOwner() {
    val root = Path.of("project").toAbsolutePath()
    val fake = Fake(root)
    val session = EditorSession(fake)
    val expected = session.handle(request(root, "read")) { true }.getAsJsonObject("document")
    val reveal = request(root, "reveal").apply { add("expected", expected); addProperty("line", 1) }
    check(!session.handle(reveal) { true }.has("error") && fake.reveals == 1)
    val edit = request(root, "replace").apply { add("expected", expected); addProperty("replacement", "seen") }
    fake.doc.getAsJsonObject("environment").addProperty("indexing", true)
    check(session.handle(edit) { true }.has("error"))
    fake.doc.getAsJsonObject("environment").addProperty("indexing", false)
    fake.disk = false
    check(session.handle(edit) { true }.has("error"))
    fake.disk = true
    check(session.handle(edit) { false }.has("error"))
    fake.doc.addProperty("trusted", false)
    check(session.handle(edit) { true }.has("error"))
    fake.doc.addProperty("trusted", true)
    val identity = fake.doc.getAsJsonObject("identity")
    val platform = identity.getAsJsonObject("jetbrains")
    platform.addProperty("module", "other")
    check(session.handle(edit) { true }.has("error"))
    platform.addProperty("module", "demo")
    platform.getAsJsonObject("configuration").addProperty("name", "Other")
    check(session.handle(edit) { true }.has("error"))
    platform.getAsJsonObject("configuration").addProperty("name", "Test")
    check(fake.writes == 0)
    check(!session.handle(edit) { true }.has("error"))
    check(fake.writes == 1 && fake.source == "int seen = 0;\n")
    check(session.handle(edit) { true }.has("error"))
    val dirty = session.handle(request(root, "read")) { true }.getAsJsonObject("document")
    edit.add("expected", dirty)
    check(session.handle(edit) { true }.has("error") && fake.writes == 1)
}

private fun paired() {
    val fake = Fake(Path.of(System.getenv("MIKA_FIXTURE")))
    val session = EditorSession(fake)
    val channel = Connection.parse(System.getenv("MIKA_PAIR_CODE"))
    try {
        channel.use { it.run(session::handle) }
        error("expected broker close")
    } catch (_: EOFException) {
        check(fake.writes == 1 && fake.reveals == 1 && fake.source == "int seen = 0;\n")
    }
}

fun main(args: Array<String>) {
    if (args.contentEquals(arrayOf("--paired"))) return paired()
    missingModuleDoesNotClaimCapability()
    changesInvalidateOwner()
    val tag = Connection.sign(ByteArray(16) { 0xaa.toByte() }, ByteArray(32), 'I', 1, byteArrayOf(1, 2, 3))
    check(HexFormat.of().formatHex(tag) == "e97069ae810d7d61f3e4a2681d0e4b25748310517c095629f1727348cda3eb36")
    for (bad in listOf("localhost:80", "1023-" + "0".repeat(32), "65536-" + "a".repeat(32))) {
        check(runCatching { Connection.parse(bad) }.isFailure)
    }
    println("JetBrains adapter tests passed for nine products, indexing, modules, trust, version, edits and protocol.")
}
