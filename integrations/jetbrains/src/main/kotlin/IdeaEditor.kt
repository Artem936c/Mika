package mika.editor

import com.google.gson.JsonArray
import com.google.gson.JsonObject
import com.intellij.execution.RunManager
import com.intellij.execution.RunnerAndConfigurationSettings
import com.intellij.execution.configurations.ModuleBasedConfiguration
import com.intellij.ide.GeneralSettings
import com.intellij.ide.impl.isTrusted
import com.intellij.openapi.application.ApplicationInfo
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.command.WriteCommandAction
import com.intellij.openapi.editor.Editor
import com.intellij.openapi.editor.LogicalPosition
import com.intellij.openapi.editor.ScrollType
import com.intellij.openapi.fileEditor.FileDocumentManager
import com.intellij.openapi.fileEditor.FileEditorManager
import com.intellij.openapi.module.Module
import com.intellij.openapi.module.ModuleUtilCore
import com.intellij.openapi.project.DumbService
import com.intellij.openapi.project.Project
import com.intellij.psi.PsiDocumentManager
import com.intellij.psi.PsiElement
import com.intellij.psi.PsiNameIdentifierOwner
import com.intellij.psi.PsiRecursiveElementWalkingVisitor
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.Path
import java.security.MessageDigest
import java.util.HexFormat
import java.util.UUID
import javax.swing.SwingUtilities

internal class IdeaEditor(
    private val project: Project, private val editor: Editor, private val product: Product
) : EditorPort {
    private val doc = editor.document
    private val files = FileDocumentManager.getInstance()
    private val file = files.getFile(doc)
    private val owner = SwingUtilities.getWindowAncestor(editor.contentComponent)
    private val window = UUID.randomUUID().toString()
    private val language = language(file?.extension)
    private val psi = PsiDocumentManager.getInstance(project)
    private val build = ApplicationInfo.getInstance().build.asStringWithoutProductCode()

    private fun configuration(settings: RunnerAndConfigurationSettings?, module: Module?): JsonObject? {
        if (settings == null || module == null || module.isDisposed) return null
        val config = settings.configuration as? ModuleBasedConfiguration<*, *> ?: return null
        if (config.configurationModule.module != module) return null
        return json("name" to settings.name, "kind" to settings.type.id)
    }

    private fun modules() = Modules(
        ProductModule.available().mapTo(mutableSetOf()) { it.id }, DumbService.isDumb(project)
    )

    private fun writable(): Boolean {
        val settings = GeneralSettings.getInstance()
        val selection = editor.selectionModel
        return !settings.isSaveOnFrameDeactivation && !settings.isAutoSaveIfInactive &&
            !editor.isViewer && doc.isWritable && file?.isWritable == true &&
            doc.getRangeGuard(selection.selectionStart, selection.selectionEnd) == null
    }

    override fun current(): JsonObject? {
        ApplicationManager.getApplication().assertIsDispatchThread()
        if (project.isDisposed || editor.isDisposed || !project.isOpen || !project.isTrusted() ||
            file == null || !file.isValid || !file.isInLocalFileSystem || files.getFile(doc) !== file ||
            owner == null || SwingUtilities.getWindowAncestor(editor.contentComponent) !== owner ||
            !editor.contentComponent.isShowing || editor.project !== project ||
            FileEditorManager.getInstance(project).selectedTextEditor !== editor ||
            editor.caretModel.caretCount != 1 || editor.isColumnMode || doc.isInBulkUpdate ||
            doc.textLength > 2097152 || doc.modificationStamp !in 0 until (1L shl 53)) return null
        val root = Path.of(project.basePath ?: return null).normalize()
        val path = file.toNioPath().normalize()
        if (!root.isAbsolute || !path.startsWith(root) || root.toString().startsWith("\\\\")) return null
        val modules = modules()
        val module = ModuleUtilCore.findModuleForFile(file, project)
        val selected = configuration(RunManager.getInstance(project).selectedConfiguration, module)
        val selection = editor.selectionModel
        return json(
            "identity" to json(
                "product" to "jetbrains", "pid" to ProcessHandle.current().pid(), "window" to window,
                "root" to root.toString(), "path" to path.toString(),
                "jetbrains" to json(
                    "product" to product.id, "build" to build, "module" to module?.name,
                    "language" to language, "configuration" to selected
                )
            ),
            "trusted" to true, "dirty" to files.isDocumentUnsaved(doc), "version" to doc.modificationStamp,
            "selection" to JsonArray().apply { add(selection.selectionStart); add(selection.selectionEnd) },
            "features" to json(
                "reveal" to true, "edit" to writable(), "diagnostics" to false,
                "tests" to false, "debug" to false
            ),
            "environment" to modules.status(language, psi.isCommitted(doc) && psi.getPsiFile(doc) != null)
        )
    }

    override fun diskMatches(digest: String): Boolean {
        val path = file?.toNioPath() ?: return false
        if (path.toRealPath() != path || !Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS)) return false
        val bytes = Files.newInputStream(path, LinkOption.NOFOLLOW_LINKS).use { it.readNBytes(2097153) }
        return bytes.size <= 2097152 &&
            HexFormat.of().formatHex(MessageDigest.getInstance("SHA-256").digest(bytes)) == digest
    }

    private fun declarations(): JsonArray {
        val rows = JsonArray()
        val source = psi.getPsiFile(doc) ?: return rows
        source.accept(object : PsiRecursiveElementWalkingVisitor() {
            private var visited = 0
            override fun visitElement(element: PsiElement) {
                if (++visited >= 8000 || rows.size() >= 32) { stopWalking(); return }
                val identifier = (element as? PsiNameIdentifierOwner)?.nameIdentifier
                if (identifier != null && identifier.textLength in 1..120) {
                    val offset = identifier.textRange.startOffset
                    if (offset in 0 until doc.textLength) {
                        rows.add(json("name" to identifier.text, "line" to (doc.getLineNumber(offset) + 1)))
                    }
                }
                super.visitElement(element)
            }
        })
        return rows
    }

    override fun inspect(): JsonObject {
        val file = requireNotNull(file)
        val modules = modules()
        val text = doc.text
        val data = json("text" to text)
        if (modules.indexing) return data
        val module = ModuleUtilCore.findModuleForFile(file, project)
        val configurations = JsonArray()
        RunManager.getInstance(project).allSettings.asSequence()
            .mapNotNull { configuration(it, module) }.take(12).forEach { configurations.add(it) }
        data.add("configurations", configurations)
        if (modules.symbols(language, psi.isCommitted(doc))) {
            data.add("symbols", declarations())
            data.add("tests", modules.hints(language, text))
            if (modules.sql(language)) {
                psi.getPsiFile(doc)?.language?.id?.let { data.addProperty("dialect", it) }
            }
        }
        if (!files.isDocumentUnsaved(doc)) {
            ProductModule.available().singleOrNull { it.id == "debugger" }?.pausedLine(project, file)
                ?.takeIf { it <= doc.lineCount }?.let { data.addProperty("paused_line", it) }
        }
        return data
    }

    override fun reveal(line: Int): Boolean {
        if (line !in 1..doc.lineCount) return false
        editor.scrollingModel.scrollTo(LogicalPosition(line - 1, 0), ScrollType.CENTER)
        return true
    }

    override fun replace(start: Int, end: Int, value: String, expected: JsonObject, live: () -> Boolean): Boolean {
        var changed = false
        WriteCommandAction.runWriteCommandAction(project, "Mika", null, Runnable {
            if (current() == expected && !files.isDocumentUnsaved(doc) && writable() && live()) {
                doc.replaceString(start, end, value)
                changed = true
            }
        })
        return changed
    }
}
