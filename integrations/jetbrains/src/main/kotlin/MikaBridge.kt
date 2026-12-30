package mika.editor

import com.google.gson.JsonObject
import com.intellij.ide.impl.isTrusted
import com.intellij.notification.NotificationGroupManager
import com.intellij.notification.NotificationType
import com.intellij.openapi.Disposable
import com.intellij.openapi.actionSystem.ActionUpdateThread
import com.intellij.openapi.actionSystem.AnActionEvent
import com.intellij.openapi.application.ApplicationInfo
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.application.ModalityState
import com.intellij.openapi.fileEditor.FileEditorManager
import com.intellij.openapi.progress.ProcessCanceledException
import com.intellij.openapi.project.DumbAwareAction
import com.intellij.openapi.project.Project
import com.intellij.openapi.ui.DialogWrapper
import java.util.Locale
import java.util.concurrent.atomic.AtomicReference
import javax.swing.JComponent
import javax.swing.JPasswordField

private fun label(en: String, ru: String) = if (Locale.getDefault().language == "ru") ru else en

private fun notice(project: Project, message: String, warning: Boolean = false) {
    if (project.isDisposed) return
    val type = if (warning) NotificationType.WARNING else NotificationType.INFORMATION
    NotificationGroupManager.getInstance().getNotificationGroup("Mika.Editor")
        .createNotification(message, type).notify(project)
}

private class Invitation(project: Project) : DialogWrapper(project) {
    private val field = JPasswordField(38)
    init {
        title = label("Mika · one-time code for the active tab", "Мика · код для активной вкладки")
        init()
    }
    override fun createCenterPanel(): JComponent = field
    override fun getPreferredFocusedComponent(): JComponent = field
    fun read(): Connection? {
        if (!showAndGet()) return null
        val value = field.password
        return try { Connection.parse(String(value)) } finally { value.fill(' '); field.text = "" }
    }
}

internal abstract class ProjectAction : DumbAwareAction() {
    override fun getActionUpdateThread() = ActionUpdateThread.BGT
    override fun update(event: AnActionEvent) {
        val project = event.project
        event.presentation.isEnabled = project != null && project.isOpen && !project.isDefault && !project.isDisposed
    }
}

internal class Connect : ProjectAction() {
    override fun actionPerformed(event: AnActionEvent) {
        val project = event.project ?: return
        if (!project.isDefault && project.isOpen) project.getService(PairingService::class.java).pair()
    }
}

internal class Disconnect : ProjectAction() {
    override fun actionPerformed(event: AnActionEvent) {
        event.project?.getService(PairingService::class.java)?.disconnect()
    }
}

/** Explicitly started by Tools, scoped to one project, never auto-reconnected. */
internal class PairingService(private val project: Project) : Disposable {
    private val active = AtomicReference<Connection?>()
    private val closed = label("Mika disconnected. Check the selected tab and code.",
        "Мика отключена. Проверь выбранную вкладку и код.")

    fun pair() {
        val editor = FileEditorManager.getInstance(project).selectedTextEditor
        val product = Product.detect(ApplicationInfo.getInstance().build.productCode)
        if (editor == null || product == null || !project.isTrusted()) {
            notice(project, label("Open a local file in a trusted project.",
                "Открой локальный файл в доверенном проекте."), true)
            return
        }
        val channel = try { Invitation(project).read() } catch (_: IllegalArgumentException) {
            notice(project, closed, true)
            return
        } ?: return
        if (project.isDisposed || editor.isDisposed || !project.isTrusted() ||
            FileEditorManager.getInstance(project).selectedTextEditor !== editor) {
            channel.close()
            notice(project, closed, true)
            return
        }
        active.getAndSet(channel)?.close()
        val app = ApplicationManager.getApplication()
        val session = EditorSession(IdeaEditor(project, editor, product))
        app.executeOnPooledThread(Runnable {
            try {
                var first = true
                channel.use { wire ->
                    wire.run { request, live ->
                        var response: JsonObject? = null
                        app.invokeAndWait({
                            if (!project.isDisposed && active.get() === channel) {
                                response = session.handle(request, live)
                                if (first && response?.has("document") == true) {
                                    first = false
                                    notice(project, label("Mika connected to this tab. Use Tools to disconnect.",
                                        "Мика подключена к вкладке. Отключение в меню Tools."))
                                }
                            }
                        }, ModalityState.nonModal())
                        requireNotNull(response)
                    }
                }
            } catch (cancelled: ProcessCanceledException) {
                throw cancelled
            } catch (_: Exception) {
                // No pairing code, editor text or host exception enters the log.
            } finally {
                if (active.compareAndSet(channel, null) && !project.isDisposed) {
                    app.invokeLater({ notice(project, closed) }, ModalityState.nonModal())
                }
            }
        })
    }

    fun disconnect() { active.getAndSet(null)?.close() }
    override fun dispose() = disconnect()
}
